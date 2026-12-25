#!/usr/bin/env python3
"""A made-up session as the Events page (#92) was drawn: 128 tool calls in 14
turns. In turn 11 `cargo test` failed at 14:04 and a helper at 14:05, in turn
12 the tests passed at 14:15 and a commit followed at 14:16, and in turn 13
auto mode blocked a `git push` at 14:19. No recorded text.

    scripts/events-session.py session.jsonl       # the session
    scripts/events-session.py --pushed            # to stdout: a push that worked after it, to append
    scripts/events-session.py --fails 28          # to stdout: 28 test runs that failed after it, to append

scripts/pane_e2e.py events shows it in a real pane, tests/query_events.rs reads
it with `cctop query`; src/events_page.rs builds the same shape for itself.
"""
import json
import sys
from pathlib import Path

PROJECT = "/p"
# The calls of each turn, and the minute after 13:00 at which it began.
TURNS = [(4, 2), (6, 5), (9, 9), (7, 14), (11, 20), (8, 26), (10, 31), (9, 38), (12, 45), (6, 53), (13, 58), (11, 71), (12, 77), (10, 80)]
# How many of a turn's calls are its news.
NEWS = {11: 2, 12: 2, 13: 1}
HELPER = "a1b2c3d4e5f6a7b8c"


def ts(minute, sec):
    s = minute * 60 + sec
    return f"2026-01-01T{13 + s // 3600:02}:{s // 60 % 60:02}:{s % 60:02}.000Z"


def assistant(at, name, content, usage, stop=None):
    message = {"id": name, "model": "claude-opus-5", "content": content, "usage": usage}
    if stop:
        message["stop_reason"] = stop
    return {"type": "assistant", "timestamp": at, "message": message}


def tool(at, call, name, given, result, is_error=False, **more):
    yield assistant(at, call, [{"type": "tool_use", "id": call, "name": name, "input": given}], {"output_tokens": 1})
    block = {"type": "tool_result", "tool_use_id": call, "content": result, **({"is_error": True} if is_error else {})}
    yield {"type": "user", "timestamp": at, "message": {"role": "user", "content": [block]}, **more}


def bash(at, call, command, out, is_error=False, **more):
    return tool(at, call, "Bash", {"command": command}, out, is_error, toolUseResult={"stdout": out, "stderr": "", "interrupted": False, **more})


def helper_failed(at):
    said = f"<task-notification><task-id>{HELPER}</task-id><status>failed</status><summary>s</summary></task-notification>"
    return {"type": "queue-operation", "operation": "enqueue", "timestamp": at, "content": said}


def news(turn):
    if turn == 11:
        started = {"isAsync": True, "status": "async_launched", "agentId": HELPER}
        yield from tool(ts(63, 0), "helper", "Agent", {"description": "tests", "prompt": "go"}, "started", toolUseResult=started)
        yield from bash(ts(64, 10), "failed", "cargo test", "test result: FAILED. 1 passed; 2 failed", is_error=True)
        yield helper_failed(ts(65, 20))
    if turn == 12:
        yield from bash(ts(75, 10), "passed", "cargo test", "test result: ok. 3 passed; 0 failed")
        commit = {"commit": {"sha": "abc1234", "kind": "committed", "branch": "main"}}
        yield from bash(ts(76, 5), "commit", "git commit -m x", "1 file changed", gitOperation=commit)
    if turn == 13:
        yield from tool(ts(79, 30), "denied", "Bash", {"command": "git push"}, "blocked", is_error=True, toolDenialKind="automode-blocked")


def session():
    for turn, (calls, minute) in enumerate(TURNS, 1):
        yield {"type": "user", "timestamp": ts(minute, 0), "cwd": PROJECT, "promptSource": "typed", "message": {"role": "user", "content": "go"}}
        for n in range(calls - NEWS.get(turn, 0)):
            yield from tool(ts(minute, 5 + n), f"t{turn}-{n}", "Read", {"file_path": f"{PROJECT}/src/part{n % 7}.rs"}, "fn main() {}")
        yield from news(turn)
        end = TURNS[turn][1] * 60 - 5 if turn < len(TURNS) else minute * 60 + 55
        usage = {"input_tokens": 5, "cache_creation_input_tokens": 500, "cache_read_input_tokens": 50_000, "output_tokens": 10}
        yield assistant(ts(0, end), f"r{turn}", [{"type": "text", "text": "ok"}], usage, "end_turn")
        yield {"type": "system", "subtype": "turn_duration", "timestamp": ts(0, end), "durationMs": (end - minute * 60) * 1000}


def main():
    given = sys.argv[1:]
    if given == ["--pushed"]:
        lines = bash(ts(82, 0), "pushed", "git push", "done")
    elif len(given) == 2 and given[0] == "--fails":
        lines = (x for n in range(int(given[1])) for x in bash(ts(83, n), f"again-{n}", "npm test", "Exit code 1", is_error=True))
    elif len(given) == 1 and not given[0].startswith("-"):
        Path(given[0]).write_text("".join(json.dumps(x) + "\n" for x in session()))
        return
    else:
        raise SystemExit(__doc__)
    for line in lines:
        print(json.dumps(line))


if __name__ == "__main__":
    main()
