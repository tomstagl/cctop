//! `cctop run` in a pseudo-terminal (#75): the real binary, its bytes
//! counted as the terminal would receive them.
//!
//! - Idle on an ended fixture (its clock stands still), it sends nothing
//!   for a minute (`CCTOP_PTY_IDLE_S` shortens that locally).
//! - A transcript line appended after a quiet spell is on screen within
//!   the default redraw interval, 250 ms.
//! - `+` and `-` still set that interval: at 2000 ms a second change waits
//!   for the interval's end, at 100 ms it does not.
//! - An ended session read in several steps shows the end, the cache time
//!   and the forecast `cctop query` answers (#107).
//! - A 5-hour limit that rises over several status lines gives `run`,
//!   `serve` and `query` the same tip (#109).
//!
//! Every run gets its own HOME, XDG_CONFIG_HOME and CLAUDE_CONFIG_DIR in a
//! fresh temporary folder, removed afterwards; the person's own files are
//! never read or written.

#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The tests share the machine's timing: one at a time.
static SERIAL: Mutex<()> = Mutex::new(());
static RUN: AtomicUsize = AtomicUsize::new(0);

type Chunks = Arc<Mutex<Vec<(Instant, Vec<u8>)>>>;

struct Pty {
    master: std::fs::File,
    child: Child,
    chunks: Chunks,
    home: PathBuf,
    /// The thread that reads the master, and what tells it to stop.
    reader: Option<std::thread::JoinHandle<()>>,
    is_closed: Arc<AtomicBool>,
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(name)
}

/// A fresh folder for one run's HOME.
fn temp_home() -> PathBuf {
    let n = RUN.fetch_add(1, Ordering::SeqCst);
    let home = std::env::temp_dir().join(format!("cctop-pty-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    home
}

impl Pty {
    fn spawn(home: PathBuf, args: &[&str], cols: u16, rows: u16) -> Pty {
        Pty::spawn_with(home, args, cols, rows, &[])
    }

    fn spawn_with(home: PathBuf, args: &[&str], cols: u16, rows: u16, env: &[(&str, &str)]) -> Pty {
        Pty::spawn_hup(home, args, cols, rows, env, true)
    }

    /// `hears_hangup`: false starts it with SIGHUP ignored, as `nohup` does.
    fn spawn_hup(
        home: PathBuf,
        args: &[&str],
        cols: u16,
        rows: u16,
        env: &[(&str, &str)],
        hears_hangup: bool,
    ) -> Pty {
        let (mut master, mut slave) = (-1, -1);
        let mut ws = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // As a pointer, which fits both of its types: see below.
        let size: *mut libc::winsize = &mut ws;
        // SAFETY: openpty fills two descriptors we then own.
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                // `*const` on Linux, `*mut` on macOS: both coerce from this.
                std::ptr::null_mut::<libc::termios>(),
                size,
            )
        };
        assert_eq!(rc, 0, "openpty: {}", std::io::Error::last_os_error());
        // SAFETY: both are open descriptors that nothing else owns.
        let (master, slave) =
            unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
        // The child must not keep the master open.
        // SAFETY: fcntl on an open descriptor.
        unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_cctop"));
        cmd.args(args)
            .env_clear()
            .env("PATH", path)
            .env("TERM", "xterm-256color")
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", &home)
            .env("CLAUDE_CONFIG_DIR", &home)
            .envs(env.iter().copied())
            .stdin(Stdio::from(slave.try_clone().unwrap()))
            .stdout(Stdio::from(slave.try_clone().unwrap()))
            .stderr(Stdio::from(slave));
        // SAFETY: only async-signal-safe calls between fork and exec. The
        // pty becomes the child's controlling terminal, so the `/dev/tty`
        // crossterm opens is the pty.
        unsafe {
            cmd.pre_exec(move || {
                if !hears_hangup {
                    libc::signal(libc::SIGHUP, libc::SIG_IGN);
                }
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd.spawn().expect("spawn cctop");
        // The parent's copies of the slave were moved into `cmd` and are
        // closed with it.
        drop(cmd);
        let master = std::fs::File::from(master);
        let chunks: Chunks = Arc::default();
        let mut reader = master.try_clone().unwrap();
        let sink = chunks.clone();
        let is_closed: Arc<AtomicBool> = Arc::default();
        let stop = is_closed.clone();
        let reader = std::thread::spawn(move || {
            let mut buf = [0u8; 65536];
            loop {
                let mut p = libc::pollfd {
                    fd: reader.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY: one pollfd of an open descriptor.
                let ready = unsafe { libc::poll(&mut p, 1, 50) };
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                if ready == 0 {
                    continue;
                }
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => sink
                        .lock()
                        .unwrap()
                        .push((Instant::now(), buf[..n].to_vec())),
                }
            }
        });
        Pty {
            master,
            child,
            chunks,
            home,
            reader: Some(reader),
            is_closed,
        }
    }

    /// Close the master, as a terminal that goes away does.
    fn hang_up(&mut self) {
        self.is_closed.store(true, Ordering::SeqCst);
        self.reader.take().unwrap().join().unwrap();
        self.master = std::fs::File::open("/dev/null").unwrap();
    }

    fn send(&self, bytes: &[u8]) {
        (&self.master).write_all(bytes).unwrap();
    }

    fn bytes_since(&self, t: Instant) -> Vec<u8> {
        let chunks = self.chunks.lock().unwrap();
        chunks
            .iter()
            .filter(|(at, _)| *at >= t)
            .flat_map(|(_, b)| b.iter().copied())
            .collect()
    }

    fn total(&self) -> usize {
        self.chunks
            .lock()
            .unwrap()
            .iter()
            .map(|(_, b)| b.len())
            .sum()
    }

    fn first_after(&self, t: Instant) -> Option<Instant> {
        let chunks = self.chunks.lock().unwrap();
        chunks.iter().map(|(at, _)| *at).find(|at| *at >= t)
    }

    /// Wait until nothing came for `quiet`, at most `max`.
    fn settle(&self, quiet: Duration, max: Duration) {
        let start = Instant::now();
        while start.elapsed() < max {
            let last = self.chunks.lock().unwrap().last().map(|(at, _)| *at);
            if last.is_some_and(|at| at.elapsed() >= quiet) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Wait up to `max` for output after `t`.
    fn wait_output(&self, t: Instant, max: Duration) -> Option<Instant> {
        let start = Instant::now();
        while start.elapsed() < max {
            if let Some(at) = self.first_after(t) {
                return Some(at);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    }

    /// Send `q` and wait up to 2 s for a clean exit.
    fn quit(&mut self) -> Option<std::process::ExitStatus> {
        self.send(b"q");
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            if let Ok(Some(status)) = self.child.try_wait() {
                return Some(status);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) && self.quit().is_none() {
            // Our own child, and only after it ignored `q` for 2 s.
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

/// A plain `kill` ends it as `q` does: the terminal is its old self again.
#[test]
fn a_killed_run_gives_the_terminal_back() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = temp_home();
    let session = fixture("session-a.jsonl");
    let args = ["run", "--session", session.to_str().unwrap()];
    let mut pty = Pty::spawn(home, &args, 100, 40);
    pty.settle(Duration::from_millis(500), Duration::from_secs(20));
    let at = Instant::now();
    // SAFETY: a signal to our own child, which has not been waited for.
    unsafe { libc::kill(pty.child.id() as libc::pid_t, libc::SIGTERM) };
    let ended = loop {
        if let Some(status) = pty.child.try_wait().unwrap() {
            break status;
        }
        assert!(at.elapsed() < Duration::from_secs(5), "still running");
        std::thread::sleep(Duration::from_millis(20));
    };
    pty.settle(Duration::from_millis(200), Duration::from_secs(2));
    let bytes = pty.bytes_since(at);
    assert!(ended.success(), "{ended}");
    assert!(contains(&bytes, b"\x1b[?1049l"), "{}", escaped(&bytes));
}

/// Its terminal gone, `cctop run` ends by itself and as `q` ends it: the
/// advisor's writer lock is released (#113). crossterm reads the end of the
/// input for ever, at a full core.
#[test]
fn a_run_ends_when_its_terminal_is_gone() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for hears_hangup in [false, true] {
        let home = temp_home();
        const ID: &str = "a6e27091-0000-4000-8000-000000000113";
        let write = |path: PathBuf, text: String| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let (pid, work) = (std::process::id(), home.join("work"));
        std::fs::create_dir_all(&work).unwrap();
        let entry = serde_json::json!({"pid": pid, "sessionId": ID, "cwd": work, "startedAt": 1,
            "status": "idle", "updatedAt": 1});
        write(
            home.join(format!(".claude/sessions/{pid}.json")),
            entry.to_string(),
        );
        write(
            home.join(format!(
                ".claude/projects/{}/{ID}.jsonl",
                cctop::slug(&work)
            )),
            "{}\n".into(),
        );
        let args = ["run", "--session", ID];
        let mut pty = Pty::spawn_hup(home.clone(), &args, 100, 40, &[], hears_hangup);
        pty.settle(Duration::from_millis(500), Duration::from_secs(20));
        let locks = || -> Vec<PathBuf> {
            let dir = std::fs::read_dir(home.join(".cctop")).unwrap();
            dir.filter_map(|e| Some(e.ok()?.path()))
                .filter(|p| p.to_string_lossy().ends_with(".advisor.lock"))
                .collect()
        };
        assert_eq!(locks().len(), 1, "the run holds the writer lock");
        pty.hang_up();
        let start = Instant::now();
        let ended = loop {
            if let Some(status) = pty.child.try_wait().unwrap() {
                break Some(status);
            }
            if start.elapsed() > Duration::from_secs(5) {
                break None;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let left = locks();
        if ended.is_none() {
            let _ = pty.child.kill();
            let _ = pty.child.wait();
        }
        let ended = ended.unwrap_or_else(|| panic!("still running, hangup heard: {hears_hangup}"));
        assert!(ended.success(), "{ended}, hangup heard: {hears_hangup}");
        assert_eq!(left, Vec::<PathBuf>::new(), "hangup heard: {hears_hangup}");
    }
}

/// The CPU a process has used, in seconds.
fn cpu_s(pid: u32) -> f64 {
    #[cfg(target_os = "linux")]
    {
        // Its name, in brackets, may hold blanks; user and system time are
        // the 12th and 13th field after it, in ticks.
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
        let fields: Vec<&str> = stat
            .rsplit(')')
            .next()
            .unwrap()
            .split_whitespace()
            .collect();
        let ticks = fields[11].parse::<f64>().unwrap() + fields[12].parse::<f64>().unwrap();
        // SAFETY: no pointers.
        ticks / unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64
    }
    #[cfg(not(target_os = "linux"))]
    {
        let ps = Command::new("ps")
            .args(["-o", "time=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        let time = String::from_utf8(ps.stdout).unwrap();
        time.trim()
            .split(':')
            .fold(0.0, |all, part| all * 60.0 + part.parse::<f64>().unwrap())
    }
}

/// More input at once than crossterm reads in one go: on Linux it does not
/// hear of the rest until another byte comes, and the loop must not ask for
/// it again and again (#113).
#[test]
fn a_burst_of_input_does_not_keep_a_run_busy() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let session = fixture("session-a.jsonl");
    let args = ["run", "--session", session.to_str().unwrap()];
    let pty = Pty::spawn(temp_home(), &args, 100, 40);
    pty.settle(Duration::from_millis(500), Duration::from_secs(20));
    // The pointer on its way over the screen: nothing to draw.
    pty.send("\x1b[<35;10;10M".repeat(300).as_bytes());
    pty.settle(Duration::from_secs(1), Duration::from_secs(5));
    std::thread::sleep(Duration::from_secs(1));
    let before = cpu_s(pty.child.id());
    std::thread::sleep(Duration::from_secs(3));
    let used = cpu_s(pty.child.id()) - before;
    assert!(used < 0.6, "{used:.2} s of CPU in 3 s without input");
}

fn idle_s() -> u64 {
    std::env::var("CCTOP_PTY_IDLE_S")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(60)
}

fn escaped(b: &[u8]) -> String {
    b.iter()
        .take(64)
        .flat_map(|c| std::ascii::escape_default(*c))
        .map(char::from)
        .collect()
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn an_idle_run_writes_nothing_for_a_minute() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let session = fixture("session-a.jsonl");
    let mut pty = Pty::spawn(
        temp_home(),
        &["run", "--session", session.to_str().unwrap()],
        120,
        40,
    );
    pty.settle(Duration::from_secs(5), Duration::from_secs(20));
    assert!(
        pty.total() > 1_000,
        "the first frame came: {} bytes",
        pty.total()
    );

    let t = Instant::now();
    std::thread::sleep(Duration::from_secs(idle_s()));
    let idle = pty.bytes_since(t);
    assert_eq!(
        idle.len(),
        0,
        "{} bytes in {} s idle, starting {}",
        idle.len(),
        idle_s(),
        escaped(&idle)
    );

    // The instrument still listens, and a real update is synchronized.
    let t = Instant::now();
    pty.send(b"?");
    std::thread::sleep(Duration::from_secs(1));
    let update = pty.bytes_since(t);
    assert!(contains(&update, b"\x1b[?2026h"), "{}", escaped(&update));
    assert!(contains(&update, b"\x1b[?2026l"), "{}", escaped(&update));

    let status = pty.quit().expect("cctop exits on q within 2 s");
    assert!(status.success(), "{status:?}");
}

/// The parameters of every SGR sequence (`ESC [ … m`) in `bytes`.
fn sgr(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    text.split("\x1b[")
        .skip(1)
        .filter_map(|s| {
            let end = s.find(|c: char| !(c.is_ascii_digit() || c == ';'))?;
            s[end..].starts_with('m').then(|| s[..end].to_string())
        })
        .collect()
}

/// Whether an SGR sets a colour: 30–38, 40–48, 90–97 or 100–107 (39 and 49
/// give the terminal's own back).
fn sets_a_colour(params: &str) -> bool {
    params
        .split(';')
        .filter_map(|p| p.parse::<u32>().ok())
        .any(|p| matches!(p, 30..=38 | 40..=48 | 90..=97 | 100..=107))
}

/// #78: under `NO_COLOR` the charts are still there, by their shapes alone.
#[test]
fn no_color_writes_no_colour() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let session = fixture("session-b.jsonl");
    let args = ["run", "--session", session.to_str().unwrap()];
    let shown = |env: &[(&str, &str)]| {
        let start = Instant::now();
        let mut pty = Pty::spawn_with(temp_home(), &args, 122, 60, env);
        pty.settle(Duration::from_secs(2), Duration::from_secs(20));
        // The overview's charts.
        let t = Instant::now();
        pty.send(b"1");
        pty.wait_output(t, Duration::from_secs(5)).expect("a view");
        pty.settle(Duration::from_secs(2), Duration::from_secs(20));
        let bytes = pty.bytes_since(start);
        assert!(pty.quit().is_some_and(|s| s.success()));
        bytes
    };
    let lang = ("LANG", "en_US.UTF-8");
    let colour = shown(&[lang]);
    assert!(sgr(&colour).iter().any(|p| sets_a_colour(p)), "the probe");
    let plain = shown(&[lang, ("NO_COLOR", "1")]);
    let set: Vec<String> = sgr(&plain)
        .into_iter()
        .filter(|p| sets_a_colour(p))
        .collect();
    assert!(set.is_empty(), "{set:?}");
    for glyph in ["█", "▚", "━"] {
        assert!(contains(&plain, glyph.as_bytes()), "no {glyph}");
    }
}

/// Fixture B's first 600 lines in a copy under `home`, and the next
/// assistant lines that carry a usage under a message id not seen yet:
/// each moves the tokens and the cost on screen.
fn b_copy(home: &Path) -> (PathBuf, Vec<String>) {
    let text = std::fs::read_to_string(fixture("session-b.jsonl")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let path = home.join("session-b.jsonl");
    std::fs::write(&path, format!("{}\n", lines[..600].join("\n"))).unwrap();
    let id = |l: &str| -> Option<String> {
        let v: serde_json::Value = serde_json::from_str(l).ok()?;
        if v["type"] != "assistant" || v["message"]["usage"].is_null() {
            return None;
        }
        Some(v["message"]["id"].as_str()?.to_string())
    };
    let mut seen: std::collections::HashSet<String> =
        lines[..600].iter().filter_map(|l| id(l)).collect();
    let next = lines[600..]
        .iter()
        .filter(|l| id(l).is_some_and(|i| seen.insert(i)))
        .map(|l| l.to_string())
        .collect();
    (path, next)
}

fn append(path: &Path, line: &str) -> Instant {
    let mut f = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(format!("{line}\n").as_bytes()).unwrap();
    f.flush().unwrap();
    Instant::now()
}

#[test]
fn a_new_line_is_on_screen_within_250_ms() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = temp_home();
    let (copy, next) = b_copy(&home);
    assert!(next.len() >= 5, "{} lines to append", next.len());
    let pty = Pty::spawn(home, &["run", "--session", copy.to_str().unwrap()], 120, 40);
    pty.settle(Duration::from_secs(3), Duration::from_secs(20));

    let mut latencies = Vec::new();
    for line in &next[..5] {
        std::thread::sleep(Duration::from_secs(1));
        let t = append(&copy, line);
        let at = pty.wait_output(t, Duration::from_secs(1));
        latencies.push(at.map(|at| at.duration_since(t)));
    }
    eprintln!("latencies: {latencies:?}");
    let drawn: Vec<Duration> = latencies.iter().flatten().copied().collect();
    assert!(drawn.len() >= 3, "{latencies:?}");
    assert!(
        drawn.iter().all(|d| *d <= Duration::from_millis(250)),
        "{latencies:?}"
    );
}

/// Line A after a quiet spell, then line B 100 ms after A's output: when
/// B's output comes, measured from A's.
fn second_draw_after(pty: &Pty, copy: &Path, a: &str, b: &str) -> Duration {
    let t = append(copy, a);
    let ta = pty
        .wait_output(t, Duration::from_secs(3))
        .expect("line A was drawn");
    std::thread::sleep((ta + Duration::from_millis(100)).saturating_duration_since(Instant::now()));
    let t = append(copy, b);
    let tb = pty
        .wait_output(t, Duration::from_secs(4))
        .expect("line B was drawn");
    tb.duration_since(ta)
}

#[test]
fn plus_and_minus_set_the_redraw_interval() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = temp_home();
    let (copy, next) = b_copy(&home);
    assert!(next.len() >= 4, "{} lines to append", next.len());
    let pty = Pty::spawn(home, &["run", "--session", copy.to_str().unwrap()], 120, 40);
    pty.settle(Duration::from_secs(3), Duration::from_secs(20));

    for _ in 0..18 {
        pty.send(b"+");
        std::thread::sleep(Duration::from_millis(30));
    }
    // The toast lasts 3 s and is drawn away once.
    std::thread::sleep(Duration::from_secs(4));
    let slow = second_draw_after(&pty, &copy, &next[0], &next[1]);

    for _ in 0..19 {
        pty.send(b"-");
        std::thread::sleep(Duration::from_millis(30));
    }
    std::thread::sleep(Duration::from_secs(4));
    let fast = second_draw_after(&pty, &copy, &next[2], &next[3]);
    eprintln!("second draw at 2000 ms: {slow:?}, at 100 ms: {fast:?}");
    assert!(slow >= Duration::from_millis(1_500), "{slow:?}");
    assert!(fast <= Duration::from_millis(600), "{fast:?}");
}

/// The screen `bytes` leave behind, as text rows: cursor moves, whole-screen
/// clears and printed characters, every one a cell wide.
fn screen(bytes: &[u8], cols: usize, rows: usize) -> Vec<String> {
    let mut cells = vec![vec![' '; cols]; rows];
    let (mut x, mut y) = (0, 0);
    let text = String::from_utf8_lossy(bytes);
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            if !c.is_control() && y < rows && x < cols {
                cells[y][x] = c;
                x += 1;
            }
            continue;
        }
        if chars.next() != Some('[') {
            continue;
        }
        let mut params = String::new();
        let end = loop {
            match chars.next() {
                Some(c) if c.is_ascii_alphabetic() => break c,
                Some(c) => params.push(c),
                None => return cells.iter().map(|r| r.iter().collect()).collect(),
            }
        };
        match end {
            'H' => {
                let mut at = params.split(';').map(|p| p.parse::<usize>().unwrap_or(1));
                y = at.next().unwrap_or(1) - 1;
                x = at.next().unwrap_or(1) - 1;
            }
            'J' => cells = vec![vec![' '; cols]; rows],
            _ => {}
        }
    }
    cells.iter().map(|r| r.iter().collect()).collect()
}

/// `cctop query <verb>` on `session`, with the run's own HOME.
fn query(home: &Path, verb: &str, session: &Path) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_cctop"))
        .args(["query", verb, "--session"])
        .arg(session)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home)
        .env("CLAUDE_CONFIG_DIR", home)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

/// #107: an ended session large enough to be read in several steps shows
/// the cache time and the forecast `cctop query` answers.
#[test]
fn an_ended_session_shows_the_querys_cache_time_and_forecast() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    const SIZE: (u16, u16) = (200, 100);
    let session = fixture("session-t.jsonl");
    let home = temp_home();
    let row = |rows: &serde_json::Value, needle: &str| {
        let text = |r: &serde_json::Value| -> String {
            let segs = r.as_array().unwrap().iter();
            segs.map(|s| s["text"].as_str().unwrap()).collect()
        };
        let rows: Vec<String> = rows.as_array().unwrap().iter().map(text).collect();
        let found = rows.iter().find(|r| r.contains(needle));
        found
            .unwrap_or_else(|| panic!("no {needle}: {rows:?}"))
            .trim()
            .to_string()
    };
    let dashboard = query(&home, "dashboard", &session);
    let bodies = dashboard["bodies"].as_array().unwrap();
    let body = |id: &str| &bodies.iter().find(|b| b["id"] == id).unwrap()["rows"];
    let ended = dashboard["header"]["line"].as_str().unwrap();
    let ended = ended
        .split(" · ")
        .find(|p| p.starts_with("ENDED "))
        .unwrap()
        .to_string();
    let cache = row(body("cache"), "left of a 1h entry");
    let burn = row(body("cost"), "burn ");
    let figure = query(&home, "overview", &session)["charts"][1]["figure"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(figure.contains(" in an hour"), "{figure}");

    let start = Instant::now();
    let mut pty = Pty::spawn_with(
        home,
        &["run", "--session", session.to_str().unwrap()],
        SIZE.0,
        SIZE.1,
        &[("LANG", "en_US.UTF-8")],
    );
    pty.settle(Duration::from_secs(5), Duration::from_secs(40));
    let shown = |keys: &[u8]| {
        let t = Instant::now();
        pty.send(keys);
        pty.wait_output(t, Duration::from_secs(5));
        pty.settle(Duration::from_secs(1), Duration::from_secs(10));
        screen(&pty.bytes_since(start), SIZE.0.into(), SIZE.1.into()).join("\n")
    };
    for (keys, wants) in [
        (&b"3"[..], [&ended, &cache]),
        (b"4", [&ended, &burn]),
        (b"11", [&ended, &figure]),
    ] {
        let screen = shown(keys);
        for want in wants {
            assert!(screen.contains(want.as_str()), "no {want:?} in\n{screen}");
        }
    }
    assert!(pty.quit().is_some_and(|s| s.success()));
}

/// One run's HOME, removed on drop, whichever step failed.
struct TempHome(PathBuf);

impl Drop for TempHome {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `cctop <args>` with that HOME and nothing else of the person's.
fn cctop_in(home: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_cctop"));
    c.args(args)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home)
        .env("CLAUDE_CONFIG_DIR", home);
    c
}

/// A `cctop serve` child; its input closes and it is waited for on drop.
struct Engine {
    child: Child,
    lines: std::sync::mpsc::Receiver<String>,
}

impl Engine {
    // The child is waited for in `Drop`.
    #[allow(clippy::zombie_processes)]
    fn spawn(home: &Path, session: &str) -> Engine {
        let mut child = cctop_in(home, &["serve", "--session", session, "--surface", "pane"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    return;
                }
            }
        });
        let mut engine = Engine { child, lines };
        // Hidden: it answers the polls alone.
        engine.send(
            r#"{"want": {"verbs": ["coach"], "maxTurns": null, "busy": false, "shown": false}}"#,
        );
        engine
    }

    fn send(&mut self, line: &str) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{line}").unwrap();
    }

    /// The `coach` answer of a fresh poll.
    fn coach(&mut self) -> serde_json::Value {
        self.answer("coach")
    }

    /// The answer of a fresh poll of `verb`.
    fn answer(&mut self, verb: &str) -> serde_json::Value {
        let poll = serde_json::json!({"poll": {"verbs": [verb], "fresh": true}});
        self.send(&poll.to_string());
        loop {
            let line = self.lines.recv_timeout(Duration::from_secs(60));
            let line: serde_json::Value = serde_json::from_str(&line.expect("a round")).unwrap();
            if line["kind"] == "round" && line["answers"][verb].is_object() {
                return line["answers"][verb].clone();
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // Our own child, and only after it ignored the closed input for 5 s.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Ends what a test started.
struct Servers(Vec<Child>);

impl Drop for Servers {
    fn drop(&mut self) {
        for c in &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// #90: `run`, `serve` and `query` count the same servers and background
/// tasks, and a server that stops while they look is named by all of them
/// for as long as it is gone, not for the second after.
#[test]
fn a_stopped_server_stays_on_the_agents_page_of_run_serve_and_query() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    const SIZE: (u16, u16) = (64, 40);
    const ID: &str = "a6e27091-0000-4000-8000-000000000000";
    const LIST: &str = "Both servers";
    let home = TempHome(temp_home());
    let home = &home.0;
    let write = |path: PathBuf, text: String| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let (pid, work) = (std::process::id(), home.join("work"));
    std::fs::create_dir_all(&work).unwrap();
    let entry = serde_json::json!({"pid": pid, "sessionId": ID, "cwd": work, "startedAt": 1,
        "status": "idle", "updatedAt": 1});
    write(
        home.join(format!(".claude/sessions/{pid}.json")),
        entry.to_string(),
    );
    let medians = serde_json::json!({"computed_at_ms": now, "days": 7, "sessions": 3,
        "cost_per_turn": null, "tokens_per_turn": null, "cache_hit_ratio": null,
        "tool_error_rate": null, "model_mix": {}});
    write(home.join(".cctop/baseline.json"), medians.to_string());
    let ts = cctop::metrics::cost::format_ts_ms;
    write(
        home.join(".claude/projects")
            .join(cctop::slug(&work))
            .join(format!("{ID}.jsonl")),
        format!(
            r#"{{"type":"user","timestamp":"{}","promptSource":"typed","message":{{"role":"user","content":"go"}}}}
"#,
            ts(now - 60_000)
        ),
    );
    let arg = |n: u32| format!("9{n}{pid}");
    let config = serde_json::json!({"mcpServers": {
        "github": {"command": "/bin/sleep", "args": [arg(1)]},
        "linear": {"command": "/bin/sleep", "args": [arg(2)]}}});
    write(home.join(".claude/mcp.json"), config.to_string());
    let start = |n| Command::new("/bin/sleep").arg(arg(n)).spawn().unwrap();
    let mut servers = Servers(vec![start(1), start(2)]);

    let began = Instant::now();
    let mut pty = Pty::spawn_with(
        home.to_path_buf(),
        &["run", "--session", ID],
        SIZE.0,
        SIZE.1,
        &[("LANG", "en_US.UTF-8")],
    );
    let shown = || screen(&pty.bytes_since(began), SIZE.0.into(), SIZE.1.into()).join("\n");
    let wait_for = |text: &str| {
        let asked = Instant::now();
        while !shown().contains(text) {
            let is_late = asked.elapsed() > Duration::from_secs(15);
            assert!(!is_late, "no {text}: {}", shown());
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    pty.settle(Duration::from_secs(1), Duration::from_secs(20));
    for key in [&b"6"[..], b"\r", b"6"] {
        pty.send(key);
        std::thread::sleep(Duration::from_millis(400));
    }
    wait_for(LIST);
    let page = || query(home, "agents-page", Path::new(ID));
    assert_eq!(page()["list"][0], LIST);

    servers.0[0].kill().unwrap();
    servers.0[0].wait().unwrap();
    wait_for("github stopped");
    // Longer than one look of the dashboard, and than one of its redraws.
    std::thread::sleep(Duration::from_secs(4));
    assert!(shown().contains("github stopped"), "{}", shown());
    let p = page();
    assert_eq!(p["servers"]["lines"][0]["text"], "github stopped", "{p}");
    let mut engine = Engine::spawn(home, ID);
    let p = engine.answer("agents-page");
    assert_eq!(p["servers"]["lines"][0]["text"], "github stopped", "{p}");

    // A `Stop` hook lists a task: counted by all of them.
    let stop = serde_json::json!({"at": now, "event": "Stop", "session_id": ID,
        "payload": {"background_tasks": [{"id": "m1", "type": "monitor", "status": "running"}]}});
    write(
        home.join(format!(".cctop/events/{ID}.jsonl")),
        format!("{stop}\n"),
    );
    const BOTH: &str = "All 2 servers and 1 background task";
    wait_for(BOTH);
    assert_eq!(page()["list"][0], BOTH);
    assert_eq!(engine.answer("agents-page")["list"][0], BOTH);
    assert!(pty.quit().is_some_and(|s| s.success()));
}

/// #109: a 5-hour limit rising over the status lines Claude Code pipes to
/// the real shim gives every surface the same tip: an engine that was open
/// all along, a query that starts from nothing, and a dashboard started in
/// the middle. None needs another one to run.
#[test]
fn a_rising_five_hour_limit_gives_run_serve_and_query_one_tip() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    const SIZE: (u16, u16) = (160, 60);
    const ID: &str = "afd065d3-054a-5984-b05e-c46a3fa0a9cb";
    const TIP: &str = "Slow down before the 5-hour limit";
    let home = TempHome(temp_home());
    let home = &home.0;
    let write = |path: PathBuf, text: String| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let (pid, work) = (std::process::id(), home.join("work"));
    std::fs::create_dir_all(&work).unwrap();
    let entry = serde_json::json!({"pid": pid, "sessionId": ID, "cwd": work, "startedAt": 0,
        "status": "idle", "updatedAt": 0});
    write(
        home.join(format!(".claude/sessions/{pid}.json")),
        entry.to_string(),
    );
    // Fresh, so nothing is recomputed in the background.
    let medians = serde_json::json!({"computed_at_ms": now, "days": 7, "sessions": 3,
        "cost_per_turn": null, "tokens_per_turn": null, "cache_hit_ratio": null,
        "tool_error_rate": null, "model_mix": {}});
    write(home.join(".cctop/baseline.json"), medians.to_string());
    let ts = cctop::metrics::cost::format_ts_ms;
    let turns: Vec<String> = (0..3)
        .map(|i| {
            let at = now - 125_000 + i * 50_000;
            format!(
                r#"{{"type":"user","timestamp":"{}","message":{{"role":"user","content":"go"}}}}
{{"type":"assistant","timestamp":"{}","message":{{"id":"m{i}","model":"claude-opus-5","content":[{{"type":"text","text":"ok"}}],"stop_reason":"end_turn","usage":{{"input_tokens":20,"output_tokens":50,"cache_read_input_tokens":9000,"cache_creation_input_tokens":200}}}}}}
{{"type":"system","subtype":"turn_duration","durationMs":20000,"timestamp":"{}"}}
"#,
                ts(at),
                ts(at + 19_000),
                ts(at + 20_000)
            )
        })
        .collect();
    write(
        home.join(".claude/projects")
            .join(cctop::slug(&work))
            .join(format!("{ID}.jsonl")),
        turns.concat(),
    );
    // A sample from before the test, as the shim keeps it: seconds alone are
    // no pace.
    let kept = home.join(format!(".cctop/status/{ID}.5h.json"));
    write(kept, format!("[[{},28.0]]", now - 240_000));
    let shim = |pct: f64| {
        let payload = serde_json::json!({"session_id": ID, "rate_limits": {
            "five_hour": {"used_percentage": pct, "resets_at": now / 1000 + 4 * 3600},
            "seven_day": {"used_percentage": 20, "resets_at": now / 1000 + 4 * 86_400}}});
        let mut c = cctop_in(home, &["statusline-shim"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = c.stdin.take().unwrap();
        stdin.write_all(payload.to_string().as_bytes()).unwrap();
        drop(stdin);
        assert!(c.wait().unwrap().success());
        std::thread::sleep(Duration::from_millis(1_200));
    };
    let tip = |coach: &serde_json::Value| {
        let text = |v: &serde_json::Value| v.as_str().unwrap_or("none").to_string();
        (
            text(&coach["page"]["tip"]["title"]),
            text(&coach["nudge"]["id"]),
        )
    };
    let slow_down = (TIP.to_string(), "A13".to_string());
    let queried = || tip(&query(home, "coach", Path::new(ID)));
    let mut wrong: Vec<String> = Vec::new();
    let mut check = |who: &str, got: (String, String)| {
        eprintln!("{who}: {got:?}");
        if got != slow_down {
            wrong.push(format!("{who}: {got:?}"));
        }
    };

    let mut engine = Engine::spawn(home, ID);
    assert_eq!(tip(&engine.coach()).0, "Nothing to do right now");
    for pct in [30.0, 30.1, 30.2] {
        shim(pct);
    }
    check("serve before run", tip(&engine.coach()));
    check("query before run", queried());

    let start = Instant::now();
    let mut pty = Pty::spawn_with(
        home.to_path_buf(),
        &["run", "--session", ID],
        SIZE.0,
        SIZE.1,
        &[("LANG", "en_US.UTF-8")],
    );
    pty.settle(Duration::from_secs(1), Duration::from_secs(20));
    for pct in [30.3, 30.4, 30.5, 30.6] {
        shim(pct);
    }
    pty.send(b"c");
    let shown = || screen(&pty.bytes_since(start), SIZE.0.into(), SIZE.1.into()).join("\n");
    let asked = Instant::now();
    while !shown().contains(TIP) && asked.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(shown().contains(TIP), "run shows no tip:\n{}", shown());
    check("serve beside run", tip(&engine.coach()));
    check("query beside run", queried());
    assert!(pty.quit().is_some_and(|s| s.success()));
    check("query after run", queried());
    assert!(wrong.is_empty(), "run shows {TIP:?}, but {wrong:#?}");
}
