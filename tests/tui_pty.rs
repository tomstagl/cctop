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
//!
//! Every run gets its own HOME, XDG_CONFIG_HOME and CLAUDE_CONFIG_DIR in a
//! fresh temporary folder, removed afterwards; the person's own files are
//! never read or written.

#![cfg(unix)]

use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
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
        let (mut master, mut slave) = (-1, -1);
        let mut ws = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // SAFETY: openpty fills two descriptors we then own.
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                // `*const` on Linux, `*mut` on macOS: both coerce from this.
                std::ptr::null_mut::<libc::termios>(),
                &mut ws,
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
            cmd.pre_exec(|| {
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
        std::thread::spawn(move || {
            let mut buf = [0u8; 65536];
            loop {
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
        }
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
