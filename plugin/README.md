# cctop plugin for Claude Code

Two skills, plus a docked pane on builds with function hooks:

- **`/cctop`** — on a build with function hooks enabled, opens the dashboard
  in a pane docked inside Claude Code itself. Otherwise opens it in a
  right-hand pane of the current terminal (tmux, zellij, WezTerm, Kitty,
  iTerm2, Ghostty) via `cctop split`. Offers `cctop install` once.
- **`cctop-insights`** — lets the session answer questions like "why is my
  cache hit ratio low?" or "what is filling my context?" by running
  `cctop query …` and reading the numbers.

## Install

The binary first:

```
brew install tomstagl/tap/cctop     # currently v0.12.0; or: cargo install --locked --git https://github.com/tomstagl/cctop cctop-tui
```

Then the plugin, from a local checkout or the marketplace entry:

```
claude plugin add /path/to/cctop/plugin
# or, once published:
claude plugin add tomstagl/cctop
```

Restart Claude Code (or `/reload-plugins`) and type `/cctop`.

### Claude Code versions

The pane needs function hooks, which shipped in Claude Code **2.1.269**.
Each plugin release is built against one Claude Code version — the
`TESTED_WITH` the header's `hooks …` light shows — and runs on the releases
between the last contract change and the next one:

| plugin | tested with | runs on |
|---|---|---|
| 0.2.0 – 0.4.0 | 2.1.269 / 2.1.270 | 2.1.269 – 2.1.270 only (`$.clock.now()` became a Promise in 2.1.271, issue #3) |
| 0.4.1 – 0.7.0 | 2.1.272 / 2.1.273 | 2.1.269 and later, as far as CI has seen (the module awaits every host call) |
| 0.8.0 | 2.1.274 | 2.1.269 – 2.1.274 (`$.agent.register`, `position: "absolute"` on `Box`, a `Markdown` element — additive, nothing the pane calls moved) |
| 0.9.0 | 2.1.278 | 2.1.269 – 2.1.284 (an `Image` element, sub-cell pointer coordinates, `$.ui.panes()` / `$.ui.root()`, `$.prompt.read()`, a budget on `next` and four events, and re-typed `$.fs.read` (a bytes form) and `$.prompt.fill`'s result — additive, nothing the pane calls moved); says so at session start (`cctop: plugin 0.10.0 (hooks contract 2.1.284) loaded; self-check ok`) and writes `testedWith` into the marker, which `cctop pane status` pairs with `claude --version` |
| 0.10.0 | 2.1.284 | 2.1.269 – 2.1.284 (`$.process.spawn`, truncation flags on `$.process.run`'s result, `startedAt` on `$.session.usage()`, and `$.ui.open` resolving whether the pane was placed — additive; the poller's engine facade now takes `run` alone from `$.process`, so the new `spawn` is not required of it); says so at session start (`cctop: plugin 0.10.0 (hooks contract 2.1.284) loaded; self-check ok`) |
| 0.11.0 | 2.1.332 | 2.1.332 and later, as far as CI has seen (the validator type-checks with `noUncheckedIndexedAccess`, and `e.props.placement` gained `widget`, laid out as inline); says so at session start (`cctop: plugin 0.11.0 (hooks contract 2.1.332) loaded; self-check ok`) |
| 0.12.0 | 2.1.332 | 2.1.332 and later, as far as CI has seen (additive: `$.wasm.compile` for the bundled `charts.wasm`, the `Image` and `Raster` elements for the charts, `$.ui.place` for rows placed in the transcript, the `$.ui.open` dialog for the act dialog, and `$.prompt.read` before every `$.prompt.fill`); says so at session start (`cctop: plugin 0.12.0 (hooks contract 2.1.332) loaded; self-check ok`) |
| 0.13.0 | 2.1.337 | 2.1.332 and later, as far as CI has seen (`e.props.placement` gained `full`, a pane seated in the whole window, drawn as docked as the contract asks of an unknown seat; `overflowY` on `Box`, card buttons and `$.process.open` — additive, nothing else the pane calls moved; `/cctop-pane mini` and the prompt surfaces of 0.12.0 are gone); says so at session start (`cctop: plugin 0.13.0 (hooks contract 2.1.337) loaded; self-check ok`) |
| 0.14.0 | 2.1.358 | 2.1.332 and later: loaded and self-checked on 2.1.332, 2.1.337, 2.1.353 and 2.1.358, and type-checked against the 2.1.332 contract on every run (additive: `cellPixels`, the terminal's cell size, among the engine's own state values, `tools` and `from` on `$.model.complete`, `asApp` on `$.mcp.call`, a toast `position` — nothing the pane calls moved); busy, waiting and idle come from the new `session.state` event where Claude Code raises it, and from the main turn's start and end where it does not; says so at session start (`cctop: plugin 0.14.0 (hooks contract 2.1.358) loaded; self-check ok`) |

Function hooks are early access and change between Claude Code releases.
CI checks the contract against the latest release daily
(`scripts/check-contract.sh`), `cctop pane status` pairs the installed
plugin with `claude --version`, and the module says at session start what
it found (see "When the contract moves"). When a release breaks the pane,
the fix is a plugin release; `claude plugin marketplace update cctop &&
claude plugin update cctop@cctop`, then restart Claude Code.

## The pane

With function hooks enabled, `/cctop-pane` docks the dashboard beside the
transcript instead of opening a terminal split. It is drawn the way the
standalone TUI draws it — Console: the header, six cells, the act line, the
rule line and one body, row for row; round frames titled `╭5 Tools ─ 257
calls╮` in the other views, gauges (`▇▇▇▁▁▁`) coloured by band, dim secondary
text — in Claude Code's own theme colours, so it follows light and dark. The
cells, the act line and `0: home` are Claude Code's own clickable chrome: a
plain Button per part, the digit it draws being its hotkey while the pane has
the keys, the whole cell
lit and pressed as one area. It shows the same views as the TUI:

| View | TUI | What it shows |
|---|---|---|
| Coach | `c` | What every turn cost, one tip in a band with why and its prompt, the last cache rebuild and the last test run. Behind `Why?`: the nudge in full (plain name, age, rule id, headline, body, evidence), its fix prompt as a card a click puts in the prompt box, Buttons by action kind and snooze, and `a` (or a press on the headline) while the pane has focus opening the act dialog: the items on the left, the selected one's detail on the right (an allow rule as a settings diff, the exact text, Buttons; a key step such as "Press Esc to stop the turn" first; cctop never stops a turn); "Up next" and the four lights opening in place (context: what fills the window and what put it there) |
| Overview | the dashboard's `1` | The coach's nudge as a band, then context, cost, cache and tools over one row of turns, each with one short sentence; a press on a number opens what is behind it |
| Tools | 5 | Which turn filled the context and with what, what to do about it next time, what is still broken; a press on the last line shows calls, errors, p50/p95 and tokens per tool |
| Agents | 6 | What each turn's helpers cost, who failed or still works, the team, workflow runs, background commands, servers that need you; a press on the last line lists them all with waste, returned tokens and restarts |
| Files | 7 | The file Claude reads over and over and what to ask for, what was read most often, what changed most, the edits no test has seen; a press on a counted line lists every file |
| Events | 8 | When trouble began, what made it good, what is still open and the prompt for it; a press on `All … events` shows the log: tool / hook / permission / compaction / coach / cost |
| Advisor | 9 | What the best tip saves as one large number, your last turn beside one with the tip, the next step and its button; a press on the last line shows every tip with its evidence and what is snoozed |

**The Coach page.** The hill is the cost of each turn, warmer as turns get
dearer and red only when the cost needs watching, on the turns that fit; in a longer session one grey column in front is
the average of the older ones. The large number says how many times the first
column the last turn cost, from twice on. With a tip to start fresh, what a turn
like the last one would cost after `/clear` stands beside it at the same scale;
it is an estimate (`≈`). Under the band: what happens, what it costs, what you
gain. The first button does the one thing the tip asks for: it puts its prompt
or command into an empty prompt box (never sent), copies a rule or a setting, or
opens the agents. `Why?` opens the whole advice, what is next and the four
lights, the limits among them; `0: coach` comes back. Without a tip the button is
`Limits and later tips`, with `◐` or `●` when a light or a queued tip waits there. `◆` is the last cache
rebuild, `✓` and `✗` the test runs, each under its turn. While edits are untested
the whole `Tests` row can be pressed and ends with `›`: it puts "Run `cargo
test` and fix what fails." in the box, with the test command of your session.
In a low terminal the page
gives up blank rows before words. With a `cctop` before 0.12.0 the view is what
is now behind `Why?`.

**The Overview page.** The band is the coach's current tip, and gone
without one. Its buttons do what the tip asks for, as on the Coach page, snooze
it, or open the Coach view. The bars of the cost and the tools turn red only when the
chart's sentence says Watch or Act; a rebuilt turn and a failed call are always red. Below the band every chart has the same
turns, so a turn reads from top to bottom: how full the context was (`•` past
300k), what it cost, whether the cache held, which tools ran (taller = more
calls). A session longer than the row keeps its newest turns and one grey
column in front, the average of the older ones, labelled with how many
(`‹47`). The pointer over a turn, in any chart or on its number, lights that
turn in every chart and shows it in the last line (where charts are pictures,
on kitty and Ghostty, only its number reacts); a press on the number keeps
both, a second press lets go. The names at the charts and in the last lines (`1: Context`,
`4: Cost`, `3: Cache`, `6: Tools`, `2: Limits`, `5: Work`), each with the number
beside it, open what is behind
each: the forecast and the composition, the spend curve, how to avoid each
rebuild. `0: overview` comes back. They are pressed with the pointer, or with
`ctrl+x tab`, `tab` and `enter`, and so are the band's buttons; a digit or a
letter typed into the composer is yours.
With a `cctop` before 0.12.0 the Overview shows the charts it had.

**The Tools page.** A bar a turn: the tokens its tools added. The three largest
results, from 5k tokens on, have another colour in their bar and a line down to
their name and size; below, one line each says how to ask for less next time.
The first button puts that advice into an empty prompt box; it never sends it.
When there are more turns than bars the first bar is grey, the average of the
older turns, and a large result among them says its turn. `✗` is the newest call
that failed or was denied and that nothing has made good since, with a button
that asks for the fix; when in doubt a failure counts as open (`open_failures`
in docs/metrics.md has the rule). The last line ends with `›`: press it for the
table of every tool, `0: tools` comes back. With a `cctop` before 0.12.0 the
view is that table.

**The Agents page.** A bar a turn: what it cost, the part of its helpers in
another colour, a failed one in red at the bottom. Lines lead from the bars to
at most three helpers, failed ones first, with their time and cost; a name too
long to stand beside a line has a row of its own. Every other
one that failed, was stopped or still runs has a row of its own; only finished
ones are counted. Below: the team, whose cost is part of the session total;
workflow runs that go on or had failures (press one for its detail); commands
that still run in the background; servers that need a login, failed to start or
stopped, with a button that puts `/mcp` into an empty prompt box and never sends
it. A group without entries is left out. The last line opens the list of them
all, `0: agents` comes back. With a `cctop` before 0.12.0 the view is that list.

**The Events page.** A bar a turn: its tool calls, those that failed on top, in
one colour when something made them good later and in red when they are still
open; one failed call is always seen, however many there were; a bar too short for
both colours has the red. In a long session
several turns share a bar. Lines lead from the bars to at most three things: what
is open first, then the latest fix and what it made good. The same failure is one
thing with a count, and the rest is counted in one line.
The sentence at the top counts only what is open; when in doubt that is a failure
too many (`open_failures` in docs/metrics.md has the rule). While something is
open the first button puts the prompt for the next step into an empty prompt box;
it never sends it. The other button opens the log with the newest 50 events, a
press on its first row shows earlier ones, `0: events` comes back. Times are UTC,
as in the log. With a `cctop` before 0.12.0 the view is that log.

**The Advisor page.** The large number is what the best tip saves, always an
estimate: dollars at the price of the session's model, tokens where it has no
price or it is less than a cent. A tip that saves time, avoids a hard stop or
saves nothing that can be measured has no number, and its sentences stand there
instead. The bars compare your last turn with one like it with the tip, when each
turn gets cheaper; for a saving that comes once or by the hour the last turn
stands alone. Tip, figure and button are the Coach's while it has a tip. When the Coach has
nothing for this moment and a tip waits, right after a `Snooze` for example, the
Coach says `Nothing to do right now` and this page shows the waiting tip, marked
`later`.
The button puts its prompt into an empty prompt box and never sends it, `Snooze`
keeps the tip quiet for five turns and the next one takes its place. The last row
opens every tip with what it is based on, `0: advisor` comes back. With a `cctop`
before 0.12.0 the view is that list.

**The Files page.** At the top stands the file read whole three times or more
with no change in between, or read again between Claude's own edits, with what to
ask Claude for; when no file stands out the block is gone. Its button puts the
prompt into an empty prompt box and never sends it. The same file is marked `◆`
in the first table, and its bar is amber. A read's size is an estimate (`≈`) and
is named from 5k tokens on. The second table counts lines since the commit the
folder was on when the session started, commits made since included; outside a
git repository it counts edits and says why. The last line counts source edits
since the last passed or failed test run. A counted line (`8 more files, read
once or twice`) ends with `›`: press it for every file, `0: files` comes back.
With a `cctop` before 0.12.0 the view is that list.

The Coach and Overview views draw `cctop query coach` and `cctop query
overview` verbatim (behind `2` and `5`, `cctop query dashboard`). These are the same objects the TUI draws, so the
pane and the terminal show the same nudge at the same moment. The frames inside the other
views carry the TUI's panel digits (`╭5 Tools ─ 257 calls╮`), the same
numbers the guide and `cctop query` use. A fix prompt or a command goes
into an empty prompt box (`$.prompt.fill`, after `$.prompt.read`: a draft is
never replaced) and is never submitted; a rule is copied (`$.ui.copy`) and
the project's `.claude/settings.local.json` opened in your editor, a setting
copied and `~/.claude/settings.json` opened, neither ever written; a
key-kind nudge (stop the turn) is a step you take with Esc.

`/cctop-pane [view|full|close]` opens the pane (optionally straight to a view — one
of `coach`, `overview`, `tools`, `agents`, `files`, `events`, `advisor`), or
closes it; with no argument it toggles.

### Best look

Terminal settings that make the pane look as designed:

- **Ghostty**: `font-family = JetBrains Mono`, `font-size = 13`, `adjust-cell-height = 23%`.
- **Terminal.app**: SF Mono Regular 13 pt, character spacing 1, antialias text on, "Use bright colors for bold text" off.

**Pictures or cells.** The Overview's and the Coach's charts are drawn as pictures (`Image`) on kitty and Ghostty. Inside tmux only kitty draws them, with passthrough and focus events on (`set -g allow-passthrough on` and `set -g focus-events on`); a 1-cell probe picture finds out whether tmux lets them through. zellij, GNU screen, tmux from any other terminal, and every other terminal (iTerm2, WezTerm, Alacritty, Warp, Zed, JetBrains, Windows Terminal, Terminal.app, the VS Code terminal) show cells (a `Raster`) from the first frame, the same characters the terminal view draws; nothing is tried first. `CCTOP_PANE_CHARTS=image` brings the pictures back on iTerm2 (3.5+). Pictures take the proportion of the terminal's cells where Claude Code knows it. Claude Code takes at most 2 MiB of pictures in one pane. All charts fit in a pane up to 190 columns wide; in a wider one those that do not fit are drawn as cells, and which ones follows from the charts' sizes (the pane's width, the number of turns and tools), not from their values. `CCTOP_PANE_CHARTS=image|cells` forces one, and `[pane] charts = "auto" | "image" | "cells"` in `~/.config/cctop/config.toml` sets the default; the variable wins. There is no text inside any picture: labels are terminal text beside it. Pictures and cells alike are drawn by `cctop` (the engine sends only the charts that changed, at the pane's width and cell; `cctop query --columns` when polling); the bundled `charts.wasm` draws only when the installed `cctop` is older or no engine runs.

**Speed.** Which terminal settings make the pane lighter, and what was measured, is in [`docs/terminals.md`](../docs/terminals.md).

**Claude Desktop and VS Code.** Where Claude Code draws the pane in an app, the charts are SVGs: the shapes of the pictures in flat colours, sharp at any size, without motion. Each app and the terminal keep their own width, so one session can be open in two of them. Where a chart cannot be drawn its words stand in its box. If the app does not let a plugin start `cctop`, the pane says so with the app's own error. Not yet checked by a person in either app (`docs/verification/pane.md`, checks 132 to 140).

**The whole window.** `/cctop-pane full`, `/cctop-pane full <view>` or `Full` in the bar (`f` while the pane has the keys) gives the pane the whole terminal; Esc puts it back beside the transcript. Without `/tui fullscreen` it opens above the prompt, as tall as Claude Code allows, with the same layout. Minimised on Claude Desktop, the pane is one gauge and one number: how full the context is.

**The pointer.** On the Tools, Agents and Events pages a turn's bar lights with its number and with the note about it. The light is a background behind the cells, drawn by Claude Code itself; the plugin runs nothing for it. A picture cannot be cut into turns, so on kitty and Ghostty only the number and the words react. With `NO_COLOR` nothing lights on the three pages with bars.

**Motion.** A chart whose values changed can ease to them in a quarter of a second, once, and is then still. It is off until you ask for it: `[pane] motion = "auto" | "on" | "off"` in `~/.config/cctop/config.toml`. `auto`, the default, is on only in terminals where its CPU was measured, and that is none yet. `on` still means off in iTerm2, in tmux before 3.7, zellij and GNU screen, with pictures, with Claude Code's reduced motion, with `NO_COLOR`, while the window has no focus, and without the engine. `CCTOP_PANE_MOTION=on|off` wins over the setting and over the terminal, for trying it out, but not over `NO_COLOR`. A new turn, or a value that changes the scale of all bars, shows at once. The new numbers never wait for it.

**Chart colours.** The charts have one palette for a dark background and one for a light one. The pane takes the side of Claude Code's theme (`$.config.list()` at the start and at each open, the `config.set` event while it is open); `auto` names no side and counts as dark. `cctop run` goes by the background of its own theme. Marks differ in shape as well as in colour.

**The act dialog, placed rows, fills.** `a` opens the act dialog (`$.ui.open`): the items on the left, the selected one's detail on the right; a settings change is shown as the line to add, copied and the file opened, never written. Notes and misses are placed in the transcript where they happened (`$.ui.place`: display only and never written to the transcript, so they are gone after `--resume`). A fill (`$.prompt.fill`, after `$.prompt.read`) goes only into an empty prompt box: a draft is never replaced, and nothing is submitted.

### Switching views

The bar `cctop  Coach  Overview  Tools  Agents  Files  Events  Advisor` is the
pane's first row, the current view drawn inverse. Click another name to switch, or
give the pane the keyboard with `ctrl+x tab`, move with `tab` / `shift+tab`,
press `enter`, and leave with `esc`. `/cctop-pane <view>` switches without
either. Nothing is drawn above the prompt: Claude Code honours a Button's
hotkey only in the band there, and that band cost the transcript a row, so
the pane's digits work only while it has the keys: one typed into the composer
is yours.

Context, cost and rate limits come from the engine itself, so the pane is
useful with nothing installed; once the `cctop` binary is found, the rest
(the lights, the nudge, tool timings, files, agents, the Advisor) is filled in
from `cctop query`.

The pane does no work nobody sees. It holds one `cctop serve` open per open
pane ([`docs/serve.md`](../docs/serve.md)): the engine keeps the session
loaded, computes every 2 s while a turn runs, every 10 s while idle and as
soon as the transcript grows, waiting longer after a slow computation (four
times its length, at most a minute), and sends only the verbs whose answer
changed. Where the engine is unavailable (Claude Code before 2.1.337, a
`cctop` without `serve`, `CCTOP_PANE_ENGINE=off`, or an engine that did not
answer) the pane runs one `cctop query round` at the same rates instead, and
`cctop pane status` names which it runs on. An answer that did not change is
not drawn again, and ages it prints itself read whole minutes while idle or
waiting on you, like the binary's. The engine's figures come with Claude Code's
own measure events and one read per main step, not on a timer. While a turn is
busy and the pane is shown it redraws once a second, so the turn's elapsed time
moves; that redraw reads nothing. Hidden (behind `/diff`, behind
another pane's tab, or not placed) it stops polling, and the engine computes
nothing on its own: one round of the coach and the summary when a turn ends, so toasts and notifications still come, and
a full round the moment it is shown again. Its marker keeps a 10 s heartbeat
all the while, so `cctop split` and `cctop pane status` see it open.

Every open answers with where the pane went, so the state is never a guess:

| reply | meaning |
|---|---|
| `cctop pane docked beside the transcript (71 columns): …` | in the side dock |
| `cctop pane drawn above the prompt: the terminal is 100 columns wide, 110 or more dock it …` | inline, terminal too narrow |
| `cctop pane drawn above the prompt: /tui fullscreen docks it …` | inline, classic renderer |
| `cctop pane is open but not shown: the /diff panel holds the side dock. Run /diff …` | hidden behind the diff panel (it stops polling until shown) |

### `/clear` and the session id

`/clear` starts a new transcript under a new session id in the same Claude
Code process, and the plugin API fires no `session.start` for it. The pane
reads the id again on every turn and every poll (with `cctop serve`, every
interval: 2 s busy, 10 s idle), so after a `/clear` it follows the new
session: the old session's figures are dropped, the context is re-read from
the engine, the `cctop serve` of the old id is closed and one for the new id
opened (or `cctop query` run for it at once), and
the marker file of the old id says `open: false` while the new id gets its
own. Before 0.3.1 the pane kept the first id and every query then failed with
`no session matches` for the rest of the process (issue #2).

### Claude Code 2.1.271 and the clock

Claude Code 2.1.271 turned `$.clock.now()` from a number into a host event
that resolves a Promise. Plugin 0.4.0 did arithmetic on it, so on 2.1.271
and later every hook failed — `marker write failed: RangeError: Invalid
Date` at the start of every session, every light on `waiting for cctop`
once the pane was open, and `cctop pane status` reporting the hooks module
as not loaded (issue #3). Plugin 0.4.1 awaits every reading and runs on
2.1.270 and 2.1.272 alike; the header's `hooks …` light names the Claude
Code version the module's contract was generated from (`2.1.358` for plugin
0.14.0; 2.1.273 added a `vscode` render surface, 2.1.274 `$.agent.register`
and absolute `Box` placement, 2.1.278 an `Image` element, `$.prompt.read()`
and a bytes form of `$.fs.read`, 2.1.284 `$.process.spawn` and a placement
result from `$.ui.open`, 2.1.332 a `widget` placement, 2.1.337 a `full`
one, 2.1.353 the terminal's cell size in pixels — none moved anything the pane calls). Update with `claude plugin marketplace update
cctop && claude plugin update cctop@cctop`, then restart Claude Code.

### When the contract moves

Function hooks are early access and change between Claude Code releases
(issue #4). At `session.start` the module checks the surfaces it cannot do
without — the clock resolves a number, `HOME` is set, the session has an id
— and writes one line to the debug log (`claude --debug`,
`~/.claude/debug/latest`) before anything else:

```
cctop: plugin 0.14.0 (hooks contract 2.1.358) loaded; self-check ok
```

When a surface moved, the line reads `self-check failed: <what>` with the
update command, the marker carries the same text under `selfCheck`, and
`cctop pane status` relays it on the hooks-module line. Every clock reading
falls back to the environment's own `Date.now()`, so the pane keeps its
books on a changed clock instead of failing every hook as 0.4.0 did.

### The `/diff` panel and the pane share one dock

Claude Code's built-in `/diff` panel and a plugin pane occupy the same
right-hand slot, and the diff panel wins: while it shows, an open cctop pane
is drawn nowhere. The plugin notices (no render arrives) and pins a status
line under the prompt — `cctop pane hidden behind the /diff panel: run /diff
to show it` — until `/diff` hides the diff panel again, at which point the
cctop pane reappears where it was. The engine gives a plugin no other signal
for this; the mechanism is written up in
[`docs/claude-code-panels.md`](../docs/claude-code-panels.md).

### `cctop pane status`

When the pane does not appear, `cctop pane status` (run from inside the
session, or with `--session <id>`) prints one line per prerequisite with the
fix after `→`, and exits 0 when the hooks module runs in that session, 2
otherwise:

```
cctop pane status · session ab339470
  ✓ Claude Code 2.1.272 (function hooks need 2.1.269 or newer)
  ✗ function hooks off → add "CLAUDE_CODE_ENABLE_FUNCTION_HOOKS": "1" to the "env" block of ~/.claude/settings.json (or export it in the shell), then restart Claude Code
  ✗ installed cctop plugin 0.1.0 has no hooks module (skills only; 0.2.0 or newer ships it) → `claude plugin update cctop@cctop` (or start with `claude --plugin-dir <checkout>/plugin`), then restart Claude Code
  ✓ fullscreen renderer (tui = "fullscreen" in ~/.claude/settings.json)
  ✓ terminal 162 columns (110 or more dock the pane)
  ! the /diff panel was open when last toggled (diffSidebarOpen in ~/.claude.json); while it shows, it holds the side dock → if it is showing, run /diff to hide it; cctop takes the dock
→ not ready: fix the ✗ lines, restart Claude Code, then run /cctop-pane
```

The `/cctop` skill runs it first and relays the lines verbatim before it
falls back to `cctop split`, so a session without the pane still tells you
exactly why. `--json` prints the same report as data.

Once a plugin with the hooks module is installed, a `compatibility` line
pairs it with the Claude Code that runs it. The plugin version is the one the
session loaded (the marker's) when the module runs, else the installed one;
what it was tested with is the module's `TESTED_WITH` (the header's `hooks
…` light), read from the marker or from the install's `hooks/model.ts`:

```
  ✓ cctop plugin 0.14.0 tested with Claude Code 2.1.358
  ! Claude Code 2.1.360 is newer than cctop plugin 0.14.0 was tested with (2.1.358); function hooks are early access and change between releases → `claude plugin marketplace update cctop && claude plugin update cctop@cctop` when a newer plugin is out, then restart Claude Code; if a hook fails meanwhile, report it with both versions
  ✗ cctop plugin 0.4.0 does not work on Claude Code 2.1.272: 2.1.271 made `$.clock.now()` resolve a Promise and the module did arithmetic on it, so every hook failed (issue #3) → `claude plugin marketplace update cctop && claude plugin update cctop@cctop` (plugin 0.4.1 or newer), then restart Claude Code
```

The ✗ comes from a short table of pairs known to fail (`KNOWN_INCOMPATIBLE`
in `src/pane.rs`), checked before the `TESTED_WITH` comparison; the `!` is
the general case, a Claude Code the module has not been tested against. The
table ships with the cctop binary, so the line is only as current as
`brew upgrade cctop`.

## Notifications (`CCTOP_PANE_NOTIFY`)

Off by default. Set `CCTOP_PANE_NOTIFY=1` in the environment Claude Code
starts in (or the `env` block of `~/.claude/settings.json`) and restart, and
the pane raises a native notification, through the channel your
`preferredNotifChannel` names, for two moments only:

- a coach nudge of urgency NOW taking the slot: its headline, once per fire
  (NEXT and LATER nudges never notify); snoozing it or acting on it asks to
  take the notification back;
- a five-hour or seven-day rate-limit window at 90 % or more: `rate limit
  resets now`, sent when the window's reset time arrives (the pane waits on
  its own timer; a new reset time replaces the wait, and dropping below 90 %
  cancels it).

Notifications are sent only while the pane is open (`/cctop-pane`): both
moments are read by the pane's own polls (the coach and the usage read),
which stop while it is closed (while it is hidden, the coach is read when a
turn ends and the usage comes with Claude Code's measure events), and a reset is not announced after you quit
Claude Code. A reset booked while the pane was open still fires after you
close it. A terminal (iTerm2,
kitty, Ghostty, the bell) raises a notification the moment it is sent and
has nothing to take back, so on a terminal "taken back" does nothing once
shown; `untilBack` (drop it if you have returned) and held delivery apply
only on clients that implement them.

With no notification channel (or `notifications_disabled`) the pane stops
asking after the first answer and logs it once. Your own `Notification`
hooks run on these too; cctop's hook ignores them, so they never count as
Claude Code waiting for you.

## Enabling function hooks

Function hooks are early access. Put the flag where every session sees it —
the `env` block of `~/.claude/settings.json` — and restart Claude Code:

```json
{ "env": { "CLAUDE_CODE_ENABLE_FUNCTION_HOOKS": "1" } }
```

(`CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1 claude` does the same for one start.)
Then `/tui fullscreen` (the classic renderer draws the pane's short form
inline above the prompt instead of docking it) and a terminal of 110 columns
or more. The first load asks you to accept the plugin's hooks module once, in
`/plugin`. The plugin must be 0.2.0 or newer — `claude plugin update
cctop@cctop` — since 0.1.0 shipped skills only.

## Fallback

Without function hooks (or on a build too old for them), `/cctop` falls back
to `cctop split`, splitting the current terminal multiplexer instead of
docking inside Claude Code. If no multiplexer is detected, it prints the
manual command for a second terminal.

## Verification status

Automated (typecheck, tests, `claude plugin validate --strict`, `cargo test`)
runs on every change and is green. On 2026-09-14 an agent drove a real
Claude Code 2.1.270 in a 162×45 tmux window (see the run notes in
[`docs/verification/pane.md`](../docs/verification/pane.md)): the pane docked,
`/diff` hid it and the status line said so, `/diff` again brought it back.
On 2026-09-15 the headless load check ran on Claude Code 2.1.272 with plugin
0.4.1 (issue #3): the module loaded, no hook failed, and the marker was
written for a session whose pane was never opened. The `Result:` lines
below are still for a person to fill in:

1. `/cctop-pane` listed in the slash menu with its description
2. pane docks at 144 columns in `/tui fullscreen`
3. pane docks at 110 columns in `/tui fullscreen`
4. pane draws inline in `/tui default`
5. `/cctop-pane` toggles open/closed
6. `/cctop-pane close` closes the pane
7. `/cctop-pane tools` opens straight to the Tools view
8. `/cctop:cctop` (the skill) still resolves, and answers the one-liner when
   the pane is already open
9. the view bar sits in the pane, nothing above the prompt; a click and
   `ctrl+x tab` + `tab` + `enter` switch views
10. `ctrl+x` arrows resize the pane and persist `pluginPanes.dockColumns`
11. the Advisor view's tip and number match `cctop query advisor-page --session <id>`
12. Context % updates within 1 s of a response
13. `/cctop-pane` opens in under 500 ms
14. `/reload-plugins` reopens the pane on its previous view
15. Claude Code's idle CPU with the pane open stays under 2 %
16. turn latency with vs. without `--plugin-dir` differs by under 1 %
17. with function hooks off, `/cctop` still splits in tmux and opens a new
    window in Apple Terminal
18. the marker file `~/.cctop/pane/<id>.json` toggles `open` on open/close
19. `cctop split` short-circuits when the pane is already open
20. `/cctop` falls back to `cctop split` when there is no fresh open marker
21. `/diff` over a docked pane hides it and pins the status line; `/diff`
    again restores the pane
22. an open while the diff panel shows answers "open but not shown"
23. `cctop pane status` from inside a session reports every line ✓ once the
    pane is docked, and names the missing prerequisites otherwise
24. `/clear` under an open pane: the next turn's queries run for the new
    session id, the old id's marker says `open: false`, the new id's
    `open: true`, and no `no session matches` line appears in the debug log
25. on Claude Code 2.1.272, a session with the pane never opened logs no
    `cctop:` failure, its marker says `loaded: true`, `cctop pane status`
    shows the module ✓, and `/cctop` fills every light within one poll

See the checklist for the exact setup, keys and expected observation for each.

## What it costs

Nothing rides in the prompt except the two one-line skill entries. Queries are
only run when you ask; the skill never injects metrics unprompted.
