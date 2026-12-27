#!/usr/bin/env python3
"""The pane end to end: the real Claude Code, the real plugin and the real
`cctop` binary, fed with a recorded session.

    scripts/pane_e2e.py check                       # every layout; exit 1 when one fails
    scripts/pane_e2e.py check --only 180            # the layouts whose name contains "180"
    scripts/pane_e2e.py shot out/ --cols 140        # one screen: out/pane.txt, .ansi, .html (and .png with Chrome)
    scripts/pane_e2e.py autocompact                 # Claude Code's own order of auto-compact sources (no pane)
    scripts/pane_e2e.py autocompact --only env      # the cases whose name contains "env"
    scripts/pane_e2e.py steady --seconds 80         # a live fixture on the real clock: the answers hold within a minute
    scripts/pane_e2e.py quiet --seconds 60          # idle with the pane open: no byte on its side but a clock step's
    scripts/pane_e2e.py hidden --seconds 60         # /diff hides the pane: no query; /diff again: a full round at once
    scripts/pane_e2e.py pictures --preset kitty     # the pictures that reach the terminal: at mount, per change, per resize
    scripts/pane_e2e.py pictures --preset iterm-default   # local iTerm2 with nothing set: cells, no picture on the wire
    scripts/pane_e2e.py theme                       # the charts' colours in a dark and a light theme, and after `/theme`
    scripts/pane_e2e.py coach                       # the Coach page at 62 (in 30 rows), 80 and 105 columns: its charts, its presses
    scripts/pane_e2e.py files                       # the Files page at 62, 80 and 105 columns: git's own counts, its presses, a live change
    scripts/pane_e2e.py tools                       # the Tools page at 62, 80 and 105 columns: the query's words, its presses, a push that worked
    scripts/pane_e2e.py agents                      # the Agents page at 62, 80 and 105 columns: the query's words, its presses, a helper that finishes
    scripts/pane_e2e.py events                      # the Events page at 62, 80 and 105 columns: the query's words, its presses, the log, a push that worked
    scripts/pane_e2e.py advisor                     # the Advisor page at 62, 80 and 105 columns: the query's words and digits, its presses, every tip
    scripts/pane_e2e.py append                      # a growing session: charts and figures are the answer's after each append, engine and polling; idle, no chart more than once a minute
    scripts/pane_e2e.py append --motion on          # the same with moving charts: every burst ends on the answer's cells
    scripts/pane_e2e.py quiet --motion on           # and an idle pane that may move sends no more, and no blit
    scripts/pane_e2e.py hover                       # the pointer over a turn at 62, 80 and 105 columns: its column, number and words light, the plugin renders nothing
    scripts/pane_e2e.py motion                      # Claude Code's CPU per burst: 25 appends, three runs without motion and three with it, one pane at a time
    scripts/pane_e2e.py pace                        # a 5-hour limit rising over real status lines: the Coach page says to slow down, engine and polling
    scripts/pane_e2e.py engine                      # `cctop serve`: update latency, and no engine left after close, /clear, a reload, kill -9
    scripts/pane_e2e.py engine --feed poll --bin B  # the latency alone, of a polling pane (a binary without serve)
    scripts/pane_e2e.py memory                      # `cctop serve` alone on fixture W (50+ subagents): RSS, peak, CPU; no Claude Code
    scripts/pane_e2e.py memory --session big.jsonl --agents 0   # the same row for another session
    scripts/pane_e2e.py states --seconds 60         # CPU and bytes with the plugin off, the pane closed, open and hidden, idle and with lines arriving
    scripts/pane_e2e.py redraw --charts cells       # Claude Code's CPU per full redraw of the overview (resizes, minus Tools' own)
    scripts/pane_e2e.py redraw --charts image --feed poll --n 6   # the same for pictures, polling
    options (memory): --polls N (fresh polls, 30), --seconds N (shown and idle, 60), --rounds N (`query round` runs, 6)
    options: --tree DIR (another checkout), --bin FILE (another binary), --jobs N (panes at once, check, 2),
             --env K=V (into Claude Code's environment; repeatable), --feed engine|poll (check: the marker must say so),
             --theme NAME (shot: Claude Code's theme, dark), --motion on (append, quiet: CCTOP_PANE_MOTION)

It needs `claude`, `tmux` and a release build (`cargo build --release`);
`memory` needs the build alone. It needs no login and makes no model call: Claude Code runs in a private tmux
server with an empty HOME and CLAUDE_CONFIG_DIR, so nothing on this machine is
read or written. A stand-in named `cctop`, first on PATH, replaces the session
id the pane asks for with the fixture's path and runs the real binary; for
`cctop serve` it copies what the pane sends into `serve-in.log` on the way
(the binary is then the stand-in's child, not the stand-in itself).

What it cannot show: how a real terminal draws the result. Those checks stay
in docs/verification/pane.md, for a person.

Claude Code runs inside tmux here, so the `auto` layouts get cells (#74):
tmux is a picture terminal only with kitty outside, and the harness's tmux
has passthrough off. `pictures` attaches a stand-in outer terminal (a pty
that names itself kitty or iTerm2 when tmux asks), the only way Claude Code
writes pictures inside tmux.
"""
import argparse
import base64
import fcntl
import hashlib
import html
import json
import os
import pty
import re
import select
import shlex
import shutil
import subprocess
import struct
import sys
import tempfile
import termios
import threading
import time
import uuid
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from pathlib import Path

VIEWS = ["Coach", "Overview", "Tools", "Agents", "Files", "Events", "Advisor"]
# Lines of the debug log that mean the pane is broken, whatever it shows.
BROKEN = re.compile(r"render failed|a tree \w+ refuses|hook failed|cctop: .*failed: ")
# The debug log's line for each render of the pane (Claude Code 2.1.354).
RENDER = re.compile(r"^(\S+) .*hooks module cctop@\S+ ui\.render settled in .* key=cctop\b")
# The trace's line for each burst of blits (#80): steps, blits, ms, how it ended.
BURST = re.compile(r"cctop: burst (\d+) steps (\d+) blits (\d+)ms (\w+)")
# The pane's idle poll (plugin/hooks/poller.ts IDLE_POLL_MS).
IDLE_POLL_S = 10
# Reads the terminal's output from `tmux pipe-pane -O` and keeps each chunk:
# `<epoch ms> <length>\n` and the chunk's bytes.
COUNTER = '''import sys, time
out = open(sys.argv[1], "ab")
while True:
    b = sys.stdin.buffer.read1(65536)
    if not b:
        break
    out.write(f"{int(time.time() * 1000)} {len(b)}\\n".encode() + b)
    out.flush()
'''
CSI = re.compile(rb"\x1b\[([0-9;?]*)([ -/]*[@-~])|\x1b[^\[]|([\r\n\b])|([^\x1b\r\n\b]+)")


def right_of(chunk, divider, rows, row=1, col=1):
    """Whether `chunk` prints or erases right of the column `divider` on one
    of the pane's `rows` (or clears the screen): cursor moves followed from
    the home position the chunk starts at (Claude Code starts each with
    `ESC[H`), each character one column. Claude Code's own notices on the
    left (a tmux hint, "Not logged in") are not the pane's."""
    for m in CSI.finditer(chunk):
        params, final, ctl, text = m.groups()
        if text is not None:
            if row in rows and col + len(text.decode(errors="replace")) - 1 > divider:
                return True
            col += len(text.decode(errors="replace"))
        elif ctl is not None:
            col = 1 if ctl == b"\r" else col - 1 if ctl == b"\b" else col
            row += ctl == b"\n"
        elif final is not None:
            n = [int(x) if x.isdigit() else 0 for x in params.decode().lstrip("?").split(";")] if params else []
            first = (n[0] if n and n[0] else 1)
            f = final[-1:]
            if f in (b"H", b"f"):
                row, col = first, (n[1] if len(n) > 1 and n[1] else 1)
            elif f == b"C":
                col += first
            elif f == b"D":
                col -= first
            elif f == b"B":
                row += first
            elif f == b"A":
                row -= first
            elif f == b"G":
                col = first
            elif f in (b"K", b"X", b"P", b"@") and row in rows and col > divider:
                # An erase from the left side ends a line with nothing after it:
                # Claude Code's diffing renderer emits none across a drawn pane.
                return True
            elif f == b"J":
                return True
    return False
CHROMES = ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "google-chrome", "chromium"]
# tmux's passthrough wrapper (each ESC inside doubled), kitty's graphics
# command, and iTerm2's file transfer (one piece, or a multipart one).
TMUX_WRAP = re.compile(rb"\x1bPtmux;((?:\x1b\x1b|[^\x1b])*)\x1b\\", re.S)
KITTY = re.compile(rb"\x1b_G([^;\x1b]*);?([^\x1b]*)\x1b\\")
ITERM = re.compile(rb"\x1b\]1337;(File|MultipartFile|FilePart|FileEnd)(?:=([^\x07\x1b]*))?(?:\x07|\x1b\\)")
# The pane's send trace (CCTOP_PANE_TRACE=1) in the debug log.
TRACE = re.compile(r"cctop: send (blit|tree) (\S+) (\d+)B ([0-9a-f]{8}) (\d{13})")


def images(chunks):
    """The pictures in what reached the terminal: `(epoch ms, protocol,
    sha256(base64)[:8], length of the base64)`, one per picture sent.
    Claude Code (2.1.354) wraps each in tmux's passthrough. kitty: `a=T`
    with the payload in `m=1` chunks, then an `a=p` placement without one.
    iTerm2: `File=…:<base64>`, or `MultipartFile` then `FilePart`s then
    `FileEnd` for a large one."""
    stream, starts = b"", []
    for ms, chunk in chunks:
        starts.append((len(stream), ms))
        stream += chunk

    def at(offset):
        """The epoch ms of the chunk that holds byte `offset` of the stream."""
        when = starts[0][1] if starts else 0
        for first, ms in starts:
            if first > offset:
                break
            when = ms
        return when

    out, kitty, parts = [], None, None
    bodies = [(m.start(), m.group(1).replace(b"\x1b\x1b", b"\x1b")) for m in TMUX_WRAP.finditer(stream)] or [(0, stream)]
    for base, body in bodies:
        for m in KITTY.finditer(body):
            ctrl = dict(kv.split(b"=", 1) for kv in m.group(1).split(b",") if b"=" in kv)
            if kitty is None:
                if ctrl.get(b"a") != b"T":
                    continue
                kitty = [at(base + m.start()), b""]
            kitty[1] += m.group(2)
            if ctrl.get(b"m", b"0") != b"1":
                out.append((kitty[0], "kitty", hashlib.sha256(kitty[1]).hexdigest()[:8], len(kitty[1])))
                kitty = None
        for m in ITERM.finditer(body):
            kind, rest = m.group(1), m.group(2) or b""
            if kind == b"File" and b":" in rest:
                data = rest.split(b":", 1)[1]
                out.append((at(base + m.start()), "iterm", hashlib.sha256(data).hexdigest()[:8], len(data)))
            elif kind == b"MultipartFile":
                parts = [at(base + m.start()), b""]
            elif kind == b"FilePart" and parts is not None:
                parts[1] += rest
            elif kind == b"FileEnd" and parts is not None:
                out.append((parts[0], "iterm", hashlib.sha256(parts[1]).hexdigest()[:8], len(parts[1])))
                parts = None
    return out


def iso_ms(stamp):
    """`2026-12-21T21:44:07.155Z` (the debug log's) as epoch ms."""
    return int(datetime.fromisoformat(stamp.replace("Z", "+00:00")).timestamp() * 1000)


class Pane:
    """One Claude Code with the pane docked. Use as a context manager."""

    def __init__(self, tree, binary, cols=140, rows=50, session=None, env=None, dock=None, settings=None, args=(), pane=True, live=False, git=False, bytes=False,
                 passthrough=False, outer=None, count_open=False, theme="dark", tmux=True, registered=False, plugin=True):  # fmt: skip
        """`settings` is merged into Claude Code's settings.json, `args` go on its
        command line; with `pane=False` it stops once the plugin is loaded:
        no `/cctop-pane`, no queries. With `live=True` the fixture reads as a
        live session on the real clock and every `query round` answer is kept
        in `answers/`, named by the second it was asked. With `git=True` the
        work folder is a repository with one committed file and one edit, so
        `/diff` has something to show. With `bytes=True` every chunk Claude
        Code writes to the terminal after the settle is counted in
        `bytes.log` (`chunks()`); with `count_open=True` from before `/cctop-pane`.
        With `passthrough=True` tmux runs with `allow-passthrough` and
        `focus-events` on. `outer` (`kitty(0.35.2)`, `iTerm2 3.5.10`) attaches
        a client through a pty that gives that name when tmux asks the outer
        terminal (XTVERSION): Claude Code writes pictures inside tmux only for
        a known outer terminal. `theme` is Claude Code's own. With
        `tmux=False` it does not learn that it runs inside tmux (no `TMUX`),
        so it takes `TERM_PROGRAM` at its word: truecolor for iTerm.app, where
        inside tmux it writes 256 colours. With `registered=True` the session
        copy has a session id that the registry in the private HOME names as
        running (with this script's own pid), so `status()` reaches it. With
        `plugin=False` Claude Code starts without cctop's plugin."""
        self.tree, self.cols, self.rows, self.pane, self.live, self.bytes = Path(tree), cols, rows, pane, live, bytes
        self.passthrough, self.outer, self.count_open = passthrough, outer, count_open
        self.theme, self.tmux, self.plugin = theme, tmux, plugin
        self.client = None
        self.dir = Path(tempfile.mkdtemp(prefix="cctop-e2e-"))
        self.socket = self.dir.name
        self.log = self.dir / "debug.log"
        # A copy, so a check can append to it while the pane is open.
        self.id = str(uuid.uuid4()) if registered else None
        self.session = self.dir / f"{self.id or 'session'}.jsonl"
        source = Path(session or self.tree / "fixtures/session-b.jsonl")
        shutil.copy(source, self.session)
        if source.with_suffix("").is_dir():
            shutil.copytree(source.with_suffix(""), self.session.with_suffix(""))
        self.binary = Path(binary).resolve()
        self._write(self.binary, env or {}, dock, settings or {}, args)
        if registered:
            now, pid = int(time.time() * 1000), os.getpid()
            entry = {"pid": pid, "sessionId": self.id, "cwd": str(self.dir.resolve() / "work"), "startedAt": now, "status": "idle", "updatedAt": now}
            (self.dir / "home/.claude/sessions").mkdir(parents=True)
            (self.dir / f"home/.claude/sessions/{pid}.json").write_text(json.dumps(entry))
            # Fresh medians, so no query starts a refresh behind the pane.
            medians = {"computed_at_ms": now, "days": 7, "sessions": 3, "cost_per_turn": None, "tokens_per_turn": None,
                       "cache_hit_ratio": None, "tool_error_rate": None, "model_mix": {}}  # fmt: skip
            (self.dir / "cctop/baseline.json").write_text(json.dumps(medians))
        if git:
            work = self.dir / "work"
            g = ["git", "-C", str(work), "-c", "user.name=pane-e2e", "-c", "user.email=pane-e2e@example.invalid"]
            subprocess.run(g + ["init", "-q"], check=True)
            (work / "notes.txt").write_text("one\n")
            subprocess.run(g + ["add", "notes.txt"], check=True)
            subprocess.run(g + ["commit", "-qm", "notes"], check=True)
            (work / "notes.txt").write_text("one\ntwo\n")

    def _write(self, binary, env, dock, settings, args):
        for name in ("home", "config", "cctop", "work", "bin"):
            (self.dir / name).mkdir()
        # A copy: an interactive Claude Code writes its types into the plugin.
        shutil.copytree(self.tree / "plugin", self.dir / "plugin")
        work = self.dir.resolve() / "work"
        (self.dir / "config/settings.json").write_text(json.dumps({"tui": "fullscreen", **settings}))
        config = {"hasCompletedOnboarding": True, "theme": self.theme, "projects": {str(work): {"hasTrustDialogAccepted": True}}}
        if dock:
            # The dock as a person drags it: without it the pane's body stops at 89 columns.
            config["pluginPanes"] = {"dockColumns": dock}
        (self.dir / "config/.claude.json").write_text(json.dumps(config))
        stand_in = self.dir / "bin/cctop"
        # bash 3.2 on macOS: no $EPOCHREALTIME, so an answer is named by its second.
        keep = ""
        if self.live:
            (self.dir / "answers").mkdir()
            keep = (
                'if [ "${args[0]}" = query ] && [ "${args[1]}" = round ]; then\n'
                '  f=$(mktemp "%s/answers/$(date +%%s)-XXXXXX")\n'
                '  "%s" "${args[@]}" > "$f"; s=$?\n  cat "$f"\n  exit $s\nfi\n' % (self.dir, binary)
            )
        stand_in.write_text(
            "#!/bin/bash\n" + ("export CCTOP_FIXTURE_LIVE=1\n" if self.live else "") + "args=()\n"
            'while [ $# -gt 0 ]; do if [ "$1" = --session ]; then args+=(--session "%s"); shift 2; '
            'else args+=("$1"); shift; fi; done\n'
            'echo "${args[*]}" >> "%s/calls.log"\n' % (self.session, self.dir) + keep
            + 'if [ "${args[0]}" = serve ]; then tee -a "%s/serve-in.log" | "%s" "${args[@]}"; exit $?; fi\n' % (self.dir, binary)
            + 'exec "%s" "${args[@]}"\n' % binary
        )
        stand_in.chmod(0o755)
        # Run once now: macOS scans a new program on its first start, which takes
        # seconds on a busy machine, and the pane gives `--version` three.
        subprocess.run([str(stand_in), "--version"], capture_output=True, timeout=60)
        (self.dir / "calls.log").unlink()
        claude = shutil.which("claude")
        if not claude:
            raise SystemExit("pane_e2e: claude not on PATH")
        values = {
            "PATH": f"{self.dir}/bin:{Path(claude).parent}:/usr/local/bin:/usr/bin:/bin",
            "TERM": "tmux-256color",
            "COLORTERM": "truecolor",
            "LANG": "en_US.UTF-8",
            "HOME": self.dir / "home",
            "CLAUDE_CONFIG_DIR": self.dir / "config",
            "CCTOP_HOME": self.dir / "cctop",
            "CLAUDE_CODE_ENABLE_FUNCTION_HOOKS": "1",
            "DISABLE_AUTOUPDATER": "1",
            **env,
        }
        # env -i: no credentials, provider switches or terminal names leak in.
        # TMUX is kept, as any program started inside tmux sees it (unless `tmux=False`).
        words = " ".join(f"'{k}={v}'" for k, v in values.items())
        inside = ' "TMUX=$TMUX" "TMUX_PANE=$TMUX_PANE"' if self.tmux else ""
        plugin = f" --plugin-dir '{self.dir}/plugin'" if self.plugin else ""
        run = self.dir / "run.sh"
        run.write_text(
            f"#!/bin/bash\ncd '{work}'\nexec env -i {words}{inside} '{claude}'"
            f" --debug-file '{self.log}' --strict-mcp-config --mcp-config '{{\"mcpServers\":{{}}}}'"
            f"{plugin}{''.join(' ' + shlex.quote(a) for a in args)}\n"
        )
        run.chmod(0o755)

    def _tmux(self, *args):
        return subprocess.run(["tmux", "-L", self.socket, *args], capture_output=True, text=True, timeout=20).stdout

    def __enter__(self):
        conf = "/dev/null"
        if self.passthrough:
            conf = self.dir / "tmux.conf"
            conf.write_text("set -g allow-passthrough on\nset -g focus-events on\n")
        if self.outer:
            self._attach(conf)
        else:
            self._tmux("-f", str(conf), "new-session", "-d", "-x", str(self.cols), "-y", str(self.rows), str(self.dir / "run.sh"))
        # Every step waits for what it needs to see, so a busy machine makes the
        # check slower, not red. A step that never comes is this script's
        # failure (an exception), not the pane's.
        self._need("Claude Code's prompt", lambda s: "❯" in s)
        if not self.plugin:
            self._settle()
            if self.bytes:
                self._count()
            return self
        self._need("the plugin", lambda _: "self-check" in self._log())
        if not self.pane:
            if self.bytes:
                self._count()
            return self
        if self.bytes and self.count_open:
            self._count()
        self._need("the typed command", self._typed("/cctop-pane"))
        self._tmux("send-keys", "Enter")
        self._need("the docked pane", lambda s: "│" in s)
        # `query round` is a whole round; `query events` ends one of a binary or plugin without it;
        # `serve` is the engine, whose first round follows.
        self._need("a full round of queries", lambda _: re.search(r"^(query (round|events)|serve )", self.calls(), re.M))
        self._settle()
        if self.bytes and not self.count_open:
            self._count()
        return self

    def _count(self):
        (self.dir / "count.py").write_text(COUNTER)
        self._tmux("pipe-pane", "-O", "-t", "0", f"python3 -u '{self.dir}/count.py' '{self.dir}/bytes.log'")

    def _attach(self, conf):
        """tmux started by a client on a pty, as a terminal starts it: the pty
        answers tmux's XTVERSION query with `self.outer` and its device
        attributes query, and drains the rest."""
        env = {k: v for k, v in os.environ.items() if k not in ("TMUX", "TMUX_PANE")}
        env["TERM"] = "xterm-256color"
        pid, fd = pty.fork()
        if pid == 0:
            os.execvpe("tmux", ["tmux", "-L", self.socket, "-f", str(conf), "new-session", "-x", str(self.cols), "-y", str(self.rows), str(self.dir / "run.sh")], env)
        self.client = (pid, fd, threading.Event())
        self.resize(self.cols)
        answer = b"\x1bP>|" + self.outer.encode() + b"\x1b\\"
        stop = self.client[2]

        def pump():
            tail = b""
            while not stop.is_set():
                if not select.select([fd], [], [], 0.2)[0]:
                    continue
                try:
                    seen = tail + os.read(fd, 65536)
                except OSError:
                    return
                # The last bytes are kept for a query split across two reads.
                tail = seen[-8:]
                if b"\x1b[>q" in seen or b"\x1b[>0q" in seen:
                    os.write(fd, answer)
                    tail = b""
                # tmux asks the primary device attributes too.
                if b"\x1b[c" in seen or b"\x1b[0c" in seen:
                    os.write(fd, b"\x1b[?62;4;22c")
                    tail = b""

        threading.Thread(target=pump, daemon=True).start()

    def resize(self, cols):
        """The terminal `cols` wide: the attached client's pty, else the window."""
        if self.client:
            fcntl.ioctl(self.client[1], termios.TIOCSWINSZ, struct.pack("HHHH", self.rows, cols, cols * 8, self.rows * 17))
        else:
            self._tmux("resize-window", "-x", str(cols))

    def _need(self, what, test):
        if not self.wait(test, 60):
            text = self.text()
            self.__exit__()
            raise RuntimeError(f"pane_e2e: {what} did not come within 60 s; the screen:\n{text}")

    def _typed(self, text):
        """Types `text` until the prompt shows it: keys sent too early are lost."""

        def shown(screen):
            if text in screen:
                return True
            self._tmux("send-keys", "-l", text)
            time.sleep(1)
            return text in self.text()

        return shown

    def command(self, text, expect, seconds=30):
        """Types `text` and Enter, then waits for the regex `expect` (any case)
        on screen and returns the screen; RuntimeError with the screen when it
        never comes."""
        self._need(f"the typed {text}", self._typed(text))
        self._tmux("send-keys", "Enter")
        if not self.wait(lambda s: re.search(expect, s, re.I), seconds):
            raise RuntimeError(f"pane_e2e: {expect!r} did not come after {text} within {seconds} s; the screen:\n{self.text()}")
        self._settle(5)
        return self.text()

    def _settle(self, seconds=15):
        """Returns once the screen has been still for a second."""
        last, since, end = self.text(), time.time(), time.time() + seconds
        while time.time() < end and time.time() - since < 1:
            time.sleep(0.2)
            now = self.text()
            if now != last:
                last, since = now, time.time()

    def _log(self):
        return self.log.read_text(errors="replace") if self.log.exists() else ""

    def __exit__(self, *_):
        self._tmux("kill-server")
        if self.client:
            pid, fd, stop = self.client
            stop.set()
            os.waitpid(pid, 0)
            os.close(fd)
            self.client = None
        # The closing pane still writes its marker, which makes the folder again.
        for _ in range(20):
            shutil.rmtree(self.dir, ignore_errors=True)
            time.sleep(0.1)

    def wait(self, test, seconds):
        end = time.time() + seconds
        while time.time() < end:
            if test(self.text()):
                return True
            time.sleep(0.25)
        return False

    def text(self):
        return self._tmux("capture-pane", "-p")

    def ansi(self):
        return self._tmux("capture-pane", "-pe")

    def keys(self, text):
        """Types `text` and Enter, whatever the screen already shows (`_typed`
        returns at once when the text is on screen, as a second `/diff` is)."""
        self._tmux("send-keys", "-l", text)
        time.sleep(1.5)
        self._tmux("send-keys", "Enter")

    def cctop(self, *args, given=None):
        """The real binary with this run's private HOME; its output."""
        env = {"PATH": "/usr/bin:/bin", "HOME": str(self.dir / "home"), "CCTOP_HOME": str(self.dir / "cctop")}
        return subprocess.run([str(self.binary), *args], input=given, env=env, capture_output=True, text=True, timeout=60, check=True).stdout

    def status(self, pct, resets_in_s=4 * 3600):
        """One status line of a `registered` session, through the real shim: `pct` of the 5-hour limit."""
        now = int(time.time())
        limits = {"five_hour": {"used_percentage": pct, "resets_at": now + resets_in_s}, "seven_day": {"used_percentage": 20, "resets_at": now + 4 * 86400}}
        self.cctop("statusline-shim", given=json.dumps({"session_id": self.id, "rate_limits": limits}))

    def chunks(self):
        """What reached the terminal since the counter started: `(epoch ms, the chunk's bytes)`."""
        log = self.dir / "bytes.log"
        data = log.read_bytes() if log.exists() else b""
        out, at = [], 0
        while at < len(data):
            end = data.index(b"\n", at)
            ms, n = map(int, data[at:end].split())
            out.append((ms, data[end + 1:end + 1 + n]))
            at = end + 1 + n
        return out

    def divider(self):
        """The dock's divider on screen: its column and the rows it spans (from 1), else None."""
        lines = self.text().split("\n")
        cols = {line.index("│") + 1 for line in lines if "│" in line}
        if not cols:
            return None
        col = min(cols)
        return col, {i + 1 for i, line in enumerate(lines) if len(line) >= col and line[col - 1] == "│"}

    def renders(self, since_ms=0):
        """The epoch ms of each render of the pane the debug log names, from `since_ms` on."""
        out = []
        for line in self._log().split("\n"):
            m = RENDER.match(line)
            if m:
                ms = iso_ms(m.group(1))
                if ms >= since_ms:
                    out.append(ms)
        return out

    def marker(self):
        """The pane's marker (`~/.cctop/pane/<session>.json` under the private HOME) that says open, else the newest; None before one."""
        files = sorted((self.dir / "home/.cctop/pane").glob("*.json"), key=lambda f: f.stat().st_mtime)
        markers = []
        for f in files:
            try:
                markers.append(json.loads(f.read_text()))
            except ValueError:
                pass  # read while the pane was writing it: the next look has it
        return next((m for m in reversed(markers) if m.get("open")), markers[-1] if markers else None)

    def columns(self, expected):
        """The body's width by the marker; waits for `expected`, a look can meet the marker half written."""
        got = lambda: (self.marker() or {}).get("bodyColumns")
        self.wait(lambda _: got() == expected, 15)
        return got()

    def calls(self):
        log = self.dir / "calls.log"
        return log.read_text() if log.exists() else ""

    def serve_in(self):
        """Every line the pane sent to its engines, in order."""
        log = self.dir / "serve-in.log"
        return log.read_text() if log.exists() else ""

    def engines(self):
        """The pids of this run's `cctop serve` processes (never another run's)."""
        out = subprocess.run(["pgrep", "-f", f"serve --session {self.session}"], capture_output=True, text=True).stdout
        return [int(p) for p in out.split()]

    def claude_pid(self):
        """This run's Claude Code (its plugin folder is this run's; without the plugin the one tmux started)."""
        if not self.plugin:
            pid = self._tmux("display-message", "-p", "#{pane_pid}").strip()
            return int(pid) if pid else None
        out = subprocess.run(["pgrep", "-f", f"plugin-dir {self.dir}/plugin"], capture_output=True, text=True).stdout
        pids = [int(p) for p in out.split()]
        return pids[0] if pids else None

    def body(self):
        """The pane's own rows: right of the divider, without it."""
        lines = [line.split("│", 1)[1] for line in self.text().split("\n") if "│" in line]
        return "\n".join(line.rstrip() for line in lines)

    def broken(self):
        return [line for line in self._log().split("\n") if BROKEN.search(line)]

    def said(self):
        """What the plugin wrote into the transcript, its one load line aside."""
        return [line for line in self._log().split("\n") if "[cctop] $.ui.log: " in line and "; self-check ok" not in line]

    def click(self, label):
        """A left click on the first `label` right of the divider."""
        for y, line in enumerate(self.text().split("\n"), 1):
            x = line.find(label, line.find("│") + 1)
            if x >= 0 and "│" in line:
                self._tmux("send-keys", "-l", f"\x1b[<0;{x + 2};{y}M")
                self._tmux("send-keys", "-l", f"\x1b[<0;{x + 2};{y}m")
                return True
        return False

    def point(self, x, y):
        """The pointer over cell `x`, `y` (from 1), no button down."""
        self._tmux("send-keys", "-l", f"\x1b[<35;{x};{y}M")

    def click_at(self, x, y):
        """A left click on cell `x`, `y` (from 1)."""
        self._tmux("send-keys", "-l", f"\x1b[<0;{x};{y}M")
        self._tmux("send-keys", "-l", f"\x1b[<0;{x};{y}m")

    def bursts(self):
        """Every burst the trace names: `(steps, blits, ms, how it ended)`."""
        return [(int(a), int(b), int(c), how) for a, b, c, how in BURST.findall(self._log())]

    def box(self):
        """What is in the prompt box: the rows below the last rule but one."""
        return " ".join(" ".join(re.split(r"\n─{20,}[^\n]*", self.text())[-2].split()).split("❯")[-1].split())

    def empty_box(self):
        """Deletes what is in the prompt box, a row at a time."""
        for _ in range(20):
            if not self.box():
                return
            self._tmux("send-keys", "C-u")
            time.sleep(0.3)
        raise RuntimeError(f"pane_e2e: the prompt box does not empty; the screen:\n{self.text()}")

    def shot(self, out):
        """Save the screen as text, ANSI, HTML and, with Chrome, as a picture."""
        out = Path(out)
        out.parent.mkdir(parents=True, exist_ok=True)
        ansi = self.ansi()
        out.with_suffix(".txt").write_text(self.text())
        out.with_suffix(".ansi").write_text(ansi)
        page = out.with_suffix(".html")
        page.write_text(to_html(ansi, self.theme.startswith("light")))
        chrome = next((c for c in CHROMES if shutil.which(c)), None)
        if chrome:
            subprocess.run(
                [chrome, "--headless=new", "--disable-gpu", "--hide-scrollbars", f"--user-data-dir={self.dir}/chrome",
                 f"--screenshot={out.with_suffix('.png')}", f"--window-size={self.cols * 9},{self.rows * 18}", page.resolve().as_uri()],
                capture_output=True, timeout=60,
            )  # fmt: skip


BASIC = "000000 cd3131 0dbc79 e5e510 2472c8 bc3fbc 11a8cd e5e5e5 666666 f14c4c 23d18b f5f543 3b8eea d670d6 29b8db ffffff".split()


def xterm(n):
    if n < 16:
        return "#" + BASIC[n]
    if n > 231:
        return "#" + f"{8 + 10 * (n - 232):02x}" * 3
    n -= 16
    return "#" + "".join(f"{0 if v == 0 else 55 + 40 * v:02x}" for v in (n // 36, n // 6 % 6, n % 6))


def styled(ansi):
    """Captured ANSI as rows of `(character, fg, bg, bold, dim, inverse)`; a colour is `#rrggbb`, or None for the terminal's own."""
    fg = bg = None
    bold = dim = inverse = False
    rows = []
    for line in ansi.split("\n"):
        row = []
        for m in re.finditer(r"\x1b\[([0-9;:]*)m|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|([^\x1b])", line):
            if m.group(2):
                row.append((m.group(2), fg, bg, bold, dim, inverse))
                continue
            if m.group(1) is None:
                continue
            codes = [int(v or 0) for v in re.split("[;:]", m.group(1))]
            while codes:
                c = codes.pop(0)
                if c == 0:
                    fg = bg = None
                    bold = dim = inverse = False
                elif c in (38, 48) and codes:
                    if codes.pop(0) == 2:
                        colour, codes = "#" + "".join(f"{v:02x}" for v in codes[:3]), codes[3:]
                    else:
                        colour = xterm(codes.pop(0))
                    if c == 38:
                        fg = colour
                    else:
                        bg = colour
                elif c in (1, 2, 22):
                    bold, dim = (c == 1 or (bold and c == 2)), (c == 2 or (dim and c == 1))
                elif c in (7, 27):
                    inverse = c == 7
                elif c == 39:
                    fg = None
                elif c == 49:
                    bg = None
                elif 30 <= c <= 37 or 90 <= c <= 97:
                    fg = xterm(c - 30 if c < 40 else c - 82)
                elif 40 <= c <= 47 or 100 <= c <= 107:
                    bg = xterm(c - 40 if c < 50 else c - 92)
        rows.append(row)
    return rows


def to_html(ansi, light=False):
    """Captured ANSI as a page with one fixed-size box per cell, so block characters tile as in a terminal."""
    paper, text = ("#f1f3f6", "#1a212c") if light else ("#17191c", "#d6d9de")
    rows = []
    for line in styled(ansi):
        row = []
        for ch, fg, bg, bold, dim, inverse in line:
            ink, ground = (bg or paper, fg or text) if inverse else (fg or text, bg)
            style = f"color:{ink}" + (f";background:{ground}" if ground else "")
            style += (";font-weight:700" if bold else "") + (";opacity:.6" if dim else "")
            row.append(f'<i style="{style}">{html.escape(ch)}</i>')
        rows.append("<div>" + "".join(row) + "</div>")
    css = (
        f"body{{margin:0;background:{paper};font:15px/18px Menlo,monospace}}div{{height:18px;white-space:pre;display:flex}}"
        "i{font-style:normal;flex:none;width:9px;height:18px;overflow:hidden}"
    )
    return f"<meta charset=utf8><style>{css}</style>" + "".join(rows)


def as_256(colour):
    """What Claude Code makes of a Raster's colour at 256: rounded to 12 bits,
    then the nearest of the cube and the grey ramp, the later of two as near
    (docs/claude-code-panels.md; the Rust twin is `colour::xterm256`)."""
    rgb = [(int(colour[i:i + 2], 16) + 8) // 17 * 17 for i in (1, 3, 5)]
    near = lambda n: sum((a - int(xterm(n)[i:i + 2], 16)) ** 2 for a, i in zip(rgb, (1, 3, 5)))
    return xterm(min(range(16, 256), key=lambda n: (near(n), -n)))


def text_256(colour):
    """What Claude Code makes of a text's colour at 256: a grey on the grey
    ramp, any other the nearest level of the cube a channel (the Rust twin is
    `colour::text256`)."""
    rgb = [int(colour[i:i + 2], 16) for i in (1, 3, 5)]
    if len(set(rgb)) == 1:
        v = rgb[0]
        return xterm(16 if v < 8 else 231 if v > 248 else 232 + int((v - 8) / 247 * 24 + 0.5))
    r, g, b = (int(v / 255 * 5 + 0.5) for v in rgb)
    return xterm(16 + 36 * r + 6 * g + b)


def palette_of(tree, side):
    """The charts' colours on a `dark` or `light` background, read from the renderer's own source."""
    text = (Path(tree) / "crates/cctop-charts/src/theme.rs").read_text()
    block = text.split(f"pub const {side.upper()}: Theme")[1].split("};")[0]
    block = re.sub(r"\bbg: \([^)]*\)", "", block)
    return {"#" + "".join(m).lower() for m in re.findall(r"\(0x(\w\w), 0x(\w\w), 0x(\w\w)\)", block)}


def chart_glyphs(tree):
    """The characters charts and their keys are drawn with."""
    text = (Path(tree) / "crates/cctop-charts/src/lib.rs").read_text()
    m = re.search(r'pub const GLYPHS: &str = "([^"]+)"', text)
    return set((m.group(1) if m else "▀▄") + "■●") - {" "}


# (terminal columns, charts, the session when the pane opens, the dock's width
# or None for Claude Code's own). `large` opens on the whole recording: what the
# first pictures weigh decides whether Claude Code takes the pane at all.
# `growing` opens at line 700 and gets the rest live. The 340-column ones give
# the pane a body of 152 columns: the words beside the charts.
LAYOUTS = [
    (140, "cells", "growing", None),
    (140, "image", "growing", None),
    (140, "auto", "large", None),
    (180, "cells", "growing", None),
    (180, "image", "growing", None),
    (180, "image", "large", None),
    (180, "auto", "growing", None),
    (180, "auto", "large", None),
    (340, "image", "large", 270),
    (340, "image", "growing", 270),
    # kitty outside a tmux without passthrough: pictures, then the probe's denial turns them to cells.
    (140, "auto-kitty", "large", None),
]
CHARTS_ENV = {"auto": {}, "auto-kitty": {"KITTY_WINDOW_ID": "1"}}


def layout_name(cols, charts, session, dock):
    return f"{cols} columns, charts {charts}, {session} session" + (f", dock {dock}" if dock else "")


def words_beside(body):
    """Whether the Overview page has its words beside the charts (from 100 columns): the axis' top left of the context's title."""
    return any(re.match(r"\s*\d+[kM]\s.*1: Context\b", line) for line in body.split("\n"))


# The numbers with charts behind them, and the body each one opens.
DETAILS = (("1: Context", "context"), ("3: Cache", "cache"), ("4: Cost", "cost"), ("6: Tools", "tools"))


def details_open(pane, binary):
    """A press on a chart's number opens the charts behind it, one on
    `0: overview` the page again. The charts must be drawn, not only their
    words: a pass of the charts drew them, and where the pane shows cells they
    are the ones `cctop` draws for that body."""
    passed = lambda: len([p for p in charts_passes(pane._log()) if sum(p[:3]) > 0])
    for press, body in DETAILS:
        for click, shown, asked in ((press, f"─ {body} ─", body), ("0: overview", "6: Tools", None)):
            # Claude Code 2.1.332 drops a click that comes right after another.
            time.sleep(2)
            before = passed()
            if not pane.click(click) or not pane.wait(lambda _: shown in pane.body(), 30):
                return [f"a click on {click} does not show {shown!r}"]
            if not pane.wait(lambda _: passed() > before, 15):
                return [f"a click on {click} draws no chart"]
            if ((pane.marker() or {}).get("charts") or {}).get("mode") == "cells":
                wrong = cells_as_queried(pane, binary, asked)
                if wrong:
                    return [f"after a click on {click}: {x}" for x in wrong]
    return []


def shows_tools(body):
    """The Tools page's last line (#89), or the table an older plugin or `cctop` has."""
    return re.search(r"tools? and (their|its) [\d,]+ calls?", body) or ("TOOL" in body and "Bash" in body)


def check_layout(tree, binary, cols, charts, session, dock, extra_env=None, feed=None):
    """One layout: the pane shows data, reacts to a click, follows the session, and writes nothing broken to the log and nothing to the transcript.
    With `feed` (`engine` or `poll`) the marker must say the pane runs on it."""
    problems = []
    source = (Path(tree) / "fixtures/session-b.jsonl").read_text().splitlines(keepends=True)
    with tempfile.NamedTemporaryFile("w", suffix=".jsonl") as first:
        first.writelines(source[:700] if session == "growing" else source)
        first.flush()
        env = {**CHARTS_ENV.get(charts, {"CCTOP_PANE_CHARTS": charts}), **(extra_env or {}), "CCTOP_PANE_TRACE": "1"}
        with Pane(tree, binary, cols, 50, first.name, env, dock) as pane:
            if not pane.wait(lambda _: "Context" in pane.body(), 30):
                problems.append("the pane is blank")
            elif charts == "auto-kitty":
                # The probe runs while the overview shows pictures.
                # Claude Code 2.1.354 denies with the alt and no `tmux-passthrough`
                # fix here: with no client attached it does not know the outer terminal.
                pane.click("Overview")
                want = {"mode": "cells", "why": "probe", "wasm": "ok"}
                got = lambda: {k: v for k, v in ((pane.marker() or {}).get("charts") or {}).items() if k in want}
                end = time.time() + 30
                while time.time() < end and got() != want:
                    time.sleep(0.5)
                if got() != want:
                    problems.append(f"kitty in tmux without passthrough: the marker's charts are {got()}, expected {want}")
            elif dock and not words_beside(pane.body()):
                problems.append("the words are not beside the charts, so this layout proves nothing")
            elif not pane.click("Tools") or not pane.wait(lambda _: shows_tools(pane.body()), 30):
                problems.append("a click on Tools does not open the Tools view")
            elif session == "growing":
                # Claude Code 2.1.332 drops a click that comes right after another.
                time.sleep(2)
                pane.click("Overview")
                pane.wait(lambda _: "Context" in pane.body(), 30)
                before = pane.body()
                with pane.session.open("a") as f:
                    f.writelines(source[700:])
                if not pane.wait(lambda _: "142k" in pane.body() and pane.body() != before, 60):
                    problems.append("data appended to the session does not reach the pane")
            if not problems and cols == 140 and charts == "cells":
                problems += cells_as_queried(pane, binary)
            if not problems and session == "growing" and has_page(binary):
                problems += details_open(pane, binary)
            got = ((pane.marker() or {}).get("feed") or {}).get("kind")
            if feed is not None and got != feed:
                problems.append(f"the marker's feed is {(pane.marker() or {}).get('feed')}, expected {feed}")
            broken = pane.broken()
            if broken:
                problems.append(f"{len(broken)} broken lines in the debug log, first: {broken[0][25:260]}")
            problems += charts_drawn_by(binary, charts, got, ((pane.marker() or {}).get("charts") or {}).get("mode"), charts_passes(pane._log()))
            said = pane.said()
            if said:
                problems.append(f"{len(said)} lines written to the transcript, first: {said[0][25:260]}")
    return problems


def draws_charts(binary):
    """Whether this `cctop` draws the pane's charts itself: its `query` takes `--columns` (#77) and `--palette` (#78)."""
    out = subprocess.run([binary, "query", "--help"], capture_output=True, text=True, timeout=30).stdout
    return "--columns" in out and "--palette" in out


def has_page(binary):
    """Whether this `cctop` sends the Overview page (#79)."""
    out = subprocess.run([binary, "query", "--help"], capture_output=True, text=True, timeout=30).stdout
    return "--body" in out


def cells_as_queried(pane, binary, detail=None, tries=5):
    """The page's four charts on screen (with `detail`, the charts behind that
    body) against what `cctop query overview` draws for the pane's width: the
    same characters, row for row. Before #79 the context chart and its bar.
    Looked at up to `tries` times, 2 s apart: once where late is wrong."""
    body = (pane.marker() or {}).get("bodyColumns")
    # What the engine was asked, or each query while polling.
    turns = re.findall(r'"maxTurns":(\d+)', pane.serve_in()) or re.findall(r"--max-turns (\d+)", pane.calls())
    if not draws_charts(binary):
        return []
    if not body or not turns:
        return ["no body width or no turns asked for: the pane's cells cannot be compared"]
    env = {**os.environ, "HOME": str(pane.dir / "home"), "CLAUDE_CONFIG_DIR": str(pane.dir / "config"), "CCTOP_HOME": str(pane.dir / "cctop"), **({"CCTOP_FIXTURE_LIVE": "1"} if pane.live else {})}
    argv = [str(binary), "query", "overview", "--session", str(pane.session), "--max-turns", turns[-1], "--columns", str(body)]
    argv += ["--body", detail] if detail else []
    missing = []
    for look in range(tries):
        if look:
            time.sleep(2)
        overview = json.loads(subprocess.run(argv, capture_output=True, text=True, timeout=60, env=env).stdout)
        context = overview["charts"][0]
        if detail:
            drawings = [c.get(k) for c in overview["charts"] for k in ("bar_drawn", "drawn")]
        else:
            drawings = [c["drawn"] for c in (overview.get("page") or {}).get("charts", [])] or [context.get("bar_drawn"), context["drawn"]]
        rows = []
        for drawn in filter(None, drawings):
            raw = base64.b64decode(drawn["cells"])
            text = "".join(chr(int.from_bytes(raw[i:i + 4], "little")) for i in range(0, len(raw), 12))
            rows += [text[i:i + drawn["cols"]].rstrip() for i in range(0, len(text), drawn["cols"])]
        if not any(row.strip() for row in rows):
            return [f"`cctop query` draws no chart for the body {detail}: nothing to compare"]
        screen = pane.body().split("\n")
        missing = [row for row in rows if row.strip() and not any(row in line for line in screen)]
        # The words of the same answer: each chart's figure stands in its title row.
        # Beside the charts the words are the shorter `figure_side`.
        words = [] if detail else [(c["figure"], c.get("figure_side") or c["figure"]) for c in (overview.get("page") or {}).get("charts", [])]
        absent = [f[0] for f in words if not any(x in line for x in f for line in screen)]
        if not missing and not absent:
            return []
    wrong = [f"the figure {absent[0]!r} is not on screen"] if absent else []
    if missing:
        wrong.append(f"{len(missing)} of {len(rows)} rows of the charts are not what `cctop query --columns {body}` draws, first: {missing[0]!r}")
    return wrong


MOTION_ENV = {False: {}, True: {"CCTOP_PANE_MOTION": "on"}}
HOVER_LAYOUTS = [(62, 150, 60), (80, 185, 60), (105, 245, 60)]


def check_append(tree, binary, feed, steps=8, idle=145, motion=False):
    """Charts and words of one answer (#108). Fixture B grows by 24 lines
    `steps` times in a pane on `feed`; as an ended session its clock stands,
    so no step redraws a chart that stayed behind. After each append, once the
    round that reads it is due, the charts and their figures are the ones
    `cctop query` answers, at the first look. Then a live, idle session with
    the charts behind the cost open, one of which ends on the minute: in
    `idle` seconds they are drawn when it steps, and at most once a minute (#72), and the
    screen then shows what the query draws. With `motion` charts may move
    (#80): the same holds, each look being long after a burst, and on the
    engine there were bursts; polling there is none."""
    problems, said = [], []
    env = {"CCTOP_PANE_CHARTS": "cells", "CCTOP_PANE_TRACE": "1", **({"CCTOP_PANE_ENGINE": "off"} if feed == "poll" else {}), **MOTION_ENV[motion]}
    source = (Path(tree) / "fixtures/session-b.jsonl").read_text().splitlines(keepends=True)
    kind = lambda pane: ((pane.marker() or {}).get("feed") or {}).get("kind")
    with tempfile.NamedTemporaryFile("w", suffix=".jsonl") as first:
        first.writelines(source[:300])
        first.flush()
        with Pane(tree, binary, 180, 50, first.name, env) as pane:
            pane.click("Overview")
            pane.wait(lambda _: "1: Context" in pane.body(), 30)
            pane._settle()
            if kind(pane) != feed:
                problems.append(f"the marker's feed is {kind(pane)}, expected {feed}")
            behind = []
            for step in range(steps):
                with pane.session.open("a") as f:
                    f.writelines(source[300 + step * 24:324 + step * 24])
                time.sleep(4 if feed == "engine" else IDLE_POLL_S + 3)
                wrong = cells_as_queried(pane, binary, tries=1)
                behind += [f"append {step + 1}: {x}" for x in wrong]
            drew = len([p for p in charts_passes(pane._log()) if sum(p[:3]) > 0])
            if drew <= steps // 2:
                problems.append(f"only {drew} passes drew a chart: the check proves nothing")
            said.append(f"{len(behind)} of {steps} appends left the screen behind the answer")
            if motion:
                bursts = pane.bursts()
                said.append(f"{len(bursts)} bursts, {sum(b[1] for b in bursts)} blits, {len([b for b in bursts if b[3] == 'denied'])} denied")
                if not ((pane.marker() or {}).get("motion") or {}).get("on"):
                    problems.append(f"the marker's motion is {(pane.marker() or {}).get('motion')}, expected on")
                if feed == "engine" and not bursts:
                    problems.append("no chart moved: the check proves nothing")
                if feed == "poll" and bursts:
                    problems.append(f"{len(bursts)} bursts while polling: there are no frames without the engine")
            problems += behind[:3]
            broken = pane.broken()
    with Pane(tree, binary, 180, 50, Path(tree) / "fixtures/session-a.jsonl", env, live=True) as pane:
        pane.click("Overview")
        pane.wait(lambda _: "1: Context" in pane.body(), 30)
        pane._settle()
        # Claude Code 2.1.332 drops a click that comes right after another.
        time.sleep(2)
        if not pane.click("4: Cost") or not pane.wait(lambda _: "─ cost ─" in pane.body(), 30):
            problems.append("a click on 4: Cost does not open its charts")
        time.sleep(5)
        drawn = lambda: len([p for p in charts_passes(pane._log()) if sum(p[:3]) > 0])
        before = drawn()
        time.sleep(idle)
        passed = drawn() - before
        said.append(f"idle and live for {idle} s: {passed} passes drew a chart")
        if passed > idle // 60 + 1:
            problems.append(f"{passed} passes drew a chart in {idle} s of an idle session: at most one a minute")
        if passed < idle // 60:
            problems.append(f"only {passed} passes drew a chart in {idle} s: the spend chart ends on the minute")
        problems += [f"after {idle} s idle: {x}" for x in cells_as_queried(pane, binary, "cost")]
        broken += pane.broken()
    if broken:
        problems.append(f"{len(broken)} broken lines in the debug log, first: {broken[0][25:260]}")
    return "; ".join(said), problems


def lit(before, after, colours):
    """The cells of two looks (`styled` rows) whose background became one of `colours`: `{row: [columns]}` from 0."""
    out = {}
    for y, (one, two) in enumerate(zip(before, after)):
        # A row's trailing blanks are not captured until they have a colour.
        xs = [x for x, cell in enumerate(two) if cell[2] in colours and (x >= len(one) or one[x][2] not in colours)]
        if xs:
            out[y] = xs
    return out


def tools_session(tree, folder):
    """The session the Tools page was drawn for (scripts/tools-session.py), written into `folder`."""
    path = Path(folder) / "session.jsonl"
    subprocess.run([sys.executable, str(Path(tree) / "scripts/tools-session.py"), str(path)], check=True)
    return path


def check_hover(tree, binary, body, cols, rows):
    """The pointer over a turn (#80): that turn's cells light in all four
    charts and in the row of the numbers and nowhere else, the last line says
    it, the characters of the charts stay, and the plugin renders nothing for
    it. The pointer gone, the pane is what it was. A click on the number keeps
    it, a second one lets go. On Tools a turn's bar lights with its note. A
    click on a figure opens the charts behind it."""
    problems, said = [], []
    source = (Path(tree) / "plugin/hooks/views/overview-charts.tsx").read_text()
    track = re.search(r"dark: \{[^}]*track: '(#\w+)'", source).group(1).lower()
    # What reaches tmux is one of 256, for a Raster's cells by another formula than for a Text's.
    colours = {track, as_256(track), text_256(track)}
    turn, slot = 3, 4 if body >= 100 else 3
    with Pane(tree, binary, cols, rows, None, {"CCTOP_PANE_CHARTS": "cells"}, body + 1) as pane:
        pane.click("Overview")
        if not pane.wait(lambda _: "1: Context" in pane.body(), 30):
            return "", [f"a click on Overview does not open the page:\n{pane.body()}"]
        pane._settle()
        if pane.columns(body) != body:
            problems.append(f"the body is {pane.columns(body)} columns wide, expected {body}: this proves nothing")
        divider = pane.divider()[0]
        # The pane alone: Claude Code's own side may change meanwhile.
        look = lambda: [row[divider:] for row in styled(pane.ansi())]
        words = lambda look: ["".join(cell[0] for cell in row).rstrip() for row in look]
        away = lambda: (pane.point(3, 3), time.sleep(1))
        away()
        rest = look()
        page = json.loads(pane.cctop("query", "overview", "--session", str(pane.session), "--max-turns", "20", "--columns", str(body)))["page"]
        heights = {c["id"]: c["drawn"]["rows"] for c in page["charts"]}
        left = 1 + 9 + (turn - 1) * slot
        number = next((y for y, line in enumerate(words(rest)) if re.match(r"^\s+1\s+2\s+3\s", line)), None)
        if number is None:
            return "", [f"no row of turn numbers:\n{pane.body()}"]
        context = number - heights["cost"] - 2
        last = lambda look: next((line for line in words(look) if re.match(r"^ Turn \d+", line)), "")

        def is_lit(now, what, kept=False):
            cells = lit(rest, now, colours)
            want = sum(heights.values()) + 1
            wrong = {y: xs for y, xs in cells.items() if set(xs) - set(range(left, left + slot))}
            if len(cells) != want or wrong:
                problems.append(f"{what}: {len(cells)} rows of turn {turn} are lit, expected {want}; outside its cells {left}-{left + slot - 1}: {wrong}\n{pane.body()}")
            moved = [y for y in cells if words(now)[y] != words(rest)[y]]
            if moved:
                problems.append(f"{what}: the characters of rows {moved} changed")
            if not last(now).startswith(f" Turn {turn}:"):
                problems.append(f"{what}: the last line is {last(now)!r}, expected turn {turn}")

        before = int(time.time() * 1000)
        # A chart, then the number: each lights all of them. The rows the context chart stands on differ by the form.
        spots = [("the cost chart", number - 2), ("the context chart", context - (0 if body >= 100 else heights["context"] // 2)), ("the number", number)]
        for what, y in spots:
            pane.point(divider + left + 2, y + 1)
            time.sleep(1.5)
            is_lit(look(), f"the pointer over {what}")
        # The log names the epoch of each render; the busy or idle clock may draw one of its own.
        drew = pane.renders(before)
        if drew:
            problems.append(f"{len(drew)} renders of the plugin for the pointer alone")
        if not pane.renders():
            problems.append("no render of the pane in the debug log at all: the RENDER pattern no longer matches")
        away()
        if look() != rest:
            changed = [y for y, (a, b) in enumerate(zip(rest, look())) if a != b]
            problems.append(f"the pointer gone, rows {changed} are not what they were")
        said.append(f"{sum(heights.values()) + 1} rows of a turn light with {len(drew)} renders")
        # Pressed: kept without the pointer, until the second press.
        pane.click_at(divider + left + 2, number + 1)
        pane.wait(lambda _: last(look()).startswith(f" Turn {turn}:"), 10)
        away()
        is_lit(look(), "the number pressed", True)
        time.sleep(1)
        pane.click_at(divider + left + 2, number + 1)
        time.sleep(1)
        away()
        if lit(rest, look(), colours) or last(look()) != last(rest):
            problems.append(f"a second press does not let go: {last(look())!r}")
        time.sleep(1)
        figure = next(c for c in page["charts"] if c["id"] == "context")["figure_side" if body >= 100 else "figure"]
        if not pane.click(figure) or not pane.wait(lambda _: "─ context ─" in pane.body(), 15):
            problems.append(f"a click on the figure {figure!r} does not open its charts:\n{pane.body()}")
        broken = pane.broken()
    # Tools: the turn of a noted result, by the page's own words, on the drawing's session.
    with tempfile.TemporaryDirectory(prefix="cctop-e2e-tools-") as folder, Pane(tree, binary, cols, rows, tools_session(tree, folder), {"CCTOP_PANE_CHARTS": "cells"}, body + 1) as pane:
        divider = pane.divider()[0]
        pane.click("Tools")
        tools = json.loads(pane.cctop("query", "tools-page", "--session", str(pane.session)))
        note = tools["large"][0]
        # With its mark: beside the chart the advice names it too.
        name = f"● {note['names'][0]}"[:14]
        pane.wait(lambda _: name in pane.body(), 15)
        pane._settle()
        away()
        rest = look()
        at = next(((y, line.index(name)) for y, line in enumerate(words(rest)) if name in line), None)
        if at is None:
            problems.append(f"no note {name!r} on the Tools page:\n{pane.body()}")
        else:
            pane.point(divider + at[1] + 2, at[0] + 1)
            time.sleep(1.5)
            now = look()
            cells = lit(rest, now, colours)
            start = 1 + (note["turn"] - 1) * 4
            bar = [y for y, xs in cells.items() if y < at[0] and start in xs]
            if len(bar) < 5 or at[0] not in cells or at[0] + 1 not in cells:
                problems.append(f"the pointer over a note lights rows {sorted(cells)}, of them its bar's {bar}: expected the bar, its number and both rows of the note\n{pane.body()}")
            if words(now) != words(rest):
                problems.append("the pointer over a note changes characters")
            said.append(f"a note lights with {len(bar)} rows of its bar")
        broken += pane.broken()
    if broken:
        problems.append(f"{len(broken)} broken lines in the debug log, first: {broken[0][25:260]}")
    return "; ".join(said), problems


def check_motion(tree, binary, runs=3, appends=25, gap=2.6, most=0.060):
    """Claude Code's CPU per burst (#80): `appends` appends of 6 lines of
    fixture B, `gap` s apart, in a pane on the Overview; `runs` runs without
    motion and as many with it, in turns, one pane at a time. The difference
    of the means over the bursts of a run is what one costs beyond the change
    it shows. What the terminal itself pays is not in it."""
    problems, said = [], []
    source = (Path(tree) / "fixtures/session-b.jsonl").read_text().splitlines(keepends=True)
    cpu, bursts = {False: [], True: []}, []
    for motion in [False, True] * runs:
        env = {"CCTOP_PANE_CHARTS": "cells", "CCTOP_PANE_TRACE": "1", **MOTION_ENV[motion]}
        with tempfile.NamedTemporaryFile("w", suffix=".jsonl") as first:
            first.writelines(source[:560])
            first.flush()
            with Pane(tree, binary, 180, 50, first.name, env) as pane:
                pane.click("Overview")
                pane.wait(lambda _: "1: Context" in pane.body(), 30)
                pane._settle()
                time.sleep(5)
                pid = pane.claude_pid()
                had, before = len(pane.bursts()), cpu_seconds(pid)
                for step in range(appends):
                    with pane.session.open("a") as f:
                        f.writelines(source[560 + step * 6:566 + step * 6])
                    time.sleep(gap)
                time.sleep(1)
                cpu[motion].append(cpu_seconds(pid) - before)
                mine = pane.bursts()[had:]
                bursts.append(mine) if motion else problems.extend(["a burst with motion off"] * bool(mine))
                if pane.broken():
                    problems.append(f"{len(pane.broken())} broken lines in the debug log, first: {pane.broken()[0][25:260]}")
    mean = lambda xs: sum(xs) / len(xs)
    said.append("off " + ", ".join(f"{x:.2f}" for x in cpu[False]) + " s; on " + ", ".join(f"{x:.2f}" for x in cpu[True]) + " s")
    counts = [len(b) for b in bursts]
    blits = sum(x[1] for b in bursts for x in b)
    denied = len([x for b in bursts for x in b if x[3] == "denied"])
    said.append(f"{counts} bursts, {blits} blits, {denied} denied")
    if min(counts) < 15:
        problems.append(f"only {min(counts)} bursts in a run of {appends} appends: the check proves too little")
    if denied:
        problems.append(f"{denied} bursts ended on a denied blit")
    if min(counts) > 0:
        extra = (mean(cpu[True]) - mean(cpu[False])) / mean(counts)
        said.append(f"{extra * 1000:.0f} ms of CPU a burst beyond the change")
        if extra > most:
            problems.append(f"{extra * 1000:.0f} ms a burst, at most {most * 1000:.0f}")
    return "; ".join(said), problems


STATES = ("plugin off", "pane closed", "pane open", "pane hidden")


def check_states(tree, binary, only, seconds):
    """What cctop costs in each state (#84): the CPU of Claude Code and of
    every `cctop` it runs, and the bytes written to the terminal, over
    `seconds` idle and over as long with a line of fixture B arriving every
    3 s. One Claude Code after another. Prints a table and judges nothing."""
    lines = (Path(tree) / "fixtures/session-b.jsonl").read_text().splitlines(keepends=True)
    print(f"| state | Claude Code, idle {seconds} s | cctop, idle | bytes, idle | Claude Code, lines arriving {seconds} s | cctop | bytes |\n|---|---|---|---|---|---|---|")
    for state in STATES:
        if only not in state:
            continue
        with tempfile.NamedTemporaryFile("w", suffix=".jsonl") as first:
            first.writelines(lines[:700])
            first.flush()
            with Pane(tree, binary, 140, 50, first.name, {"CCTOP_PANE_CHARTS": "cells"}, live=True, git=True, bytes=True,
                      plugin=state != "plugin off", pane=state in ("pane open", "pane hidden")) as pane:  # fmt: skip
                if state == "pane hidden":
                    pane.keys("/diff")
                    if not pane.wait(lambda _: re.search(r"^\s*cctop\s+Diff\b", pane.body(), re.M), 30):
                        raise RuntimeError(f"pane_e2e: /diff showed no Diff tab; the screen:\n{pane.text()}")
                time.sleep(20)
                pid = pane.claude_pid()
                if pid is None:
                    raise RuntimeError("pane_e2e: no Claude Code process for this run")

                def spent(work):
                    engines = pane.engines()
                    asked = len(pane.calls().splitlines())
                    before = (cpu_seconds(pid), sum(map(cpu_seconds, engines)), sum(len(c) for _, c in pane.chunks()))
                    work()
                    polled = len(pane.calls().splitlines()) - asked
                    after = (cpu_seconds(pid), sum(map(cpu_seconds, engines)), sum(len(c) for _, c in pane.chunks()))
                    own = f"{after[1] - before[1]:.2f} s" + (f" and {polled} starts" if polled else "")
                    return f"{after[0] - before[0]:.2f} s | {own} | {after[2] - before[2]:,}"

                def arriving():
                    end = time.time() + seconds
                    for line in lines[700:]:
                        if time.time() >= end:
                            break
                        with open(pane.session, "a") as f:
                            f.write(line)
                        time.sleep(3)

                print(f"| {state} | {spent(lambda: time.sleep(seconds))} | {spent(arriving)} |", flush=True)


def charts_drawn_by(binary, charts, feed, mode, passes):
    """Who drew the charts, from the pane's `cctop: charts pass` trace (#77).
    A `cctop` that draws: no wasm call where the pane shows cells or runs on
    the engine (a polled picture is still the wasm's). An older one: the wasm
    drew, so the fallback is alive. No pass at all proves nothing."""
    if not passes:
        return ["no `cctop: charts pass` line in the debug log: nothing says who drew the charts"]
    wasm = sum(p[0] for p in passes)
    if not draws_charts(binary):
        return [] if wasm > 0 else [f"an older cctop, yet the wasm drew nothing in {len(passes)} passes: the fallback is dead"]
    strict = feed == "engine" or charts == "cells" or (charts == "auto" and mode == "cells")
    if strict and wasm > 0:
        seen = " ".join(f"{w}/{n}/{q}" for w, n, q, _ in passes)
        return [f"the wasm drew {wasm} charts in {len(passes)} passes (feed {feed}, charts {charts}, mode {mode}; wasm/native/query per pass: {seen}); cctop should have"]
    return []


def answers_of(folder):
    """The kept `query round` answers: `(second asked, bytes)`, oldest first."""
    files = sorted(Path(folder).iterdir(), key=lambda f: (int(f.name.split("-")[0]), f.stat().st_mtime_ns))
    return [(int(f.name.split("-")[0]), f.read_bytes()) for f in files]


def moved(one, two):
    """The `verb.key` paths whose value differs between two rounds."""
    try:
        a, b = json.loads(one).get("answers", {}), json.loads(two).get("answers", {})
    except ValueError:
        return ["(not JSON)"]
    out = []
    for verb in sorted(set(a) | set(b)):
        x, y = a.get(verb), b.get(verb)
        if x == y:
            continue
        if isinstance(x, dict) and isinstance(y, dict):
            out += [f"{verb}.{k}" for k in sorted(set(x) | set(y)) if x.get(k) != y.get(k)]
        else:
            out.append(verb)
    return out


def minute_of(t, answer):
    """The minute of the shown clock that second `t` falls in, and the second
    within it: whole minutes counted from the change the answer's
    `summary.clock.from_ms` names (src/clock.rs); the wall clock's minutes
    for a binary without it."""
    try:
        start = json.loads(answer)["answers"]["summary"]["clock"].get("from_ms")
    except (ValueError, KeyError, TypeError, AttributeError):
        start = None
    if start is None:
        return t // 60, t % 60, None
    off = t - start / 1000
    return int(off // 60), off % 60, start


def check_steady(tree, binary, session, seconds):
    """One pane on a live fixture for `seconds`: answers asked in the same
    minute of the shown clock (neither within 2 s of its edge) are
    byte-identical."""
    problems = []
    with Pane(tree, binary, 140, 50, session, {"CCTOP_PANE_CHARTS": "cells"}, live=True) as pane:
        time.sleep(seconds)
        kept = answers_of(pane.dir / "answers")
        broken = pane.broken()
    same, across = 0, []
    for (t1, one), (t2, two) in zip(kept, kept[1:]):
        (m1, s1, f1), (m2, s2, f2) = minute_of(t1, one), minute_of(t2, two)
        inside = f1 == f2 and m1 == m2 and all(2 <= x <= 57 for x in (s1, s2))
        if inside:
            same += 1
            if one != two:
                problems.append(f"asked at :{int(s1):02} and :{int(s2):02} of one minute, the answers differ: {', '.join(moved(one, two)) or 'bytes only'}")
        elif m1 != m2:
            across.append(f"{time.strftime('%H:%M:%S', time.localtime(t1))} → {time.strftime('%H:%M:%S', time.localtime(t2))}: {', '.join(moved(one, two)) or 'nothing'}")
    if same < 3:
        problems.append(f"only {same} pairs of answers inside one minute ({len(kept)} answers kept): the check proves nothing")
    if broken:
        problems.append(f"{len(broken)} broken lines in the debug log, first: {broken[0][25:260]}")
    return f"{len(kept)} answers, {same} pairs inside a minute", across, problems


def check_quiet(tree, binary, session, seconds, motion=False):
    """One pane idle on a live fixture for `seconds` after the settle: no byte
    reaches the pane's side of the terminal outside `[step, step + IDLE_POLL_S + 5 s]` of a step
    of the shown clock (the poll after the step, plus a round), and the pane
    renders at most once per step plus one probe. With `motion` charts may
    move (#80), and none does: no blit."""
    problems = []
    env = {"CCTOP_PANE_CHARTS": "cells", **({"CCTOP_PANE_TRACE": "1", **MOTION_ENV[True]} if motion else {})}
    with Pane(tree, binary, 140, 50, session, env, live=True, bytes=True) as pane:
        if motion and not ((pane.marker() or {}).get("motion") or {}).get("on"):
            problems.append(f"the marker's motion is {(pane.marker() or {}).get('motion')}, expected on")
        burst = len(pane.bursts())
        began = int(time.time() * 1000)
        asked = len(pane.calls().splitlines())
        time.sleep(seconds)
        ended = int(time.time() * 1000)
        divider = pane.divider()
        every = [c for c in pane.chunks() if c[0] >= began]
        chunks = [(t, len(b)) for t, b in every if divider is None or right_of(b, *divider)]
        own = sum(len(b) for _, b in every) - sum(n for _, n in chunks)
        renders = pane.renders(began)
        # The instruments themselves: the open drew the pane before `began`,
        # so a counter that never started or a render line in a wording the
        # pattern no longer matches shows here, not as a quiet pass.
        counted = pane.chunks()
        opened = pane.renders(0)
        queries = len(pane.calls().splitlines()) - asked
        steps = sorted({json.loads(b)["answers"]["summary"]["clock"]["now_ms"] for _, b in answers_of(pane.dir / "answers") if b.strip()})
        if not steps:
            # The engine's answers are not kept: the idle clock's steps count from its last change.
            out = subprocess.run([str(pane.dir / "bin/cctop"), "query", "summary", "--session", "x"], capture_output=True, text=True, timeout=60).stdout
            clock = json.loads(out)["clock"]
            steps = [t for t in range(clock["from_ms"], ended + 1, clock["step_ms"]) if t >= began - 60_000]
        broken = pane.broken()
        burst = len(pane.bursts()) - burst
    if burst:
        problems.append(f"{burst} bursts of blits in an idle pane")
    steps = [t for t in steps if began - (IDLE_POLL_S + 5) * 1000 <= t <= ended]
    windows = [(t, t + (IDLE_POLL_S + 5) * 1000) for t in steps]
    outside = [(t, n) for t, n in chunks if not any(a <= t <= b for a, b in windows)]
    if outside:
        problems.append(f"{sum(n for _, n in outside)} bytes in {len(outside)} chunks outside a step's window, first at +{(outside[0][0] - began) / 1000:.1f} s")
    if len(renders) > len(steps) + 1:
        problems.append(f"{len(renders)} renders for {len(steps)} steps: at most {len(steps) + 1}")
    if broken:
        problems.append(f"{len(broken)} broken lines in the debug log, first: {broken[0][25:260]}")
    at = ", ".join(f"+{(t - began) / 1000:.0f} s" for t in steps) or "none"
    said = (
        f"{sum(n for _, n in chunks)} bytes in {len(chunks)} chunks to the pane's side ({own} more of Claude Code's own notices),"
        f" {len(renders)} renders, {queries} queries; clock steps at {at}"
    )
    if divider is None:
        problems.append("no divider on screen: every byte counted")
    if not counted:
        problems.append("the byte counter saw nothing, not even the open: it did not run")
    if not opened:
        problems.append("no render of the pane in the debug log, not even the open's: the RENDER pattern no longer matches")
    return said, problems


def chart_colours(pane, glyphs):
    """The colours of the chart and key glyphs right of the divider: `{colour: characters}`."""
    out = {}
    for row in styled(pane.ansi()):
        edge = next((i for i, cell in enumerate(row) if cell[0] == "│"), None)
        for ch, fg, bg, *_ in row[edge + 1:] if edge is not None else []:
            if ch in glyphs:
                for colour in (fg, bg):
                    if colour or colour is fg:
                        out.setdefault(colour, set()).add(ch)
    return out


def check_theme(tree, binary, theme, tmux):
    """The charts in Claude Code's `theme`: every colour of a chart or key
    glyph is of the palette for its side, exactly in truecolor (`tmux=False`),
    as its 256-colour entry inside tmux. With `auto` the pane draws for a dark
    one; then `/theme` picks the light mode and the open pane follows."""
    problems, said = [], []
    glyphs = chart_glyphs(tree)
    env = {"CCTOP_PANE_CHARTS": "cells", "CCTOP_PANE_TRACE": "1", **({} if tmux else {"TERM_PROGRAM": "iTerm.app"})}

    def side_shown(pane, side, least=5, shown=as_256):
        """What is wrong with the pane as one drawn for `side`; `shown`: how
        its glyphs are rounded to 256 colours, as a Raster's or as text."""
        got = ((pane.marker() or {}).get("charts") or {}).get("palette")
        if got != side:
            return [f"the marker's palette is {got}, expected {side}"], 0
        want = palette_of(tree, side)
        want = {shown(c) for c in want} if tmux else want
        seen = chart_colours(pane, glyphs)
        wrong = {c: "".join(sorted(chars)) for c, chars in seen.items() if c not in want}
        out = [f"colours that are not the {side} palette's: {wrong}"] if wrong else []
        if len(seen) < least:
            out.append(f"only {len(seen)} colours seen: the check proves nothing")
        return out, len(seen)

    def until(pane, side, seconds, least=5, shown=as_256):
        end = time.time() + seconds
        while True:
            wrong, n = side_shown(pane, side, least, shown)
            if not wrong or time.time() > end:
                return wrong, n
            time.sleep(0.5)

    with Pane(tree, binary, 140, 60, None, env, theme=theme, tmux=tmux) as pane:
        pane.click("Overview")
        pane.wait(lambda _: re.search(r"4: Cost|Cost per turn", pane.body()), 30)
        side = "light" if theme.startswith("light") else "dark"
        wrong, n = until(pane, side, 15)
        problems += wrong
        said.append(f"{n} colours, all of the {side} palette" if not wrong else f"{n} colours")
        if has_page(binary) and not wrong:
            # The Coach page's: the hill, the band, the number (#88).
            time.sleep(2)
            pane.click("Coach")
            pane.wait(lambda _: "Why?" in pane.body() and "4: Cost" not in pane.body(), 30)
            # The fewest: a calm hill's two steps on light, and the band.
            wrong, n = until(pane, side, 15, least=3)
            problems += [f"the coach: {x}" for x in wrong]
            said.append(f"{n} on the coach")
            # The Files page's bars (#91), which are text: the grey ones and their track.
            time.sleep(2)
            pane.click("Files")
            pane.wait(lambda _: "Read most often" in pane.body() and "Why?" not in pane.body(), 30)
            wrong, n = until(pane, side, 15, least=2, shown=text_256)
            problems += [f"the files: {x}" for x in wrong]
            said.append(f"{n} on the files")
            # The Tools page's bars (#89), text too: fixture B has no large result, so sand alone.
            time.sleep(2)
            pane.click("Tools")
            pane.wait(lambda _: shows_tools(pane.body()) and "Read most often" not in pane.body(), 30)
            wrong, n = until(pane, side, 15, least=1, shown=text_256)
            problems += [f"the tools: {x}" for x in wrong]
            said.append(f"{n} on the tools")
            # The Agents page's (#90): without a helper its own grey alone.
            time.sleep(2)
            pane.click("Agents")
            pane.wait(lambda _: "What each turn cost" in pane.body(), 30)
            wrong, n = until(pane, side, 15, least=1, shown=text_256)
            problems += [f"the agents: {x}" for x in wrong]
            said.append(f"{n} on the agents")
            # The Events page's (#92): sand and red, fixture B has nothing solved.
            time.sleep(2)
            pane.click("Events")
            pane.wait(lambda _: "things are still open" in pane.body(), 30)
            wrong, n = until(pane, side, 15, least=2, shown=text_256)
            problems += [f"the events: {x}" for x in wrong]
            said.append(f"{n} on the events")
            time.sleep(2)
            pane.click("Overview")
            pane.wait(lambda _: "4: Cost" in pane.body(), 30)
            wrong = []
        if theme == "auto" and not wrong:
            pane.command("/theme", r"Light mode")
            for _ in range(12):
                if any("❯" in line and re.search(r"Light mode\s*✔?\s*$", line.split("│")[0]) for line in pane.text().split("\n")):
                    break
                pane._tmux("send-keys", "Down")
                time.sleep(0.5)
            else:
                raise RuntimeError(f"pane_e2e: no light mode in /theme; the screen:\n{pane.text()}")
            pane._tmux("send-keys", "Enter")
            picked = time.time()
            wrong, n = until(pane, "light", 10)
            problems += [f"after /theme: {x}" for x in wrong]
            said.append(f"after /theme {n} colours of the light palette in {time.time() - picked:.1f} s")
        wasm = sum(p[0] for p in charts_passes(pane._log()))
        if draws_charts(binary) and wasm:
            problems.append(f"the wasm drew {wasm} charts: cctop should have")
        broken = pane.broken()
        if broken:
            problems.append(f"{len(broken)} broken lines in the debug log, first: {broken[0][25:260]}")
    if has_page(binary):
        # The Advisor page's bars (#93), on a session whose tip has some.
        with tempfile.TemporaryDirectory(prefix="cctop-e2e-theme-") as folder:
            session = Path(folder) / "session.jsonl"
            subprocess.run([sys.executable, str(Path(tree) / "scripts/coach-session.py"), str(session)], check=True)
            with Pane(tree, binary, 140, 60, session, env, theme=theme, tmux=tmux) as pane:
                pane.click("Advisor")
                pane.wait(lambda _: "Your last turn" in pane.body(), 30)
                # The digits, the last turn, one with the tip.
                wrong, n = until(pane, side, 15, least=3, shown=text_256)
                problems += [f"the advisor: {x}" for x in wrong]
                said.append(f"{n} on the advisor")
    return "; ".join(said), problems


SLOW_DOWN = "Slow down before the 5-hour limit"


def quiet_session(now):
    """Three finished turns on a small context, the last ending 5 s before `now` (epoch s): no tip."""
    at = lambda s: datetime.fromtimestamp(s, timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.000Z")
    for i in range(3):
        start = now - 125 + i * 50
        usage = {"input_tokens": 20, "output_tokens": 50, "cache_read_input_tokens": 9000, "cache_creation_input_tokens": 200}
        message = {"id": f"m{i}", "model": "claude-opus-5", "content": [{"type": "text", "text": "ok"}], "stop_reason": "end_turn", "usage": usage}
        yield {"type": "user", "timestamp": at(start), "message": {"role": "user", "content": "go"}}
        yield {"type": "assistant", "timestamp": at(start + 19), "message": message}
        yield {"type": "system", "subtype": "turn_duration", "durationMs": 20_000, "timestamp": at(start + 20)}


def check_pace(tree, binary, feed):
    """The 5-hour limit rises over three status lines through the real shim
    (#109): the Coach page of a pane on `feed`, which had nothing to say, says
    to slow down, in the words `cctop query coach` answers, and asks for data
    no more often than that feed does anyway."""
    problems = []
    env = {"CCTOP_PANE_CHARTS": "cells", "CCTOP_PANE_TRACE": "1", **({"CCTOP_PANE_ENGINE": "off"} if feed == "poll" else {})}
    with tempfile.NamedTemporaryFile("w", suffix=".jsonl") as first:
        first.writelines(json.dumps(line) + "\n" for line in quiet_session(int(time.time())))
        first.flush()
        with Pane(tree, binary, 180, 50, first.name, env, registered=True) as pane:
            words = lambda: " ".join(pane.body().split())
            pane.click("Coach")
            if not pane.wait(lambda _: "Nothing to do right now" in words(), 30):
                return "", [f"the Coach page does not start without a tip, so this proves nothing: {words()[:200]!r}"]
            # One sample from four minutes ago, as the shim keeps it: seconds alone are no pace.
            kept = pane.dir / "cctop/status" / f"{pane.id}.5h.json"
            kept.parent.mkdir(parents=True, exist_ok=True)
            kept.write_text(json.dumps([[int(time.time() * 1000) - 240_000, 58.0]]))
            for i, pct in enumerate((59.8, 59.9, 60)):
                time.sleep(1.2 if i else 0)
                pane.status(pct)
            start = time.time()
            if pane.wait(lambda _: SLOW_DOWN in words() and "60 % of the 5-hour limit is used." in words(), 30):
                said = f"the tip came after {time.time() - start:.0f} s"
            else:
                said = "no tip"
                problems.append(f"{SLOW_DOWN!r} is not on the Coach page within 30 s: {words()[:200]!r}")
            title = json.loads(pane.cctop("query", "coach", "--session", str(pane.session)))["page"]["tip"]["title"]
            if title != SLOW_DOWN or title not in words():
                problems.append(f"`cctop query coach` says {title!r}")
            got = ((pane.marker() or {}).get("feed") or {}).get("kind")
            if got != feed:
                problems.append(f"the marker's feed is {got}, expected {feed}")
            before = len(pane.calls().splitlines())
            time.sleep(30)
            calls = pane.calls().splitlines()[before:]
            said += f"; {len(calls)} cctop calls in the next 30 s"
            if len(calls) > (0 if feed == "engine" else 30 // IDLE_POLL_S + 1):
                problems.append(f"{len(calls)} cctop calls in 30 s: {calls[:5]}")
            if SLOW_DOWN not in words():
                problems.append(f"the tip went away without a reason: {words()[:200]!r}")
            pane.status(100)
            if not pane.wait(lambda _: "Nothing to do right now" in words(), 30):
                problems.append(f"at 100 % the Coach page still says {words()[:200]!r}")
            if pane.broken():
                problems.append(f"{len(pane.broken())} broken lines in the debug log, first: {pane.broken()[0][25:260]}")
            if pane.said():
                problems.append(f"written to the transcript: {pane.said()[0][25:260]}")
    return said, problems


# `coach`: the pane's body columns, and the terminal's columns and rows that give them.
COACH_LAYOUTS = [(62, 150, 30), (80, 185, 50), (105, 245, 50)]
HANDOFF = "Write a short hand-off note to HANDOFF.md: goal, decisions, open items, next step."


def check_coach(tree, binary, body, cols, rows):
    """The Coach page (#88) on a session whose tip is to start fresh
    (scripts/coach-session.py): tip, reason and buttons are on screen without
    scrolling, the charts are what `cctop query coach --body coach` draws, the
    first button and the tests' row put their text in the prompt box and send
    nothing, `Why?` opens the lights and `0: coach` the page again, and a test
    run that passed takes the `›` away."""
    problems, said = [], []
    make = [sys.executable, str(Path(tree) / "scripts/coach-session.py")]
    with tempfile.TemporaryDirectory(prefix="cctop-e2e-coach-") as folder:
        session = Path(folder) / "session.jsonl"
        subprocess.run(make + [str(session)], check=True)
        env = {"CCTOP_PANE_CHARTS": "cells", "CCTOP_PANE_TRACE": "1"}
        with Pane(tree, binary, cols, rows, session, env, body + 1) as pane:
            line = lambda what: next((x for x in pane.body().split("\n") if what in x), "")
            box = pane.box

            def press(label, what, test):
                # Claude Code 2.1.332 drops a click that comes right after another.
                time.sleep(2)
                if not pane.click(label) or not pane.wait(lambda _: test(), 15):
                    problems.append(f"a click on {label!r} {what}; the prompt box holds {box()!r}")

            press("Coach", "does not show the page", lambda: "Start fresh after this task" in pane.body())
            got = pane.columns(body)
            if got != body:
                problems.append(f"the body is {got} columns wide, expected {body}: this proves nothing")
            # At this width once the engine or a query has answered for it.
            pane.wait(lambda _: coach_cells(pane, binary, body) == [], 20)
            problems += coach_cells(pane, binary, body)
            button = "Put the prompt in the box"
            for what in ("Start fresh after this task", "Claude re-reads", button, "Snooze", "Why?", "Cache", "Tests"):
                if not line(what):
                    problems.append(f"{what!r} is not on screen in {rows} rows")
            said.append(f"{len([x for x in pane.body().split(chr(10)) if x.strip()])} rows")
            press(button, "does not fill the box", lambda: box() == HANDOFF and "In your prompt box, not sent." in pane.body())
            for at in ("Tests", "edits"):
                pane._tmux("send-keys", "C-u")
                pane._tmux("send-keys", "C-u")
                if not pane.wait(lambda _: HANDOFF[:20] not in box() and "Run" not in box(), 10):
                    problems.append(f"the prompt box is not empty again: {box()!r}")
                press(at, "does not fill the box", lambda: box() == "Run `cargo test` and fix what fails.")
            sent = [f for f in (pane.dir / "config").rglob("*.jsonl") if "HANDOFF" in f.read_text() or "cargo test" in f.read_text()]
            if sent:
                problems.append("a press sent its text: it is in Claude Code's own transcript")
            # In few rows the lights are further down: the pane's body scrolls.
            press("Why?", "does not open the lights", lambda: "0: coach" in pane.body() and (rows < 50 or "Up next" in pane.body()))
            press("0: coach", "does not go back", lambda: "Start fresh after this task" in pane.body())
            if "›" not in line("Tests"):
                problems.append(f"no `›` with untested edits: {line('Tests')!r}")
            with pane.session.open("a") as f:
                f.write(subprocess.run(make + ["--passed-test"], check=True, capture_output=True, text=True).stdout)
            if not pane.wait(lambda _: line("Tests") and "›" not in line("Tests"), 60):
                problems.append(f"a passed run does not end the press: {line('Tests')!r}")
            wasm = sum(p[0] for p in charts_passes(pane._log()))
            if wasm:
                problems.append(f"the wasm drew {wasm} charts: cctop should have")
            if pane.broken():
                problems.append(f"{len(pane.broken())} broken lines in the debug log, first: {pane.broken()[0][25:260]}")
            if pane.said():
                problems.append(f"written to the transcript: {pane.said()[0][25:260]}")
    return "; ".join(said), problems


def coach_cells(pane, binary, body):
    """The rows of the page's two charts that are not on screen as `cctop
    query coach` draws them. The number stands over blank cells of the hill,
    so a row counts from its first mark on."""
    env = {**os.environ, "HOME": str(pane.dir / "home"), "CLAUDE_CONFIG_DIR": str(pane.dir / "config"), "CCTOP_HOME": str(pane.dir / "cctop")}
    argv = [str(binary), "query", "coach", "--session", str(pane.session), "--columns", str(body), "--body", "coach"]
    page = json.loads(subprocess.run(argv, capture_output=True, text=True, timeout=60, env=env).stdout)["page"]
    drawn = [c["drawn"] for c in page["charts"]]
    if [d["key"] for d in drawn] != ["coach-cost", "coach-after"]:
        return [f"`cctop query coach` draws {[d['key'] for d in drawn]}"]
    screen, missing = pane.body().split("\n"), []
    for d in drawn:
        raw = base64.b64decode(d["cells"])
        text = "".join(chr(int.from_bytes(raw[i:i + 4], "little")) for i in range(0, len(raw), 12))
        rows = [text[i:i + d["cols"]].strip() for i in range(0, len(text), d["cols"])]
        missing += [row for row in rows if row and not any(row in x for x in screen)]
    return [f"{len(missing)} rows of the charts are not what `cctop query coach` draws, first: {missing[0]!r}"] if missing else []


# `files`: the pane's body columns, and the terminal's columns and rows that give them.
FILES_LAYOUTS = [(62, 150, 40), (80, 185, 50), (105, 245, 50)]
READ_LESS = "You already have src/state.rs in context: don't read it whole again. Read only the lines you need, with offset and limit."


def check_files(tree, binary, body, cols, rows):
    """The Files page (#91) on a session in a real repository
    (scripts/files-session.py): what stands out, both tables and the untested
    line are on screen with the counts git and `cctop query files-page` give;
    the button puts its prompt in the box and sends nothing; a counted line
    opens every file and `0: files` the page; a line written into a changed
    file and a test run that passed reach the pane; git's index is as it was."""
    problems, said = [], []
    make = [sys.executable, str(Path(tree) / "scripts/files-session.py")]
    with tempfile.TemporaryDirectory(prefix="cctop-e2e-files-") as folder:
        subprocess.run(make + [folder], check=True)
        project = Path(folder).resolve() / "project"
        index = (project / ".git/index").read_bytes()
        env = {"CCTOP_PANE_CHARTS": "cells", "CCTOP_PANE_TRACE": "1"}
        with Pane(tree, binary, cols, rows, Path(folder) / "session.jsonl", env, body + 1) as pane:
            line = lambda what: next((x for x in pane.body().split("\n") if what in x), "")

            def press(label, what, test):
                # Claude Code 2.1.332 drops a click that comes right after another.
                time.sleep(2)
                if not pane.click(label) or not pane.wait(lambda _: test(), 15):
                    problems.append(f"a click on {label!r} {what}; the pane shows\n{pane.body()}")

            press("Files", "does not show the page", lambda: "src/state.rs was read 6 times" in pane.body())
            got = pane.columns(body)
            if got != body:
                problems.append(f"the body is {got} columns wide, expected {body}: this proves nothing")
            button = "Put the prompt in the box"
            for what in ("One read alone took", "Next:", button, "Read most often", "≈22k in one read", "never changed", "8 more files, read once or twice", "Changed most", "3 edits are not tested yet"):
                if not line(what):
                    problems.append(f"{what!r} is not on screen in {rows} rows")
            # Git's own counts, the query's and the pane's.
            home = {**os.environ, "HOME": str(pane.dir / "home"), "CCTOP_HOME": str(pane.dir / "cctop")}
            page = json.loads(subprocess.run([str(binary), "query", "files-page", "--session", str(pane.session)], capture_output=True, text=True, timeout=60, env=home).stdout)
            queried = {row["names"][0]: row["note"] for row in page["changed"]["rows"]}
            diff = subprocess.run(["git", "-C", str(project), "diff", "--numstat"], capture_output=True, text=True, check=True, env={**os.environ, "GIT_OPTIONAL_LOCKS": "0"}).stdout
            for added, removed, name in (x.split("\t") for x in diff.splitlines()):
                note = f"+{added}  −{removed}"
                if queried.get(name) != note or note not in pane.body():
                    problems.append(f"{name}: git says {note!r}, `cctop query` {queried.get(name)!r}, the pane {line(note)!r}")
            said.append(f"{len(diff.splitlines())} files as git counts them")
            press(button, "does not fill the box", lambda: pane.box() == READ_LESS and "In your prompt box, not sent." in pane.body())
            if [f for f in (pane.dir / "config").rglob("*.jsonl") if "You already have" in f.read_text()]:
                problems.append("the press sent its text: it is in Claude Code's own transcript")
            press("8 more files", "does not open every file", lambda: "0: files" in pane.body() and "Cargo.toml" in pane.body() and "R×6" in pane.body())
            press("0: files", "does not go back", lambda: "Read most often" in pane.body())
            with (project / "src/main.rs").open("a") as f:
                f.write("one more\n")
            with pane.session.open("a") as f:
                f.write(subprocess.run(make + ["--passed-test"], check=True, capture_output=True, text=True).stdout)
            started = time.time()
            if not pane.wait(lambda _: "+10  −4" in pane.body() and "not tested yet" not in pane.body(), 60):
                problems.append(f"a changed file and a passed test run do not reach the pane:\n{pane.body()}")
            said.append(f"a change on screen after {time.time() - started:.0f} s")
            if (project / ".git/index").read_bytes() != index:
                problems.append("the repository's index was written")
            if pane.broken():
                problems.append(f"{len(pane.broken())} broken lines in the debug log, first: {pane.broken()[0][25:260]}")
            if pane.said():
                problems.append(f"written to the transcript: {pane.said()[0][25:260]}")
    return "; ".join(said), problems


# `agents`: as FILES_LAYOUTS, but with room for the menu Claude Code opens
# below the box for `/mcp`: it takes its rows from the pane.
AGENTS_LAYOUTS = [(62, 150, 50), (80, 185, 50), (105, 245, 50)]
# A time in a text: what runs goes on between the question and the screen.
TIMES = re.compile(r", no news for .*|<?\d+ ?(?:seconds?|minutes?|hours?|[smhd]\b)(?: \d\d[smh]\b)?|less than a minute")


def check_agents(tree, binary, body, cols, rows):
    """The Agents page (#90) on the drawing's session, live
    (scripts/agents-session.py): every word `cctop query agents-page` sends is
    on screen but the running times; the button puts `/mcp` in the box and sends
    nothing; a run's row opens its detail, the last line the list; what ends the
    running helper reaches the page."""
    problems, said = [], []
    make = [sys.executable, str(Path(tree) / "scripts/agents-session.py")]
    with tempfile.TemporaryDirectory(prefix="cctop-e2e-agents-") as folder:
        session = Path(folder) / "session.jsonl"
        subprocess.run(make + [str(session)], check=True)
        env = {"CCTOP_PANE_CHARTS": "cells", "CCTOP_PANE_TRACE": "1"}
        with Pane(tree, binary, cols, rows, session, env, body + 1, live=True) as pane:
            words = lambda: " ".join(pane.body().split())

            def press(label, what, test):
                # Claude Code 2.1.332 drops a click that comes right after another.
                time.sleep(2)
                if not pane.click(label) or not pane.wait(lambda _: test(), 15):
                    problems.append(f"a click on {label!r} {what}; the pane shows\n{pane.body()}\nand the box {pane.box()!r}")

            headline = "One helper failed in turn 11; the tests passed in turn 12"
            press("Agents", "does not show the page", lambda: headline in words())
            got = (pane.marker() or {}).get("bodyColumns")
            if got != body:
                problems.append(f"the body is {got} columns wide, expected {body}: this proves nothing")
            home = {**os.environ, "HOME": str(pane.dir / "home"), "CCTOP_HOME": str(pane.dir / "cctop"), "CCTOP_FIXTURE_LIVE": "1"}

            def asked():
                out = subprocess.run([str(binary), "query", "agents-page", "--session", str(pane.session)], capture_output=True, text=True, timeout=60, env=home)
                page = json.loads(out.stdout)
                want = [page["headline"]] + [k["words"][0] for k in page["caption"]["keys"]]
                for x in page["helpers"]:
                    want += [x["names"][0], x["said"][0]]
                # Beside the chart the groups are wrapped: their words are there.
                team, server = page["team"], page["servers"]
                groups = [team["words"], team["total"][0], team["cost"], page["list"][body >= 100], server["button"]["label"]]
                groups += [m[k] for m in team["rows"] for k in ("name", "model", "word", "context", "cost")]
                groups += [r[k] for r in page["runs"] for k in ("words", "cost")] + [x for t in page["background"] for x in (t["name"], t["time"][0])]
                groups += [y["text"] for y in server["lines"]]
                want += groups if body < 100 else [w for g in groups for w in TIMES.sub(" ", g).split()]
                return page, [part.strip(" ,") for t in want for part in TIMES.split(t) if part.strip(" ,")]

            # A run is quiet or not, a teammate idle or not, a moment later.
            for _ in range(5):
                page, want = asked()
                missing = [x for x in want if x not in words()]
                if not missing:
                    break
                time.sleep(1)
            else:
                problems.append(f"{missing} not on screen in {rows} rows:\n{pane.body()}")
            said.append(f"{len(want)} texts as queried")
            press(page["servers"]["button"]["label"], "does not fill the box", lambda: pane.box().strip() == "/mcp" and "In your prompt box, not sent." in words())
            if [f for f in (pane.dir / "config").rglob("*.jsonl") if "/mcp" in f.read_text()]:
                problems.append("the press sent its text: it is in Claude Code's own transcript")
            pane.empty_box()
            press("build ticket", "does not open the run", lambda: "Verify" in words() and headline not in words() and re.search(r"\bback\b", pane.body()))
            press("back", "does not go back", lambda: headline in words())
            press(page["list"][body >= 100], "does not open the list", lambda: "0: agents" in pane.body() and "0.36 failed" in words())
            press("0: agents", "does not go back", lambda: headline in words())
            subprocess.run(make + ["--reviewed", str(pane.session)], check=True)
            started = time.time()
            if not pane.wait(lambda _: "still running" not in pane.body() and "✓ Review the diff" in words(), 60):
                problems.append(f"a helper that finished does not reach the pane:\n{pane.body()}")
            said.append(f"the finished helper on screen after {time.time() - started:.0f} s")
            if pane.broken():
                problems.append(f"{len(pane.broken())} broken lines in the debug log, first: {pane.broken()[0][25:260]}")
            if pane.said():
                problems.append(f"written to the transcript: {pane.said()[0][25:260]}")
    return "; ".join(said), problems


# `theme`: Claude Code's theme, and whether it knows it is inside tmux (then
# it writes 256 colours, else truecolor).
THEMES = [("dark", True), ("light", True), ("dark", False), ("light", False), ("auto", True)]


# `pictures` presets: the pane's environment, the outer terminal tmux is told
# about, whether pictures are expected, and whether Claude Code knows of tmux.
PICTURE_PRESETS = {
    "kitty": ({"KITTY_WINDOW_ID": "1"}, "kitty(0.35.2)", True, True),
    "iterm": ({"TERM_PROGRAM": "iTerm.app", "CCTOP_PANE_CHARTS": "image"}, "iTerm2 3.5.10", True, True),
    "iterm-default": ({"TERM_PROGRAM": "iTerm.app"}, "iTerm2 3.5.10", False, False),
    "ghostty-tmux": ({"TERM_PROGRAM": "ghostty"}, "ghostty 1.2.3", False, True),
}


# `events`: as FILES_LAYOUTS.
EVENTS_LAYOUTS = [(62, 150, 40), (80, 185, 50), (105, 245, 50)]
# `tools`: as FILES_LAYOUTS.
TOOLS_LAYOUTS = [(62, 150, 40), (80, 185, 50), (105, 245, 50)]


def check_tools(tree, binary, body, cols, rows):
    """The Tools page (#89) on the drawing's session (scripts/tools-session.py):
    every word `cctop query tools-page` sends is on screen; both buttons put
    their prompt in the box and send nothing; the last line opens the table
    and `0: tools` the page; a push that worked takes the broken line away."""
    problems, said = [], []
    make = [sys.executable, str(Path(tree) / "scripts/tools-session.py")]
    with tempfile.TemporaryDirectory(prefix="cctop-e2e-tools-") as folder:
        session = Path(folder) / "session.jsonl"
        subprocess.run(make + [str(session)], check=True)
        env = {"CCTOP_PANE_CHARTS": "cells", "CCTOP_PANE_TRACE": "1"}
        with Pane(tree, binary, cols, rows, session, env, body + 1) as pane:
            # The words of the screen, whatever row they stand in.
            words = lambda: " ".join(pane.body().split())

            def press(label, what, test):
                # Claude Code 2.1.332 drops a click that comes right after another.
                time.sleep(2)
                if not pane.click(label) or not pane.wait(lambda _: test(), 15):
                    problems.append(f"a click on {label!r} {what}; the pane shows\n{pane.body()}\nand the box {pane.box()!r}")

            press("Tools", "does not show the page", lambda: "Three results brought in about 54k of the 153k tokens" in words())
            got = (pane.marker() or {}).get("bodyColumns")
            if got != body:
                problems.append(f"the body is {got} columns wide, expected {body}: this proves nothing")
            home = {**os.environ, "HOME": str(pane.dir / "home"), "CCTOP_HOME": str(pane.dir / "cctop")}
            page = json.loads(subprocess.run([str(binary), "query", "tools-page", "--session", str(pane.session)], capture_output=True, text=True, timeout=60, env=home).stdout)
            advice, broken = page["advice"], page["broken"]
            want = [page["headline"], page["caption"]["key"][0], advice["title"], advice["button"]["label"], broken["what"] + broken["said"], broken["button"]["label"], page["table"]]
            for x in page["large"]:
                want += [x["names"][0], x["size"][0]]
            # Beside the chart the advice is wrapped: its words are.
            advised = [w for row in advice["rows"] for w in ([row["text"]] if body < 100 else row["text"].split())]
            missing = [x for x in want + advised if x not in words()]
            if missing:
                problems.append(f"{missing} not on screen in {rows} rows:\n{pane.body()}")
            said.append(f"{len(want) + len(advised)} texts as queried")
            for button in (advice["button"], broken["button"]):
                prompt = button["text"]
                # A box as wide as the main view wraps between words.
                press(button["label"], "does not fill the box", lambda: "".join(pane.box().split()) == "".join(prompt.split()) and "In your prompt box, not sent." in words())
                if [f for f in (pane.dir / "config").rglob("*.jsonl") if prompt[:30] in f.read_text()]:
                    problems.append("the press sent its text: it is in Claude Code's own transcript")
                pane.empty_box()
            press(page["table"], "does not open the table", lambda: "0: tools" in pane.body() and "top ctx" in pane.body() and "p95" in pane.body())
            press("0: tools", "does not go back", lambda: advice["title"] in words())
            with pane.session.open("a") as f:
                f.write(subprocess.run(make + ["--pushed"], check=True, capture_output=True, text=True).stdout)
            started = time.time()
            if not pane.wait(lambda _: "git push denied" not in pane.body() and "What to do next time" in words(), 60):
                problems.append(f"a push that worked does not reach the pane:\n{pane.body()}")
            said.append(f"the push on screen after {time.time() - started:.0f} s")
            if pane.broken():
                problems.append(f"{len(pane.broken())} broken lines in the debug log, first: {pane.broken()[0][25:260]}")
            if pane.said():
                problems.append(f"written to the transcript: {pane.said()[0][25:260]}")
    return "; ".join(said), problems


def check_events(tree, binary, body, cols, rows):
    """The Events page (#92) on the drawing's session (scripts/events-session.py):
    every text `cctop query events-page` sends is on screen; one button puts
    its prompt in the box and sends nothing, the other opens the log, which
    shows earlier events on a press and goes back; a push that worked leaves
    nothing open."""
    problems, said = [], []
    make = [sys.executable, str(Path(tree) / "scripts/events-session.py")]
    with tempfile.TemporaryDirectory(prefix="cctop-e2e-events-") as folder:
        session = Path(folder) / "session.jsonl"
        subprocess.run(make + [str(session)], check=True)
        env = {"CCTOP_PANE_CHARTS": "cells", "CCTOP_PANE_TRACE": "1"}
        with Pane(tree, binary, cols, rows, session, env, body + 1) as pane:
            # The words of the screen, whatever row they stand in.
            words = lambda: " ".join(pane.body().split())

            def press(label, what, test):
                # Claude Code 2.1.332 drops a click that comes right after another.
                time.sleep(2)
                if not pane.click(label) or not pane.wait(lambda _: test(), 15):
                    problems.append(f"a click on {label!r} {what}; the pane shows\n{pane.body()}\nand the box {pane.box()!r}")

            press("Events", "does not show the page", lambda: "Fine until turn 11" in words())
            got = (pane.marker() or {}).get("bodyColumns")
            if got != body:
                problems.append(f"the body is {got} columns wide, expected {body}: this proves nothing")
            home = {**os.environ, "HOME": str(pane.dir / "home"), "CCTOP_HOME": str(pane.dir / "cctop")}
            page = json.loads(subprocess.run([str(binary), "query", "events-page", "--session", str(pane.session)], capture_output=True, text=True, timeout=60, env=home).stdout)
            button, log = page["next"]["button"], page["log"]
            want = [page["headline"], page["caption"]["one"][0], button["label"] if body < 100 else button["short"], log[0] if body < 100 else log[1]]
            want += [key["words"][0] for key in page["caption"]["keys"]]
            for x in page["notes"]:
                want += [x["names"][0], x["said"][0]]
            # Beside the chart the next step is wrapped: its words are.
            nexts = [page["next"]["text"]] if body < 100 else page["next"]["text"].split()
            missing = [x for x in want + nexts if x not in words()]
            if missing:
                problems.append(f"{missing} not on screen in {rows} rows:\n{pane.body()}")
            said.append(f"{len(want) + len(nexts)} texts as queried")
            fill, prompt = want[2], button["text"]
            # A box as wide as the main view wraps between words.
            press(fill, "does not fill the box", lambda: "".join(pane.box().split()) == "".join(prompt.split()) and "In your prompt box, not sent." in words())
            if [f for f in (pane.dir / "config").rglob("*.jsonl") if prompt[:30] in f.read_text()]:
                problems.append("the press sent its text: it is in Claude Code's own transcript")
            pane.empty_box()
            earlier = re.compile(r"(\d+) of (\d+) earlier events")
            press(want[3], "does not open the log", lambda: "0: events" in pane.body() and earlier.search(pane.body()))
            left = earlier.search(pane.body())
            if left:
                count = int(re.search(r"\d+", log[1]).group())
                if int(left[2]) != count - 50:
                    problems.append(f"{left[0]!r} of {count} events, 50 of them shown")
                press("earlier events", "shows no more of the log", lambda: f"of {int(left[2]) - 50} earlier events" in pane.body())
                said.append(f"the log with {left[0]}")
            press("0: events", "does not go back", lambda: page["headline"] in words())
            with pane.session.open("a") as f:
                f.write(subprocess.run(make + ["--pushed"], check=True, capture_output=True, text=True).stdout)
            started = time.time()
            if not pane.wait(lambda _: "nothing is still open" in words() and "Next:" not in pane.body(), 60):
                problems.append(f"a push that worked does not reach the pane:\n{pane.body()}")
            said.append(f"the push on screen after {time.time() - started:.0f} s")
            if pane.broken():
                problems.append(f"{len(pane.broken())} broken lines in the debug log, first: {pane.broken()[0][25:260]}")
            if pane.said():
                problems.append(f"written to the transcript: {pane.said()[0][25:260]}")
    return "; ".join(said), problems


# `advisor`: the pane's body columns, and the terminal's columns and rows that give them.
ADVISOR_LAYOUTS = [(62, 150, 30), (80, 185, 50), (105, 245, 50)]


def check_advisor(tree, binary, body, cols, rows):
    """The Advisor page (#93) on a session whose tip is to start fresh
    (scripts/coach-session.py): the digits, the bars' words and the tip are on
    screen as `cctop query advisor-page` sends them, and the Coach page beside
    it names the same dollars; the button puts its prompt in the box and sends
    nothing; the last row opens every tip with its evidence and `0: advisor`
    the page again. `Snooze` is not pressed: a recorded session has no state to
    keep one in (tests/pane/advisor-page.test.ts does)."""
    problems, said = [], []
    make = [sys.executable, str(Path(tree) / "scripts/coach-session.py")]
    with tempfile.TemporaryDirectory(prefix="cctop-e2e-advisor-") as folder:
        session = Path(folder) / "session.jsonl"
        subprocess.run(make + [str(session)], check=True)
        env = {"CCTOP_PANE_CHARTS": "cells", "CCTOP_PANE_TRACE": "1"}
        with Pane(tree, binary, cols, rows, session, env, body + 1) as pane:
            # The words of the screen, whatever row they stand in.
            words = lambda: " ".join(pane.body().split())

            def press(label, what, test):
                # Claude Code 2.1.332 drops a click that comes right after another.
                time.sleep(2)
                if not pane.click(label) or not pane.wait(lambda _: test(), 15):
                    problems.append(f"a click on {label!r} {what}; the pane shows\n{pane.body()}\nand the box {pane.box()!r}")

            press("Advisor", "does not show the page", lambda: "Your last turn" in pane.body())
            got = (pane.marker() or {}).get("bodyColumns")
            if got != body:
                problems.append(f"the body is {got} columns wide, expected {body}: this proves nothing")
            home = {**os.environ, "HOME": str(pane.dir / "home"), "CCTOP_HOME": str(pane.dir / "cctop")}
            page = json.loads(subprocess.run([str(binary), "query", "advisor-page", "--session", str(pane.session)], capture_output=True, text=True, timeout=60, env=home).stdout)
            number, tip, best = page["number"], page["tip"], page["tips"][0]
            button = tip["button"]
            sentence = lambda runs: "".join(r["text"] for r in runs)
            want = [*number["art"], *number["label"], tip["title"], button["label"]]
            for bar in page["bars"]:
                want += [bar["name"], bar["value"]] + ([bar["inside"]] if "inside" in bar else [])
            # Beside the bars the next step is wrapped: its words are.
            nexts = [sentence(tip["next"])] if body < 100 else sentence(tip["next"]).split()
            screen = lambda: pane.body() + words()
            missing = [x for x in want + nexts if x.rstrip() not in screen()]
            # The longest form that has room.
            rest = next((x for x in page["rest"] if x in words()), None)
            if rest is None or (rest != page["rest"][0] and body < 100):
                missing.append(page["rest"][0])
            if missing:
                problems.append(f"{missing} not on screen in {rows} rows:\n{pane.body()}")
            bars = [len(m) for m in re.findall(r"█{4,}", pane.body())]
            longest = max(bars, default=0)
            if longest < 40 or not [n for n in bars if n == round(page["bars"][1]["share"] * longest)]:
                problems.append(f"no bar of {page['bars'][1]['share']:.2f} beside one of {longest} cells:\n{pane.body()}")
            said.append(f"{len(want) + len(nexts) + 1} texts as queried")
            prompt = button["text"]
            # A box as wide as the main view wraps between words.
            press(button["label"], "does not fill the box", lambda: "".join(pane.box().split()) == "".join(prompt.split()) and "In your prompt box, not sent." in words())
            if [f for f in (pane.dir / "config").rglob("*.jsonl") if prompt[:30] in f.read_text()]:
                problems.append("the press sent its text: it is in Claude Code's own transcript")
            pane.empty_box()
            press(rest or page["rest"][-1], "does not open every tip", lambda: "0: advisor" in pane.body())
            # The facts of the first tip, which stand on the first rows.
            facts = [best["saving"], *best["evidence"]]
            missing = [x for x in facts if x not in words()]
            if missing:
                problems.append(f"{missing} not in the list:\n{pane.body()}")
            press("0: advisor", "does not go back", lambda: "Your last turn" in pane.body())
            usd = number["line"].split()[1]
            press("Coach", "does not show the Coach page", lambda: "Why?" in pane.body())
            if f"{usd} less" not in words() or f"about {usd} per turn" not in words():
                problems.append(f"the Coach page does not name {usd}:\n{pane.body()}")
            said.append(f"the Coach names {usd} too")
            if pane.broken():
                problems.append(f"{len(pane.broken())} broken lines in the debug log, first: {pane.broken()[0][25:260]}")
            if pane.said():
                problems.append(f"written to the transcript: {pane.said()[0][25:260]}")
    return "; ".join(said), problems


def repeats(found):
    """Payloads seen more than once: `{sha8: count}`."""
    seen = {}
    for item in found:
        seen[item[2]] = seen.get(item[2], 0) + 1
    return {h: n for h, n in seen.items() if n > 1}


def passes(stamps, gap=50):
    """Sends grouped into passes: a pass ends where `gap` ms go by without one."""
    groups = []
    for t in sorted(stamps):
        if groups and t - groups[-1][-1] <= gap:
            groups[-1].append(t)
        else:
            groups.append([t])
    return groups


def check_pictures(tree, binary, preset):
    """One pane at 140 columns on fixture B cut at line 700, live, inside a
    tmux with passthrough on and a stand-in outer terminal, with the send
    trace on. What reaches the terminal (T) against what the plugin sent (P):
    1. at mount, payloads sent twice in the 5 s after Overview opens;
    2. after one turn appended (lines 700 to 766), payloads T has more often
       than P (reported, not failed: an older tree of the pane's, as before #108, or Claude Code's re-sends) and payloads P
       sends twice (the plugin's, failed);
    3. a resize in three steps 100 ms apart: the passes of sends after it;
    4. no broken line in the debug log."""
    env, outer, pictures, tmux = PICTURE_PRESETS[preset]
    problems, said = [], []
    source = (Path(tree) / "fixtures/session-b.jsonl").read_text().splitlines(keepends=True)
    with tempfile.NamedTemporaryFile("w", suffix=".jsonl") as first:
        first.writelines(source[:700])
        first.flush()
        with Pane(tree, binary, 140, 50, first.name, {**env, "CCTOP_PANE_TRACE": "1"}, live=True, bytes=True, count_open=True,
                  passthrough=True, outer=outer, tmux=tmux) as pane:  # fmt: skip
            def sent(since, until=None):
                out = []
                for line in pane._log().split("\n"):
                    m = TRACE.search(line)
                    if m and int(m.group(5)) >= since and (until is None or int(m.group(5)) < until):
                        out.append((int(m.group(5)), m.group(1), m.group(4), int(m.group(3)), m.group(2)))
                return out

            # The counter runs from before `/cctop-pane`: the mount is everything up to the append.
            pane.click("Overview")
            pane.wait(lambda _: re.search(r"4: Cost|Cost per turn", pane.body()), 30)
            time.sleep(5)
            mount = images(pane.chunks())
            twice = repeats(mount)
            # The probe's own 92-byte picture is drawn, then blitted: twice by design.
            probe = {x[2] for x in sent(0) if x[4] == "cctop-probe"}
            twice = {h: n for h, n in twice.items() if h not in probe}
            if twice:
                problems.append(f"at mount {len(twice)} payloads reached the terminal more than once: {twice}")
            said.append(f"mount: {len(mount)} pictures ({len(sent(0))} sends of the plugin), {len(twice)} charts sent twice")
            if pictures and not mount:
                problems.append("no picture reached the terminal: the check proves nothing")
            if not pictures and mount:
                problems.append(f"{len(mount)} pictures reached the terminal where cells were expected")
            charts = (pane.marker() or {}).get("charts")
            said.append(f"marker charts {charts}")
            if preset == "iterm-default" and [(charts or {}).get(k) for k in ("mode", "why")] != ["cells", "terminal"]:
                problems.append("local iTerm2 with nothing set: the marker should say cells, terminal")
            # 2. One turn.
            appended = int(time.time() * 1000)
            with pane.session.open("a") as f:
                f.writelines(source[700:766])
            time.sleep(15)
            changed = int(time.time() * 1000)
            t = [i for i in images(pane.chunks()) if appended <= i[0] < changed]
            p = sent(appended, changed)
            p_count = {}
            for item in p:
                p_count[item[2]] = p_count.get(item[2], 0) + 1
            t_count = {}
            for item in t:
                t_count[item[2]] = t_count.get(item[2], 0) + 1
            # On the wire more often than the plugin sent it in this window: an older tree's, or a re-send.
            resent = {h: n - p_count.get(h, 0) for h, n in t_count.items() if n > p_count.get(h, 0)}
            doubled = {h: n for h, n in p_count.items() if n > 1}
            said.append(
                f"one turn: the plugin sent {len(p)} ({len(set(p_count))} payloads), the terminal got {len(t)};"
                f" {sum(resent.values())} more than sent ({len(resent)} payloads, {sum(1 for h in resent if h in p_count)} of them also sent by the plugin)"
            )
            if doubled:
                which = [f"{x[1]} {x[4]} {x[2]} at +{x[0] - appended} ms" for x in p if x[2] in doubled]
                problems.append(f"after one turn the plugin sent {len(doubled)} payloads more than once: {', '.join(which)}")
            # 3. A resize.
            resized = int(time.time() * 1000)
            for cols in (150, 160, 170):
                pane.resize(cols)
                time.sleep(0.1)
            time.sleep(3)
            after = sent(resized)
            groups = passes([x[0] for x in after])
            renders = pane.renders(resized)
            wire = [i for i in images(pane.chunks()) if i[0] >= resized]
            mine = {x[2] for x in after}
            said.append(
                f"resize: {len(groups)} passes of sends ({len(after)} sends), {len(renders)} renders,"
                f" {len(wire)} pictures on the wire ({sum(1 for i in wire if i[2] not in mine)} of them Claude Code's re-sends)"
            )
            if pictures and len(groups) > 1:
                problems.append(f"a resize in three steps drew {len(groups)} passes, expected one")
            broken = pane.broken()
            if broken:
                problems.append(f"{len(broken)} broken lines in the debug log, first: {broken[0][25:260]}")
    return "; ".join(said), problems


# The pane's trace of one charts pass (CCTOP_PANE_TRACE=1, #77).
PASS = re.compile(r"cctop: charts pass wasm=(\d+) native=(\d+) query=(\d+) (\d+)ms")


def charts_passes(log):
    """Every `cctop: charts pass` of a debug log: `(wasm, native, query, ms)`."""
    return [tuple(map(int, m.groups())) for m in PASS.finditer(log)]


def resizes_cpu(pane, n, pid):
    """Claude Code's CPU over `n` resizes alternating 180 and 140 columns, 8 s
    apart (the slowest redraw measured, 2.8 s, the 300 ms settle and margin);
    the pane's bodies at each width."""
    bodies = {}
    cpu0 = cpu_seconds(pid)
    for i in range(n):
        cols = 180 if i % 2 == 0 else 140
        pane.resize(cols)
        time.sleep(8)
        bodies[cols] = pane.body()
    return cpu_seconds(pid) - cpu0, bodies


def check_redraw(tree, binary, charts, feed, n):
    """Claude Code's CPU per full redraw of the overview (#77): one pane at
    140 columns on fixture B with the charts trace on; `n` resizes with Tools
    shown (Claude Code's own cost of a resize, no chart on screen), then the
    same `n` with the Overview shown. The difference over `n` is what the
    plugin spends drawing every chart again."""
    problems, said = [], []
    env = {"CCTOP_PANE_CHARTS": charts, "CCTOP_PANE_TRACE": "1"}
    if feed == "poll":
        env["CCTOP_PANE_ENGINE"] = "off"
    with Pane(tree, binary, 140, 50, None, env) as pane:
        pid = pane.claude_pid()
        if pid is None:
            raise RuntimeError("pane_e2e: no Claude Code process for this run")
        if not pane.wait(lambda _: "Context" in pane.body(), 30):
            problems.append("the pane is blank")
            return "", problems
        if not pane.click("Tools") or not pane.wait(lambda _: shows_tools(pane.body()), 30):
            problems.append("a click on Tools does not open the Tools view")
            return "", problems
        time.sleep(15)
        tools, _ = resizes_cpu(pane, n, pid)
        pane.resize(140)
        time.sleep(2)
        # Claude Code 2.1.332 drops a click that comes right after another.
        pane.click("Overview")
        if not pane.wait(lambda _: "Context" in pane.body() and re.search(r"4: Cost|Cost per turn", pane.body()), 30):
            problems.append("a click on Overview does not open the Overview")
            return "", problems
        time.sleep(15)
        before = len(charts_passes(pane._log()))
        overview, bodies = resizes_cpu(pane, n, pid)
        passes = charts_passes(pane._log())[before:]
        wide = {cols: max((len(line) for line in body.split("\n")), default=0) for cols, body in bodies.items()}
        if len(set(wide.values())) < 2:
            problems.append(f"the overview is as wide at 140 as at 180 columns ({wide}): the resizes redrew nothing")
        said.append(f"redraw {charts}/{feed or 'engine'}: {(overview - tools) / n:.3f} s claude CPU per full redraw (overview {overview:.2f} s, tools {tools:.2f} s, n {n})")
        if passes:
            said.append(
                f"{len(passes)} charts passes: wasm={sum(p[0] for p in passes)} native={sum(p[1] for p in passes)}"
                f" query={sum(p[2] for p in passes)} {sum(p[3] for p in passes)} ms"
            )
        broken = pane.broken()
        if broken:
            problems.append(f"{len(broken)} broken lines in the debug log, first: {broken[0][25:260]}")
    return "; ".join(said), problems


def round_verbs(line):
    """The verbs of a `query round --verbs a,b …` line, else None."""
    m = re.match(r"query round --verbs (\S+)", line)
    return set(m.group(1).split(",")) if m else None


def polls(sent):
    """The poll lines the pane sent to its engines."""
    return [line for line in sent.splitlines() if line.startswith('{"poll"')]


def wants(sent):
    """The want lines the pane sent to its engines."""
    return [line for line in sent.splitlines() if line.startswith('{"want"')]


def cpu_seconds(pid):
    """The CPU time `ps` gives a process, in seconds; 0 when it is gone."""
    out = subprocess.run(["ps", "-o", "time=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()
    if not out:
        return 0.0
    parts = [float(x) for x in out.replace("-", ":").split(":")]
    total = 0.0
    for x in parts:
        total = total * 60 + x
    return total


def rss_kb(pid):
    out = subprocess.run(["ps", "-o", "rss=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()
    return int(out) if out else None


def gone(pane, pids, seconds):
    """Whether every pid in `pids` is gone within `seconds`."""
    end = time.time() + seconds
    while time.time() < end:
        if not set(pids) & set(pane.engines()):
            return True
        time.sleep(0.2)
    return not set(pids) & set(pane.engines())


def new_engine(pane, old, seconds):
    """A pid of this run's engines not in `old`, within `seconds`; None otherwise."""
    end = time.time() + seconds
    while time.time() < end:
        fresh = [p for p in pane.engines() if p not in old]
        if fresh:
            return fresh[0]
        time.sleep(0.2)
    return None


def maxrss_mb(usage):
    """`ru_maxrss` in MB: bytes on macOS, KB on Linux."""
    return usage.ru_maxrss / (1024 * 1024 if sys.platform == "darwin" else 1024)


def reap(proc):
    """Waits for `proc` and returns its own rusage (not every child's)."""
    _, status, usage = os.wait4(proc.pid, 0)
    # os.waitstatus_to_exitcode is 3.9+; this runs on 3.7 too.
    proc.returncode = os.WEXITSTATUS(status) if os.WIFEXITED(status) else -os.WTERMSIG(status)
    return usage


def check_memory(binary, session, polls_n, seconds, rounds, min_agents):
    """The engine alone, the way docs/serve.md's "Memory and CPU" table is
    measured (#76): `cctop serve` with `HOME` in a temporary folder and every
    verb wanted; the first round's time and the RSS after it, the RSS after
    `polls_n` fresh polls, the CPU of `seconds` shown and idle, the peak RSS
    of its life; then `cctop query round` over the same verbs `rounds` times
    (the polled minute), their CPU and each one's peak. No Claude Code.
    Fails when the session has fewer than `min_agents` subagents."""
    problems, lines = [], []
    home = tempfile.mkdtemp(prefix="cctop-memory-")
    env = {k: v for k, v in os.environ.items() if k not in ("CCTOP_HOME", "CCTOP_FAKE_NOW", "CCTOP_SERVE_LEASE_MS")}
    env["HOME"] = home
    now = Path(session).with_suffix(".now")
    if now.is_file():
        env["CCTOP_FAKE_NOW"] = now.read_text().strip()
    proc = None
    try:
        out = subprocess.run([str(binary), "query", "agents", "--session", str(session)],
                             env=env, capture_output=True, text=True)
        agents = len(json.loads(out.stdout).get("agents") or []) if out.returncode == 0 else None
        if agents is None:
            problems.append(f"cctop query agents failed: {out.stderr.strip()[:200]}")
        elif agents < min_agents:
            problems.append(f"{agents} subagents; the measurement needs {min_agents} or more")
        proc = subprocess.Popen([str(binary), "serve", "--session", str(session), "--surface", "pane"],
                                env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, text=True, bufsize=1)
        got = []
        cond = threading.Condition()

        def read():
            for line in proc.stdout:
                with cond:
                    got.append(json.loads(line))
                    cond.notify_all()
            with cond:
                got.append(None)
                cond.notify_all()

        threading.Thread(target=read, daemon=True).start()

        def next_line(after, secs):
            end = time.time() + secs
            with cond:
                while len(got) <= after and time.time() < end:
                    cond.wait(end - time.time())
                return got[after] if len(got) > after else None

        def send(obj):
            proc.stdin.write(json.dumps(obj) + "\n")
            proc.stdin.flush()

        def answered_round(after, secs):
            """The first round past line `after` that answered a verb: (index, line)."""
            i = after
            while True:
                m = next_line(i, secs)
                if m is None:
                    return i, None
                i += 1
                if m.get("kind") == "failed":
                    return i, m
                if m.get("kind") == "round" and m.get("answered"):
                    return i, m

        hello = next_line(0, 10)
        if not hello or hello.get("kind") != "hello":
            problems.append(f"no hello from cctop serve: {hello}")
            return lines, problems
        verbs = hello["verbs"]
        send({"want": {"verbs": verbs, "maxTurns": None, "busy": False, "shown": True}})
        seen, first = answered_round(1, 120)
        if not first or first.get("kind") != "round":
            problems.append(f"no first round: {first}")
            return lines, problems
        time.sleep(0.2)
        rss_first = rss_kb(proc.pid) / 1024
        for _ in range(polls_n):
            send({"poll": {"verbs": None, "fresh": True}})
            seen, m = answered_round(seen, 120)
            if not m or m.get("kind") != "round":
                problems.append(f"a fresh poll got no round: {m}")
                return lines, problems
        time.sleep(0.2)
        rss_polled = rss_kb(proc.pid) / 1024
        cpu0 = cpu_seconds(proc.pid)
        # The pane's heartbeat: without a line for 60 s the engine ends its lease.
        end = time.time() + seconds
        while time.time() < end:
            send({"lease": True})
            time.sleep(min(10, max(0, end - time.time())))
        if proc.poll() is not None:
            problems.append(f"the engine exited while shown and idle ({proc.returncode})")
            return lines, problems
        cpu_idle = cpu_seconds(proc.pid) - cpu0
        proc.stdin.close()
        peak = maxrss_mb(reap(proc))
        proc = None
        cpu_q, peak_q = 0.0, 0.0
        for _ in range(rounds):
            q = subprocess.Popen([str(binary), "query", "round", "--verbs", ",".join(verbs), "--session", str(session)],
                                 env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            u = reap(q)
            if q.returncode != 0:
                problems.append(f"cctop query round exited {q.returncode}")
            cpu_q += u.ru_utime + u.ru_stime
            peak_q = max(peak_q, maxrss_mb(u))
        lines.append(f"{Path(session).name}: {agents} subagents, {len(verbs)} verbs")
        lines.append("| session | first round | RSS after it | RSS after %d fresh polls | peak | CPU, %d s shown and idle | `query round` × %d |"
                     % (polls_n, seconds, rounds))
        lines.append(f"| {Path(session).name} | {first.get('ms')} ms | {rss_first:.1f} MB | {rss_polled:.1f} MB | {peak:.1f} MB"
                     f" | {cpu_idle:.2f} s | {cpu_q:.2f} s, peak {peak_q:.1f} MB each |")
        return lines, problems
    finally:
        if proc is not None and proc.poll() is None:
            proc.kill()
            proc.wait()
        shutil.rmtree(home, ignore_errors=True)


def check_engine(tree, binary, session, append, polled=False):
    """`cctop serve` in the real pane (#76): the engine runs, five appends of
    20 lines each reach the pane, and no engine is left after the pane is
    closed, after /clear, after a hot reload and after `kill -9` of Claude Code.
    Each step prints one line; a step that cannot run says so and fails."""
    problems, lines = [], []
    extra = Path(append).read_text().splitlines(keepends=True)
    with Pane(tree, binary, 140, 50, session, {"CCTOP_PANE_CHARTS": "cells"}) as pane:
        if not pane.wait(lambda _: "Context" in pane.body(), 30):
            problems.append("the pane is blank")
        engines = pane.engines()
        feed = (pane.marker() or {}).get("feed")
        if polled:
            # A binary or a setting without the engine: the latency alone, for comparison.
            lines.append(f"{len(engines)} engines, feed {feed}")
            pid = None
        elif len(engines) != 1:
            problems.append(f"{len(engines)} engines while the pane is open; the marker's feed is {feed}")
            return lines, problems
        else:
            pid = engines[0]
            lines.append(f"engine {pid}: RSS {rss_kb(pid)} KB, feed {feed}")
        # Latency: what the pane shows changes after each append.
        took = []
        for step in range(5):
            before = pane.text()
            with pane.session.open("a") as f:
                f.writelines(extra[step * 20:(step + 1) * 20])
            t = time.time()
            while time.time() - t < 10 and pane.text() == before:
                time.sleep(0.05)
            took.append(None if pane.text() == before else int((time.time() - t) * 1000))
            pane._settle(5)
        timeouts = [l for l in pane._log().split("\n") if re.search(r"timed out|timeout|cctop: .*failed", l)]
        lines.append(f"latency ms {took}; {len(timeouts)} timeout or failure lines" + ("" if pid is None else f"; RSS {rss_kb(pid)} KB"))
        if polled:
            return lines, problems
        if any(t is None or t > 2000 for t in took):
            problems.append(f"an append took over 2 s to reach the pane: {took}")
        if timeouts:
            problems.append(f"{len(timeouts)} timeout lines, first: {timeouts[0][25:200]}")
        # Close and reopen.
        pane.command("/cctop-pane close", r".", 10)
        ok = gone(pane, [pid], 5)
        lines.append(f"close: engine {'gone' if ok else 'still there'}")
        if not ok:
            problems.append("an engine outlived the closed pane")
        # `keys`: "/cctop-pane" is on screen already, `command` would not type it.
        pane.keys("/cctop-pane")
        pid = new_engine(pane, [pid], 10)
        lines.append(f"reopen: engine {pid}")
        if pid is None:
            problems.append("no engine after reopening")
            return lines, problems
        # /clear: a new session id, so a fresh engine.
        # No turn follows: the pane reads the id at its next interval (10 s idle).
        was = (pane.marker() or {}).get("sessionId")
        pane.command("/clear", r".", 10)
        ok = gone(pane, [pid], IDLE_POLL_S + 5)
        fresh = new_engine(pane, [pid], 5)
        now = (pane.marker() or {}).get("sessionId")
        lines.append(f"/clear: old engine {'gone' if ok else 'still there'}, new engine {fresh}, session id {'changed' if now != was else 'unchanged'}")
        if now == was:
            # A session without a turn keeps its id through /clear: nothing to follow.
            lines[-1] += " (no new id without a turn: the step proves nothing here)"
        elif not ok or fresh is None:
            problems.append("/clear did not replace the engine")
        pid = fresh or pid
        # A hot reload: the plugin's module changed on disk.
        loads = pane._log().count("self-check")
        with open(pane.dir / "plugin/hooks/pane.tsx", "a") as f:
            f.write("\n// reload\n")
        end = time.time() + 20
        while time.time() < end and pane._log().count("self-check") == loads:
            time.sleep(0.5)
        if pane._log().count("self-check") == loads:
            lines.append("reload: no hot reload in this build")
            problems.append("no hot reload in this build: the step proves nothing")
        else:
            ok = gone(pane, [pid], 65)
            fresh = new_engine(pane, [pid], 20)
            lines.append(f"reload: old engine {'gone' if ok else 'still there'}, restored engine {fresh}")
            if not ok:
                problems.append("an engine outlived the reload")
            pid = fresh or pid
        # kill -9 of Claude Code.
        claude = pane.claude_pid()
        if claude is None:
            problems.append("no Claude Code process of this run found")
        else:
            left = pane.engines()
            os.kill(claude, 9)
            ok = gone(pane, left, 5)
            lines.append(f"kill -9 {claude}: engines {'gone' if ok else 'left: ' + str(pane.engines())}")
            if not ok:
                problems.append("an engine outlived a force-killed Claude Code")
                # Ours: started by this run.
                for p in pane.engines():
                    os.kill(p, 9)
    return lines, problems


def check_hidden(tree, binary, session, seconds):
    """/diff hides the pane: no `cctop` process for `seconds`, the marker open,
    hidden and fresh; /diff again: a full round within IDLE_POLL_S."""
    problems = []
    with Pane(tree, binary, 140, 50, session, {"CCTOP_PANE_CHARTS": "cells"}, git=True) as pane:
        full = next((v for v in map(round_verbs, reversed(pane.calls().splitlines())) if v), None)
        pane.keys("/diff")
        if not pane.wait(lambda _: re.search(r"^\s*cctop\s+Diff\b", pane.body(), re.M), 30):
            raise RuntimeError(f"pane_e2e: /diff showed no Diff tab; the screen:\n{pane.text()}")
        # Count from when the pane knows it is hidden: an idle pane learns it
        # from the heartbeat (every 10 s), and a poll before that is no fault.
        end = time.time() + 30
        while time.time() < end and (pane.marker() or {}).get("visibility") != "hidden":
            time.sleep(0.5)
        if (pane.marker() or {}).get("visibility") != "hidden":
            raise RuntimeError(f"pane_e2e: the marker never said hidden behind /diff: {pane.marker()}")
        time.sleep(1)
        asked = len(pane.calls().splitlines())
        polled = len(polls(pane.serve_in()))
        engines = pane.engines()
        cpu0 = sum(cpu_seconds(p) for p in engines)
        time.sleep(seconds)
        hidden = pane.calls().splitlines()[asked:] + polls(pane.serve_in())[polled:]
        engine_cpu = sum(cpu_seconds(p) for p in engines) - cpu0 if engines else None
        marker = pane.marker() or {}
        age = (time.time() * 1000 - iso_ms(marker["heartbeatAt"])) / 1000 if "heartbeatAt" in marker else None
        if hidden:
            problems.append(f"{len(hidden)} queries while hidden, first: {hidden[0][:80]}")
        if marker.get("open") is not True or marker.get("visibility") != "hidden":
            problems.append(f"the marker while hidden: open {marker.get('open')}, visibility {marker.get('visibility')}")
        if age is None or age >= 30:
            problems.append(f"the marker's heartbeat is {age} s old while hidden: a reader counts it closed past 30 s")
        before = len(pane.calls().splitlines())
        sent = len(wants(pane.serve_in()))
        pane.keys("/diff")
        shown = time.time()
        back = None
        while time.time() - shown < IDLE_POLL_S + 3 and back is None:
            later = pane.calls().splitlines()[before:]
            if any(round_verbs(line) is not None and (full is None or full <= round_verbs(line)) for line in later):
                back = time.time() - shown
            # The engine answers a want that says shown in full, at once.
            if any('"shown":true' in line for line in wants(pane.serve_in())[sent:]):
                back = time.time() - shown
            time.sleep(0.2)
        pane._settle(5)
        if back is None:
            problems.append(f"no full round within {IDLE_POLL_S} s of the second /diff ({len(pane.calls().splitlines()) - before} queries)")
        # The dock's tab row reads `cctop  Diff` while the diff shows, the pane's view bar after.
        if not re.search(r"^\s*cctop\s+Coach\b", pane.body(), re.M):
            problems.append(f"the pane is not shown after the second /diff; the screen:\n{pane.text()}")
        broken = pane.broken()
    if broken:
        problems.append(f"{len(broken)} broken lines in the debug log, first: {broken[0][25:260]}")
    if engine_cpu is not None and engine_cpu > 0.05:
        problems.append(f"the engine used {engine_cpu:.2f} s of CPU while hidden")
    when = "never" if back is None else f"{back:.1f} s"
    heart = "none" if age is None else f"{age:.0f} s old"
    cpu = "" if engine_cpu is None else f"; the engine's CPU while hidden {engine_cpu:.2f} s"
    said = f"{len(hidden)} queries in {seconds} s hidden; marker {marker.get('visibility')}, heartbeat {heart}; a full round {when} after the second /diff{cpu}"
    return said, problems


# Claude Code's model page: the variable over `--autocompact` over the settings;
# in one file `modelSettings.<model>.autoCompactWindow` over `autoCompactWindow`;
# "auto" is a choice; the variable below 100K reads as 100K. Each case:
# (name, env, settings, args, the size `/autocompact` must name, or None to print
# it only, or "!300k" for any size but that).
OPUS_SETTINGS = {"autoCompactWindow": 300000, "modelSettings": {"claude-opus-5-5": {"autoCompactWindow": 500000}}}
AUTOCOMPACT_CASES = [
    ("default", {}, {}, [], None),
    ("autoCompactWindow", {}, {"autoCompactWindow": 300000}, [], "300k"),
    ("modelSettings beats it", {}, OPUS_SETTINGS, [], "500k"),
    ("\"auto\" beats it", {}, {"autoCompactWindow": 300000, "modelSettings": {"claude-opus-5-5": {"autoCompactWindow": "auto"}}}, [], "!300k"),
    ("the flag beats the settings", {}, OPUS_SETTINGS, ["--autocompact", "600k"], "600k"),
    ("the variable beats the flag", {"CLAUDE_CODE_AUTO_COMPACT_WINDOW": "400000"}, OPUS_SETTINGS, ["--autocompact", "600k"], "400k"),
    ("the variable below the minimum", {"CLAUDE_CODE_AUTO_COMPACT_WINDOW": "200"}, {}, [], "100k"),
    ("the settings env beats the process env", {"CLAUDE_CODE_AUTO_COMPACT_WINDOW": "400000"}, {"env": {"CLAUDE_CODE_AUTO_COMPACT_WINDOW": "600000"}}, [], "600k"),
]
SETTING = r"Current setting for [^\n]*?: (\S+) tokens \(([^)\n]*)\)"


def check_autocompact(tree, binary, name, env, settings, args, want):
    """One case: the size `/autocompact` names, and for 400K the window and buffer of `/context`."""
    with Pane(tree, binary, 120, 40, env=env, settings=settings, args=["--model", "claude-opus-5-5", *args], pane=False) as pane:
        size, source = re.search(SETTING, pane.command("/autocompact", SETTING)).groups()
        said = f"{size} ({source})"
        if want is None:
            return said, []
        if want.startswith("!") and size == want[1:] or not want.startswith("!") and size != want:
            return said, [f"/autocompact names {said}, expected {want}"]
        if want != "400k":
            return said, []
        pane._tmux("send-keys", "Escape")
        pane._settle(5)
        screen = pane.command("/context", r"Auto-compact window:\s+\S+ tokens")
        window = re.search(r"Auto-compact window:\s+(\S+) tokens", screen).group(1)
        buffer = re.search(r"Autocompact buffer: (\S+)", screen)
        buffer = buffer.group(1) if buffer else "?"
        said += f"; /context: window {window}, buffer {buffer}"
        problems = [] if (window, buffer) == ("400k", "33k") else [f"/context: window {window}, buffer {buffer}, expected 400k and 33k (367k)"]
        return said, problems


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("what", choices=["check", "shot", "autocompact", "steady", "quiet", "hidden", "pictures", "theme", "coach", "files", "tools", "agents", "events", "advisor", "append", "hover", "motion", "pace", "engine", "memory", "redraw", "states"])
    p.add_argument("out", nargs="?", default="pane-e2e")
    p.add_argument("--tree", default=Path(__file__).resolve().parent.parent)
    p.add_argument("--bin")
    p.add_argument("--only", default="")
    p.add_argument("--cols", type=int, default=140)
    p.add_argument("--rows", type=int, default=50)
    p.add_argument("--session")
    p.add_argument("--charts", choices=["auto", "cells", "image"], default="cells")
    p.add_argument("--seconds", type=int, help="default 80; memory: 60")
    p.add_argument("--preset", choices=sorted(PICTURE_PRESETS), default="kitty")
    p.add_argument("--jobs", type=int, default=2)
    p.add_argument("--env", action="append", default=[], help="K=V into Claude Code's environment (check)")
    p.add_argument("--feed", choices=["engine", "poll"])
    p.add_argument("--append", help="engine: the file whose lines are appended (default fixture A)")
    p.add_argument("--polls", type=int, default=30, help="memory: fresh polls after the first round")
    p.add_argument("--rounds", type=int, default=6, help="memory: `cctop query round` runs to compare")
    p.add_argument("--agents", type=int, default=50, help="memory: fewest subagents the session must have")
    p.add_argument("--n", type=int, default=6, help="redraw: resizes per view")
    p.add_argument("--theme", default="dark", help="shot: Claude Code's theme")
    p.add_argument("--motion", choices=["on", "off"], default="off", help="append, quiet: whether charts may move (#80)")
    a = p.parse_args()
    if a.seconds is None:
        a.seconds = 60 if a.what == "memory" else 80
    extra_env = dict(kv.split("=", 1) for kv in a.env)
    binary = a.bin or Path(a.tree) / "target/release/cctop"
    if not os.access(binary, os.X_OK):
        sys.exit(f"pane_e2e: no binary at {binary}: cargo build --release")
    if a.what == "shot":
        env = {} if a.charts == "auto" else {"CCTOP_PANE_CHARTS": a.charts}
        with Pane(a.tree, binary, a.cols, a.rows, a.session, env, theme=a.theme) as pane:
            for view in VIEWS:
                if pane.click(view):
                    pane._settle()
                    pane.shot(Path(a.out) / view.lower())
        print(a.out)
        return
    if a.what == "steady":
        session = a.session or Path(a.tree) / "fixtures/session-a.jsonl"
        said, across, problems = check_steady(a.tree, binary, session, a.seconds)
        print(f"{'FAIL' if problems else 'ok  '} steady, {Path(session).name}: {said}" + "".join(f"\n       {x}" for x in problems))
        for line in across:
            print(f"       across a minute {line}")
        sys.exit(1 if problems else 0)
    if a.what in ("append", "pace"):
        check = check_append if a.what == "append" else check_pace
        # One pane at a time.
        failed = False
        for feed in [a.feed] if a.feed else ["engine", "poll"]:
            said, problems = check(a.tree, binary, feed, **({"motion": True} if a.motion == "on" and a.what == "append" else {}))
            failed |= bool(problems)
            print(f"{'FAIL' if problems else 'ok  '} {a.what}, {feed}: {said}" + "".join(f"\n       {x}" for x in problems), flush=True)
        sys.exit(1 if failed else 0)
    if a.what == "states":
        check_states(a.tree, binary, a.only, a.seconds)
        return
    if a.what == "motion":
        said, problems = check_motion(a.tree, binary)
        print(f"{'FAIL' if problems else 'ok  '} motion: {said}" + "".join(f"\n       {x}" for x in problems))
        sys.exit(1 if problems else 0)
    if a.what == "redraw":
        said, problems = check_redraw(a.tree, binary, a.charts, a.feed, a.n)
        print(f"{'FAIL' if problems else 'ok  '} {said}" + "".join(f"\n       {x}" for x in problems))
        sys.exit(1 if problems else 0)
    if a.what == "pictures":
        said, problems = check_pictures(a.tree, binary, a.preset)
        print(f"{'FAIL' if problems else 'ok  '} pictures, {a.preset}: {said}" + "".join(f"\n       {x}" for x in problems))
        sys.exit(1 if problems else 0)
    if a.what == "theme":
        # One Claude Code at a time.
        failed = False
        for theme, tmux in THEMES:
            name = f"theme {theme}, {'256 colours' if tmux else 'truecolor'}"
            if a.only not in name:
                continue
            try:
                said, problems = check_theme(a.tree, binary, theme, tmux)
            except RuntimeError as e:
                said, problems = "", [str(e)]
            failed |= bool(problems)
            print(f"{'FAIL' if problems else 'ok  '} {name}: {said}" + "".join(f"\n       {x}" for x in problems), flush=True)
        sys.exit(1 if failed else 0)
    if a.what in ("coach", "files", "tools", "agents", "events", "advisor", "hover"):
        check, sizes = {"hover": (check_hover, HOVER_LAYOUTS), "coach": (check_coach, COACH_LAYOUTS), "files": (check_files, FILES_LAYOUTS), "tools": (check_tools, TOOLS_LAYOUTS), "agents": (check_agents, AGENTS_LAYOUTS), "events": (check_events, EVENTS_LAYOUTS), "advisor": (check_advisor, ADVISOR_LAYOUTS)}[a.what]
        failed = False
        for body, cols, rows in sizes:
            name = f"{a.what}, {body} columns in {rows} rows"
            if a.only not in name:
                continue
            try:
                said, problems = check(a.tree, binary, body, cols, rows)
            except RuntimeError as e:
                said, problems = "", [str(e)]
            failed |= bool(problems)
            print(f"{'FAIL' if problems else 'ok  '} {name}: {said}" + "".join(f"\n       {x}" for x in problems), flush=True)
        sys.exit(1 if failed else 0)
    if a.what in ("quiet", "hidden"):
        session = a.session or Path(a.tree) / "fixtures/session-a.jsonl"
        check = check_quiet if a.what == "quiet" else check_hidden
        said, problems = check(a.tree, binary, session, a.seconds, **({"motion": True} if a.motion == "on" and a.what == "quiet" else {}))
        print(f"{'FAIL' if problems else 'ok  '} {a.what}, {Path(session).name}: {said}" + "".join(f"\n       {x}" for x in problems))
        sys.exit(1 if problems else 0)
    if a.what == "engine":
        session = a.session or Path(a.tree) / "fixtures/session-b.jsonl"
        append = a.append or Path(a.tree) / "fixtures/session-a.jsonl"
        lines, problems = check_engine(a.tree, binary, session, append, polled=a.feed == "poll")
        for line in lines:
            print(f"       {line}")
        print(f"{'FAIL' if problems else 'ok  '} engine, {Path(session).name}" + "".join(f"\n       {x}" for x in problems))
        sys.exit(1 if problems else 0)
    if a.what == "memory":
        session = a.session or Path(a.tree) / "fixtures/session-w.jsonl"
        lines, problems = check_memory(binary, session, a.polls, a.seconds, a.rounds, a.agents)
        for line in lines:
            print(f"       {line}")
        print(f"{'FAIL' if problems else 'ok  '} memory, {Path(session).name}" + "".join(f"\n       {x}" for x in problems))
        sys.exit(1 if problems else 0)
    if a.what == "autocompact":
        # One Claude Code at a time: each case is a fresh start.
        failed = False
        for name, env, settings, args, want in AUTOCOMPACT_CASES:
            if a.only not in name:
                continue
            try:
                said, problems = check_autocompact(a.tree, binary, name, env, settings, args, want)
            except RuntimeError as e:
                said, problems = "", [str(e)]
            failed |= bool(problems)
            print(f"{'FAIL' if problems else 'ok  '} {name}: {said}" + "".join(f"\n       {x}" for x in problems), flush=True)
        sys.exit(1 if failed else 0)
    layouts = [l for l in LAYOUTS if a.only in " ".join(map(str, l))]

    def one(layout):
        # A step that never comes is this layout's problem: the others still count.
        try:
            return check_layout(a.tree, binary, *layout, extra_env=extra_env, feed=a.feed)
        except (RuntimeError, subprocess.TimeoutExpired) as e:
            return [str(e)]

    with ThreadPoolExecutor(a.jobs) as pool:
        results = list(pool.map(one, layouts))
    for layout, problems in zip(layouts, results):
        print(f"{'FAIL' if problems else 'ok  '} {layout_name(*layout)}" + "".join(f"\n       {x}" for x in problems))
    sys.exit(1 if any(results) or not layouts else 0)


if __name__ == "__main__":
    main()
