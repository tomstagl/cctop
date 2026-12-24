#!/usr/bin/env python3
"""A made-up session as the Agents page (#90) was drawn: 14 turns with a helper
that finished in turn 5, one that failed in turn 11 and one that runs since
turn 14; the tests passed in turn 12; a team of three; a workflow in its second
step; `npm run dev` in the background since turn 6; a server that needs a login.
Every text is made up, every name is one of the drawing's.

    scripts/agents-session.py session.jsonl                  # the session and its folder session/, as if now were its last moment
    scripts/agents-session.py session.jsonl --at 1767265934000   # its last moment, epoch ms
    scripts/agents-session.py --reviewed session.jsonl       # appends what ends the running helper, there and in its own transcript

scripts/pane_e2e.py agents shows it in a real pane, tests/query_agents.rs reads
it with `cctop query`; src/agents_page.rs builds the same shape for itself.
"""
import argparse
import json
import time
from datetime import datetime, timezone
from pathlib import Path

LEAD = "a6e27000-0000-4000-8000-000000000000"
TEAM = f"session-{LEAD[:8]}"
RUN = "wf_0b17d000-001"
MODEL = "claude-opus-5-5"
# USD per output token, all a made-up response costs besides a small prompt.
PRICES = {"claude-opus-5-5": 20e-6, "claude-sonnet-5-5": 10e-6, "claude-haiku-5-5": 0.5e-6}
CACHED = {"claude-opus-5-5": 0.2e-6, "claude-sonnet-5-5": 0.1e-6, "claude-haiku-5-5": 0.01e-6}
# What each turn cost, its helpers with it.
COSTS = [0.46, 0.52, 0.61, 0.58, 0.84, 0.71, 0.93, 1.02, 1.10, 0.88, 1.36, 1.52, 1.96, 2.33]
# Turn, id, call, name, seconds, USD, how it ended.
HELPERS = [
    (5, "a0000000000000005", "toolu_helper5", "Explore the parser", 70, 0.18, "completed"),
    (11, "a0000000000000011", "toolu_helper11", "Run the test suite", 202, 0.36, "failed"),
    (14, "a0000000000000014", "toolu_helper14", "Review the diff", 124, 0.41, None),
]
MATES = [("parser", "claude-sonnet-5-5", 212_000, 1.85), ("tests", "claude-haiku-5-5", 88_000, 0.22), ("review", "claude-opus-5-5", 64_000, 0.93)]
TURN_S = 300
# The last moment: this far into the last turn.
NOW_S = 134


class Clock:
    def __init__(self, at_ms):
        self.zero = at_ms - (len(COSTS) * TURN_S + NOW_S) * 1000

    def ms(self, turn, sec):
        return self.zero + (turn * TURN_S + sec) * 1000

    def __call__(self, turn, sec):
        return iso(self.ms(turn, sec))


def iso(ms):
    return datetime.fromtimestamp(ms / 1000, timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.") + f"{ms % 1000:03}Z"


def worth(at, name, model, context, usd, content, stop):
    """A response that costs `usd` with `context` tokens in its prompt."""
    output = max(0, round((usd - context * CACHED[model]) / PRICES[model]))
    usage = {"cache_read_input_tokens": context, "output_tokens": output}
    return {"type": "assistant", "timestamp": at, "message": {"id": name, "model": model, "content": content, "stop_reason": stop, "usage": usage}}


def says(at, name, model, context, usd):
    return worth(at, name, model, context, usd, [{"type": "text", "text": "ok"}], "end_turn")


def calls(at, name, tool, given, model=MODEL, context=0, usd=0.0):
    return worth(at, name, model, context, usd, [{"type": "tool_use", "id": name, "name": tool, "input": given}], "tool_use")


def result(at, name, text, **more):
    return {"type": "user", "timestamp": at, "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": name, "content": text}]}, **more}


def prompt(at, text="go", **more):
    return {"type": "user", "timestamp": at, "promptSource": "typed", "message": {"role": "user", "content": text}, **more}


def notification(at, task, call, status, ms):
    text = (f"<task-notification><task-id>{task}</task-id><tool-use-id>{call}</tool-use-id><status>{status}</status><summary>s</summary>"
            f"<result>done</result><usage><duration_ms>{ms}</duration_ms></usage></task-notification>")
    return {"type": "queue-operation", "operation": "enqueue", "timestamp": at, "content": text}


def lead(at):
    for turn, usd in enumerate(COSTS, 1):
        own = usd
        yield prompt(at(turn, 0), cwd="/p", sessionId=LEAD)
        if turn == 1:
            yield {"type": "attachment", "timestamp": at(1, 1), "attachment": {"type": "deferred_tools_delta", "addedNames": [], "removedNames": [], "pendingMcpServers": [], "failedMcpServers": [], "needsAuthMcpServers": ["playwright"]}}
            for i, (name, model, _, _) in enumerate(MATES):
                call = f"toolu_mate{i}"
                yield calls(at(1, 2 + i), call, "Agent", {"description": name, "prompt": "go", "name": name})
                yield result(at(1, 3 + i), call, "started", toolUseResult={"status": "teammate_spawned", "agent_id": f"{name}@{TEAM}", "agent_type": "general-purpose", "model": model, "name": name, "team_name": TEAM})
        if turn == 6:
            yield calls(at(6, 74), "toolu_dev", "Bash", {"command": "npm run dev", "run_in_background": True})
            yield result(at(6, 74), "toolu_dev", "started", toolUseResult={"stdout": "", "stderr": "", "interrupted": False, "backgroundTaskId": "bdev00001"})
        if turn == 12:
            out = "test result: ok. 3 passed; 0 failed"
            yield calls(at(12, 45), "toolu_test", "Bash", {"command": "cargo test"})
            yield result(at(12, 47), "toolu_test", out, toolUseResult={"stdout": out, "stderr": "", "interrupted": False})
        if turn == 14:
            yield calls(at(14, 5), "toolu_flow", "Workflow", {"scriptPath": "/p/build.js"})
            yield result(at(14, 6), "toolu_flow", "started", toolUseResult={"status": "async_launched", "taskId": "wbuild001", "taskType": "workflow", "workflowName": "build ticket", "runId": RUN})
        for t, agent, call, name, seconds, cost, ended in HELPERS:
            if t != turn:
                continue
            own -= cost
            yield calls(at(t, 9), call, "Agent", {"description": name, "prompt": "go", "subagent_type": "Explore"})
            # Claude waits for the last one: its call has no result yet.
            if ended:
                yield result(at(t, 10), call, "started", toolUseResult={"status": "async_launched", "isAsync": True, "agentId": agent})
                yield notification(at(t, 10 + seconds), agent, call, ended, seconds * 1000)
        if turn < len(COSTS):
            yield says(at(turn, 250), f"r{turn}", MODEL, 1000, own)
            yield {"type": "system", "subtype": "turn_duration", "timestamp": at(turn, 251), "durationMs": 251_000}
        else:
            yield calls(at(turn, 8), f"r{turn}", "TodoWrite", {}, context=1000, usd=own)
            yield result(at(turn, 8), f"r{turn}", "ok")


def write(path, lines):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("".join(json.dumps(line) + "\n" for line in lines))


def agent(folder, name, meta, lines):
    write(folder / f"agent-{name}.jsonl", lines)
    (folder / f"agent-{name}.meta.json").write_text(json.dumps(meta))


def session(path, at_ms):
    at = Clock(at_ms)
    write(path, lead(at))
    subagents = path.with_suffix("") / "subagents"
    for turn, name, call, what, seconds, usd, ended in HELPERS:
        end = at(turn, 10 + (seconds if ended else seconds // 2))
        last = says(end, "x", MODEL, 1000, usd) if ended else calls(end, "x", "Bash", {}, context=1000, usd=usd)
        agent(subagents, name, {"agentType": "Explore", "description": what, "toolUseId": call, "spawnDepth": 1}, [prompt(at(turn, 10)), last])
    flow = subagents / "workflows" / RUN
    last = len(COSTS)
    for name, usd, line in (("b0000000000000001", 0.70, says), ("b0000000000000002", 0.50, None)):
        when = at(last, 40 if line else NOW_S)
        agent(flow, name, {"agentType": "workflow-subagent"}, [prompt(at(last, 7)), says(when, "x", MODEL, 1000, usd) if line else calls(when, "x", "Bash", {}, context=1000, usd=usd)])
    write(flow / "journal.jsonl", [
        {"type": "launched"},
        {"type": "started", "agentId": "b0000000000000001", "label": "build", "phase": "Build"},
        {"type": "result", "agentId": "b0000000000000001"},
        {"type": "started", "agentId": "b0000000000000002", "label": "verify", "phase": "Verify"},
    ])
    for i, (name, model, context, usd) in enumerate(MATES):
        own = f"a6e2700{i + 1}-0000-4000-8000-000000000000"
        who = {"sessionId": own, "teamName": TEAM, "agentName": name}
        lines = [prompt(at(1, 10 + i), **who)]
        if name == "review":
            lines.append({**says(at(last, 60), "x", model, context, usd), **who})
            lines.append({"type": "cost-state", "sessionId": own, "totalCostUSD": usd, "startTime": at.ms(1, 10), "modelUsage": {}})
        else:
            # At work: a call without its result.
            lines.append({**calls(at(last, NOW_S), "x", "Bash", {}, model, context, usd), **who})
        write(path.with_suffix("") / "teammates" / f"{own}.jsonl", lines)


def reviewed(path):
    """What ends the running helper: its last answer, and the result Claude waited for."""
    _, name, call, _, _, _, _ = HELPERS[-1]
    now = int(time.time() * 1000)
    with (path.with_suffix("") / "subagents" / f"agent-{name}.jsonl").open("a") as f:
        f.write(json.dumps(result(iso(now), "x", "ok")) + "\n")
        f.write(json.dumps(says(iso(now), "y", MODEL, 1000, 0.01)) + "\n")
    done = {"status": "completed", "agentId": name, "content": [{"type": "text", "text": "ok"}], "totalToolUseCount": 1, "usage": {"output_tokens": 1}}
    with path.open("a") as f:
        f.write(json.dumps(result(iso(now), call, "ok", toolUseResult=done)) + "\n")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("session", type=Path)
    p.add_argument("--at", type=int, default=None, help="the session's last moment, epoch ms (now)")
    p.add_argument("--reviewed", action="store_true", help="append the end of the running helper instead")
    a = p.parse_args()
    if a.reviewed:
        reviewed(a.session)
    else:
        session(a.session, a.at or int(time.time() * 1000))


if __name__ == "__main__":
    main()
