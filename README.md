<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/svg/cctop-lockup-vertical-dark.svg">
    <img src="brand/svg/cctop-lockup-vertical-light.svg" alt="cctop" width="220">
  </picture>
</p>

<!-- hero:start -->
<p align="center"><strong>See what Claude Code is doing — live, in a pane beside it.</strong></p>
<!-- hero:end -->

<p align="center">
  <a href="https://github.com/tomstagl/cctop/releases">Releases</a> ·
  <a href="tasks/prd-cctop.md">PRD</a> ·
  <a href="ralph/prd.json">build plan</a> ·
  <a href="brand/README.md">brand</a> ·
  <a href="LICENSE">MIT</a>
</p>

---

<!-- lede:start -->
**cctop** is an `htop`/`btop`-style terminal dashboard for a running Claude Code session. It shows the internals Claude Code doesn't — context fill and when the next compaction hits, tokens and cost with cache-hit ratio, rate limits with an exhaustion forecast, what the current turn is waiting on, per-tool latency and how much context each tool pushed, subagents and MCP servers, touched files — on one page, in real time, in a right-hand split while you keep working on the left.
<!-- lede:end -->

Type `/cctop` in a Claude Code session and it appears — docked **inside**
Claude Code as a panel when the build supports it, otherwise attached as a
**terminal** split beside it. One command either way; see
[Two ways to see it](#two-ways-to-see-it).

## What it looks like

```
 cctop  claude-sonnet-5 · turn 6 · 9h 25m · ENDED 23:28 · /home…  ● COMMITTING 8h 40m
 1: ctx 14% · 425k left     2: 5h — · no status line   3: cache 59m≈ · 1h TTL
 4: spend $18.7 · ≈$1.01/h  5: ✓ python3 -… 9h01 · re… 6: 140 calls · 6 err
 ▸ `cd lorem_ipsum_dolor_sit_amet…` blocked the turn… — queue: 'run       a: advisor
   builds and test suites longer than a …  LATER · turn 6
─── events ─────────────────────────────────────────────────── 0: home  ·  ? keys ───
  23:29  api     cost-state $18.75 · api 22:14 · retries 0:00
  23:29  note    /clear · continued in a new session
  23:28  coach   LATER A10 fired · `cd lorem_ipsum_dolor_sit_amet…` blocked the turn…
  23:28  tool    Bash ✓ 49
  23:28  tool    Bash git commit -m "$(cat lorem_i lorem lore lor lorem_i lorem_ip l…
  23:27  tool    Bash ✓ 16
  23:27  tool    Bash git push lorem_ lore 2>&1 ▶
  23:27  tool    Bash ✓ 32
  23:27  cost    model opus-5 → sonnet-5
  23:27  tool    Bash git commit -m "$(cat lorem_i lorem_ipsu lorem_i lore cctop lor…
  23:25  tool    AskUserQuestion ✓ 83
  14:49  tool    AskUserQuestion ▶
  14:49  api     API error: invalid_request 400
  14:49  compact compacted auto 567k → 230k in 1:20
  14:48  note    interrupted after 6 calls
  14:47  api     API error: request failed
  14:46  tool    TaskUpdate ✓ 5
  14:46  tool    TaskUpdate completed ▶
```

Claude Code keeps running in the left pane; `cctop` attaches to it from the right. A header that never moves and one body that fills the rest: the identity line with the phase cell (`● COMMITTING 8h 40m`) at the right; six cells — context, limits, cache, spend, work, tools — three per row from 80 columns and two below, each a target whose digit opens its body in place; the act line, the coach's slot, wrapped rather than cut, `a` for the advisor; the rule line naming the open body, `0` the way home, `?` its key map; then the body — `1` opens the Overview page the pane opens on (`cctop query overview`): context, cost, cache and tools over one row of turns, so you read a turn from top to bottom, each chart with one short sentence and a `Do:` only when there is something to do; a session longer than the row keeps its newest turns and one grey column in front, the average of the older ones (`‹47`); a second `1` shows the charts behind the page, context with its forecast and composition, spend, cost per turn, the cache with how to avoid each rebuild, tool calls; it scrolls with `j`/`k` and `PgUp`/`PgDn`; `4` the spend with its provenance and the token mix; `6` the by-tool table with the agents and the team. `Enter` opens the body's full-screen panel (`Esc` back), and inside a panel the digits `1`–`9` still switch panels: inside panels 1 and 2 `Enter` opens the turn ledger; inside panel 6 it opens the agents view — one row per subagent with its model, time, tokens, priced cost, what came back (`ret`) and what was wasted, with the reason (`failed`, `killed`, `no ret`, `idle`), workflow runs folded into one row each, and the team the session leads as a second group — one row per teammate with its context, tokens, its own cost (Claude Code's own figure once it ended) and turns — sorted with `s`/`S`. Press `c` for the coach: what every turn cost as a hill that gets warmer, one tip in a band with three short sentences why and its prompt, then the last cache rebuild and the last test run; with a tip to start fresh, what a turn would cost after `/clear` stands beside the hill. `e` (or `1`–`4`, `n`, `$`) opens the card behind it: the four lights with the nudge in full, what is next and what is snoozed; `Esc` goes back a step.

## Best look

The pane and the terminal view draw their charts in cells, and the pane draws them as pictures where the terminal can show them. Two terminal settings make both look as designed.

**Ghostty** (`~/.config/ghostty/config`):

```
font-family = JetBrains Mono
font-size = 13
adjust-cell-height = 23%
```

**Terminal.app**: SF Mono Regular, 13 pt, character spacing 1, antialias text on, "Use bright colors for bold text" off.

**Which terminals show pictures.** kitty and Ghostty show the pane's charts as images. Inside tmux only kitty does, with passthrough and focus events on (`set -g allow-passthrough on` and `set -g focus-events on`). zellij, GNU screen, tmux from any other terminal, and every other terminal (iTerm2, WezTerm, Alacritty, Warp, Zed, JetBrains, Windows Terminal, Terminal.app, the VS Code terminal) show the same charts as cells from the first frame, character for character what the terminal view draws; nothing is tried first. `CCTOP_PANE_CHARTS=image` brings the pictures back on iTerm2 (3.5+). Claude Code takes at most 2 MiB of pictures in one pane. All charts fit in a pane up to 190 columns wide; in a wider one those that do not fit are drawn as cells, and which ones follows from the charts' sizes (the pane's width, the number of turns and tools), not from their values. `CCTOP_PANE_CHARTS=image|cells` forces one or the other, and `charts = "auto" | "image" | "cells"` under `[pane]` in `~/.config/cctop/config.toml` sets the default (the environment variable wins). No chart carries text inside the picture: labels are terminal text beside it.

**Speed.** What each terminal and its settings cost, and which settings make Claude Code and cctop lighter, is in [`docs/terminals.md`](docs/terminals.md).

**The pointer and motion.** In the pane, the pointer over a turn lights that turn in every chart (where charts are pictures, only from its number); a press on its number keeps it lit. A changed chart can ease to its new values in a quarter of a second: `motion = "on"` under `[pane]` in `~/.config/cctop/config.toml`. It is off by default (`"auto"`) until its cost has been measured in real terminals, and stays off in iTerm2, tmux before 3.7, zellij and GNU screen, where charts are pictures, with reduced motion, with `NO_COLOR`, and while the window has no focus. `CCTOP_PANE_MOTION=on|off` overrides the setting and the terminal.

**Chart colours.** The charts have one palette for a dark background and one for a light one. The pane follows Claude Code's theme, also when you change it with `/theme` while the pane is open; with `auto` Claude Code does not say which one it picked, so the pane draws for a dark one. `cctop run` goes by the background of its own theme. Colour is never the only sign: a cache rebuild or a failed call is a checker, a helper agent's turn is striped, and more calls make a taller mark, so the charts also read with `NO_COLOR`.

In the pane, `a` opens the act dialog (the items on the left, the selected one's detail on the right), notes and misses are placed in the transcript where they happened (display only and never written to the transcript, so they are gone after `--resume`), and a fix prompt only ever goes into an empty prompt box: it never replaces a draft and is never sent.

## Two ways to see it

`/cctop` picks one automatically — it never asks you to choose.

**Terminal view.** The dashboard above, running as its own
process (`cctop run`) in a split of your terminal multiplexer (tmux, zellij,
WezTerm, Kitty, iTerm2). This is what `/cctop` falls back to, and what you get
from `cctop split` directly. See [Install & attach](#install--attach). It
writes to the terminal only when something it shows changes, so an idle
dashboard lets the terminal rest; `+` / `-` set the most often that can be.

**Panel view.** On a Claude Code build with function hooks enabled, `/cctop`
docks the same dashboard *inside* Claude Code, above the prompt, drawn in
Claude Code's own frame and colour style — no multiplexer needed. Its
Overview is the page behind `1` above, row for row, with the coach's nudge as
a band on top; the number at each chart is clickable and opens what is behind
it, `0: overview` comes back. Its Coach view says what to do next, why, and
offers one button (made-up session):

```
 ██████                              ▁▁▁███
     ██                              ██████
     ██  ██  ██   the cost        ▇▇▇██████
     ██    ██     of turn 1    ▇▇▇█████████    about
     ██  ██  ██          ▁▁▁███████████████    $1.81 less
                      ▄▄▄██████████████████    per turn
                ▃▃▃▇▇▇█████████████████████
 ▂▂▂▂▂▂▃▃▃▅▅▅██████████████████████████████         ▂▂▂▂▂▂
 ██████████████████████████████████████████         ██████
 $0.28                                $2.09         ≈$0.28
 turn 1                             turn 14    after /clear

 ▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄
   Start fresh after this task
 ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀
 Claude re-reads 412k tokens on every call. Your last turn
 cost $2.09, the first one $0.28. A fresh start would save
 about $1.81 per turn.

 ▎ Write a short hand-off note to HANDOFF.md: goal,
 ▎ decisions, open items, next step.
 ▎ Then /clear, then start with the note.

  Put the prompt in the box    Snooze    Why?

 Cache ┈┈┈┈┈┈┈┈┈ ◆ rebuilt, turn 6
 Tests ┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈ failed ✗  ✓ 4m ago, 3 edits since  ›
```

The Tools view, and panel `5` in the terminal view, open on a page: which turns
filled the context, the three largest results with their turn and size, what to
ask for next time, and the newest failure that is still open. The table of every
tool is a press on the last line away, or `e` in the terminal view.

The Agents view, and panel `6` in the terminal view, open on a page: what the
helpers of each turn cost, who failed or still works, the team and whether its
cost is in the session total, workflow runs, what runs in the background and
the servers that need a login. The list with waste, returned tokens and restarts
is a press on the last line away; in the terminal view `Enter` opens the ledger
and `e` the servers.

The Files view, and panel `7` in the terminal view, open on a page too: the file
Claude reads over and over with a prompt against it, what was read most often,
what changed most since the session started, and the edits no test has seen. A
press on a line that ends with `›` lists every file; in the terminal view `e`
does, and `Esc` comes back.

The Events view, and panel `8` in the terminal view, open on a page as well: the
tool calls of each turn with the failed ones in colour, when trouble began, what
made it good and what is still open, with a prompt for the next step (made-up
session):

```
 Fine until turn 11; one thing is still open: git push
 Tool calls in each turn. ██ failed, solved ▚▚ failed, open

                                 ▄▄▄     ███     ▚▚▚
                 ▇▇▇     ▃▃▃     ███     ▇▇▇ ▇▇▇ ▇▇▇ ▃▃▃
         ▇▇▇     ███ ▂▂▂ ███ ▇▇▇ ███     ███ ███ ███ ███
     ▂▂▂ ███ ▆▆▆ ███ ███ ███ ███ ███ ▂▂▂ ███ ███ ███ ███
 ▁▁▁ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███
 ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███
 ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███
  1   2   3   4   5   6   7   8   9  10  11  12  13  14
                                          │   │   │
 ✗ cargo test and a helper failed ────────╯   │   │
   14:04 and 14:05, solved in turn 12         │   │
 ✓ cargo test passed, then a commit ──────────╯   │
   14:15 and 14:16                                │
 ✗ git push denied ───────────────────────────────╯
   14:19, needs your approval

 Next: ask Claude to push again, and allow it this time.
```

The log of every event is a press away; in the terminal view `e` shows it, with
`/` to search, and `Enter` has it full screen.

The Advisor view, and panel `9` in the terminal view, open on what the best tip
is worth: dollars where the model has a price, else tokens, and no number where
nothing can be measured (made-up session):

```
 about
 ▄▄██▄▄  ████        ██████  ████
 ██▀▀▀▀    ██        ██  ██    ██
 ██████    ██        ██████    ██
 ▄▄▄▄██    ██        ██  ██    ██     less per turn
 ▀▀██▀▀  ██████  ██  ██████  ██████   if you start fresh

 Your last turn                                         $2.09
 ████████████████████████████████████████████████████████████
 ████████████████████████████████████████████████████████████
 ████████████████████████████████████████████████████████████

 A turn after /clear                                   ≈$0.28
 ████████
 ████████  ≈$1.81 saved
 ████████

 ◆ Start fresh after this task
 Next: ask for a hand-off note, then type /clear.

 Later: compact with a focus at the next stop
```

The tip is the one the Coach shows, and so is the figure. The last row opens
every tip with its evidence; in the terminal view `e` does, `n` goes to the next
one, `x` snoozes and `Enter` has them full screen.

The view bar switches between the Overview, the Coach, Tools, Agents, Files,
Events and the Advisor, the same way `c`/`s`/`f`/`p` work in the terminal
view. The Coach view opens on the page above, the same rows as the TUI's `c`
view. Its first button puts the prompt in the prompt box and nothing is ever
submitted (an empty box only: a draft you are typing is never replaced); for an
allow rule or a setting it copies it. `Snooze` keeps the tip quiet for five
turns. `Why?` opens all that is behind the page: the nudge in full with every
button it has, "Up next", and the four lights, the limits among them; `0: coach`
comes back. While edits are untested the whole `Tests` row is a button that asks
Claude to run them. Without a tip a mark on `Limits and later tips` (`◐`, or `●`
when it is urgent) says that a light or a queued tip waits there. Press a button
with the pointer, or with `ctrl+x tab`, `tab` and `enter`. cctop never
edits a settings file, and a nudge that needs a key says "Press Esc" as a step,
never as a stop button. It needs
`"CLAUDE_CODE_ENABLE_FUNCTION_HOOKS": "1"` in the `env` block of
`~/.claude/settings.json` and `/tui fullscreen`; `cctop pane status` tells you
which prerequisite is missing. The `/diff` panel and the cctop panel share one
dock, so hide one to see the other — see
[`docs/claude-code-panels.md`](docs/claude-code-panels.md). Falls back to the
terminal view automatically when function hooks are off. The pane holds one
`cctop serve` open while it is shown or hidden ([`docs/serve.md`](docs/serve.md)),
which keeps the session loaded and sends only what changed; on a Claude Code
before 2.1.337, with a `cctop` without `serve`, or with
`CCTOP_PANE_ENGINE=off`, it polls `cctop query` as before.

## Bodies

The nine panels of the terminal view collapse into eight bodies on Console; every panel stays reachable with `Enter`.

<!-- panels:start -->
| key | Body | Answers | `Enter` opens |
|---|---|---|---|
| `1` | **overview** | The page the pane opens on (`cctop query overview`): context, cost, cache and tools over one row of turns, each with one short sentence. `1` again: the five charts behind it, each with its verdict in full | panel 1 Context |
| `2` | **limits** | 5 h and 7 d usage as meters, reset countdown, the model's weight, will I run out before the reset | panel 3 Limits |
| `3` | **cache** | The countdown while the entry is warm, misses, the hit ratio, the re-write at stake if it goes cold | panel 2 Tokens & Cost |
| `4` | **cost** | The session's spend with its provenance (ledger, since, agents, team), the token mix, burn rate, the cost of continuing, who spent it | panel 2 Tokens & Cost |
| `5` | **work** | The last check, the rework light, files touched and re-read, git, the turn's counters | panel 7 Files |
| `6` | **tools** | Calls, errors, p50 and tokens each tool pushed into context; what is running; the agents, the team, MCP servers | panel 5 Tools |
| `a` | **advisor** | The nudge whole — headline, action, evidence, class — what is next and what is snoozed | the coach view |
| `0` | **events** | Tool / hook / permission / compaction / coach / note stream — the way home | panel 8 Events |
<!-- panels:end -->

The Advisor is rule-based (36 rules today, no model call). On the token axis: named cache misses, cache expiry, the cache countdown while a question waits, runaway tool results, re-reads, exploration runs in the main context, post-compaction re-triggers, idle MCP servers and plugins, thinking share, permission waits, long foreground commands, pasted input, chatty turns, rate-limit pacing, subagent model choice, agents whose work did not come back, hook overhead, oversized prefix, a warm model switch, a cold resume, the context cost past 200 k, an armed loop. On the outcome axis: the turn that died on an API error, Claude waiting on you, a failure cascade, a denial streak (with the allow rule), a correction streak (Esc Esc), a commit without a check, source edits with no test run, a natural boundary to /clear at, a PR without a review pass, destructive git on a dirty tree, an IDE/Claude edit collision; plan-first and long-context drift sit in the next row only. Every trigger is structural (a tool result, a denial kind, an interrupt marker, an API-error line, a git operation), never a keyword in your prompt. Its engine keeps one nudge in a slot by class (NOW › NEXT › LATER), with hard TTLs, cooldowns, an `acted` predicate per rule and persistent snoozes (`x` five turns, `X` the session), and the coach view (`c`) shows that slot beside four lights: context, cache, limits, rework.

The coach measures itself. Every fire is recorded in `~/.cctop/<session>.advisor.json` (rule, class, the surface that showed it, idle time at fire, the snooze delay, acted or expired, version, model, project); `cctop run --coach auto` alternates sessions between an exposed arm and a control arm — fires still recorded, nothing shown — within each project / model family / version, and `cctop coach-stats [--since 4w] [--replay ~/.claude/projects]` prints per rule the exposed fires, acted, snoozed, reflex dismissals (x within 2 s), toggle-aways, expired-unacted, the control arm's acted-anyway rate, the false-positive rate and the causal lift, with the verdict: a rule past 20 % false positives after ten exposed fires is demoted to the next row, a precision collapse on a new Claude Code version to LATER, both applied at the next attach. The same command reports what the coach costs (socket sends, CPU, git shell-outs, hook latency). The first turn of a session shows one dim line from Claude Code's own `/insights` analysis of this project (medians, satisfaction, the top friction), counts and verdicts only.

Some numbers moved with the coach work: the turn count is Claude Code's own (`promptId`; interrupts, slash commands and task notifications no longer count, so it reads ~15 % lower than before), API-error lines no longer set the model or count as a compaction, compactions come from the `compact_boundary` records Claude Code writes since 2.1.263, and the autocompact threshold is the effective window − 13 000 tokens (967 k on 1M-window models) rather than 80 %.

## How it works

Read-only. No changes to Claude Code. Data comes from what Claude Code already writes:

- `~/.claude/sessions/*.json` — which sessions exist and whether they're busy
- `~/.claude/projects/<cwd>/<session>.jsonl` — the transcript: per-response usage (deduplicated by `message.id`), tool calls and results, turn durations, hook timings, Claude Code's own `cost-state`
- `…/<session>/subagents/` — subagent transcripts: each agent's own calls (a message's last streamed line, a fork's replayed parent message skipped), priced into the headline cost beside the main transcript's — the `cost-state` already holds the agents' earlier calls, so only the calls after it are added — and, with the `<task-notification>` that returned each agent's result, what came back and what was wasted (`cost_combined`, `agents_waste` in the reference below; `cctop query summary` keeps `cost` main-only for one release)
- `~/.claude/teams/<team>/config.json` and the teammates' own transcripts (`…/<cwd>/<session>.jsonl`, matched by the `teamName` on their lines) — when the session leads an agent team: each teammate's context, tokens, turns and its own `cost-state`, exact once it ended and priced while it runs, folded into the headline cost as `team ≈$X (N of M read)` and listed as a second group in the agents view; the team directory goes when the team ends and the transcripts stay, so a finished session still shows its team (`team_cost`, `teammate_cost` below)
- the status-line JSON (via an optional shim) — context size and rate limits;
  the shim also keeps the 5-hour percentages of the last 30 minutes, times and
  numbers only, for the pace, and they are deleted after 7 days
- hooks (optional) — exact tool timings, permission prompts, compactions; kept as facts, without prompts or tool results, in `~/.cctop/events`, deleted 7 days after the session's last event. The only tool text in there is what the dashboard shows: 60 characters of an error and the first two words of a command that asks for permission (never an assignment before it); no denial reason, suggested rule, or text of a skill's or background task's command
- the process tree — running commands, MCP servers, memory; the names, process ids and memory of the servers last seen are kept in `~/.cctop/servers`, so that every view can say which one stopped, and deleted after 7 days

`/clear` starts a new transcript under a new session id in the same Claude
Code process; the dashboard notices within 2 s and re-attaches to the new
session (a toast says so), and `cctop query --session <old id>` still answers
from the old transcript as an ended session.

Everything on screen is defined once in a metrics registry (`src/metrics/registry.rs`) that generates [`docs/metrics.md`](docs/metrics.md) and the reference below; CI fails if either drifts.

<!-- metrics:start -->
### Header

| Metric | Unit | How it is computed | Sources | Caveats | Estimate |
|---|---|---|---|---|---|
| **Status** <a id="session_status"></a> `session_status` | enum | `status` from the session registry (busy/idle); WAITING when a permission request is pending; ENDED when the pid is gone | D1 D4 | — | never |
| **Turn** <a id="turn_number"></a> `turn_number` | count | Prompts the person wrote so far, one per `promptId` (`promptSource` typed / suggestion_accepted / queued, or `origin.kind` human); interrupts, slash commands, task notifications, teammate messages and the compaction summary are not turns | D2 | A resumed session starts counting at the resume point; before Claude Code 2.1.220 every non-meta text line counts | never |
| **Turn elapsed** <a id="turn_elapsed"></a> `turn_elapsed` | ms | `turn_duration.durationMs` once the turn ended; without one, up to the interrupt or, once the next turn started, its last line; else now − turn start | D2 | Claude Code writes `turn_duration` per attempt and re-drives the same prompt (after `/login`) with no new user line: a response after it reopens the turn, which is live again until the next one. Panel 4 reads the turn; the header's phase word is the classifier over the last calls, and the two are labelled as such | never |
| **Effort** <a id="effort"></a> `effort` | enum | `perTurnEffort` of the latest assistant line when set, else its `effort`, else the status line's `effort.level`; with thinking on/off and fast mode from the status line | D2 D3 | — | never |
| **Plan** <a id="plan_tier"></a> `plan_tier` | enum | `oauthAccount.userRateLimitTier` (else `organizationRateLimitTier`) from `~/.claude.json` | D12 | The status line never carries a plan; keys are read, never the account's names | never |
| **CPU** <a id="process_cpu"></a> `process_cpu` | % | CPU share of the `claude` process over the last sample interval | D5 | — | never |
| **Memory** <a id="process_rss"></a> `process_rss` | bytes | Resident set size of the `claude` process | D5 | — | never |
| **Added directories** <a id="workspace_added_dirs"></a> `workspace_added_dirs` | count | `workspace.added_dirs.length` from the status line (`--add-dir`, `/add-dir`) | D3 | The header and `cctop query` carry the count only; the paths are shown in the sources view and nowhere else | never |
| **Output style** <a id="output_style"></a> `output_style` | enum | `output_style.name` from the status line; `default` is not drawn in the header | D3 | — | never |

### Context

| Metric | Unit | How it is computed | Sources | Caveats | Estimate |
|---|---|---|---|---|---|
| **Context size** <a id="context_size"></a> `context_size` | tokens | `cache_read + cache_write + input` of the turn's last API call — everything the model read | D2 D3 | The status line's `total_input_tokens` is preferred when the shim is installed | est when computed from the transcript alone |
| **Context window** <a id="context_window"></a> `context_window` | tokens | `context_window_size` from the status line, else the model's default window | D3 | — | est without the status-line shim |
| **Fixed prefix** <a id="context_prefix"></a> `context_prefix` | tokens | `cache_read + cache_write` of the session's first API call: system prompt, CLAUDE.md, tool schemas — lowered to the context right after any boundary that lands below it, and replaced by the `/context` table's own categories (all but Messages) when the person ran one and no model switch followed | D2 | With a warm cache the first call is a read, so both fields are summed. The first call also carries the opening message and its attachments, so the figure overstates the fixed part (+33 % on the one ground truth); a `/context` run corrects it | ≈ until a /context has run |
| **Context sources** <a id="context_sources"></a> `context_sources` | tokens | One row per kind of content in the window since the last boundary: prefix · files · bash output · mcp results · agent returns · web · other results · prompts · harness · thinking · tool inputs · prose · other. Results, inputs and prompts are chars / 4 placed on the API call that first carried them and reconciled per step against `Δcontext − previous output_tokens`; thinking and prose are exact | D2 | The rows sum to the context size by construction, so the sum is not the test — `overflow_raw` (what the estimates would have exceeded the size by with no reconciliation) and `reconciled` (what came off) are. The inspector opens with `m` on the Context panel | ≈ on every row but thinking and prose |
| **Tokens by source** <a id="source_tokens"></a> `source_tokens` | tokens | Σ `tokens_to_ctx` of the calls whose results a step carried, by kind: `Read` and a Bash `cat` / `sed -n` / `head` / `tail` of exactly one path → files; other Bash → bash output; `mcp:*` → mcp results; `Agent` → agent returns; `WebFetch` / `WebSearch` → web; the rest → other results. Prompts: `prompt_chars / 4` + 1 500 per pasted image. Harness: the attachments' tokens | D2 | Scaled down on a step whose estimates exceed its exact growth; a Bash command that reads two or more files stays in bash output | ≈ |
| **Per-file tokens** <a id="file_tokens"></a> `file_tokens` | tokens | A file's `Read` results in the window (`read`: in the files row) and the bytes the model wrote into `Edit` / `Write` of it (`written`: in tool inputs), with its read count | D2 | Relative Bash paths resolve against the session's cwd; a file read before the last boundary shows nothing — its content left with it | ≈ |
| **Context reference** <a id="context_reference"></a> `context_reference` | enum | Where the window's accounting starts: `session-start`, or the last boundary's kind with the index of its first call and the Δcontext that opened it | D2 | A model switch that did not shrink the window keeps the rows in the old model's tokens and is reported as `model_switch_kept` | never |
| **Context velocity** <a id="context_velocity"></a> `context_velocity` | tokens/turn | Exponential moving average (α = 1/5) of Δ context size per turn | D2 | Turns that compacted are excluded from the average; `—` until a second turn has made a call (no sample is not zero growth) | never |
| **Turns until autocompact** <a id="turns_until_compaction"></a> `turns_until_compaction` | turns | (autocompact threshold − context size) / context velocity | D2 D3 | Threshold = the auto-compact window − a 20 000-token output reserve − 13 000: ≈ 367 000 on a current 1M model from Claude Code 2.1.334 (the default `auto` window, 400K), 967 000 before that and with a 1M window set, 167 000 on 200 k windows. First an auto-compaction observed for the model (a `/compact`, or a drop inferred on a transcript before 2.1.263, says nothing about it), then Claude Code's own figure from the pane's breakdown, then the window set in `CLAUDE_CODE_AUTO_COMPACT_WINDOW`, `--autocompact`, `modelSettings` or `autoCompactWindow`, then the default; a session that ran past 400K without compacting falls back to 1M | ≈ while Claude Code's default window applies; est until a compaction or Claude Code's own figure |
| **Context anatomy** <a id="context_anatomy"></a> `context_anatomy` | tokens | The stacked bar: prefix · tool inputs (chars the model wrote / 4, capped per call at its output less its thinking) · tool results (`tokens_to_ctx`, each placed on the API call that first carried it) · retained thinking (exact) · harness (attachments, each placed on the call that first carried it) · prose (exact: `output − thinking − inputs` per call) · unattributed (prompts and the rest of the size), since the last boundary. Every step's estimates are reconciled against that step's exact growth, `Δcontext − previous output_tokens`, before they are summed | D2 | A boundary is /clear, a compaction, a microcompact, a resume or fork, a ≥ 30 % drop with no marker, any smaller drop with no marker, or a model switch that re-measured the window smaller; the in-flight call and results after it are not resident. Encoding: the slices are drawn in order of agency and coloured by the theme's series ramp derived from its `accent` — dim for what cannot change this session (prefix, harness), mid for what the next boundary drops (thinking), bright for what the person can move (inputs, results, prose) — never by the status palette, and adjacent slices alternate the fill glyph so the order survives 16 colours, `NO_COLOR` and the pane | ≈ on every slice but thinking and prose |
| **Context composition** <a id="context_composition"></a> `context_composition` | tokens | The window by category as Claude Code itself counted it: the used categories of the newer of the `/context` table in the transcript (`per /context`) and the pane's breakdown spool, written after a turn (`per Claude Code`), then free space and the autocompact buffer. Dropped when a compaction has happened since (a `/clear` starts a new session, which has no capture yet) | D2 | The spool's `deferred` rows (tools Claude Code loads on demand) are left out: they do not count toward the window. The line is cut at 52 cells: when it does not fit, the buffer goes first, then the smallest used categories other than Messages, and a `…` says so. Present only when a capture exists | never |
| **Harness per turn** <a id="harness_tokens"></a> `harness_tokens` | tokens | Attachment tokens (reminders, injected files, listings) ÷ human turns since the last boundary | D2 | `rendered[].content` since Claude Code 2.1.266; per-subtype ratios before | ≈ before 2.1.266 |
| **Context band** <a id="context_band"></a> `context_band` | enum | ok below threshold − 20 000 · warn inside that band (Claude Code's footer turns to "Context low") · blocked at the threshold or window − 3 000; the footer text is Claude Code's own (`N% until auto-compact`, `N% context used` when autocompact is off); precompute armed at 80 % of the auto-compact window | D2 D3 D12 | Overrides come from the project's `.claude/settings.local.json` and `.claude/settings.json`, the user's settings.json (`modelSettings.<model>.autoCompactWindow`, `autoCompactWindow`, `autoCompactEnabled`, their `env` blocks), the claude process environment (`CLAUDE_CODE_AUTO_COMPACT_WINDOW`, `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE`, `DISABLE_AUTO_COMPACT`) and its `--autocompact` (only that value of the command line is read). Not visible: managed settings, the window saved to a claude.ai account, Claude Code's experiments, and the raised window of a session with a large prefix | never |
| **Compactions** <a id="compactions"></a> `compactions` | count | `system/compact_boundary` lines (exact: trigger, pre/post tokens, duration), or a PreCompact hook | D2 D4 | API-error lines (`<synthetic>`, zero usage) never count | Before Claude Code 2.1.263 (no `compact_boundary`) a drop between two API calls is a compaction when the compaction summary or a `/compact` sits between them, or when it is ≥ 30 % on the same model with no `/model` between (a model switch or a handover re-measures the window) |

### Tokens & Cost

| Metric | Unit | How it is computed | Sources | Caveats | Estimate |
|---|---|---|---|---|---|
| **Cache read** <a id="cache_read"></a> `cache_read` | tokens | Σ `cache_read_input_tokens` over distinct API responses | D2 | Counted once per `message.id`; Claude Code writes one line per content block | never |
| **Cache write** <a id="cache_write"></a> `cache_write` | tokens | Σ `cache_creation_input_tokens`, split into 5-minute and 1-hour TTL from `cache_creation.ephemeral_*` | D2 | — | never |
| **Fresh input** <a id="fresh_input"></a> `fresh_input` | tokens | Σ `input_tokens` (uncached) | D2 | — | never |
| **Output** <a id="output"></a> `output` | tokens | Σ `output_tokens` | D2 | — | never |
| **Thinking** <a id="thinking"></a> `thinking` | tokens | Σ `output_tokens_details.thinking_tokens` (a subset of output) | D2 | — | never |
| **Cache hit ratio** <a id="cache_hit_ratio"></a> `cache_hit_ratio` | ratio | cache_read / (cache_read + cache_write + fresh_input) | D2 | Green ≥ 0.8, amber ≥ 0.5, red below | never |
| **Cache TTL** <a id="cache_ttl"></a> `cache_ttl` | enum | `prompt_cache.ttl` from the status line; else 1h if the latest call reports `ephemeral_1h_input_tokens > 0`, else 5m | D3 D2 | — | ≈ without the shim |
| **Cache warm** <a id="cache_warm"></a> `cache_warm` | bool | `prompt_cache.warm` from the status line; else whether the last API call is younger than the observed TTL | D3 D2 | — | ≈ without the shim |
| **Cache expires in** <a id="cache_expires_in"></a> `cache_expires_in` | ms | `prompt_cache.expires_at` − now, clock-driven between status rewrites; else last API call + observed TTL − now | D3 D2 | The status file is rewritten only at expiry, so the countdown runs on cctop's clock; the shim's figure is ignored when the file predates the last assistant line | ≈ without the shim, or when the status file is stale |
| **Re-cache if cold** <a id="cache_recache_if_cold"></a> `cache_recache_if_cold` | tokens | `prompt_cache.recache_tokens_if_cold`: what the next call re-writes if the cache expires first | D3 | — | never |
| **Cache misses** <a id="cache_misses"></a> `cache_misses` | count | `prompt_cache.misses` with `miss_causes` (model_changed, tools_changed, messages_rewritten, ttl_expired_1h/5m, likely_server_side…) and `expected_rebuilds` | D3 | Claude Code counts a miss when the cache read is < 95 % of the input and ≥ 2 000 tokens were re-processed. From Claude Code 2.1.302 the request chain also names what changed, as a located cause: params_changed, tools_changed, system_changed, prefix_rewritten, expired or unlocated (see `cache_miss_located`) | never |
| **Cache requests** <a id="cache_requests"></a> `cache_requests` | count | `prompt_cache.requests` from the status line: the API requests Claude Code has counted for the session's cache diagnosis | D3 | Claude Code's own count; the transcript's response count can differ (sidechains, retries) | never |
| **Cache written (status line)** <a id="cache_write_shim"></a> `cache_write_shim` | tokens | `prompt_cache.cache_write_tokens` from the status line: tokens Claude Code counts as written to the cache over the session | D3 | Claude Code's own tally, shown beside the transcript's `cache_write`; the two need not agree | never |
| **Re-written by misses** <a id="cache_miss_recache"></a> `cache_miss_recache` | tokens | `prompt_cache.miss_recache_tokens` from the status line: tokens the cache misses so far made Claude Code re-write | D3 | — | never |
| **Last miss: tools added / removed** <a id="cache_miss_tools_delta"></a> `cache_miss_tools_delta` | count | `prompt_cache.last_miss_cause.tools_added` and `tools_removed` from the status line | D3 | Describes the status line's last miss only; A01 and the cache card show them just for the miss they match | never |
| **Last miss: system prompt change** <a id="cache_miss_system_delta"></a> `cache_miss_system_delta` | chars | `prompt_cache.last_miss_cause.system_char_delta` from the status line: characters the system prompt grew (negative: shrank) | D3 | Describes the status line's last miss only | never |
| **Thinking dropped** <a id="thinking_dropped"></a> `thinking_dropped` | count | Σ `thinking_drop` attachments: `newlyDropped.blockCount` (blocks) and `turnCount` (turns) Claude Code removed from a request because the history it re-sent no longer matched, per turn in the ledger and in total (`by_kind`: blocks by `clientChange.kinds`, e.g. `messagesHistoryChanged`). A located cache miss with no other cause takes the drop's kind (`thinking_drop`) | D2 | Only on 2.1.308+; counts blocks no longer sent, not tokens | never |
| **Located cache misses** <a id="cache_miss_located"></a> `cache_miss_located` | count | One row per cache miss, with the located cause: the request's `api-request` line compared with the request sent just before it — idle past the TTL first (a lost cache entry explains the miss whatever else changed), then params (model, effort, betas, max tokens) › tool list (`api-request-shape`: names added, removed, resized) › system block sizes › messages re-sent (`keep` shrank). A miss is a response named by `diagnostics.cache_miss_reason` (not `unavailable`), or whose cached prefix shrank by ≥ 20 000 tokens | D2 | Requests and responses are paired in order, so a response line that is missing or out of order shifts the pairing. Main thread and `sdk` only: sidechains are not chained. Needs Claude Code 2.1.302+ transcripts; older ones carry the API's reason only | never |
| **Re-write cost of a located miss** <a id="cache_miss_cost"></a> `cache_miss_cost` | USD | The located miss's `cache_write` tokens × the cache-write price of the model that wrote them (the price A01 and the overview use) | D2 D11 | Absent when the model has no price row; API-equivalent prices | always |
| **Cost** <a id="cost"></a> `cost` | USD | Claude Code's `cost-state.totalCostUSD`, the latest per writing process (`startTime`: a `--resume` beside the live session or a bridge appends a second process's own running total to the same file) summed, plus a priced estimate of responses newer than the last ledger | D11 D2 D9 | Subscription plans have no per-token bill; the figure is the API-equivalent list price. Each request is priced by the length of its own prompt (Haiku 5.5 costs more above 100 k tokens); a model version without a row in the price table has no price. A ledger that covers less than the transcript's own responses are worth is another process's (this one's is still to come) and does not displace the estimate — so two readers of one file never disagree by a process, and a `$0` ledger from a process that did nothing never zeroes a busy session | ≈ when any part is estimated, or while the ledgers cover less than the responses |
| **Combined cost** <a id="cost_combined"></a> `cost_combined` | USD | The session's whole spend: `cost-state.totalCostUSD` (every process's, as `cost`; it already holds the subagents' calls and calls no transcript shows), plus the priced main responses after it, plus the priced subagent calls whose line timestamp is after the ledger's moment (the last timestamped line before the cost-state); with no cost-state, every main and agent call priced. Panel 2's headline, dashboard row 2, `cctop report` and `cctop query`'s `cost_combined` | D2 D2a D9 D11 | Never a subtraction: `main` and `agents` are not derived from the ledger. A fork's replayed parent message is not priced. `source` says ledger / priced / mixed; `cost` keeps the main-only meaning for one release | ≈ when any priced part is non-zero |
| **Cost by model** <a id="cost_by_model"></a> `cost_by_model` | USD | `cost-state.modelUsage[*].costUSD` plus estimates per model | D11 D9 | — | ≈ when any part is estimated |
| **Cost per call** <a id="cost_per_call"></a> `cost_per_call` | USD | context × cache-read price + median output × output price, at the current context; at the cache-write price of the observed TTL when the cache is cold | D2 D3 D9 | What the next API call costs, not what the last one did | ≈ (always priced from the table) |
| **Cost per turn** <a id="cost_per_turn"></a> `cost_per_turn` | USD | cost per call × the session's own median calls per turn (turns with ≥ 1 call), also given at 100 k of context; `next 30 calls` = cost per call × 30 | D2 D9 | The median is the session's, never a constant | ≈ (always priced from the table) |
| **Where the tokens went** <a id="attribution"></a> `attribution` | ratio | Input tokens of API responses by their `attributionSkill` / `attributionPlugin` / `attributionAgent` / `attributionMcpServer` owner, machine-originated turns under `idle`, the subagents' own usage under `agents`; shares of all input tokens | D2 D6 | A response without an attribution key is the person's own work | never |
| **Agents cost** <a id="agents_cost"></a> `agents_cost` | USD | Priced usage of every subagent transcript (incl. `subagents/workflows/**`) and its share of the session's total | D2a D9 | — | ≈ (priced from the table) |
| **Team cost** <a id="team_cost"></a> `team_cost` | USD | Σ over the teammates of the team this session leads, each from its own transcript: its `cost-state.totalCostUSD` where one exists, plus its priced calls after that line (all of them while it has none); members found from `~/.claude/teams/<team>/config.json`, the lead's `teammate_spawned` results and a scan of the transcripts naming the team (`teamName == session-<lead id8>`). Part of `cost_combined`, toggled with the agents by `a` | D12 D2c D11 D9 | A teammate's ledger already holds its own subagents and hidden calls; never a subtraction. A member whose transcript is not found adds nothing and marks the sum | ≈ for a teammate's calls after its last cost-state, or all of them while it runs; ≈ and "N of M read" when a transcript is missing |
| **Limit weight** <a id="limit_weight"></a> `limit_weight` | ratio | `/usage`'s weight of a call: (cached + uncached × 10 + cache-create × 12.5 + output × 50) × tier (fable 10, opus 5, sonnet 3, haiku 1) | D2 D12 | Why the limit bar moves faster than dollars | never |
| **Behaviour flags** <a id="behaviour_flags"></a> `behaviour_flags` | % | `/usage`'s five flags as shares of the weighted usage: cache_miss (requests with > 100 k uncached tokens), long_context (> 150 k context), subagent_heavy, high_parallel (≥ 4 live sessions), cron (active ≥ 8 h); shown with Claude Code's own tip text at ≥ 10 % | D2 D1 D12 | — | never |
| **Burn rate** <a id="burn_rate"></a> `burn_rate` | USD/h | Cost of turns active in the trailing 15 minutes, scaled to an hour over the part of the window they cover | D2 D9 | A turn counts from its start (clamped to the window) to its last line; windows shorter than 1 minute are treated as 1 minute | ≈ (always priced from the table) |
| **Input rate** <a id="input_rate"></a> `input_rate` | tokens/min | Total input tokens of turns started in the trailing 15 minutes ÷ window | D2 | — | never |
| **Long-context flag** <a id="exceeds_200k_tokens"></a> `exceeds_200k_tokens` | bool | `exceeds_200k_tokens` from the status line: the session's context passed 200 k tokens | D3 | Not a price limit: at list price only Haiku 5.5 costs more for a long prompt, above 100 k tokens; `long_context_pct` (above 150 k) is a separate, transcript-derived share | never |

### Limits

| Metric | Unit | How it is computed | Sources | Caveats | Estimate |
|---|---|---|---|---|---|
| **5-hour usage** <a id="limit_5h"></a> `limit_5h` | % | `rate_limits.five_hour.used_percentage` from the status line | D3 | Account-wide: other live sessions contribute | never |
| **7-day usage** <a id="limit_7d"></a> `limit_7d` | % | `rate_limits.seven_day.used_percentage` from the status line | D3 | Account-wide | never |
| **Resets in** <a id="limit_reset"></a> `limit_reset` | duration | `resets_at` − now | D3 | — | never |
| **Rate limited** <a id="limit_hit"></a> `limit_hit` | enum | The newest API-error line with `error: rate_limit` (or status 429): `quotaLimits.rateLimitType`, `resetsAt`, `lowPriorityRetryAfterSeconds` — cleared by the next successful call | D2 | Exact without the shim: Claude Code writes the 429 into the transcript | never |
| **Spend limit** <a id="spend_limit"></a> `spend_limit` | % | `rate_limits.spend_limit.used_percentage` from the status line, for accounts with a monthly limit | D3 | — | never |
| **Spend limit (USD)** <a id="spend_limit_usd"></a> `spend_limit_usd` | USD | `rate_limits.spend_limit.used_usd` and `limit_usd` from the status line, with its `period` and `resets_at`; follows the latest sample | D3 | Gateway accounts with an overage only: absent on every other account, so nothing may assume it | never |
| **Budget (USD)** <a id="budget_usd"></a> `budget_usd` | USD | The latest `budget_usd` attachment of a `--max-budget-usd` / SDK run: `used` and `total` dollars, repeated every turn (the latest wins); the ratio used ÷ total is clamped to 0–1 and drawn red from 90 % | D2 | Only on 2.1.332+ and only for a run given a budget: absent on every other session. Claude Code's own figure, not an estimate | never |
| **Budget halt ETA** <a id="budget_halt_eta"></a> `budget_halt_eta` | duration | (total − used) ÷ the burn rate (`burn_rate`, the trailing 15 minutes), shown as `halts in ~N min` only while it is under 60 minutes | D2 | None while the session is idle (no burn), the budget is spent, or the halt is an hour or more away | ≈ (the burn rate is priced from the table) |
| **Other sessions** <a id="other_sessions"></a> `other_sessions` | list | Live registry entries other than this one: busy/idle and how long (`statusUpdatedAt`) | D1 | They share the rate limit | never |
| **Projected exhaustion** <a id="limit_exhaustion"></a> `limit_exhaustion` | duration | Least-squares slope of used_percentage samples over the last 30 min, or since the limit reset, up to the newest one, extrapolated from there to 100 % | D3 | Needs ≥ 3 samples over at least 3 min, which `cctop statusline-shim` keeps in `~/.cctop/status/<session>.5h.json`; none for an ended session, at 100 %, once the projected moment or the reset has passed, or once the newest sample is over 30 min old; rate-limit units are plan-specific, so tokens are not used | ≈ always |

### Turn

| Metric | Unit | How it is computed | Sources | Caveats | Estimate |
|---|---|---|---|---|---|
| **Turn duration** <a id="turn_duration"></a> `turn_duration` | ms | `turn_duration.durationMs` system line written when the turn ends | D2 | — | never |
| **API calls** <a id="api_calls"></a> `api_calls` | count | Distinct `message.id`s in the turn | D2 | — | never |
| **API time** <a id="api_time"></a> `api_time` | ms | `cost-state.totalAPIDuration` for the session; per turn, gaps between a user/tool_result line and the next assistant line | D11 D2 | — | ≈ per turn |
| **Retry time** <a id="retry_time"></a> `retry_time` | ms | `totalAPIDuration − totalAPIDurationWithoutRetries` | D11 | — | never |
| **API retries** <a id="api_retries"></a> `api_retries` | count | Per turn, `gen_ai.request.attempt` events beyond the first on each `llm_request` span joined to the turn's responses by `gen_ai.response.id` = `requestId`; the added time is its last attempt event − the span's start (attempt events are stamped when an attempt begins, so the final attempt's own duration is not counted) | D10 D2 | Only with OpenTelemetry traces; a span with no attempt event counts as one attempt | never |
| **Hook overhead** <a id="hook_overhead"></a> `hook_overhead` | ms | Sum of `claude_code.hook` span durations (`duration_ms`, else span end − start), per `hook_event`; a span belongs to the turn whose start is the latest not after the span's start; a turn over 500 ms gets an events row | D10 | Only with OpenTelemetry traces; cctop's own hooks are included; totals cover the last 2000 spans per session (the ring); spans before the first turn are not assigned | never |
| **Phase** <a id="phase"></a> `phase` | enum | The last call's phase over the last seven calls (`phase.rs`: EXPLORING / IMPLEMENTING / VERIFYING / COMMITTING / PLANNING / DELEGATING / BROWSING / OPS / WAITING) and its run length; WAITING when a permission dialog, an `AskUserQuestion` or a Notification is pending | D2 D4 | A test-class command is VERIFYING only once its output confirmed a run | never |
| **Last check** <a id="last_check"></a> `last_check` | enum | The newest test-class Bash call whose output confirmed a run (`test result:`, `N passed`, `# pass`…), its verdict and age; `edits since` counts Edit/Write calls after it | D2 | — | never |
| **Waiting on you** <a id="waiting"></a> `waiting` | enum | A pending permission dialog (hook), a running `AskUserQuestion` / `ExitPlanMode`, an `idle_prompt` / `agent_needs_input` notification, or a finished turn whose last text ended with `?`; with the wait's duration | D2 D4 | — | never |
| **Steers** <a id="steers"></a> `steers` | count | Human `queued_command` attachments folded into the turn (absorbed mid-turn); task notifications are machine turns, not steers | D2 | — | never |
| **Interrupts** <a id="interrupts"></a> `interrupts` | count | `[Request interrupted by user…]` lines with `interruptedMessageId`, and the output tokens the cut turns had produced | D2 | — | never |
| **Hook time by command** <a id="hook_by_command"></a> `hook_by_command` | ms | `stop_hook_summary.hookInfos[].command` and `hook_success` attachments summed per command over the session; `preventedContinuation` marks a blocked stop | D2 | — | never |
| **Goal** <a id="goal"></a> `goal` | enum | The last `goal_status` attachment (`/goal`): met, iterations, tokens | D2 | — | never |
| **Hook runs** <a id="hook_runs"></a> `hook_runs` | count | Number of `hookInfos` entries in the turn's `stop_hook_summary` | D2 | Only Stop hooks are summarised by Claude Code; other hook events need `cctop install` | never |
| **Hook time** <a id="hook_ms"></a> `hook_ms` | ms | Σ `hookInfos[].durationMs` for the turn | D2 D4 | — | never |
| **Permission wait** <a id="permission_wait"></a> `permission_wait` | ms | PermissionRequest → PostToolUse for the same tool_use_id, minus the tool's median duration | D4 | PreToolUse fires before the prompt, so it cannot bound the wait | ≈ always |
| **Who decided each wait** <a id="permission_decisions"></a> `permission_decisions` | count | `claude_code.tool.blocked_on_user` spans joined to the permission wait of the same `tool_use_id` (through the parent `claude_code.tool` span), grouped by `source`: `user` shown as you, `config` as rule, `classifier`, `hook`, anything else as other; zero groups omitted | D4 D10 | Needs `--otlp` with traces; without hooks only spans that were a real wait count (a person decided, or the span lasted); a wait whose span has not arrived is not counted in any group. The permission-wait nudge counts only `you` once traces exist | never |
| **MCP prompt wait** <a id="elicitation_wait"></a> `elicitation_wait` | ms | `Elicitation` → the next `ElicitationResult` for the same MCP server (FIFO per server), summed per session with the count and the `accept` / `decline` / `cancel` split; a `Stop` or the next prompt closes an open one without counting it | D4 | Hooks only (`cctop install`); a subagent's prompt counts as the session's (Claude Code builds the hook input without agent info); a result with no open prompt counts nothing; what the server asked and what was answered is never read, only its size | never |
| **Queued prompts** <a id="queued_prompts"></a> `queued_prompts` | count | `queue-operation` enqueue − dequeue/remove; popAll resets to 0 | D2 | — | never |

### Tools

| Metric | Unit | How it is computed | Sources | Caveats | Estimate |
|---|---|---|---|---|---|
| **Calls** <a id="tool_calls"></a> `tool_calls` | count | `tool_use` blocks per tool name; MCP tools grouped as `mcp:<server>` | D2 | — | never |
| **Errors** <a id="tool_errors"></a> `tool_errors` | count | `tool_result` blocks with `is_error` per tool | D2 | — | never |
| **p50 duration** <a id="tool_p50"></a> `tool_p50` | ms | Median of tool_use → tool_result durations | D2 D4 | Transcript timings include any permission wait | ≈ until hook timings replace them |
| **p95 duration** <a id="tool_p95"></a> `tool_p95` | ms | 95th percentile (nearest rank) of durations | D2 D4 | — | ≈ until hook timings replace them |
| **Last call** <a id="tool_last_call"></a> `tool_last_call` | duration | now − the tool's most recent `tool_use` timestamp | D2 | — | never |
| **Tokens → context** <a id="tokens_to_ctx"></a> `tokens_to_ctx` | tokens | Σ len(result text) / 4 per tool, plus `w·h/750` per image (1 500 when the size is unknown); cleared results count 0 | D2 D10 | Heuristic; exact with OpenTelemetry. Uses the text in the transcript, not offloaded `tool-results/` files (their size is shown beside it) | ≈ without OTel |
| **Open failures** <a id="open_failures"></a> `open_failures` | count | Calls that failed (`is_error`, a denial, or a test run whose output says so) and that nothing made good later. Solved: for every command the call may have failed by, the same kind of command (its name, its subcommand, or an interpreter's script; a script written in the line itself only by the same script) succeeded later, or the very same line ended without an error; the commands it may have failed by are the tests when the output says that tests failed, else those whose exit status the line returned (`b` of `a; b`, both of `a && b`, before an `exit` the one whose status it reads, else any), or all of them after a timeout; a call of the same message, or one that began before the failure, is no second try; for another tool, the same tool on the same file (Edit, Write and NotebookEdit count as one); a denied call as soon as it was let through; an `Agent` call by what its helper's notification says, not by having started it: it fails with a helper that failed, and only a test run started after that which passed makes it good. Never open: a look-up (reads, searches, `git status`), a call you refused yourself, a denied call once you started a new task (a prompt that opens with an implementation verb, says `done`, `ok`, `next`, or names the next task). The same failure counts once; the Events page lists each such cause with how often it failed and the call that made it good | D2 | In doubt a failure is open: a retry whose exit status a pipe, `;`, a loop, a condition or an or-operator hides, one still running or in the background, or a command that cannot be named solves nothing, unless its own output names the result (a test run, a push). `cargo test a` and `cargo test b` are the same kind of command | never |
| **Input → context (IN→CTX)** <a id="input_tokens"></a> `input_tokens` | tokens | Characters the model wrote as tool inputs / 4, per tool — they stay in context like results do | D2 | Bash command text is the largest share | ≈ always |
| **Bash by class** <a id="bash_class"></a> `bash_class` | count | Bash calls by the phase classifier's class: explore / implement / test / build-lint / commit / gitread / ops / wait (`Bash·test` rows) | D2 | — | never |
| **Error class** <a id="error_class"></a> `error_class` | count | Failed calls by Claude Code's own taxonomy (Command Failed / User Rejected / Edit Failed / File Changed / File Too Large / File Not Found / Other) plus Content Not Found, Timeout, Tool Not Found and Denied (`toolDenialKind`) | D2 | Classified from the result text, in Claude Code's order | never |
| **Top context consumers** <a id="top_ctx"></a> `top_ctx` | tokens | The n single results with the largest `tokens_to_ctx`; ⊘ marks a result cut at a cap (`truncatedByTokenCap`, a persisted spill) | D2 | — | ≈ without OTel |
| **Re-read tax** <a id="reread_tax"></a> `reread_tax` | USD | API calls since the result landed × its tokens × the cache-read price: what re-reading it has cost so far | D2 D9 | — | ≈ always |
| **ToolSearch loads** <a id="tool_search_loads"></a> `tool_search_loads` | count | Deferred tools loaded through `ToolSearch` per MCP server (`matches` of its result); each load rewrites the cached prefix | D2 | — | never |

### Agents & MCP

| Metric | Unit | How it is computed | Sources | Caveats | Estimate |
|---|---|---|---|---|---|
| **Agent state** <a id="agent_state"></a> `agent_state` | enum | running while tool_uses are pending; done when the last response ends with text and no pending tool_use; failed when the last result is an error and nothing followed for 60 s | D2a D4 | — | never |
| **Agent cost** <a id="agent_cost"></a> `agent_cost` | USD | The agent's own calls priced from the table (a fork's replayed parent message excluded); `—` with the token count on a model the table does not know | D2a D9 | — | ≈ always |
| **Agent status** <a id="agent_status"></a> `agent_status` | enum | `<status>` of the agent's `<task-notification>` (completed / failed / killed), by whichever of Claude Code's three deliveries it came — a user line, a `queue-operation` enqueue or a `queued_command` attachment; without one, `killed` or `failed` when the `Agent` call Claude waited for ended with an error (`killed`: you refused or interrupted it); else absent | D2 | Claude Code's word beats the 60 s heuristic of `agent_state` where both exist | never |
| **Agent limits** <a id="agent_limits"></a> `agent_limits` | count | `$.agent.limits()` as the pane wrote it to its marker: how many agents may run at once (`concurrent`) and how deep they may nest (`depth`), as at the last turn; absent without the pane | D13 | The engine may let the model's own spawns go past the concurrency bound | never |
| **Agent returned** <a id="agent_returned"></a> `agent_returned` | tokens | Length of the notification's `<result>` ÷ 4 (a synchronous `Agent` result's content ÷ 4): what came back into the session; absent until a result exists, 0 for an empty one | D2 | A size, never a judgement of the result; the text is not kept | ≈ always |
| **Agent waste** <a id="agent_waste"></a> `agent_waste` | USD | The agent's priced cost under one reason, tested in order: `failed` (the notification, a workflow-journal `failed` entry, or, without a notification, an `Agent` call that ended with an error or the 60 s heuristic), `killed` (the notification, or you interrupted the call), `no ret` (completed with an absent or empty result), `idle` (no notification, running, no line for 5 min, nothing in flight — no tool the hook spool saw start and not finish, none the transcript shows unanswered); a finished agent without a notification is not waste, and a notification's `completed` outranks the journal | D2 D2a D4 D9 | Structural evidence only: statuses, lengths, counts, timings | ≈ always |
| **Agents waste** <a id="agents_waste"></a> `agents_waste` | USD | Σ `agent_waste` by reason over every subagent, and the agents classified | D2 D2a D4 D9 | — | ≈ always |
| **Cold starts** <a id="agents_cold_starts"></a> `agents_cold_starts` | count | Agents (forks excluded) whose first call wrote more cache than it read, and the cache-write dollars of those first calls | D2a D9 | A cost of the design, not counted as waste | ≈ for the dollars |
| **Return ratio** <a id="agents_return_ratio"></a> `agents_return_ratio` | ratio | Σ `agent_returned` ÷ Σ agent output tokens: the share of what the agents wrote that came back | D2 D2a | — | ≈ always |
| **Workflow failed** <a id="workflow_failed"></a> `workflow_failed` | count | Agents of a workflow run with a `failed` journal entry, by phase, each with one cause from its last API-error line (`apiErrorStatus`, `error` token) and its call count | D2a | A 429 on the first call costs ≈$0: read it with the count, not the dollars | never |
| **Workflow failed $** <a id="workflow_failed_usd"></a> `workflow_failed_usd` | USD | Σ `agent_cost` of the run's failed agents | D2a D9 | — | ≈ always |
| **Workflow waste** <a id="workflow_waste_pct"></a> `workflow_waste_pct` | % | Σ `agent_waste` of the run's agents ÷ the run's priced cost | D2 D2a D4 D9 | — | ≈ always |
| **Workflow overhead** <a id="workflow_overhead"></a> `workflow_overhead` | ratio | The run's priced cost ÷ the main thread's priced responses between the run's start and its end (or now) | D2 D2a D9 | A ratio, not a counterfactual: the main thread would not necessarily have done the work cheaper; `—` under $0.01 of main spend | ≈ always |
| **Workflow cold starts** <a id="workflow_cold_start_pct"></a> `workflow_cold_start_pct` | % | Cache-write $ of the first call of the run's cold-started agents ÷ the run's priced cost | D2a D9 | A cost of the design, not waste | ≈ always |
| **Agent tokens** <a id="agent_tokens"></a> `agent_tokens` | tokens | Deduplicated usage of the agent's own transcript: the last line of each `message.id` (subagent transcripts stream `output_tokens`), without a fork's replayed first message (the parent's launching response, billed in the parent) | D2a | — | never |
| **MCP memory** <a id="mcp_rss"></a> `mcp_rss` | bytes | RSS of the MCP server process | D5 | `cctop run` reads it every second; `cctop query` and the pane at most every 30 s, and keep the last figure while it moved by less than an eighth | never |
| **MCP calls** <a id="mcp_calls"></a> `mcp_calls` | count | Calls of tools named `mcp__<server>__*` | D2 | — | never |
| **Workflow runs** <a id="agent_workflows"></a> `agent_workflows` | count | `subagents/workflows/<run>/journal.jsonl`: agents launched, finished (`result`) and `failed` per run; the run's agents are scanned like the top-level ones | D2a | — | never |
| **Spawn depth** <a id="agent_depth"></a> `agent_depth` | count | Deepest `spawnDepth` among the agents (Claude Code caps it at 3) | D2a | — | never |
| **Teammates** <a id="teammates"></a> `teammates` | list | Members of `~/.claude/teams/<team>/config.json` when this session leads the team | D12 | — | never |
| **Teammate cost** <a id="teammate_cost"></a> `teammate_cost` | USD | The teammate's own `cost-state.totalCostUSD` plus its priced calls after that line; all of them priced while it has none; `—` with `no transcript` when its file is not found | D2c D11 D9 | Claude Code's own number once the teammate ended | ≈ while it runs or after its ledger's moment |
| **Teammate context** <a id="teammate_context"></a> `teammate_context` | tokens | The teammate's current context: the input of its last API call, as Panel 1 computes the lead's | D2c | — | never |
| **Teammate tokens** <a id="teammate_tokens"></a> `teammate_tokens` | tokens | Deduplicated usage of the teammate's transcript (one figure per `message.id`), as the lead's Panel 2 | D2c | — | never |
| **Teammate turns** <a id="teammate_turns"></a> `teammate_turns` | count | Turns of the teammate's transcript, human / machine: a `<teammate-message>` starts a machine turn | D2c | — | never |
| **Teammate state** <a id="teammate_state"></a> `teammate_state` | enum | active (`isActive: true` in the team config) · recent (no config; a line in the last 5 min) · ended (its file ends with a `cost-state`, or `isActive: false`) · gone (no ledger, no config, no recent line) · missing (known from the config or a spawn, no transcript found) | D12 D2c | No process mapping: liveness is Claude Code's flag or line recency | never |
| **Teammate waste** <a id="teammate_waste"></a> `teammate_waste` | USD | The cost of the teammate's current turn under one reason: `idle` (alive, no API call for 5 min, no tool call unanswered in its transcript) or `errored` (its last response was an API-error line and nothing followed for 60 s) | D2c D9 | Structural evidence of its own transcript only; no inbox, no message body | ≈ always |
| **Team waste** <a id="team_waste"></a> `team_waste` | USD | Σ `teammate_waste` over the team | D2c D9 | — | ≈ always |
| **MCP needs auth** <a id="mcp_auth"></a> `mcp_auth` | list | `deferred_tools_delta.needsAuthMcpServers` / `failedMcpServers` from the transcript | D2 | — | never |

### Files

| Metric | Unit | How it is computed | Sources | Caveats | Estimate |
|---|---|---|---|---|---|
| **Touches** <a id="file_touches"></a> `file_touches` | count | Read / Edit / Write / MultiEdit / NotebookEdit calls per file path, plus Bash `cat` / `sed -n` / `head` / `tail` reads of it | D8 | A read counts when its result arrives | never |
| **Lines ±** <a id="file_lines"></a> `file_lines` | lines | Lines added and removed since the commit the folder was on when the session started (`git diff --numstat`, the session's files only); a file the session created and git does not track counts its lines | D7 | Empty outside a git repository, for a file of another repository, for a file that was there before the session and is not in that commit, and where git shows no lines (a link, a binary file, `-diff`, a sparse checkout). What was not committed when the session started counts as its own | never |
| **Uncommitted** <a id="uncommitted"></a> `uncommitted` | lines | `git diff --numstat HEAD` (added, removed, files) and the last commit Claude Code summarised (`gitOperation.commit`) with the edits since it | D7 D2 | — | never |
| **Rewind points** <a id="rewind_points"></a> `rewind_points` | count | `file-history-snapshot` lines in the current turn (checkpoints `/rewind` can restore) and the Bash writes of the turn no checkpoint covers; per file: the checkpoint version (`file-history-delta`, ⚠ at v8+), IDE edits (`edited_text_file`), stale markers (`staleRecovered`, `staleReadFileStateHint`), edit → re-read → edit churn | D2 | — | never |
| **Re-reads** <a id="file_rereads"></a> `file_rereads` | count | Whole-file reads (Read or a Bash reader) with no Edit/Write in between; ⚠ at ≥ 3 | D8 | Ranged reads (offset/limit) and `file_unchanged` results do not count; the counter resets when the file changed under the model (an IDE edit, a stale-read recovery) and at every context boundary | never |

### Advisor

| Metric | Unit | How it is computed | Sources | Caveats | Estimate |
|---|---|---|---|---|---|
| **Estimated saving** <a id="advice_saving"></a> `advice_saving` | USD|tokens|seconds | What following the tip saves in each turn, once or in an hour, as every surface that names the tip says it: dollars at the price of the session's model, tokens where it has none or it is less than a cent, a time for what makes you wait, `avoids a hard stop`, or nothing. To start fresh: `cost_after_clear`'s saving per turn, nothing where the last turn would be less than 5 cents or a tenth cheaper. A cache that is written again (a rebuild, a pause, a model switch): once, what writing it costs; the re-read it replaces, under a tenth of that, is not taken off. A large result, an unused server, searching in the chat: its tokens × the session's median calls per turn, read from the cache. The first tokens of every request: a fifth of them. Less thinking: the share of the output that Claude Code's own effort index gives. A loop: its wake-ups in an hour × the context above a fresh one, only when its interval is known | D2 D2a D3 D4 D9 | Not the ranking key. It is about the next time, not about what is already spent: another paste, another run of agents or a search as long again would cost it | ≈ always |

### Coach

| Metric | Unit | How it is computed | Sources | Caveats | Estimate |
|---|---|---|---|---|---|
| **Context light** <a id="coach_context"></a> `coach_context` | percent | The context size as % of the exact window; ○ below 150k, ◐ from 150k (or ≥ 300k on a 1M window while a turn runs), ● inside the autocompact warn band (effective window − 13 000 − 20 000) or at ≥ 300k with a clean stop available | D1 D3 | Never a fixed 80 %: a deliberate 1M session sits amber | ≈ when the window is the model default |
| **Cache light** <a id="coach_cache"></a> `coach_cache` | minutes|tokens | Minutes of cache left (`prompt_cache.expires_at`, else last call + observed TTL ≈), or the re-write size when cold; ◐ inside the countdown band (the last 5 min of a 1 h entry, 2 min of a 5 m one), ● when a reply now would save ≥ 50k | D1 D3 | — | ≈ without the status-line shim |
| **Limits light** <a id="coach_limits"></a> `coach_limits` | percent | The 5 h window used; ◐ when the exhaustion fit lands before the reset or ≥ 80 %, ● on a rate-limit or spend-limit error line; `—` without the status line | D3 D1 | — | never |
| **Rework light** <a id="coach_rework"></a> `coach_rework` | state | Open issues: consecutive failed calls of the turn (denials excluded), corrections (interrupts, rejected calls) in the last three turns, blocked calls; else the source edits since the last confirmed test run. The figure is a state word — `N open`, `N unchecked`, `ok`, or `—` before the session has called anything — never a `0` that means healthy and no data alike. ◐ after 10 min or 14 calls unverified, two fails, a PR without a review, an uncommitted tail; ● on a cascade, a denial streak, a correction streak, destructive git on a dirty tree, a commit without a check | D1 D7 | — | never |
| **Cost after /clear** <a id="cost_after_clear"></a> `cost_after_clear` | USD | The last turn again on a small context: what it cost (its own calls and its helpers), less the cache reads each of its calls saves when the turn starts at the prefix (at least 20k tokens) instead of the context it had, every call at the price of its own new length. Shown with a tip to start fresh, from $0.05 and a tenth of the turn | D2 D9 | A turn like the last one; the first turn after /clear also writes the cache | ≈ always |

### Overview

| Metric | Unit | How it is computed | Sources | Caveats | Estimate |
|---|---|---|---|---|---|
| **Context verdict** <a id="verdict_context"></a> `verdict_context` | level | good / watch / act, the worst of: turns until autocompact (`ctx_turns_left`: watch ≤ 15, act ≤ 5 — trusted only after `ctx_growth_deltas`, 2 turn-to-turn steps since the last compaction), headroom below the autocompact threshold (`ctx_headroom`: act ≤ 20 000, Claude Code's own "Context low" band), the window's size (`ctx_size`: watch ≥ 300 000) and MCP tools per the `/context` capture (`ctx_mcp`: watch ≥ 25 000) — never above the coach's context light for the same state (a quiet light reads Good). A Good verdict offers "/compact when you finish this task" only within `ctx_compact_do` (30 turns) and says the window is nearly all conversation at `ctx_messages` (≥ 0.8). Good before the first API call; the chart's forecast follows the same trust rule | D2 D3 | The MCP share counts only while a capture of the current window exists | when the threshold or the window is an estimate (turns_until_compaction, context_window) |
| **Spend verdict** <a id="verdict_spend"></a> `verdict_spend` | level | good / watch / act, the worst of: spend per minute over the last 15 minutes (`spend_rate`: watch ≥ $0.30, act ≥ $1.00), the share of a `--max-budget-usd` budget used (`spend_budget`: watch ≥ 0.75, act ≥ 0.90), the minutes until it halts at that rate (`spend_halt`: watch ≤ 60, act ≤ 15) and the account's spend limit used per the status line (`spend_limit`: watch ≥ 0.80). Names the last two jumps — from `spend_jump_from` (3) priced turns on, turns at ≥ 2× the median turn and ≥ $0.50, never the first (which writes the cache) — by what cost most in them: the agents launched (priced) or the located cache rebuilds (at the write price), else a costly turn; the Do follows the latest jump. The chart's line is the turns priced one by one (≈), the figure Claude Code's own count (`cost_combined`); past `spend_priced_gap` (2 %) apart, a readout names both | D2 D2a D3 D9 D11 | API-equivalent prices; a subscription is not billed per token | always |
| **Cost-per-turn verdict** <a id="verdict_cost_per_turn"></a> `verdict_cost_per_turn` | level | The last two priced turns' mean (a turn's own calls plus the agents it launched) against the median of the turns before them: watch at ≥ 2× and ≥ $0.50, act at ≥ 4× and ≥ $2.00 (`cost_turn_ratio`, `cost_turn_floor` — both must pass). The sentence names the cause: agents or located rebuilds when either is at least `cost_cause_share` (half) of the two turns' cost, else the context every turn re-sends. The figure is the median of every priced turn; an unpriced turn has no bar | D2 D2a D9 | Needs three priced turns; the `>200k` markers only with the status line's `exceeds_200k_tokens` | always |
| **Cache verdict** <a id="verdict_cache"></a> `verdict_cache` | level | From the cache hit ratio (`cache_hit`: watch ≤ 0.80, act ≤ 0.50, the cost body's tones), from the second turn with an API call. Counts the located rebuilds (the request chain, Claude Code 2.1.302+) that a habit avoids — an MCP tool came or went (a built-in tool Claude Code loads on demand does not count), an earlier message changed, effort or model changed, the TTL expired — and the Do is the habit of the costliest; with none, replying within the TTL. A chart that shows only the latest turns says how many of them it shows. The countdown turns warn inside `cache_countdown_1h` (5 min) of a 1 h entry or `cache_countdown_5m` (2 min) of a 5 m one | D2 D3 | Rebuilds are located only on transcripts with request lines | when the hit ratio comes from the transcript |
| **Tool-calls verdict** <a id="verdict_tool_calls"></a> `verdict_tool_calls` | level | good / watch / act, the worst of: the failed share (denials excluded) of the last three turns' calls from `tools_failed_from` (6) calls (`tools_failed`: watch ≥ 0.15, act ≥ 0.30), hook time per turn from trace spans (`tools_hooks`: watch ≥ 500 ms, act ≥ 2 000 ms), the most re-read file's whole reads with no edit between (`tools_reread`: watch ≥ 3) and reads per edit from `tools_reads_from` (15) reads (`tools_reads_per_edit`: watch ≥ 3) | D2 D8 D10 | Hook time needs OpenTelemetry trace spans | never |
<!-- metrics:end -->

## OpenTelemetry (optional)

`cctop install --otel` prints the `env` block for `~/.claude/settings.json` (cctop never writes it) and `cctop run --otlp` receives what Claude Code exports on a loopback port: metrics (exact tokens, cost, active time), logs (exact tool durations, API errors) and, since the traces beta, spans. Traces add exact permission-wait deciders (you, a rule, the classifier, a hook), API retries and the time they cost, and hook overhead per turn. The sources view (`m` on Context) shows `otel: metrics · logs · traces`, each lit once data of that kind has arrived.

Traces need two more lines in the block: `OTEL_TRACES_EXPORTER=otlp` and `CLAUDE_CODE_ENHANCED_TELEMETRY_BETA=1`. They are a Claude Code beta and are the only way to see who decided a permission.

**What it costs, and what cctop keeps.** Every exported span carries account identifiers (`user.email`, `user.id`, `organization.id`), and the interaction span carries the prompt unless `OTEL_LOG_USER_PROMPTS` is unset — keep it unset. cctop keeps none of that: its receiver stores an allowlist of timing and outcome attributes per span (never identifiers, prompts, content or tool inputs) and drops the rest even when present. It holds the last 2000 spans per session, refuses trace bodies over 4 MB (metrics and logs over 64 MB), and does not accept protobuf (`http/json` only). Spans whose names it does not know are counted, not stored.

To host the receiver on every `cctop run`, including the dashboards `cctop split` and `/cctop` open, put `otlp = "127.0.0.1:4318"` in `~/.config/cctop/config.toml`; `--otlp` still wins for one run. A second dashboard finds the port taken, says `OTLP receiver off` and runs without it, where `--otlp` given on the command line stops instead.

OTel data is live in `cctop run --otlp` only: `cctop query` and the pane run in other processes and do not see it. Without `--otlp`, or without traces, every surface is exactly what it was.

## Ask your session about it

`cctop query … --json` exposes every number, and the bundled `cctop-insights` skill teaches Claude Code to use it — ask *"why is my cache hit ratio low?"* in the session and get numbers plus one change to make. See [`plugin/skills/cctop-insights/SKILL.md`](plugin/skills/cctop-insights/SKILL.md).

## Install & attach

<!-- install:start -->
```
brew install tomstagl/tap/cctop           # currently v0.12.0; or: cargo install --locked --git https://github.com/tomstagl/cctop cctop-tui
claude plugin marketplace add tomstagl/cctop
claude plugin install cctop               # adds /cctop and cctop-insights
/cctop                                     # opens the dashboard: panel or terminal split
```
<!-- install:end -->

`/cctop` is the only command you need — see [Two ways to see
it](#two-ways-to-see-it) for what decides panel vs. terminal, and
[`docs/claude-code-panels.md`](docs/claude-code-panels.md) for how the panel
and the built-in `/diff` panel share one dock. If neither the panel nor a
multiplexer split can attach, `/cctop` prints exactly what is missing and how
to fix it — a rate-limit shim install, a terminal that isn't tmux/zellij/
WezTerm/Kitty/iTerm2/Ghostty, or `cctop run --session <id>` to run it by hand in a
second terminal.

## Repository

| Path | What |
|---|---|
| `tasks/prd-cctop.md` | Product requirements, v1.1 |
| `ralph/prd.json` | 43 dependency-ordered implementation stories |
| `plugin/skills/` | Claude Code plugin skills |
| `brand/` | Logo (SVG/PNG), build script, candidates |

## License

[MIT](LICENSE). Brand fonts are IBM Plex under the [SIL OFL](brand/fonts/LICENSE.txt).
