//! Follow an append-only JSONL file and emit parsed [`Line`]s.
//!
//! Existing content is parsed first, then appends are picked up from `notify`
//! events (kqueue/inotify) with a 1 s poll as a fallback for filesystems that
//! do not deliver events. Truncation or rotation restarts from byte 0.

use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc as std_mpsc, Arc};
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use tokio::sync::mpsc;

use crate::transcript::Line;

/// Poll interval when no filesystem event arrives.
pub const POLL_INTERVAL: Duration = Duration::from_secs(1);

static LIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Tailers currently alive (their threads stop when dropped).
pub fn live_count() -> usize {
    LIVE.load(Ordering::Relaxed)
}

/// Tests that assert on [`live_count`], or open many tailers at once, hold
/// this so they do not count each other's threads (the counter is
/// process-wide and the test harness runs tests in parallel).
#[cfg(test)]
pub static TEST_TAILERS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A running tailer. Drop it (or call [`Tailer::stop`]) to end the thread.
pub struct Tailer {
    rx: mpsc::UnboundedReceiver<Line>,
    stop: Arc<AtomicBool>,
    /// Set before the lines of a rewound file come again from its start.
    rewound: Arc<AtomicBool>,
    path: PathBuf,
}

impl Tailer {
    /// Start tailing `path`. The file need not exist yet; it is picked up
    /// when created. Existing content is delivered first, in order.
    pub fn open(path: impl AsRef<Path>) -> std::io::Result<Tailer> {
        let path = path.as_ref().to_path_buf();
        let (tx, rx) = mpsc::unbounded_channel();
        let stop = Arc::new(AtomicBool::new(false));
        let rewound = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            path: path.clone(),
            tx,
            stop: stop.clone(),
            rewound: rewound.clone(),
        };
        std::thread::Builder::new()
            .name(format!("tail:{}", path.display()))
            .spawn(move || worker.run())?;
        LIVE.fetch_add(1, Ordering::Relaxed);
        Ok(Tailer {
            rx,
            stop,
            rewound,
            path,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Next line, or `None` once the tailer has stopped.
    pub async fn recv(&mut self) -> Option<Line> {
        self.rx.recv().await
    }

    /// Non-blocking variant for render loops.
    pub fn try_recv(&mut self) -> Option<Line> {
        self.rx.try_recv().ok()
    }

    /// Lines read and not yet taken.
    #[cfg(test)]
    pub fn queued(&self) -> usize {
        self.rx.len()
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Whether the file was rewound (shrunk or rewritten in place) since
    /// the last call: the lines given out after it start again from the
    /// file's first one, so what was applied before must be dropped. Set
    /// before those lines are sent, so a line received after it is seen
    /// here.
    pub fn take_rewound(&self) -> bool {
        self.rewound.swap(false, Ordering::AcqRel)
    }
}

impl Drop for Tailer {
    fn drop(&mut self) {
        self.stop();
        LIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Whether a watcher's event may mean new content. inotify also reports each
/// open and close of a watched file, so of every read of ours: one that woke
/// the next read would never let it rest.
pub(crate) fn is_change(event: notify::Result<notify::Event>) -> bool {
    event.is_ok_and(|e| !matches!(e.kind, notify::EventKind::Access(_)))
}

/// The file shrank: the [`Reader`] is back at byte 0 and gave out nothing.
#[derive(Debug, PartialEq, Eq)]
pub struct Rewound;

/// Reads a JSONL file from where the last read ended, one parsed line at a
/// time: only the line being parsed is held in memory.
#[derive(Debug)]
pub struct Reader {
    path: PathBuf,
    offset: u64,
    /// The last line, while its newline is not there yet.
    partial: Vec<u8>,
    /// Device and inode of the file first read.
    file: Option<(u64, u64)>,
    /// Its first bytes as read, up to [`HEAD_BYTES`]: a file rewritten in
    /// place keeps its inode, but not these.
    head: Vec<u8>,
}

/// How much of a file's start tells it from another one: a transcript's
/// first line holds its session id and first timestamp.
const HEAD_BYTES: usize = 4096;

/// The first `n` bytes of `file`, or fewer when it is shorter.
fn head_of(file: &mut File, n: usize) -> Vec<u8> {
    use std::io::Read;
    let mut out = Vec::with_capacity(n);
    if file.seek(SeekFrom::Start(0)).is_ok() {
        let _ = file.take(n as u64).read_to_end(&mut out);
    }
    out
}

impl Reader {
    pub fn new(path: impl AsRef<Path>) -> Reader {
        Reader {
            path: path.as_ref().to_path_buf(),
            offset: 0,
            partial: Vec::new(),
            file: None,
            head: Vec::new(),
        }
    }

    /// Whether another file took the place of the one being read. Only the
    /// inode, so it costs no open: a file rewritten in place is found by the
    /// next [`Reader::read`], which then rewinds.
    pub fn is_replaced(&self) -> bool {
        self.file.is_some() && file_id(std::fs::metadata(&self.path)) != self.file
    }

    /// Whether `file` starts with the bytes read from it so far.
    fn same_head(&self, file: &mut File) -> bool {
        self.head.is_empty() || head_of(file, self.head.len()) == self.head
    }

    /// Whether the file has something this reader did not read yet.
    pub fn is_behind(&self) -> bool {
        std::fs::metadata(&self.path).is_ok_and(|m| m.len() != self.offset)
    }

    /// Calls `each` for every line since the last read, blank and unreadable
    /// ones left out, until it breaks. A last line without its newline counts
    /// once it is whole JSON. A missing file has no lines.
    pub fn read(&mut self, each: impl FnMut(Line) -> ControlFlow<()>) -> Result<(), Rewound> {
        let Ok(mut file) = File::open(&self.path) else {
            return Ok(());
        };
        let meta = file.metadata();
        let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        self.file = self.file.or(file_id(meta));
        if len < self.offset || !self.same_head(&mut file) {
            self.offset = 0;
            self.partial.clear();
            self.head.clear();
            return Err(Rewound);
        }
        if len == self.offset || file.seek(SeekFrom::Start(self.offset)).is_err() {
            return Ok(());
        }
        // The head first, from what was on disk when the file was opened
        // (appends never change those bytes), so a rewrite during the read
        // cannot pair another file's head with this offset.
        let want = (len as usize).min(HEAD_BYTES);
        if self.head.len() < want {
            self.head = head_of(&mut file, want);
            if file.seek(SeekFrom::Start(self.offset)).is_err() {
                return Ok(());
            }
        }
        // No further than it was then: what a rewrite puts behind that place
        // is no next line. An append's lines come with the next read.
        let seen = std::io::Read::take(file, len - self.offset);
        self.offset += read_lines(&mut BufReader::new(seen), &mut self.partial, each);
        Ok(())
    }
}

fn file_id(meta: std::io::Result<std::fs::Metadata>) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    meta.ok().map(|m| (m.dev(), m.ino()))
}

/// The lines of `input`, the first one continuing `partial`; what follows the
/// last newline stays there. Returns the bytes read.
fn read_lines(
    input: &mut impl BufRead,
    partial: &mut Vec<u8>,
    mut each: impl FnMut(Line) -> ControlFlow<()>,
) -> u64 {
    let mut read = 0;
    loop {
        let before = partial.len();
        // An error ends the read like the end of the file does.
        let _ = input.read_until(b'\n', partial);
        read += (partial.len() - before) as u64;
        let is_whole = partial.last() == Some(&b'\n');
        let line = Line::parse(String::from_utf8_lossy(partial).trim());
        if is_whole || line.is_ok() {
            partial.clear();
        }
        if line.is_ok_and(|l| each(l).is_break()) || !is_whole {
            return read;
        }
    }
}

struct Worker {
    path: PathBuf,
    tx: mpsc::UnboundedSender<Line>,
    stop: Arc<AtomicBool>,
    rewound: Arc<AtomicBool>,
}

impl Worker {
    fn run(self) {
        // Watch the parent so we also see the file being created or replaced.
        let (ev_tx, ev_rx) = std_mpsc::channel::<()>();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if is_change(res) {
                let _ = ev_tx.send(());
            }
        })
        .ok();
        if let (Some(w), Some(parent)) = (watcher.as_mut(), self.path.parent()) {
            let _ = w.watch(parent, RecursiveMode::NonRecursive);
        }
        // kqueue only reports writes for a watched *file*, so add that watch
        // as soon as the file exists (and again after it is replaced).
        let mut file_watched = false;

        let mut reader = Reader::new(&self.path);
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return;
            }
            if !file_watched && self.path.exists() {
                if let Some(w) = watcher.as_mut() {
                    file_watched = w.watch(&self.path, RecursiveMode::NonRecursive).is_ok();
                }
            }
            let mut is_receiver_gone = false;
            let read = reader.read(|line| match self.tx.send(line) {
                Ok(()) => ControlFlow::Continue(()),
                Err(_) => {
                    is_receiver_gone = true;
                    ControlFlow::Break(())
                }
            });
            match read {
                Ok(()) if is_receiver_gone => return,
                Ok(()) => {}
                Err(Rewound) => {
                    self.rewound.store(true, Ordering::Release);
                    // The inode may have changed; re-arm the file watch and
                    // read the new content right away.
                    if let Some(w) = watcher.as_mut() {
                        let _ = w.unwatch(&self.path);
                    }
                    file_watched = false;
                    continue;
                }
            }
            // Block until an event or the poll interval; drain bursts.
            let _ = ev_rx.recv_timeout(POLL_INTERVAL);
            while ev_rx.try_recv().is_ok() {}
        }
    }
}

/// Parse a whole file synchronously (benchmarks, and callers that need the
/// lines more than once).
pub fn parse_file(path: impl AsRef<Path>) -> std::io::Result<Vec<Line>> {
    let mut out = Vec::new();
    read_lines(
        &mut BufReader::new(File::open(path)?),
        &mut Vec::new(),
        |line| {
            out.push(line);
            ControlFlow::Continue(())
        },
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::Instant;
    use tokio::time::timeout;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cctop-tail-{}-{}", std::process::id(), name));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("session.jsonl")
    }

    fn line(n: usize) -> String {
        format!(r#"{{"type":"queue-operation","operation":"enqueue","timestamp":"{n}"}}"#)
    }

    async fn next(t: &mut Tailer) -> Line {
        timeout(Duration::from_millis(500), t.recv())
            .await
            .expect("line within 500 ms")
            .expect("tailer alive")
    }

    /// Hands out `data` and counts the bytes taken.
    struct Counted<'a>(&'a [u8], &'a std::cell::Cell<usize>);

    impl std::io::Read for Counted<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = std::io::Read::read(&mut self.0, buf)?;
            self.1.set(self.1.get() + n);
            Ok(n)
        }
    }

    #[test]
    fn a_line_is_given_out_before_the_rest_of_the_file_is_read() {
        let text = (0..20_000).map(|n| line(n) + "\n").collect::<String>();
        let taken = std::cell::Cell::new(0);
        let mut lines = 0;
        let mut input = BufReader::new(Counted(text.as_bytes(), &taken));
        let read = read_lines(&mut input, &mut Vec::new(), |_| {
            lines += 1;
            assert!(taken.get() <= lines * line(19_999).len() + 64 * 1024);
            ControlFlow::Continue(())
        });
        assert_eq!((lines, read), (20_000, text.len() as u64));
    }

    /// What one read gives out, by timestamp.
    fn read(r: &mut Reader) -> Result<Vec<String>, Rewound> {
        let mut out = Vec::new();
        r.read(|l| {
            if let Line::QueueOperation(q) = l {
                out.push(q.timestamp.unwrap());
            }
            ControlFlow::Continue(())
        })?;
        Ok(out)
    }

    #[test]
    fn a_reader_goes_on_where_it_ended() {
        let path = temp("reader");
        let _ = std::fs::remove_file(&path);
        let mut r = Reader::new(&path);
        assert_eq!(read(&mut r).unwrap(), [""; 0], "no file yet");
        // Line 1 whole, line 2 cut in the middle of a character.
        let two = line(2).replace('2', "é2");
        let cut = two.find('é').unwrap() + 1;
        let mut f = File::create(&path).unwrap();
        f.write_all(format!("{}\nnot json\n\n", line(1)).as_bytes())
            .unwrap();
        f.write_all(&two.as_bytes()[..cut]).unwrap();
        assert_eq!(read(&mut r).unwrap(), ["1"]);
        assert_eq!(read(&mut r).unwrap(), [""; 0], "nothing new");
        // The rest of it, without its newline: whole JSON counts, once.
        f.write_all(&two.as_bytes()[cut..]).unwrap();
        assert_eq!(read(&mut r).unwrap(), ["é2"]);
        f.write_all(format!("\n{}\n", line(3)).as_bytes()).unwrap();
        assert_eq!(read(&mut r).unwrap(), ["3"]);
        assert!(!r.is_behind() && !r.is_replaced());
        // Shorter: said once, then from the start.
        std::fs::write(&path, line(4)).unwrap();
        assert!(r.is_behind());
        assert_eq!(read(&mut r), Err(Rewound));
        assert_eq!(read(&mut r).unwrap(), ["4"]);
        std::fs::write(path.with_extension("new"), line(5)).unwrap();
        std::fs::rename(path.with_extension("new"), &path).unwrap();
        assert!(r.is_replaced());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_file_rewritten_in_place_with_more_is_read_from_the_start() {
        // Same inode, longer than what was read: never read on into the
        // middle of the new content (`cctop mcp` keeps its Reader, #70).
        let path = temp("reader-rewrite");
        let mut r = Reader::new(&path);
        std::fs::write(&path, format!("{}\n{}\n", line(1), line(2))).unwrap();
        assert_eq!(read(&mut r).unwrap(), ["1", "2"]);
        let other = (5..9).map(|n| line(n) + "\n").collect::<String>();
        std::fs::write(&path, &other).unwrap(); // O_TRUNC, the inode stays
        assert_eq!(read(&mut r), Err(Rewound), "another file's first bytes");
        assert_eq!(read(&mut r).unwrap(), ["5", "6", "7", "8"]);
        // The same length, too (the tailer missed this before).
        let same = other.replace("\"5", "\"0");
        assert_eq!(same.len(), other.len());
        std::fs::write(&path, &same).unwrap();
        assert_eq!(read(&mut r), Err(Rewound));
        assert_eq!(read(&mut r).unwrap(), ["0", "6", "7", "8"]);
        // An append is not a rewrite.
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        f.write_all(format!("{}\n", line(9)).as_bytes()).unwrap();
        assert_eq!(read(&mut r).unwrap(), ["9"]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_read_of_a_watched_file_is_no_change() {
        use notify::event::{AccessKind, AccessMode, EventKind, ModifyKind};
        let is = |kind| is_change(Ok(notify::Event::new(kind)));
        assert!(!is(EventKind::Access(AccessKind::Open(AccessMode::Any))));
        assert!(is(EventKind::Modify(ModifyKind::Any)));
        assert!(is(EventKind::Any));
    }

    /// Our own reads are no reason to read again: the tailer rests.
    #[test]
    fn a_tailer_does_not_wake_itself() {
        let _tailers = TEST_TAILERS.lock().unwrap_or_else(|e| e.into_inner());
        let path = temp("rests");
        std::fs::write(&path, line(1) + "\n").unwrap();
        let (tx, rx) = std_mpsc::channel::<()>();
        let mut w = notify::recommended_watcher(move |res| {
            if is_change(res) {
                let _ = tx.send(());
            }
        })
        .unwrap();
        w.watch(&path, RecursiveMode::NonRecursive).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        while rx.try_recv().is_ok() {}
        let mut r = Reader::new(&path);
        for _ in 0..20 {
            let _ = r.read(|_| ControlFlow::Continue(()));
        }
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(rx.try_iter().count(), 0);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_file_rewritten_while_it_is_read_is_no_append() {
        let path = temp("reader-during");
        let text = |lines: &[usize]| -> String { lines.iter().map(|n| line(*n) + "\n").collect() };
        std::fs::write(&path, text(&[1, 2])).unwrap();
        let mut r = Reader::new(&path);
        let mut seen = 0;
        r.read(|_| {
            seen += 1;
            if seen == 2 {
                std::fs::write(&path, text(&[5, 6, 7])).unwrap();
            }
            ControlFlow::Continue(())
        })
        .unwrap();
        assert_eq!(seen, 2, "7 stands where the next line would");
        assert_eq!(read(&mut r), Err(Rewound));
        assert_eq!(read(&mut r).unwrap(), ["5", "6", "7"]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_reader_that_is_stopped_reads_on_from_the_next_line() {
        let path = temp("reader-stop");
        std::fs::write(&path, format!("{}\n{}\n{}\n", line(1), line(2), line(3))).unwrap();
        let mut r = Reader::new(&path);
        let mut seen = 0;
        r.read(|_| {
            seen += 1;
            if seen == 2 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })
        .unwrap();
        assert_eq!(seen, 2);
        assert_eq!(read(&mut r).unwrap(), ["3"]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn a_rewound_file_is_said_before_its_lines_come_again() {
        // The lines come again from the start; whoever applied the first
        // ones must start over, so the tailer says so (fix review, 3).
        let path = temp("rewound");
        std::fs::write(&path, format!("{}\n{}\n", line(1), line(2))).unwrap();
        let mut t = Tailer::open(&path).unwrap();
        next(&mut t).await;
        next(&mut t).await;
        assert!(!t.take_rewound());
        std::fs::write(&path, format!("{}\n{}\n{}\n", line(5), line(6), line(7))).unwrap();
        match next(&mut t).await {
            Line::QueueOperation(q) => assert_eq!(q.timestamp.unwrap(), "5"),
            other => panic!("{other:?}"),
        }
        assert!(t.take_rewound(), "said before its first line");
        assert!(!t.take_rewound(), "said once");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn existing_content_then_fifty_appends_in_order() {
        let path = temp("append");
        let mut f = File::create(&path).unwrap();
        for n in 0..3 {
            writeln!(f, "{}", line(n)).unwrap();
        }
        let mut t = Tailer::open(&path).unwrap();
        for n in 0..3 {
            match next(&mut t).await {
                Line::QueueOperation(q) => assert_eq!(q.timestamp.unwrap(), n.to_string()),
                other => panic!("{other:?}"),
            }
        }
        let start = Instant::now();
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        for n in 100..150 {
            writeln!(f, "{}", line(n)).unwrap();
        }
        drop(f);
        for n in 100..150 {
            match next(&mut t).await {
                Line::QueueOperation(q) => assert_eq!(q.timestamp.unwrap(), n.to_string()),
                other => panic!("{other:?}"),
            }
        }
        assert!(
            start.elapsed() < Duration::from_millis(500),
            "{:?}",
            start.elapsed()
        );
    }

    #[tokio::test]
    async fn partial_line_is_buffered_until_newline() {
        let path = temp("partial");
        std::fs::write(&path, "").unwrap();
        let mut t = Tailer::open(&path).unwrap();
        let full = line(7);
        let (a, b) = full.split_at(20);
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        write!(f, "{a}").unwrap();
        f.flush().unwrap();
        assert!(
            timeout(Duration::from_millis(300), t.recv()).await.is_err(),
            "must wait for newline"
        );
        writeln!(f, "{b}").unwrap();
        assert!(matches!(next(&mut t).await, Line::QueueOperation(_)));
    }

    #[tokio::test]
    async fn truncation_restarts_from_zero() {
        let path = temp("truncate");
        std::fs::write(&path, format!("{}\n{}\n", line(1), line(2))).unwrap();
        let mut t = Tailer::open(&path).unwrap();
        next(&mut t).await;
        next(&mut t).await;
        std::fs::write(&path, format!("{}\n", line(9))).unwrap();
        match timeout(Duration::from_millis(1500), t.recv())
            .await
            .unwrap()
            .unwrap()
        {
            Line::QueueOperation(q) => assert_eq!(q.timestamp.unwrap(), "9"),
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn file_created_after_open_is_picked_up() {
        let path = temp("late");
        let _ = std::fs::remove_file(&path);
        let mut t = Tailer::open(&path).unwrap();
        std::fs::write(&path, format!("{}\n", line(3))).unwrap();
        assert!(timeout(Duration::from_millis(1500), t.recv())
            .await
            .unwrap()
            .is_some());
    }

    #[tokio::test]
    async fn unknown_types_pass_through_and_bad_json_is_skipped() {
        let path = temp("unknown");
        std::fs::write(&path, "{\"type\":\"future\"}\n{not json}\n").unwrap();
        let mut t = Tailer::open(&path).unwrap();
        assert!(matches!(next(&mut t).await, Line::Unknown(_)));
        assert!(timeout(Duration::from_millis(200), t.recv()).await.is_err());
    }

    #[test]
    fn fixture_parses_synchronously() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-a.jsonl");
        assert_eq!(parse_file(p).unwrap().len(), 1463);
    }

    /// `cargo test -- --ignored bench_ten_megabytes`
    #[test]
    #[ignore]
    fn bench_ten_megabytes() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-a.jsonl");
        let text = std::fs::read_to_string(src).unwrap();
        let path = temp("bench");
        let mut f = File::create(&path).unwrap();
        while f.metadata().unwrap().len() < 10 * 1024 * 1024 {
            f.write_all(text.as_bytes()).unwrap();
        }
        drop(f);
        let start = Instant::now();
        let n = parse_file(&path).unwrap().len();
        let took = start.elapsed();
        assert!(n >= 5 * 1463);
        assert!(took < Duration::from_millis(500), "10 MB took {took:?}");
    }
}
