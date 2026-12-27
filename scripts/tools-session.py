#!/usr/bin/env python3
"""A made-up session as the Tools page (#89) was drawn: 14 turns whose tools
added 153k tokens, 14k of them in one read of docs/metrics.md in turn 4, 22k in
one read of src/state.rs in turn 9 and 18k in a test run in turn 11; in turn 13
auto mode blocked a `git push`. No recorded text: every result is numbered
lines.

    scripts/tools-session.py session.jsonl        # the session
    scripts/tools-session.py --pushed             # to stdout: a push that worked after it, to append

scripts/pane_e2e.py tools shows it in a real pane, tests/query_tools.rs reads
it with `cctop query`; src/tools_page.rs builds the same shape for itself.
"""
import json
import sys
from pathlib import Path

PROJECT = "/p"
# What each turn's tools added besides the large results, in tokens.
SMALL = [2500, 5000, 7500, 3000, 10_000, 7500, 10_000, 7500, 7000, 5000, 6500, 10_000, 7500, 10_000]
LARGE = {4: ("Read", "docs/metrics.md", 14_000), 9: ("Read", "src/state.rs", 22_000), 11: ("Bash", "cargo test", 18_000)}
DENIED = 13


def ts(turn, sec):
    return f"2026-01-01T10:{turn:02}:{sec:02}.000Z"


def lines(tokens, last=""):
    """Numbered lines of `tokens` tokens (four characters each), ending with `last`."""
    text = "".join(f"line {n}\n" for n in range(tokens))
    return text[: tokens * 4 - len(last)] + last


def assistant(at, name, content, usage, stop=None):
    message = {"id": name, "model": "claude-opus-5", "content": content, "usage": usage}
    if stop:
        message["stop_reason"] = stop
    return {"type": "assistant", "timestamp": at, "message": message}


def tool(turn, sec, name, given, result, is_error=False, **more):
    at, call = ts(turn, sec), f"t{turn}-{sec}"
    yield assistant(at, call, [{"type": "tool_use", "id": call, "name": name, "input": given}], {"output_tokens": 1})
    block = {"type": "tool_result", "tool_use_id": call, "content": result, **({"is_error": True} if is_error else {})}
    yield {"type": "user", "timestamp": at, "message": {"role": "user", "content": [block]}, **more}


def bash(turn, sec, command, out):
    return tool(turn, sec, "Bash", {"command": command}, out, toolUseResult={"stdout": out, "stderr": "", "interrupted": False})


def session():
    files = 0
    for turn, tokens in enumerate(SMALL, 1):
        yield {"type": "user", "timestamp": ts(turn, 0), "cwd": PROJECT, "promptSource": "typed", "message": {"role": "user", "content": "go"}}
        sec = 10
        while tokens > 0:
            part = min(tokens, 2500)
            yield from tool(turn, sec, "Read", {"file_path": f"{PROJECT}/src/part{files % 7}.rs"}, lines(part))
            tokens, files, sec = tokens - part, files + 1, sec + 1
        if turn in LARGE:
            name, what, tokens = LARGE[turn]
            if name == "Read":
                yield from tool(turn, 40, name, {"file_path": f"{PROJECT}/{what}"}, lines(tokens))
            else:
                yield from bash(turn, 40, what, lines(tokens, "\ntest result: ok. 3 passed; 0 failed"))
        if turn == DENIED:
            yield from tool(turn, 45, "Bash", {"command": "git push"}, "blocked", is_error=True, toolDenialKind="automode-blocked")
        usage = {"input_tokens": 5, "cache_creation_input_tokens": 500, "cache_read_input_tokens": 50_000, "output_tokens": 10}
        yield assistant(ts(turn, 50), f"r{turn}", [{"type": "text", "text": "ok"}], usage, "end_turn")
        yield {"type": "system", "subtype": "turn_duration", "timestamp": ts(turn, 51), "durationMs": 51_000}


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    if sys.argv[1] == "--pushed":
        for line in bash(len(SMALL), 55, "git push", "done"):
            print(json.dumps(line))
        return
    with Path(sys.argv[1]).open("w") as f:
        for line in session():
            f.write(json.dumps(line) + "\n")


if __name__ == "__main__":
    main()
