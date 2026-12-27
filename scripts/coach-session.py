#!/usr/bin/env python3
"""A made-up session whose tip is to start fresh (#88): 14 finished turns of
ten calls each on a context that grows to 412k tokens, a failed test run in
turn 11, a passed one in turn 12, three edits in turn 13. No recorded text.

    scripts/coach-session.py out.jsonl            # the session
    scripts/coach-session.py --passed-test        # to stdout: a passed run after it, to append

scripts/pane-fixtures.sh makes tests/pane/fixtures/coach-fresh.json from it,
scripts/pane_e2e.py coach shows it in a real pane; tests/pane_boxes.rs and
src/coach_page.rs build the same shape for themselves.
"""
import json
import sys

TURNS = 14


def ts(turn, sec):
    m = (turn - 1) * 2 + sec // 60
    return f"2026-01-01T{10 + m // 60:02}:{m % 60:02}:{sec % 60:02}.000Z"


def assistant(at, name, content, usage, stop=None):
    message = {"id": name, "model": "claude-opus-5", "content": content, "usage": usage}
    if stop:
        message["stop_reason"] = stop
    return {"type": "assistant", "timestamp": at, "message": message}


def tool(at, name, tool_name, given, stdout, result=None):
    use = {"type": "tool_use", "id": name, "name": tool_name, "input": given}
    yield assistant(at, name, [use], {"output_tokens": 1})
    block = {"type": "tool_result", "tool_use_id": name, "content": stdout}
    yield {"type": "user", "timestamp": at, "message": {"role": "user", "content": [block]}, **(result or {})}


def tests(at, name, stdout):
    result = {"toolUseResult": {"stdout": stdout, "stderr": "", "interrupted": False}}
    return tool(at, name, "Bash", {"command": "cargo test"}, stdout, result)


def session():
    for t in range(1, TURNS + 1):
        context = 50_000 + 362_000 * (t - 1) ** 2 // (TURNS - 1) ** 2
        yield {"type": "user", "timestamp": ts(t, 0), "promptSource": "typed", "message": {"role": "user", "content": "go"}}
        if t == 11:
            yield from tests(ts(t, 10), "failed", "1 passed, 2 failed")
        if t == 12:
            yield from tests(ts(t, 10), "passed", "3 passed, 0 failed")
        if t == 13:
            for i in range(3):
                yield from tool(ts(t, 10 + i), f"edit{i}", "Edit", {"file_path": "/p/src/a.rs", "old_string": "a", "new_string": "b"}, "ok")
        for k in range(10):
            usage = {"input_tokens": 5, "cache_creation_input_tokens": 500, "cache_read_input_tokens": context - 505, "output_tokens": 10}
            yield assistant(ts(t, 40 + k), f"r{t}-{k}", [{"type": "text", "text": "ok"}], usage, "end_turn")
        yield {"type": "system", "subtype": "turn_duration", "timestamp": ts(t, 50), "durationMs": 50_000}


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    if sys.argv[1] == "--passed-test":
        out, lines = sys.stdout, tests(ts(TURNS, 55), "again", "3 passed, 0 failed")
    else:
        out, lines = open(sys.argv[1], "w"), session()
    with out:
        for line in lines:
            out.write(json.dumps(line) + "\n")


if __name__ == "__main__":
    main()
