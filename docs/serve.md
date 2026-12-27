# `cctop serve`

The pane's engine (#76): one process per open pane that keeps the session
loaded and answers the [`cctop query`](query.md) verbs over its own stdin and
stdout, sending only what changed. Before it, the pane started one
`cctop query round` every 2 s while a turn ran and every 10 s while idle, and
each of them read the whole transcript again: on an 80 MB session that was
about a second of CPU per round, and the pane's figures lagged by several
seconds.

```
cctop serve --session <id|name|pid|fixture.jsonl> [--surface pane]
```

It is a reader like every `cctop query`: it never writes the advisor file and
takes no lock. A snooze stays a `cctop query coach --snooze` process, and the
pane then asks the engine for the coach in full. The answers are those of
`cctop query` for the same point in time, verb by verb, because both run
`query::answer_round` over a state that `load::Kept` keeps between calls (the
reader `cctop mcp` keeps too); `tests/serve.rs` compares the two on every
fixture and while a live session grows.

## The protocol

One JSON object per line in each direction, ASCII only: every character above
0x7F is written as `\uXXXX`, so a piece of output can never split a character.

From the engine:

| line | when |
|---|---|
| `{"kind":"hello","schema":1,"version":"0.12.0","verbs":[…],"draws":["cells","png"],"palettes":["dark","light"]}` | at once, before any load |
| `{"kind":"round","seq":n,"ms":t,"answers":{verb: answer},"errors":{verb: text},"answered":[verb, …],"pictures":{key: drawing or null},"drawnFor":{"columns":n,"cell":c,"palette":p,"body":b}}` | an answer or a picture changed, an error appeared or cleared, a `poll`, or a beat |
| `{"kind":"failed","seq":n,"ms":t,"error":"…"}` | the session cannot be loaded (it keeps trying at its cadence) |

`answers` holds only the verbs whose answer differs from the one last sent;
`answered` names every verb that answered in this round. `ms` is how long the
round took. A beat is a `round` with no answers, sent when nothing else was
for 10 s while the pane is shown, so the pane knows the engine is there.
`draws` says the engine draws the overview's charts (see Charts below); an
engine without it does not, and its rounds carry no `pictures`. `palettes` are
the ones it draws in; the pane has its `charts.wasm` draw for an engine that
does not name both, as one that draws in dark only does not.

From the pane:

| line | meaning |
|---|---|
| `{"want":{"verbs":[…],"maxTurns":n,"busy":b,"shown":s,"columns":n or null,"cell":{"w":px,"h":px} or null,"frames":n,"palette":"dark" or "light","body":null or "context", "cache", "cost", "tools", "coach"}}` | what to compute and how often, and what to draw; sent when any of it changed |
| `{"poll":{"verbs":[…] or null,"fresh":b}}` | compute now (null: every wanted verb); `fresh` forgets what was sent, so those verbs come in full |
| `{"lease":true}` | every heartbeat (10 s), shown or hidden |

These are verbs, numbers and booleans (and a cell's pixels and a palette's name): no session text goes through what
other mods can see. The session key goes on argv, as it does for
`cctop query`. A line the engine cannot read is logged by its length (never
its text) and counts as a lease.

## Charts

With `columns` in the want (the pane's body width, 1 to 1024, sent only
while the Overview or the Coach page shows; null or absent: none),
the engine draws every chart of the screen that is open at the box the pane
gives it at that width: the Overview page's four (`body` null or absent), the
charts behind one of them, or the Coach page's (`body` `coach`; any other name
makes a want line that is not read, so the pane names `coach` only to a
`cctop` whose coach answer has a `page`). They are the same boxes `cctop query
overview --columns N [--body B]` and `cctop query coach --columns N --body
coach` draw at (`src/pane_draw.rs`, pinned against the pane's own `pageJobs`,
`pictureJobs`, `coachJobs` and `imagePlan` by `tests/pane/fixtures/pane-boxes.json`). With `cell` (the
cell's pixels, sent only when the pane draws pictures, 1 to 64 a side as
charts.wasm takes them; a want line with any other cell is not read and
counts as a lease) the boxes the pane's
image plan picks come as PNGs at that cell, the rest as cells; without it
every box comes as cells. A chart is drawn again only when its spec, its box,
the cell or the palette moved. `palette` (absent: `dark`) is the background
the pane sits on; any other word makes a want line that is not read.

The drawings travel beside the answer, never in it: the overview's and the
coach's answers from the engine carry no `drawn` or `bar_drawn`, so a new
drawing does not make their text differ. A round's `pictures` holds only the keys
(`page-<id>`, `chart-<id>`, `chart-<id>-bar`, `coach-<id>`) whose drawing differs from the one last
sent: `{key, cols, rows, palette, cells}` (base64 of little-endian u32 triplets, as
the pane's Raster takes them) or `{key, cols, rows, palette, png, cell}`; `null` when
the box is gone. `drawnFor` is the `{columns, cell, palette, body}` they were drawn for;
the pane draws nothing new until it matches its own width, cell, palette and body, and the
bundled `charts.wasm` draws only a box the engine did not draw, or every box
when no engine that `draws` runs.

`frames` (0 to 8; the pane sends 5 where its charts may move, else 0; #80) asks for in-between frames:
a cells drawing that changed while its box and its shape (kind, series, x
values, markers) held then carries `frames`, the `n - 1` cells between the
old and the new one, `y` and the y axis eased linearly. The last step is
`cells` itself. Frames go out once, with the change they lead to: a drawing
sent again (a fresh poll, a chart wanted again) has none, since the pane would
play an old motion. A `want` that changes only `frames` sends no picture.

The engine's PNGs are deflated harder than the wasm's (`encode_png_small`:
the Balanced level without filters, the fast one when the data does not
compress): on fixture B at 16 × 32 px a cell, 557,273 B → 12,648 B at 140
columns and 744,832 B → 13,074 B at 190, 4.2 and 5.4 ms against 2.6 and 3.4
ms (release build).

**What a full redraw costs Claude Code** (`pane_e2e.py redraw`: one pane at
140 columns on fixture B, six resizes between 180 and 140 columns with Tools
shown, then six with the Overview shown; the difference over six is what the
plugin spends drawing every chart again). Measured 2026-12-22 on the same
Intel Core i7-9750H Mac (macOS 26.7), release builds, Claude Code 2.1.354:

| charts | base (`charts.wasm` draws), engine | base, polling | #77, engine | #77, polling (`--columns`) |
|---|---|---|---|---|
| cells | 0.237 s | 0.298 s | 0.072 s (wasm=0) | 0.130 s (wasm=0) |
| pictures | 1.348 s | 1.372 s | 0.073 s (wasm=0) | 1.465 s (wasm=18: polling, the pictures are still the wasm's) |

The base is the branch before #77 (`c765ba8`); `wasm=` is the sum of the
pane's `cctop: charts pass` trace (`CCTOP_PANE_TRACE=1`) over the run.
`pane_e2e.py check` fails a cell-mode or engine layout whose trace shows a
wasm call, and an older `cctop` (no `--columns` or no `--palette`) whose trace shows none.

## When it computes

Shown: every 2 s while the pane says busy, every 10 s otherwise, and as soon
as the transcript grew (one `stat` every 250 ms). Two computations are at
least `max(1 s, 4 × the last one's duration)` apart and at most a minute;
the first, the full load, does not count, so a line written just after the
pane opens waits 1 s at most. Lines appended while a round runs count as
growth. Hidden (`shown: false`): never on its own. It answers a `poll`,
which the pane sends at a main turn's end for the coach and the summary;
the want with `shown: true` makes it answer the moment the pane is shown
again.

## When it exits

Exit code 0, with one line on stderr naming why:

| stderr | cause |
|---|---|
| `cctop serve: stdin closed` | the pane closed, or the read failed |
| `cctop serve: stdout broken` | a write failed (`SIGPIPE` is ignored, so a closed pipe is a write error) |
| `cctop serve: its parent is gone` | its parent pid changed (checked at least every 250 ms): a force-killed Claude Code whose pipe another process still holds |
| `cctop serve: lease expired` | no line for 60 s, counted from the end of a round (leases sent during one wait in line): six missed heartbeats, as after a reload whose old copy stopped while the host kept its child |

## The fallback

The pane polls with `cctop query round` as before when:

- `$.process.open` is missing (Claude Code before 2.1.337; the first call is a
  `TypeError`),
- `CCTOP_PANE_ENGINE=off` is in Claude Code's environment,
- the child exits or its read fails before `hello` (a `cctop` without `serve`
  exits 2 at once),
- no `hello` comes within 10 s.

If the engine exits after `hello`, the pane polls for the rest of that open
and logs one line to the debug log; the next open tries the engine again. The
marker's `feed` says which runs (`{"kind":"engine"}` or
`{"kind":"poll","why":"off"|"no process.open"|"no serve"|"no hello"|"exited"}`),
and `cctop pane status` prints it: `data from one cctop serve process`, or
`data polled with cctop query (…)`.

The pane follows the session as before: a new id at a turn's start, or one
read at the next interval while idle or when the pane is shown again
(`/resume`, `/branch`, `/rewind`, also picked while the pane was hidden),
closes the engine and opens one for the new id. A hot reload of the plugin
ends the old copy's engine (the host closes its children, the lease covers a
host that does not) and the restored pane opens a new one.

## What it costs

Measured 2026-12-22 on an Intel Core i7-9750H Mac (macOS 26.7), release build of the
`fluid-0.12.0` branch, Claude Code 2.1.354 in the harness
(`scripts/pane_e2e.py`). `big.jsonl` is fixture B repeated 50 times (83 MB).

**Update latency in the real pane** (`pane_e2e.py engine`: 20 lines appended,
five times, until the screen changes):

| session | engine | polling (base build, no `serve`) |
|---|---|---|
| fixture B | 233–454 ms | — |
| big.jsonl (83 MB) | 166–387 ms, 0 timeout lines | 2,833–8,676 ms, 0 timeout lines |

**Memory and CPU** (the engine alone, `HOME` in a temporary folder; all 14
verbs wanted; `pane_e2e.py memory --session <file>`, which prints one row and
fails on a session with fewer than 50 subagents unless given `--agents 0`):

| session | first round | RSS after it | RSS after 30 fresh polls | peak | CPU, 60 s shown and idle | `query round` × 6 (the polled minute) |
|---|---|---|---|---|---|---|
| fixture B | 173 ms | 12.6 MB | 22.8 MB | 23.8 MB | 0.09 s | 0.36 s, peak 12.1 MB each |
| fixture W (210 subagents) | 265 ms | 24.2 MB | 40.3 MB | 42.7 MB | 0.34 s | 1.02 s, peak 23.9 MB each |
| big.jsonl (83 MB) | 1,024 ms | 23.3 MB | 44.1 MB | 52.7 MB | 0.24 s | 5.34 s, peak 25.0 MB each |

RSS levels off: 300 fresh polls on fixture B end at 30.4 MB, and 120 on
fixture W at 45.1 MB. Hidden behind `/diff` for 60 s, the engine used 0.01 s
of CPU (`pane_e2e.py hidden`).
