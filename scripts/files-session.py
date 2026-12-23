#!/usr/bin/env python3
"""A made-up session in a real git repository, as the Files page (#91) was
drawn: twelve files read, src/state.rs six times and once with 22k tokens in
turn 9; five changed, one of them new; three edits of source since the tests
passed. No recorded text: the files hold numbered lines.

    scripts/files-session.py out/                 # out/project (one commit, then the changes) and out/session.jsonl
    scripts/files-session.py --passed-test        # to stdout: a passed test run after it, to append

scripts/pane_e2e.py files shows it in a real pane; src/files_page.rs builds
the same shape for itself.
"""
import json
import os
import subprocess
import sys
from pathlib import Path

TURNS = 9
# Lines added and removed in the session; the one without a commit is new.
CHANGED = {"src/state.rs": (142, 38), "src/hooks.rs": (88, 51), "tests/hooks.rs": (120, 0), "docs/hooks.md": (14, 2), "src/main.rs": (9, 4)}
NEW = "tests/hooks.rs"
ONCE = ["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs", "Cargo.toml", "README.md", "src/lib.rs"]


def ts(turn, sec):
    return f"2026-01-01T10:{turn:02}:{sec:02}.000Z"


def assistant(at, name, content, usage, stop=None):
    message = {"id": name, "model": "claude-opus-5", "content": content, "usage": usage}
    if stop:
        message["stop_reason"] = stop
    return {"type": "assistant", "timestamp": at, "message": message}


def tool(turn, n, name, given, result, detail=None):
    at, call = ts(turn, 10 + n), f"t{turn}-{n}"
    yield assistant(at, call, [{"type": "tool_use", "id": call, "name": name, "input": given}], {"output_tokens": 1})
    block = {"type": "tool_result", "tool_use_id": call, "content": result}
    yield {"type": "user", "timestamp": at, "message": {"role": "user", "content": [block]}, **({"toolUseResult": detail} if detail else {})}


def tests(turn, n):
    out = "3 passed, 0 failed"
    return tool(turn, n, "Bash", {"command": "cargo test"}, out, {"stdout": out, "stderr": "", "interrupted": False})


def calls(turn):
    """What Claude did in a turn: `(tool, file, tokens of the result)`."""
    if turn == 1:
        often = ["src/hooks.rs", "src/hooks.rs", "docs/metrics.md", "src/tail.rs"]
        return [("Read", f, 900) for f in often] + [("Read", f, 300) for f in ONCE[:5]]
    if turn == 2:
        return [("Edit", f, 10) for f in ("src/state.rs", "docs/hooks.md", "src/main.rs")] + [("Read", "src/a.rs", 300)]
    if 4 <= turn <= 8:
        out = [("Read", "src/state.rs", 1200)]
        if turn < 6:
            out += [("Read", f, 900) for f in ("docs/metrics.md", "src/tail.rs", "src/hooks.rs")]
        if turn == 6:
            out += [("Read", f, 300) for f in ("src/main.rs", *ONCE[5:])]
        return out
    if turn == 9:
        return [("Read", "src/state.rs", 22_000), ("Edit", "src/hooks.rs", 10), ("Edit", "docs/hooks.md", 10), ("Write", NEW, 10), ("Edit", "src/main.rs", 10)]
    return []


def session(project):
    for turn in range(1, TURNS + 1):
        yield {"type": "user", "timestamp": ts(turn, 0), "cwd": str(project), "promptSource": "typed", "message": {"role": "user", "content": "go"}}
        for n, (name, file, tokens) in enumerate(calls(turn)):
            path = str(project / file)
            given = {"file_path": path}
            detail = None
            if name == "Edit":
                given.update(old_string="a", new_string="b")
                detail = {"filePath": path, "oldString": "a", "newString": "b", "originalFile": "a", "structuredPatch": []}
            if name == "Write":
                given["content"] = "x"
                detail = {"type": "create", "filePath": path, "content": "x", "originalFile": None, "structuredPatch": []}
            yield from tool(turn, n, name, given, "x" * (tokens * 4), detail)
        if turn == 3:
            yield from tests(turn, 0)
        usage = {"input_tokens": 5, "cache_creation_input_tokens": 500, "cache_read_input_tokens": 50_000, "output_tokens": 10}
        yield assistant(ts(turn, 50), f"r{turn}", [{"type": "text", "text": "ok"}], usage, "end_turn")
        yield {"type": "system", "subtype": "turn_duration", "timestamp": ts(turn, 51), "durationMs": 51_000}


def repository(project):
    """One commit from before the session, then its changes, uncommitted."""
    when = "2026-01-01T09:00:00Z"
    env = {**os.environ, "GIT_AUTHOR_DATE": when, "GIT_COMMITTER_DATE": when}

    def git(*args):
        who = ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"]
        subprocess.run(["git", "-C", str(project), *who, *args], check=True, env=env)

    def write(name, lines):
        path = project / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("".join(f"{x}\n" for x in lines))

    project.mkdir(parents=True)
    git("init", "-q")
    old = [f"old {n}" for n in range(200)]
    for name in [*CHANGED, "docs/metrics.md", "src/tail.rs", *ONCE]:
        if name != NEW:
            write(name, old)
    git("add", "-A")
    git("commit", "-q", "-m", "before the session")
    for name, (added, removed) in CHANGED.items():
        write(name, ([] if name == NEW else old[removed:]) + [f"new {n}" for n in range(added)])


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    if sys.argv[1] == "--passed-test":
        for line in tests(TURNS, 45):
            print(json.dumps(line))
        return
    out = Path(sys.argv[1]).resolve()
    repository(out / "project")
    with (out / "session.jsonl").open("w") as f:
        for line in session(out / "project"):
            f.write(json.dumps(line) + "\n")


if __name__ == "__main__":
    main()
