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
    options: --tree DIR (another checkout), --bin FILE (another binary)

It needs `claude`, `tmux` and a release build (`cargo build --release`). It
needs no login and makes no model call: Claude Code runs in a private tmux
server with an empty HOME and CLAUDE_CONFIG_DIR, so nothing on this machine is
read or written. A stand-in named `cctop`, first on PATH, replaces the session
id the pane asks for with the fixture's path and runs the real binary.

What it cannot show: how a real terminal draws the result. Those checks stay
in docs/verification/pane.md, for a person.
"""
import argparse
import html
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime
from pathlib import Path

VIEWS = ["Coach", "Overview", "Tools", "Agents", "Files", "Events", "Advisor"]
# Lines of the debug log that mean the pane is broken, whatever it shows.
BROKEN = re.compile(r"render failed|a tree \w+ refuses|hook failed|cctop: .*failed: ")
# The debug log's line for each render of the pane (Claude Code 2.1.354).
RENDER = re.compile(r"^(\S+) .*hooks module cctop@\S+ ui\.render settled in .* key=cctop\b")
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


def iso_ms(stamp):
    """`2026-12-21T21:44:07.155Z` (the debug log's) as epoch ms."""
    return int(datetime.fromisoformat(stamp.replace("Z", "+00:00")).timestamp() * 1000)


class Pane:
    """One Claude Code with the pane docked. Use as a context manager."""

    def __init__(self, tree, binary, cols=140, rows=50, session=None, env=None, dock=None, settings=None, args=(), pane=True, live=False, git=False, bytes=False):
        """`settings` is merged into Claude Code's settings.json, `args` go on its
        command line; with `pane=False` it stops once the plugin is loaded:
        no `/cctop-pane`, no queries. With `live=True` the fixture reads as a
        live session on the real clock and every `query round` answer is kept
        in `answers/`, named by the second it was asked. With `git=True` the
        work folder is a repository with one committed file and one edit, so
        `/diff` has something to show. With `bytes=True` every chunk Claude
        Code writes to the terminal after the settle is counted in
        `bytes.log` (`chunks()`)."""
        self.tree, self.cols, self.rows, self.pane, self.live, self.bytes = Path(tree), cols, rows, pane, live, bytes
        self.dir = Path(tempfile.mkdtemp(prefix="cctop-e2e-"))
        self.socket = self.dir.name
        self.log = self.dir / "debug.log"
        # A copy, so a check can append to it while the pane is open.
        self.session = self.dir / "session.jsonl"
        source = Path(session or self.tree / "fixtures/session-b.jsonl")
        shutil.copy(source, self.session)
        if source.with_suffix("").is_dir():
            shutil.copytree(source.with_suffix(""), self.session.with_suffix(""))
        self._write(Path(binary).resolve(), env or {}, dock, settings or {}, args)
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
        config = {"hasCompletedOnboarding": True, "theme": "dark", "projects": {str(work): {"hasTrustDialogAccepted": True}}}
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
            'echo "${args[*]}" >> "%s/calls.log"\n' % (self.session, self.dir) + keep + 'exec "%s" "${args[@]}"\n' % binary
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
        # TMUX is kept, as any program started inside tmux sees it.
        words = " ".join(f"'{k}={v}'" for k, v in values.items())
        run = self.dir / "run.sh"
        run.write_text(
            f"#!/bin/bash\ncd '{work}'\nexec env -i {words} \"TMUX=$TMUX\" \"TMUX_PANE=$TMUX_PANE\" '{claude}'"
            f" --debug-file '{self.log}' --strict-mcp-config --mcp-config '{{\"mcpServers\":{{}}}}'"
            f" --plugin-dir '{self.dir}/plugin'{''.join(' ' + shlex.quote(a) for a in args)}\n"
        )
        run.chmod(0o755)

    def _tmux(self, *args):
        return subprocess.run(["tmux", "-L", self.socket, *args], capture_output=True, text=True, timeout=20).stdout

    def __enter__(self):
        self._tmux("-f", "/dev/null", "new-session", "-d", "-x", str(self.cols), "-y", str(self.rows), str(self.dir / "run.sh"))
        # Every step waits for what it needs to see, so a busy machine makes the
        # check slower, not red. A step that never comes is this script's
        # failure (an exception), not the pane's.
        self._need("Claude Code's prompt", lambda s: "❯" in s)
        self._need("the plugin", lambda _: "self-check" in self._log())
        if not self.pane:
            return self
        self._need("the typed command", self._typed("/cctop-pane"))
        self._tmux("send-keys", "Enter")
        self._need("the docked pane", lambda s: "│" in s)
        # `query round` is a whole round; `query events` ends one of a binary or plugin without it.
        self._need("a full round of queries", lambda _: re.search(r"^query (round|events)", self.calls(), re.M))
        self._settle()
        if self.bytes:
            (self.dir / "count.py").write_text(COUNTER)
            self._tmux("pipe-pane", "-O", "-t", "0", f"python3 -u '{self.dir}/count.py' '{self.dir}/bytes.log'")
        return self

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
        shutil.rmtree(self.dir, ignore_errors=True)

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
        markers = [json.loads(f.read_text()) for f in files]
        return next((m for m in reversed(markers) if m.get("open")), markers[-1] if markers else None)

    def calls(self):
        log = self.dir / "calls.log"
        return log.read_text() if log.exists() else ""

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

    def shot(self, out):
        """Save the screen as text, ANSI, HTML and, with Chrome, as a picture."""
        out = Path(out)
        out.parent.mkdir(parents=True, exist_ok=True)
        ansi = self.ansi()
        out.with_suffix(".txt").write_text(self.text())
        out.with_suffix(".ansi").write_text(ansi)
        page = out.with_suffix(".html")
        page.write_text(to_html(ansi))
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


def to_html(ansi):
    """Captured ANSI as a page with one fixed-size box per cell, so block characters tile as in a terminal."""
    fg = bg = None
    bold = dim = inverse = False
    rows = []
    for line in ansi.split("\n"):
        row = []
        for m in re.finditer(r"\x1b\[([0-9;:]*)m|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|([^\x1b])", line):
            if m.group(2):
                ink, ground = (bg or "#17191c", fg or "#d6d9de") if inverse else (fg or "#d6d9de", bg)
                style = f"color:{ink}" + (f";background:{ground}" if ground else "")
                style += (";font-weight:700" if bold else "") + (";opacity:.6" if dim else "")
                row.append(f'<i style="{style}">{html.escape(m.group(2))}</i>')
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
        rows.append("<div>" + "".join(row) + "</div>")
    css = (
        "body{margin:0;background:#17191c;font:15px/18px Menlo,monospace}div{height:18px;white-space:pre;display:flex}"
        "i{font-style:normal;flex:none;width:9px;height:18px;overflow:hidden}"
    )
    return f"<meta charset=utf8><style>{css}</style>" + "".join(rows)


# (terminal columns, charts, the session when the pane opens, the dock's width
# or None for Claude Code's own). `large` opens on the whole recording: what the
# first pictures weigh decides whether Claude Code takes the pane at all.
# `growing` opens at line 700 and gets the rest live. The 340-column ones give
# the pane a body of 152 columns: the overview in two columns.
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
]


def layout_name(cols, charts, session, dock):
    return f"{cols} columns, charts {charts}, {session} session" + (f", dock {dock}" if dock else "")


def two_columns(body):
    """Whether the overview draws its charts in pairs: two of their titles on one row."""
    return any(re.match(r"\s*Spend\b.*│\s*Cost per turn\b", line) for line in body.split("\n"))


def check_layout(tree, binary, cols, charts, session, dock):
    """One layout: the pane shows data, reacts to a click, follows the session, and writes nothing broken to the log and nothing to the transcript."""
    problems = []
    source = (Path(tree) / "fixtures/session-b.jsonl").read_text().splitlines(keepends=True)
    with tempfile.NamedTemporaryFile("w", suffix=".jsonl") as first:
        first.writelines(source[:700] if session == "growing" else source)
        first.flush()
        env = {} if charts == "auto" else {"CCTOP_PANE_CHARTS": charts}
        with Pane(tree, binary, cols, 50, first.name, env, dock) as pane:
            if not pane.wait(lambda _: "Context" in pane.body(), 30):
                problems.append("the pane is blank")
            elif dock and not two_columns(pane.body()):
                problems.append("the charts are not in two columns, so this layout proves nothing")
            elif not pane.click("Tools") or not pane.wait(lambda _: "Bash" in pane.body(), 30):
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
            broken = pane.broken()
            if broken:
                problems.append(f"{len(broken)} broken lines in the debug log, first: {broken[0][25:260]}")
            said = pane.said()
            if said:
                problems.append(f"{len(said)} lines written to the transcript, first: {said[0][25:260]}")
    return problems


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


def check_quiet(tree, binary, session, seconds):
    """One pane idle on a live fixture for `seconds` after the settle: no byte
    reaches the pane's side of the terminal outside `[step, step + IDLE_POLL_S + 5 s]` of a step
    of the shown clock (the poll after the step, plus a round), and the pane
    renders at most once per step plus one probe."""
    problems = []
    with Pane(tree, binary, 140, 50, session, {"CCTOP_PANE_CHARTS": "cells"}, live=True, bytes=True) as pane:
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
        broken = pane.broken()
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


def round_verbs(line):
    """The verbs of a `query round --verbs a,b …` line, else None."""
    m = re.match(r"query round --verbs (\S+)", line)
    return set(m.group(1).split(",")) if m else None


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
        time.sleep(seconds)
        hidden = pane.calls().splitlines()[asked:]
        marker = pane.marker() or {}
        age = (time.time() * 1000 - iso_ms(marker["heartbeatAt"])) / 1000 if "heartbeatAt" in marker else None
        if hidden:
            problems.append(f"{len(hidden)} queries while hidden, first: {hidden[0][:80]}")
        if marker.get("open") is not True or marker.get("visibility") != "hidden":
            problems.append(f"the marker while hidden: open {marker.get('open')}, visibility {marker.get('visibility')}")
        if age is None or age >= 30:
            problems.append(f"the marker's heartbeat is {age} s old while hidden: a reader counts it closed past 30 s")
        before = len(pane.calls().splitlines())
        pane.keys("/diff")
        shown = time.time()
        back = None
        while time.time() - shown < IDLE_POLL_S + 3 and back is None:
            later = pane.calls().splitlines()[before:]
            if any(round_verbs(line) is not None and (full is None or full <= round_verbs(line)) for line in later):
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
    when = "never" if back is None else f"{back:.1f} s"
    heart = "none" if age is None else f"{age:.0f} s old"
    said = f"{len(hidden)} queries in {seconds} s hidden; marker {marker.get('visibility')}, heartbeat {heart}; a full round {when} after the second /diff"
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
    p.add_argument("what", choices=["check", "shot", "autocompact", "steady", "quiet", "hidden"])
    p.add_argument("out", nargs="?", default="pane-e2e")
    p.add_argument("--tree", default=Path(__file__).resolve().parent.parent)
    p.add_argument("--bin")
    p.add_argument("--only", default="")
    p.add_argument("--cols", type=int, default=140)
    p.add_argument("--rows", type=int, default=50)
    p.add_argument("--session")
    p.add_argument("--charts", choices=["auto", "cells", "image"], default="cells")
    p.add_argument("--seconds", type=int, default=80)
    a = p.parse_args()
    binary = a.bin or Path(a.tree) / "target/release/cctop"
    if not os.access(binary, os.X_OK):
        sys.exit(f"pane_e2e: no binary at {binary}: cargo build --release")
    if a.what == "shot":
        env = {} if a.charts == "auto" else {"CCTOP_PANE_CHARTS": a.charts}
        with Pane(a.tree, binary, a.cols, a.rows, a.session, env) as pane:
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
    if a.what in ("quiet", "hidden"):
        session = a.session or Path(a.tree) / "fixtures/session-a.jsonl"
        check = check_quiet if a.what == "quiet" else check_hidden
        said, problems = check(a.tree, binary, session, a.seconds)
        print(f"{'FAIL' if problems else 'ok  '} {a.what}, {Path(session).name}: {said}" + "".join(f"\n       {x}" for x in problems))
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
    with ThreadPoolExecutor(4) as pool:
        results = list(pool.map(lambda l: check_layout(a.tree, binary, *l), layouts))
    for layout, problems in zip(layouts, results):
        print(f"{'FAIL' if problems else 'ok  '} {layout_name(*layout)}" + "".join(f"\n       {x}" for x in problems))
    sys.exit(1 if any(results) or not layouts else 0)


if __name__ == "__main__":
    main()
