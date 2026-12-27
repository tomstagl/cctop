# cctop pane — verification

The pane is the cctop dashboard drawn inside Claude Code's own TUI through the
function-hooks plugin API (early access, `CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1`).
Its module lives in `plugin/hooks/pane.tsx`.

Two kinds of checks live here:

- **Automated** checks run in CI and on every story (`npm run typecheck`,
  `npm test`, `cargo test`). The headless load check below and everything
  else that needs the `claude` CLI (`claude plugin validate --strict
  ./plugin`, the contract surface against the installed Claude Code, the
  version pins) run in CI's `contract` job — on every push and daily, against
  the latest Claude Code release — through `scripts/check-contract.sh`
  (`make check-contract` here). The job writes §A's result line to its step
  summary; a person copies it into the `Last automated run:` line below when
  recording a run by hand.
- **End to end** (`make check-pane`, local: it needs `claude` and `tmux`):
  the docked pane in a real Claude Code, fed with a recorded session, at
  several widths and chart modes. It shows that the pane draws, reacts to a
  click and follows the session. It says nothing about how a real terminal
  looks, so it replaces no live check.
- **Live** checks need a person at a real terminal (a docked pane at a given
  width, hotkeys, `/reload-plugins`, CPU, latency, `cctop split` in tmux or
  Apple Terminal). An agent never marks these as passed.

Every item ends in a `Result:` line. `Result: pending` means nobody has run it
yet. A **person** fills it in with `pass` or `fail`, the date and the Claude
Code version they ran it on. Automated tooling must not touch `Result:` lines.

## A. Headless load check (US-001)

Confirms that Claude Code admits the hooks module, that it registers its
command, and that the engine refused nothing the module asked for.

Setup: a checkout of this repository, `claude` 2.1.269 or newer on `PATH`, and
`plugin/.claude/types/claude-code.d.ts` written by the same version (its first
line names it).

Command (from the repository root):

```
CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1 claude -p --plugin-dir ./plugin --debug --max-turns 1 'say ok'
echo "exit $?"
```

With `-p`, `--debug` writes to a log file, not to stderr. The newest log is
`~/.claude/debug/latest` (a symlink to `~/.claude/debug/<session-id>.txt`).
Grep it:

```
grep -cE 'hooks module cctop(@[A-Za-z0-9_.-]+)? loaded' ~/.claude/debug/latest   # expect 1
grep -c '/cctop-pane listed' ~/.claude/debug/latest            # expect 1
grep 'cctop: plugin ' ~/.claude/debug/latest                    # expect one line ending "self-check ok"
grep -i 'refused' ~/.claude/debug/latest                        # expect no output
grep 'hook failed' ~/.claude/debug/latest                       # expect no output
```

Expected:

- `claude -p` prints `ok` (or similar) and exits 0.
- The log holds one line `hooks module cctop loaded (... ); events: session.start,command.run,ui.render`
  — since 2.1.278 `hooks module cctop@inline loaded (worker, environment 1, tier user); events: …`:
  the plugin is named with its source (`@inline` under `--plugin-dir`).
- The log holds `$.command.register (cctop): /cctop-pane listed`.
- The log holds one `$.ui.log` line `cctop: plugin <version> (hooks contract
  <TESTED_WITH>) loaded; self-check ok` (plugin 0.8.0+): session.start's
  check of the clock, `HOME` and the session id. A `self-check failed: …`
  line names the surface that moved and is the one line to read when a
  Claude Code release breaks the contract (issue #4).
- No line contains `refused` or `hook failed`.
- `~/.cctop/pane/<session>.json` holds `loaded: true`, `open: false`, the
  plugin's `version` (read before the marker since 0.8.0; earlier modules
  wrote `null` here in a `-p` run), `testedWith` and `selfCheck: "ok"`.

The same check without a model call, and so without credentials — what CI
runs (`.github/workflows/ci.yml`, the `contract` job) through
`scripts/check-contract.sh`: the prompt is `noop`, with `</dev/null` and
`HOME` and `CLAUDE_CONFIG_DIR` pointing at a temp dir. `session.start` fires
like in any run, and the run then stops at "Not logged in". That non-zero
exit is the expected pass path; the checks above read the debug log and the
marker. The contract surface is read from the installed binary by
`scripts/extract-dts.py` (needs `zstd`) and diffed against the checked-in d.ts.
The script's result line has the shape of the Result line below, with
`exit 1 (Not logged in, expected without credentials)` in place of `exit 0`.

```
HOME=$(mktemp -d) CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1 claude -p --debug --plugin-dir ./plugin "noop" </dev/null
```

Known benign line: `[WARN] plugin cctop: options requested but its manifest
declares no userConfig; every option reads as absent`. The plugin declares no
`userConfig`, so every option is absent; nothing is refused.

Why the command is `/cctop-pane` and not `/cctop`: on 2.1.269 the engine
reserves `/cctop` for the plugin's own skill (`/cctop:cctop`) and refuses
`$.command.register({ name: "cctop" })` with
`"/cctop" refused: it is the plugin's /cctop:cctop`. This resolves open
question 1 of `tasks/prd-cctop-pane.md`: the native command is `cctop-pane`,
and `/cctop` keeps resolving to the skill, which is the fallback path.

Last automated run: 2026-12-27 (the v0.12.0 release: the resident engine, the page views, the whole window, charts in the apps), Claude Code 2.1.358 with the contract regenerated against it, `TESTED_WITH` 2.1.358, `READ_FROM` still 2.1.337 (the build carries bytecode only: the constants are unverified since), plugin 0.14.0, by the agent through `scripts/check-contract.sh` (no model call): all ten checks ok — load line present, `/cctop-pane listed`, `cctop: plugin 0.14.0 (hooks contract 2.1.358) loaded; self-check ok`, nothing refused, no `hook failed` or `cctop: … failed` line, marker written, contract surface unchanged, validator and version pins green. Earlier: 2026-12-05 (the v0.11.0 release: `/cctop-pane mini` reverted, `otlp` in config.toml, the POC 7 overview), Claude Code 2.1.337 with the contract regenerated against it (`full` added to `e.props.placement` and `$.ui.open`'s placement, `overflowY` on `Box`, card buttons, `$.process.open` — `npm run typecheck` named one call site, the render hook's placement, now mapped to `dock` for any seat but `inline` and `widget`), `TESTED_WITH` and `READ_FROM` 2.1.337, every probed harness fact unchanged (the threshold probe's pattern widened: the buffer now sits in `Math.min(e-BUFFER,o.compactAtMost??1/0)`), plugin 0.13.0, by the agent through `scripts/check-contract.sh` (no model call): all ten checks ok — load line present, `/cctop-pane listed`, `cctop: plugin 0.13.0 (hooks contract 2.1.337) loaded; self-check ok`, nothing refused, no `hook failed` or `cctop: … failed` line, marker written, contract surface unchanged, validator and version pins green. Earlier: 2026-11-28 (the v0.10.0 release: PRDs 0–7 and the mod pane), Claude Code 2.1.332, plugin 0.12.0, by the agent through `scripts/check-contract.sh` (no model call): all ten checks ok — load line present, `/cctop-pane listed`, `cctop: plugin 0.12.0 (hooks contract 2.1.332) loaded; self-check ok`, nothing refused, no `hook failed` or `cctop: … failed` line, marker written, contract surface unchanged, validator and version pins green. Earlier: 2026-09-29 (the v0.9.1 release: pricing only, the module unchanged), Claude Code 2.1.284, plugin 0.10.0, by the agent through `scripts/check-contract.sh` (no model call): all ten checks ok — load line present, `/cctop-pane listed`, `cctop: plugin 0.10.0 (hooks contract 2.1.284) loaded; self-check ok`, nothing refused, no `hook failed` or `cctop: … failed` line, marker written, contract surface unchanged, validator and version pins green. Earlier: 2026-09-29 (the daily `contract` job had been red since 2.1.283; PR #19's runs showed the same), Claude Code 2.1.284 with the contract regenerated against it (`$.process.spawn`, `isStdoutTruncated` / `isStderrTruncated` on `$.process.run`'s result, `startedAt` on `SessionUsage`, `$.ui.open` resolving `{ isPlaced }` — additive; `npm run typecheck` named one call site, the poller's engine facade, which took the whole of `$.process` and now takes `run` alone, and the fake engine's results and usage), `TESTED_WITH` and `READ_FROM` 2.1.284, every probed harness fact unchanged (the output-reserve probe's pattern widened: the lookup now takes `e.model`) — released as plugin 0.10.0 / cctop v0.9.0 (release: v0.9.0), by the agent through `scripts/check-contract.sh` (no model call): load line present, `/cctop-pane listed`, `cctop: plugin 0.10.0 (hooks contract 2.1.284) loaded; self-check ok`, nothing refused, no `hook failed` line, no `cctop: … failed` line, marker written with `loaded: true`, `version: "0.10.0"`, `testedWith: "2.1.284"`, `selfCheck: "ok"`; contract surface unchanged; validator and version pins green. Earlier: 2026-09-20 (the daily `contract` job went red when npm's latest reached 2.1.278; PR #10's runs showed the same), Claude Code 2.1.278 with the contract regenerated against it (an `Image` element, sub-cell pointer coordinates, `$.ui.panes()` / `$.ui.root()`, `$.prompt.read()`, a budget on `next`, four events; `$.fs.read` overloaded for bytes and `$.prompt.fill`'s result widened — additive; `npm run typecheck` named the fake engine's `read` and `fill` and no call site of the pane; the load line now reads `hooks module cctop@inline loaded (worker, environment 1, tier user)`, which the check accepts since this run), `TESTED_WITH` and `READ_FROM` 2.1.278, every probed harness fact unchanged — released as plugin 0.9.0 / cctop v0.8.0 (release: v0.8.0), by the agent through `scripts/check-contract.sh` (no model call): exit 0, load line present, `/cctop-pane listed`, `cctop: plugin 0.9.0 (hooks contract 2.1.278) loaded; self-check ok`, nothing refused, no `hook failed` line, no `cctop: … failed` line, marker written with `loaded: true`, `version: "0.9.0"`, `testedWith: "2.1.278"`, `selfCheck: "ok"`; contract surface unchanged; validator and version pins green. Earlier: 2026-09-17 (the v0.7.0 release, issue #4), Claude Code 2.1.274 with the contract regenerated against it (`$.agent.register`, `position: "absolute"` on `Box`, a `Markdown` element — additive; `npm run typecheck` names no call site; the first run of `make check-contract` on this machine caught the drift, 32 declarations named), the module released as plugin 0.8.0, by the agent through `scripts/check-contract.sh` (no model call): exit 0, load line present, `/cctop-pane listed`, `cctop: plugin 0.8.0 (hooks contract 2.1.274) loaded; self-check ok`, nothing refused, no `hook failed` line, no `cctop: … failed` line, marker written with `loaded: true`, `version: "0.8.0"`, `testedWith: "2.1.274"`, `selfCheck: "ok"`; contract surface unchanged; validator and version pins green. Earlier: 2026-09-16 (the v0.6.0 release, Console — schema 2), Claude Code 2.1.273, the contract unchanged (`make check-types` matches it), the module released as plugin 0.7.0, by the agent: exit 0, load line present, `/cctop-pane listed`, no `refused` or `hook failed` line, no `cctop: … failed` line, marker written with `loaded: true`, `open: false`, `loadedAt` and `heartbeatAt` 12 ms apart. Earlier: 2026-09-16 (the v0.5.0 release), Claude Code 2.1.273, the contract unchanged (`make check-types` matches it), the module released as plugin 0.6.0, by the agent: exit 0, load line present, `/cctop-pane listed`, no `refused` or `hook failed` line, no `cctop: … failed` line, marker written with `loaded: true`, `open: false`, `loadedAt` and `heartbeatAt` 25 ms apart. Earlier: 2026-09-16, Claude Code 2.1.273 with the contract regenerated against it (a `vscode` render surface added, nothing the pane calls changed), the module of plugin 0.5.0, by the agent: exit 0, load line present, `/cctop-pane listed`, no `refused` or `hook failed` line, no `cctop: … failed` line, marker written with `loaded: true`, `open: false`, `loadedAt` and `heartbeatAt` 15 ms apart. Earlier: 2026-09-15, Claude Code 2.1.272, plugin 0.4.1 (issue #3), by the agent: exit 0, load line present, `/cctop-pane listed`, no `refused` or `hook failed` line, no `cctop: … failed` line, and `~/.cctop/pane/<session>.json` written with `loaded: true`, `open: false` and ISO timestamps (`loadedAt` and `heartbeatAt` 15 ms apart: two clock round trips) for a session whose pane was never opened — the case of issue #3's comment. Earlier: 2026-09-12, Claude Code 2.1.269, the same result.
Claude Code version:
Result: pending

## B. Live checks (US-010)

Every item below needs a person at a real terminal. Read `/cctop-pane` as the
native command (US-001's resolution of PRD open question 1) and `/cctop`/
`/cctop:cctop` as the plugin's skill, which is the fallback path when function
hooks are off or before its module is accepted.

1. **Slash-menu entry.** `/cctop-pane` appears in the slash-command
   typeahead with the description `Open the cctop dashboard pane` and the
   hint `[view|close]`.
   Setup: `CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1 claude --plugin-dir ./plugin`.
   Keys: type `/cctop-` and read the menu.
   Expected: one entry, `/cctop-pane`, with that description and hint.
   Claude Code version:
   Result: pending

2. **Docks at 144 columns.** In `/tui fullscreen` at a 144-column terminal,
   `/cctop-pane` docks a pane beside the transcript whose body reads `cctop`.
   Setup: terminal resized to 144 columns; `CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1
   claude --plugin-dir ./plugin`; `/tui fullscreen`.
   Keys: `/cctop-pane`.
   Expected: a docked pane appears to the right of the transcript (not
   inline above the prompt).
   Claude Code version:
   Result: pending

3. **Docks at 110 columns.** Same as item 2 but at exactly 110 columns (the
   d.ts's documented minimum dock width).
   Setup: terminal resized to 110 columns; same session setup as item 2.
   Keys: `/cctop-pane`.
   Expected: the pane still docks (does not fall back to inline) at 110
   columns.
   Claude Code version:
   Result: pending

4. **Inline in `/tui default`.** In the classic renderer the pane draws its
   short form inline above the prompt instead of docking.
   Setup: `CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1 claude --plugin-dir ./plugin`;
   `/tui default`.
   Keys: `/cctop-pane`.
   Expected: the pane's content is drawn inline, above the prompt; no docked
   pane appears.
   Claude Code version:
   Result: pending

5. **Toggle.** `/cctop-pane` with no argument opens the pane, and running it
   again closes it.
   Setup: pane closed; `/tui fullscreen`.
   Keys: `/cctop-pane`, then `/cctop-pane` again.
   Expected: first run opens the pane; second run closes it.
   Claude Code version:
   Result: pending

6. **`close` argument.** `/cctop-pane close` closes an open pane.
   Setup: pane open (`/cctop-pane`).
   Keys: `/cctop-pane close`.
   Expected: the pane closes; running `/cctop-pane close` again while already
   closed is a harmless no-op.
   Claude Code version:
   Result: pending

7. **View argument.** `/cctop-pane tools` opens the pane straight to the
   Tools view without a further keypress.
   Setup: pane closed.
   Keys: `/cctop-pane tools`.
   Expected: the pane opens with Tools (view 2) drawn, view bar shows it
   selected.
   Claude Code version:
   Result: pending

8. **The skill still resolves; the one-liner when the pane is already
   open.** Resolves PRD open questions 1 and 2 together — record which
   event(s) the debug log shows for the skill invocation in both cases.
   Setup (a): pane closed, function hooks enabled.
   Keys (a): `/cctop:cctop`.
   Expected (a): the skill behaves as it did before the pane existed (offers
   `cctop install` / runs `cctop split`, per `plugin/skills/cctop/SKILL.md`);
   note in this file which of `skill.prompt`/`command.run` the debug log
   shows.
   Setup (b): pane open (`/cctop-pane`), function hooks enabled.
   Keys (b): `/cctop:cctop`.
   Expected (b): the model's only reply is the one line `cctop is open in the
   side pane.`; it runs no tool; the debug log lists `skill.prompt` firing.
   Claude Code version:
   Result: pending

9. **The view bar in the pane.** The bar `cctop  Overview  Tools …` is the
   pane's first row, the current view inverse, the others plain Buttons
   without hotkeys; nothing is drawn in the band above the prompt, and a
   digit typed into the empty composer stays there. Verified at 110, 144
   and 200 columns.
   Setup: pane open and docked, at each of 110/144/200 columns in turn.
   Keys: type `2` into the empty composer and wait a second; clear it; click
   `Tools` in the bar; then `ctrl+x tab`, `tab` to `Files`, `enter`, `esc`.
   Expected: the `2` stays in the composer and the pane does not change; the
   click switches to Tools and the bar reads `cctop  Overview  Tools …`
   with `Tools` inverse; the keyboard route switches to Files; the plain
   Buttons draw as their bare label (no `:`, no `[ ]`) — if they draw
   otherwise, `viewBar` in `pane.tsx` must drop `plain` for the `[ Label ]`
   chrome. Nothing appears above the prompt.
   Claude Code version:
   Result: pending

10. **Resize persists to settings.** `ctrl+x` arrows resize the docked pane
    and the engine persists the width to `pluginPanes.dockColumns`.
    Setup: pane open and docked, focused (`ctrl+x tab`).
    Keys: `ctrl+x` left-arrow / right-arrow a few times; then open
    `/config` (or inspect the user's `settings.json`).
    Expected: the pane visibly narrows/widens with each keypress; a
    `pluginPanes.dockColumns` value is present in settings and matches the
    resized width.
    Claude Code version:
    Result: pending

11. **Advisor matches the CLI.** The pane's Advisor view's top row is the
    coach's slot occupant, the same one the binary reports.
    Setup: pane open, `cctop` binary present, a session with at least one
    nudge (the TUI dashboard running in a split makes the occupant the
    running dashboard's, persisted in `~/.cctop/<session>.advisor.json`).
    Keys: `/cctop-pane advisor`; separately, in a shell, run
    `cctop query advice --session <id>`.
    Expected: the pane's top Advisor row (headline / evidence) matches
    `primary` of the CLI's schema-2 JSON for the same session id, and the
    rows below it are `items` in order; with a TUI running beside it, the
    TUI's Advisor row and its dashboard nudge name the same rule.
    Claude Code version:
    Result: pending

11a. **Coach matches the CLI.** The pane's Coach view is the coach object.
    Setup: pane open, `cctop` binary present.
    Keys: `/cctop-pane coach`; separately, in a shell, run
    `cctop query coach --session <id>` and `cctop query coach --line`.
    Expected: the state line, the four light rows and the nudge's two lines
    are the JSON's `state.line`, `lights[].text` and `nudge.line1/line2`
    byte for byte; the status line under the prompt is `--line`'s output
    (L0 at ≥ 80 body columns, L1 below); `[1 fill]` appears only for a
    prompt- or slash-class action and writes it into the prompt box without
    submitting; `[2 snooze]` removes the nudge and `cctop query coach` on
    the same id shows it under `snoozed`.
    Claude Code version:
    Result: pending

12. **Context % is live.** Engine-native values (no `cctop` binary needed)
    update promptly after a turn.
    Setup: pane open on Overview.
    Keys: send any prompt and wait for the response to finish; watch the
    Context percent field.
    Expected: the Context percent reflects the new usage within 1 s of the
    response completing.
    Claude Code version:
    Result: pending

13. **Open latency.** `/cctop-pane` opens fast enough to feel instant.
    Setup: pane closed, fullscreen renderer, function hooks enabled.
    Keys: type `/cctop-pane`, press Enter, and time until the pane's content
    is drawn (a screen recording or a stopwatch is enough precision).
    Expected: under 500 ms from Enter to the pane's body being visible.
    Claude Code version:
    Result: pending

14. **`/reload-plugins` reopens the pane.** US-008's `{ open, view }`
    restore from `$.store` on `session.start`.
    Setup: `CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1 claude --plugin-dir
    ./plugin`, `/tui fullscreen`, `/cctop-pane tools`.
    Keys: `/reload-plugins`.
    Expected: the pane reopens by itself, still on the Tools view, without a
    further command.
    Claude Code version:
    Result: pending

15. **Idle CPU.** Claude Code's CPU stays low while the pane sits idle
    (US-008: 10 s idle poll cadence, redraws throttled to 4/s).
    Setup: pane open, no turn running.
    Keys: `top -pid $(pgrep -n claude)` for about a minute; read the `%CPU`
    column.
    Expected: under 2 %.
    Claude Code version:
    Result: pending

16. **Turn latency is unaffected.** Loading the hooks module adds no
    perceptible per-turn cost.
    Setup: two runs of 20 turns each from the repository root:
    `for i in $(seq 20); do time claude -p --max-turns 1 'say ok'; done`
    once with `CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1 --plugin-dir ./plugin` and
    once with neither.
    Keys: none beyond running the loop; record the average wall-clock time
    of each set of 20.
    Expected: the two averages differ by less than 1 %.
    Claude Code version:
    Result: pending

17. **Flag off: fallback still works.** Without function hooks, `/cctop`
    (the skill) still uses `cctop split` exactly as before this feature.
    Setup (a): inside a tmux session, function hooks NOT set (no
    `CLAUDE_CODE_ENABLE_FUNCTION_HOOKS`), `claude --plugin-dir ./plugin`.
    Keys (a): `/cctop`.
    Expected (a): tmux still splits a right-hand pane running the TUI, as it
    did before this feature.
    Setup (b): Apple Terminal (no multiplexer), function hooks NOT set.
    Keys (b): `/cctop`.
    Expected (b): a new Terminal window opens running the TUI (US-011's
    `open -na Terminal <file.command>`), not a new tab.
    Claude Code version:
    Result: pending

18. **Marker file toggles `open`.** `~/.cctop/pane/<session id>.json`
    tracks whether the pane is open, for the skill's short-circuit (US-009)
    and for `cctop split`'s own check.
    Setup: pane closed; note the session id (`$.session.id` / the id in the
    marker filename once created).
    Keys: `/cctop-pane` to open, read the marker file; then close the pane
    with `ctrl+x x` (or `/cctop-pane close`), read the marker file again.
    Expected: after opening, `open: true` with a fresh `heartbeatAt`; after
    closing, `open: false` with a fresh `heartbeatAt`; no further `cctop
    query` calls appear in the debug log after the close.
    Claude Code version:
    Result: pending

19. **`cctop split` short-circuits on an open pane.** Running `cctop split`
    from a shell while the pane is already open for that session does not
    open a second dashboard (US-009's `pane_marker_open`).
    Setup: pane open (`/cctop-pane`, function hooks enabled).
    Keys: from a separate shell, `cctop split --session <id>` (the id from
    the marker file of item 18).
    Expected: prints `cctop pane is already open in this session`, exits 0,
    and opens no terminal split or window.
    Claude Code version:
    Result: pending

20. **No stale marker false-positive.** `/cctop` on a build *without*
    function hooks (or before accepting the plugin's hooks module) still
    falls through to `cctop split` when there is no fresh open marker.
    Setup: no `CLAUDE_CODE_ENABLE_FUNCTION_HOOKS`, no marker file for this
    session (or one with `open: false` / a stale `heartbeatAt`).
    Keys: `/cctop`.
    Expected: the skill's step 3 (`plugin/skills/cctop/SKILL.md`) finds no
    fresh `open: true` marker and falls through to `cctop split` exactly as
    it did before US-009.
    Claude Code version:
    Result: pending

21. **`/diff` hides the pane and says so.** With the cctop pane docked, `/diff`
    takes the dock: the pane disappears and, within a few seconds (the next
    redraw the module asks for), the status line under the prompt reads
    `cctop pane hidden behind the /diff panel: run /diff to show it`.
    Setup: `/tui fullscreen`, ≥ 110 columns, `/cctop-pane` docked.
    Keys: `/diff`; wait up to 12 s.
    Expected: the diff panel shows where the pane was; the status line
    appears; `/diff` again removes the diff panel, the cctop pane is back on
    its previous view and the status line is gone.
    Claude Code version:
    Result: pending

22. **An open while hidden answers "not shown".** With the diff panel showing,
    `/cctop-pane tools` answers `cctop pane on Tools is open but not shown:
    the /diff panel holds the side dock. Run /diff …`, and `/diff` then shows
    the pane on the Tools view.
    Setup: as item 21, diff panel showing.
    Keys: `/cctop-pane tools`, then `/diff`.
    Claude Code version:
    Result: pending

23. **`cctop pane status` inside the session.** `!cctop pane status` (the
    shell prefix) prints every line `✓` and `pane open, docked (N columns)`
    while the pane is docked; without the flag, in a fresh shell, it prints
    the `✗` lines with their actions and exits 2.
    Setup: as item 21.
    Keys: `!cctop pane status`.
    Claude Code version:
    Result: pending

24. **`/clear` rotates the session id under the pane** (issue #2). `/clear`
    starts a new transcript under a new id in the same process and fires no
    `session.start`; the module re-reads the id on every turn and poll and
    follows it.
    Setup: `/tui fullscreen`, ≥ 110 columns, `cctop` binary installed,
    `/cctop-pane` docked, one prompt answered; note the session id in the
    marker filename (`ls -t ~/.cctop/pane | head -1`).
    Keys: `/clear`, then one short prompt (`say ok`); wait for the answer.
    Expected: the header shows `turn 1` and a context of a few k tokens; the
    Tools view fills again within 2 s of the turn; the debug log shows
    `cctop: session <old id> rotated to <new id>: following it` and its
    `cctop query … --session <new id>` lines, and no `no session matches`
    line; `~/.cctop/pane/<old id>.json` reads `open: false`,
    `~/.cctop/pane/<new id>.json` reads `open: true` with a fresh
    `heartbeatAt`; `!cctop pane status` reports the pane open.
    Claude Code version:
    Result: pending

25. **The clock is a Promise on Claude Code ≥ 2.1.271** (issue #3). 2.1.271
    turned `$.clock.now()` into a host event; plugin 0.4.1 awaits every
    reading. A session with the pane never opened must be silent and must
    still write its marker, and an opened pane must fill.
    Setup: Claude Code 2.1.272, plugin 0.4.1 (`claude plugin marketplace
    update cctop && claude plugin update cctop@cctop`, then a restart),
    function hooks on, `cctop` binary installed, `--debug`; note the session
    id (`!cctop pane status` prints it in its first line; `ls -t
    ~/.cctop/pane | head -1` names whichever open pane heartbeat last,
    which is another session's when several are open).
    Keys: one short prompt (`say ok`) with the pane closed; `!cctop pane
    status`; then `/cctop`; wait one poll (≤ 10 s).
    Expected: the transcript shows no `cctop:` line at start-up and the
    debug log no `hook failed`, `Invalid Date` or `takes a non-negative
    number of milliseconds` line; `~/.cctop/pane/<session id>.json` exists
    with `loaded: true`, `open: false` and ISO timestamps; `!cctop pane
    status` shows the hooks-module line ✓; `/cctop` docks the pane, its
    header reads `hooks 2.1.272`, and every light is filled within one poll
    (no `waiting for cctop`).
    Claude Code version: 2.1.273
    Result: pass, 2026-09-16, Claude Code 2.1.273, plugin 0.7.0

26. **The Agents view's columns and the combined cost** (the agent-costs
    PRD). The pane's Agents view lists each subagent as the TUI's agents
    view does — type, model family, time, tokens, `≈$`, `ret`, waste with
    its reason — and the Overview's row 2 prints the combined cost with its
    mark, row 6 `wasted ≈$X` once an agent was killed or came back empty.
    Setup: as item 25; a session that launched two agents, one of them
    stopped with `TaskStop` while it ran (`Explore` something, then stop it
    from the task list), one that returned.
    Keys: `/cctop agents` (or the view bar); then the Overview.
    Expected: two agent rows within one poll of the task notifications;
    the stopped one `✗ … killed` with its dollars, the returned one with a
    `ret` count and `0.00`; below 58 body columns the model and `ret`
    columns are gone and the waste column stays; the Overview's row 2 reads
    `≈$…` with `agents ≈$… (N %)` in its detail and row 6 ends with
    `wasted ≈$…`; `cctop query agents --session <id> | jq .totals` agrees
    with the rows.
    Claude Code version:
    Result: pending

27. **The team group and the team's part of the cost** (the team-costs
    PRD). The pane's Agents view lists the teammates of a team the session
    leads under the subagents — a `team N · M active · ≈$X` group row, then
    one row per member with the TUI's columns: glyph, name, model family,
    time, `ctx`, `tok`, `$` with its mark, human/machine turns, the status
    word — and the Overview's row 2 carries `team ≈$X (P %, N of M)` in its
    detail, row 6 `team ≈$X`.
    Setup: as item 25; a session that spawned two teammates through the
    `Agent` tool (`Agent` with `name` and `team_name`, or a `/team` flow),
    one of which has ended (its transcript ends with a `cost-state`) while
    the other still works.
    Keys: `/cctop agents` (or the view bar); then the Overview; then, in
    the TUI, `6` and Enter, and `a` on Panel 2.
    Expected: the group row within one poll of the second spawn, marked
    `≈` while a teammate works; the ended member `○ … ended` with an exact
    figure (no `≈`, Claude Code's own `totalCostUSD`), the working one
    `● …` with `≈`; below 58 body columns the model and `ctx` columns are
    gone and the status word stays; the Overview's row 2 reads `≈$…` with
    `team ≈$… (N %, 2 of 2)` in its detail and row 6 `team ≈$…`; `cctop
    query agents --session <id> | jq .team` says `source: "config"` while
    `~/.claude/teams/session-<id8>/` exists and `"transcripts"` after the
    team ended and the directory went, with the same members either way;
    the TUI's team rows and the pane's are the same characters at 120
    columns; `a` on Panel 2 takes the team out (`main only`) and back.
    Claude Code version:
    Result: pending

28. **A plain Button with no hotkey draws only its label** (Console,
    PRD dashboard-v2 US-109). Every part of a Console cell after the first
    — the rest of the label, the padding — is a `plain` Button without a
    `hotkey`; the d.ts says such a Button draws the label alone. If the
    engine draws chrome around it, the cells stop being one run of text.
    Setup: as item 25, plugin 0.7.0 (Console), cctop 0.6.0 or newer, a
    docked pane at 162 columns (67 body columns) on a live session.
    Keys: `/cctop`; look at rows 2–4 of the Overview.
    Expected: each cell reads `1: ctx 35% 616k left` as one run — the digit
    in the accent colour, a colon, the label, no brackets and no second
    digit anywhere in the row; the three (two below 80 body columns) cells
    of a row sit at the same column stops as the TUI's at the same width
    (`cctop run --once --session <id> --size 67x24`, the same characters).
    Claude Code version: 2.1.273
    Result: pass, 2026-09-16, Claude Code 2.1.273, plugin 0.7.0

29. **The hover scope lights a Button whose label is only spaces**
    (Console). A cell's padding is a Button of spaces so that the whole
    area presses and lights (FR-13); the d.ts says a `scope` lights every
    element drawn with it while any is hovered, and says nothing about a
    label of spaces.
    Setup: as item 28, a terminal with mouse reporting on.
    Keys: hover the empty tail of a cell (the spaces after `616k left`),
    then the digit, then the label; click the tail.
    Expected: hovering any part inverts the whole cell — digit, label and
    padding together, and nothing of the neighbouring cell; a click on the
    padding swaps the body exactly as a click on the digit does (the rule
    line reads `─── context …`); the act line lights and presses as one
    area too, `a: advisor` included.
    Claude Code version: 2.1.273
    Result: fail, 2026-09-16, Claude Code 2.1.273, plugin 0.7.0 — each Button inverts on its own, not the cell

30. **Six Buttons in one band each claim a bare digit** (Console, FR-15).
    The cells carry `hotkey` `1`–`6`, the act line `a`, home `0`; the
    d.ts says a digit presses from an empty composer and that of two
    Buttons on one hotkey the later wins — it does not say six digits in
    one pane are all honoured.
    Setup: as item 28, the composer empty.
    Keys: `1`, `2`, `3`, `4`, `5`, `6`, `a`, `0` in turn; then type a
    character into the composer and press `3`.
    Expected: each digit swaps the body (the rule line names it and that
    cell alone turns green and bold), `a` opens the advisor body, `0`
    returns to events; with text in the composer the digit goes to the
    composer and nothing swaps; nothing else in Claude Code reacts to the
    digits (no view switch, no dialog).
    Claude Code version:
    Result: pending

31. **The real `bodyColumns` at 35 / 54 / 67 / 85** (Console, PRD
    dashboard-v2 §3.6). The dock arithmetic — `min(floor(columns × 0.45),
    90, columns − 70)`, then the borders and the grip — was traced from the
    binary, not measured on a screen; the width ladder (three cells per
    row at 80, the middle cell form at 28, the act line's tail at 66 and
    its full copy at 72) is pinned to those four widths.
    Setup: as item 28; `~/.cctop/pane/<session>.json` holds `bodyColumns`
    after each render — the marker is the only source (`pane.tsx` writes
    no width line to the debug log; `cctop pane status` prints the
    marker's figure as `docked (N columns)`). A persisted `ctrl+x` resize,
    `pluginPanes.dockColumns` in `~/.claude.json`, replaces the ladder
    with `min(columns − 70, max(24, dockColumns))`
    (`docs/claude-code-panels.md` §4): remove the key with Claude Code
    stopped to read the default, or record which of the two was set.
    Keys: resize the terminal to 110, 132, 162 and 200 columns, `/cctop`
    at each, and read `bodyColumns` from the marker file.
    Expected: `bodyColumns` 35, 54, 67, 85 (±1 for the grip) at the four
    terminal widths; at 35 two short cells per row and no `a: advisor`
    tail, at 54 two short cells and the short act copy, at 67 two middle
    cells, at 85 three wide cells with the full act copy; the pane's rows
    at each width are the TUI's at `--size <bodyColumns>x24`, row for row,
    the footer aside; below 110 columns no dock, the inline strip above the
    prompt: the status line, the engine's usage line, the coach's line, the
    act line.
    Claude Code version:
    Result: pending

32. **`? keys` expands the rule line and collapses it again** (Console,
    PRD dashboard-v2 US-106). Console has no footer; the rule line's right
    half is `0: home  ·  ? keys`, and `?` (the TUI) or a click on `? keys`
    (the pane, a plain Button without a hotkey — the engine takes digits
    and lowercase letters only) turns it into the open body's key map: the
    body's own keys, then the global ones in the TUI, the pane's hotkeys
    and pointer targets in the pane.
    Setup: as item 28.
    Keys: `?` in the TUI (`cctop run`), then `?` again; in the pane, click
    `? keys`, then click the key map.
    Expected: in the TUI the tail reads `0: home  ·  Enter panel  ·  1-6 a
    0 body  ·  Esc home  ·  c coach  ·  A ask  ·  t theme  ·  p pause  ·  L
    sessions  ·  q quit` cut at the width with `…`, and `?` again restores
    `? keys`; the help overlay is not what `?` opens on Console (it is in a
    panel and the coach view); in the pane the click swaps the tail for
    `1-6 a 0 body  ·  click a cell, the act line or home  ·  the view bar
    for the other views` and a click on that text collapses it; the rows
    above and below do not move on either surface.
    Claude Code version:
    Result: pending

33. **The workflow strip appears while a run is live** (the workflows PRD
    §4.5, FR-7). A second header row, ` wf     ▸ <phase> <res>/<started>
    ✗<failed> <cause>×<n> $<run$> <ratio>×main  <name>`, sits under the header
    and above the six cells while a run is `Live` or `Stalled`.
    Setup: as item 28, cctop and the plugin from `workflows-prd`; a small
    workflow ready to start (two phases, a handful of agents); `cctop run`
    in a second terminal on the same session.
    Keys: `0` (home, the events body) in the TUI and in the pane; then ask
    Claude to run the workflow.
    Expected: within 5 s of the launch the strip appears in both, the same
    characters at the same width; its phase field names the phase that is
    running and moves on when the next one starts; the counts are that
    phase's, the dollars the run's; the body below loses one line and
    nothing else moves.
    Claude Code version:
    Result: pending

34. **The strip goes when the run ends; the detail says `completed`**
    (the workflows PRD §4.1, §4.5).
    Setup: as item 33, the run of item 33 left to finish.
    Keys: none until the completion notification; then `/cctop-pane agents`
    and press the run's row; in the TUI the agents view, `Enter` on the
    run's group row.
    Expected: within 5 s of the notification the strip is gone and the
    dashboard reads as it did before the launch; the run detail's first row
    reads `completed` in both, with its duration and dollars.
    Claude Code version:
    Result: pending

35. **When the run record is first written** (the workflows PRD §8 Q1).
    `<session>/workflows/<run>.json` was only ever seen after a run ended;
    whether it appears at launch, per phase or only at the end decides
    whether the run's name and the pointer exist while it is live.
    Setup: as item 33; `ls -lT ~/.claude/projects/<project>/<session>/workflows/`
    run every few seconds from the launch on (the journal is
    `<session>/subagents/workflows/<run>/journal.jsonl`).
    Keys: none.
    Expected: record here the time the file first appeared against the
    launch, the phase changes and the completion notification, and whether
    its `status` was already set when it appeared.
    First written:
    Claude Code version:
    Result: pending

36. **Whether a resume appends a second `launched` line** (the workflows
    PRD §8 Q2). Both recorded runs show one `launched` line in the journal
    though one was resumed three times; if a resume writes none, the
    invocations cannot be told apart from the journal.
    Setup: the run of item 34, completed; `grep -c '"type":"launched"'
    <session>/subagents/workflows/<run>/journal.jsonl` before the resume.
    Keys: ask Claude to resume the run; after it ends, the same `grep -c`.
    Expected: record the count before and after.
    Count before / after:
    Claude Code version:
    Result: pending

37. **A resumed run is live again, then completed again** (the workflows
    PRD §4.1, FR-6). A resume keeps the `runId`, so the earlier
    invocation's notification and run record stay on disk; a later launch
    of the same run supersedes them.
    Setup: as item 36, the same resume.
    Keys: `0` in the TUI and the pane while it runs; the run detail as in
    item 34 while it runs and after it ends.
    Expected: within 5 s of the resume the strip is back in both; the run
    detail's first row reads `live` while it runs, whatever the previous
    notification said, and `completed` again once it ends, when the strip
    goes as in item 34.
    Claude Code version:
    Result: pending

38. **A run opened with its Button in the pane, a whole fix line read**
    (the workflows PRD §4.3, §4.5). Below 116 body columns the pane draws
    the query's `detail_narrow` (the 52-cell layout); fix lines are
    wrapped, never clipped, with a two-cell hanging indent. The run row
    and `back` are each a `plain` Button whose label is the row's text
    padded with spaces to the pane's inner width; the test fake draws the
    label as given, and how the real engine lays out such a label (one
    row, or wrapped or truncated at the border, the padding kept or
    trimmed) is unread.
    Setup: as item 34, a run with at least one failed agent (a phase that
    hits the rate limit gives one); the terminal under 120 columns, or any
    docked pane (every dock is narrower than 116 body columns).
    Keys: `/cctop-pane agents`; click the run's row; click `back`.
    Expected: the run row and `back` each draw on one line between the
    borders, the padding blank and not wrapped onto a second line, and the
    whole width presses; the click on the run row opens its detail — the
    phase table and every fix line in full, each continuation line
    indented two cells, the `→ <file>:<line> <call>()` pointer under it —
    and the same rows as `cctop query agents --session <id> | jq
    '.workflows[0].detail_narrow'`; `back` returns to the list.
    Claude Code version:
    Result: pending

39. **An interactive session rewrites
    `plugin/.claude-plugin/types/claude-code/index.d.ts`** (PRD 0 §8).
    Setup: `claude --plugin-dir ./plugin` in a real terminal, then quit.
    Expected: the file exists and line 1 names the running version.
    Claude Code version:
    Result: pending

40. **A `/model` or `/effort` switch mid-session shows `ParamsChanged` in
    A01** (request ledger PRD §9).
    Setup: a real session on Claude Code 2.1.302 or later; switch effort
    (`/effort`) or model (`/model`) part-way through, send another prompt,
    then `cctop query summary --session <id>`.
    Expected: `cache.located_misses` has an entry whose cause is
    `params_changed`.
    Claude Code version:
    Result: pending

41. **After a turn the TUI's context cell shows `per Claude Code` while the
    pane is loaded** (context breakdown PRD 3, US-003).
    Setup: a real session with the pane loaded and `cctop run` in another
    terminal; finish one turn.
    Expected: the composition row appears in the context body, labelled
    `per Claude Code`, within a minute, and
    `cctop query dashboard --session <id> | jq .composition_source` says
    the same.
    Claude Code version:
    Result: pending

42. **An MCP elicitation with cctop's silent hook installed still shows
    the person the prompt unchanged** (hook events PRD, §6).
    Setup: an MCP server that elicits, and cctop's hooks installed
    (`cctop install`, so `Elicitation` and `ElicitationResult` have a
    `cctop hook` entry).
    Expected: the prompt appears and works as it does without cctop;
    cctop shows it until it is answered: the TUI's turn panel reads
    `waiting on you · MCP <server> asks`, the dashboard and the pane read
    `◆ WAITING … — MCP <server> asks`.
    Claude Code version:
    Result: pending

43. **A teammate going idle shows `idle` on the lead's team view at once
    (`TeammateIdle`)** (hook events PRD, §6).
    Setup: a lead session running a team of two or more teammates, cctop's
    hooks installed (`cctop install`) and the Agents view open (or
    `cctop query agents --session <lead id>`); let one teammate finish its
    turn and wait for work.
    Expected: that teammate's row shows `idle <age>` within a few seconds
    of the turn ending, not after the five-minute inference window, and
    `~/.cctop/events/<teammate session id>.jsonl` holds the `TeammateIdle`
    event (it is in the teammate's own spool, not the lead's). Its money
    counts as idle waste only after five minutes.
    Claude Code version:
    Result: pending

44. **Pressing an agent row shows its transcript; back to main returns**
    (the pane-APIs PRD, US-003).
    Setup: a session with a running `Explore` agent (ask it to explore
    something slow in the background), the pane docked on the Agents view.
    Expected: the agent's row is a Button; pressing it puts that agent's
    transcript in Claude Code's main view and `back to main` appears in the
    pane's view bar; pressing that returns to the main conversation. A row
    for an agent the engine refuses (a teammate in a pane of its own, a
    stopped one) raises one toast with the reason and does not move the
    view. Record whether cctop's agent ids equal `AgentInfo.id` (a press on
    a row with no match draws no Button: the mapping falls back on
    description and type only for a running agent whose pair is unique,
    so two running agents alike show no button).
    Claude Code version:
    Result: pending

45. **Notifications on a real terminal: a NOW nudge once, a reset at the
    reset time** (the pane-APIs PRD, notifications).
    Setup: `CCTOP_PANE_NOTIFY=1` in the environment Claude Code starts in,
    a terminal with a notification channel (iTerm2, kitty, Ghostty), the
    pane open; a window at 90 % or more with a `resets_at` a few minutes
    ahead.
    Expected: a NOW nudge taking the slot notifies once; the reset
    notification `rate limit resets now` arrives at the reset time, not
    before (nothing when the window first crosses 90 %).
    Claude Code version:
    Result: pending

46. **A session with traces on: span names, `blocked_on_user` `source`
    values, and whether `mcp.rpc` / `bash.subprocess` appear** (the OTel
    traces PRD, §8).
    Setup: the env from `cctop install --otel` (after the traces task adds
    `CLAUDE_CODE_ENHANCED_TELEMETRY_BETA=1` and `OTEL_TRACES_EXPORTER=otlp`
    to it) in the environment Claude Code starts in, and `cctop run --otlp
    --dump-otel /tmp/otel` for that session in a real terminal; accept one
    permission prompt, call one MCP tool, run one Bash command. The dumped
    bodies keep keys, span names, numbers and the enum-like values cctop
    reads; every other string (prompts, emails, account ids, log bodies) is
    replaced by `<redacted N chars>`. cctop creates the directory 0700 and
    the files 0600.
    Expected: `blocked_on_user` spans with `source` `user_temporary` (allow
    once) or `user_permanent` (always allow) for the prompt you accepted; note every other `source` value, and whether
    `claude_code.mcp.rpc` and `claude_code.bash.subprocess` spans appear in
    `/tmp/otel/*-traces.json`.
    Headless capture (Claude Code 2.1.332, `claude -p --max-turns 2`, one
    `ls`, OTLP/JSON to a throwaway receiver; keys and enum values only):
    spans `claude_code.interaction` (`parent.source` `none`),
    `claude_code.llm_request` (two, `llm_request.context` `interaction`,
    one `gen_ai.request.attempt` event each), `claude_code.tool` (`Bash`),
    `claude_code.tool.blocked_on_user` (`decision` `accept`, `source`
    `config`: a rule allowed it, no prompt), `claude_code.tool.execution`.
    No `hook`, `compaction`, `mcp.rpc` or `bash.subprocess` span appeared
    (no hooks configured, no MCP call, no compaction). Every span carried
    `session.id` and account attributes (`user.email`, `user.id`,
    `organization.id`), and `interaction` carried `user_prompt` and
    `user_prompt_length`: the PRD's allowlist must drop those. `llm_request`
    carries `query_source_safe` (not `query_source`), `tool` carries
    `tool_name_safe`, `bash_argv0` and `bash_command_class`.
    Claude Code version:
    Result: pending

47. **Ghostty draws the overview's charts as pictures** (the mod-pane PRD,
    US-007; items 50–53 are the later tasks').
    Setup: Ghostty with `font-family = JetBrains Mono`, `font-size = 13`,
    `adjust-cell-height = 23%`; Claude Code in `/tui fullscreen`, the pane
    docked 100 or more columns wide on the Overview; press cell 1 (or `1`).
    Expected: the context chart across the width, then spend beside cost
    per turn and the cache beside the tool calls, each chart smooth (a
    picture, not cells) and sitting on whole cells: the axis labels,
    titles and verdicts line up with the picture's edges and no letter is
    inside a picture. `cctop pane status` prints `charts drawn as
    pictures (this terminal)`. While a turn runs, a chart that changes swaps in place
    without the pane flickering, and resizing the pane redraws the charts
    at the new width.
    Claude Code version:
    Result: pending

48. **Terminal.app draws the same overview in cells** (US-007).
    Setup: Terminal.app with SF Mono Regular 13 pt, character and line
    spacing 1, antialias on, bright-bold off; the pane docked on the
    Overview, body 1 open, as in item 47.
    Expected: the same layout as item 47 with every chart in cells (eight
    steps a row since #78), the same labels and verdicts in
    the same places; `cctop pane status` prints `charts drawn as cells
    (this terminal)`. Below 60 body columns each chart is one row of cells. The
    rows of each chart match what `cctop run` shows at the same width.
    Claude Code version:
    Result: pending

49. **tmux with and without passthrough** (US-006/US-007).
    Setup: Claude Code inside tmux 3.3 or later in Ghostty, first with
    `set -g allow-passthrough on` and `set -g focus-events on`, then with
    either off (restart Claude Code between the two); body 1 open.
    Expected: with both on the charts are pictures, as in item 47. With
    either off the first picture is probed, refused, and the overview
    switches to cells within a second; `cctop pane status` warns `charts
    drawn as cells (a probe picture the terminal would not draw): tmux
    holds pictures back` with the `allow-passthrough` / `focus-events` fix.
    Claude Code version:
    Result: pending

50. **The coach card's fix prompt: fill, then Enter** (US-008).
    Setup: the pane docked on the Coach view during a session where a
    nudge with a fix prompt holds the slot (a failing retry loop gives
    A38, three foreground builds of a minute A10); also one whose
    actions are an allow rule (approve the same `gh` command three times:
    A09) and one with a key step (A38 or A36).
    Expected: the NOW card shows the plain name, the age and the dim rule
    id, the headline, the body and the evidence wrapped, nothing cut
    mid-word, also with the pane narrowed to 59 columns. With the prompt
    box empty, clicking any line of the fix-prompt card puts the prompt in
    the box and nothing is sent: the card then says `It's in your prompt
    box. Nothing has been sent`, and the turn starts only when you press
    Enter. The line goes with the turn, or within a few seconds once you
    empty the box yourself. With a draft in the box (type a few words
    first) the press fills nothing: the draft stays exactly as typed, a
    toast says `cctop: Your draft is kept — clear the prompt box, then
    press again`, and the card does not change. Under a dialog the fill is
    refused with the toast `the prompt box is busy`. A key-kind card shows
    `1  Press Esc to stop the turn` as text before its Buttons: there is
    no stop Button, and Esc itself stops the turn. The NOW card's Buttons
    keep their digits (1, 2, …) across polls; "Up next" Buttons have none.
    An allow rule's `Copy the rule` puts the rule on the clipboard (paste
    it somewhere to check) and the toast names the project's
    `.claude/settings.local.json`; `Open settings.local.json` opens that
    file in your editor without changing it (`git diff` stays clean; a
    missing file is reported, not created); `Put /permissions in the box`
    fills `/permissions` (into an empty box only). A setting opens
    `~/.claude/settings.json`; with HOME unset the toast names the file to
    open by hand. A tip's `Got it` silences it for the session. An "Up
    next" row and each light open in place on a click and close on a
    second; the context light shows what fills the window with its age
    (`per Claude Code, 12s ago` once a turn has written the spool) and the
    residency rows.
    Claude Code version:
    Result: pending

51. **The act dialog: the Esc hint first, and Esc stops the turn** (US-009).
    Setup: the pane docked on the Coach view during a session where a
    key-kind nudge holds the slot (a failing retry loop gives A38). Press
    `a` on the NOW card (or click its headline).
    Expected: the dialog `cctop-act` opens with the keyboard. The detail
    on the right starts with `1  Press Esc to stop the turn`, before the
    headline and body, and there is no Button that stops a turn (cctop
    never calls `$.turn.abort`). Record what the first Esc does while a
    turn runs (the dialog's `closeOnEscape` should hand the keys back and
    close it; the dialog says so) and that a second Esc at the prompt
    stops the turn and Claude Code writes its own interrupt marker
    (`[Request interrupted by user]`) in the transcript.
    Claude Code version:
    Result: pending

52. **The act dialog's keys, detail and buttons** (US-009, US-011 PRD 6).
    Setup: as item 51, with two items (a NOW nudge and an "Up next" one:
    an allow rule from approving the same `gh` command three times is
    one, a setting from a slow hook another), and a running subagent for
    the agents-key nudge.
    Expected: the list is on the left (the detail stacks below under 72
    body columns), Tab and the arrow keys walk the list and the Buttons,
    Enter presses one, Esc closes. Toasts raised while the dialog is
    open wait for it to close (`holdToasts`); the outcome of a copy or an
    open is drawn in the dialog instead. An allow rule shows
    `.claude/settings.local.json` as a diff (`+` line green) and the
    rule; `Copy the rule` copies it, `Open settings.local.json` opens the
    file without changing it (`git diff` stays clean). A fill (the exact
    text, or its Button) closes the dialog and drafts into an empty
    prompt box without sending; with a draft in the box the draft is kept
    and the toast says so. The digit keys 1, 2, … press the numbered
    Buttons. On the agents-key item, `Jump to agent <type>` puts the
    agent's transcript in the main view (the dialog closes first) and
    `back to main` returns. Pressing `a` again while open retitles it, no
    second dialog.
    Claude Code version:
    Result: pending

53. **Placed rows scroll with the conversation and are gone after `--resume`** (US-010).
    Setup: the pane open in `/tui fullscreen` with a NOW nudge firing
    (a failing retry loop gives A38) and a session where a located cache
    miss happens (a new MCP tool loaded mid-session). Scroll the
    transcript up and down, then quit and `claude --resume` the session.
    Expected: at the turn end a bordered `cctop` card with the NOW
    headline, one line of body and two Buttons (the first action and
    Snooze, doing what the coach card's do) stands in the transcript, and
    a located miss adds one dim row naming the cause and the tokens
    re-written. Both scroll with the conversation, `onScreen` following
    the viewport. Once the nudge is snoozed or gone the card reads as one
    dim "no longer current" line. Nothing is written to the transcript
    file (`git diff`-style: the `.jsonl` is unchanged), the model never
    mentions the rows, and after `--resume` none comes back. Record
    whether a compaction removes them.
    Claude Code version:
    Result: pending

54. **Hover readouts on the per-turn charts** (US-007).
    Setup: as item 47 or 48, body 1 open, a session with five or more
    turns.
    Expected: moving the pointer over a turn's column of cost per turn,
    the cache strip or the tool-call heat map shows that turn's readout:
    in cost per turn's readout row (`Turn 4 · $9.26. A costly turn …`),
    over the heat map's key row, and for the cache under its countdown
    (beside the taller heat map, so the pair does not move); the latest
    turn's readout comes back when the pointer leaves. Clicking a
    turn number under the chart pins that turn's readout, also in a
    terminal that reports no pointer movement. Record whether the hover
    areas, drawn over the picture, take the pointer in Ghostty and in
    Terminal.app.
    Claude Code version:
    Result: pending

55. **The Overview looks like the approved Ghostty board (POC 7).**
    Setup: Ghostty, `font-family = JetBrains Mono`, `font-size = 13`,
    `adjust-cell-height = 23%`; a session with ten or more turns; the pane
    dragged to 103 columns or wider (two columns from 100), then again at
    the default dock width.
    Expected: the view bar reads `cctop  Coach  Overview  …` with
    `Opus 5.5 · turn N · elapsed` at its right; no Console header, cells or
    rule line, one blank row, then the board's rows: `Context window` with
    the figure in teal and the note at the right; the verdict's word bold
    in its colour, two cells, the sentence; the rounded composition bar
    and one row of grouped swatches; `auto-compact …` right-aligned in
    amber above the area chart (translucent teal under a crisp line, the
    blue system band, whole `now` dot); `turn 1 … N · now · …` under it;
    then spend beside cost per turn and the cache beside the tool calls,
    one `│` between, both charts of a pair starting on one row, figures
    right-aligned; the spend jumps as `●` rows; the tool totals right of
    the heat map; the nudge as ` NOW `/` NEXT `/` LATER ` with
    `[ c  open in Coach ]` (a click opens the Coach view); the footer
    `spent so far $X at API prices`. At the default width the same rows
    stack. Compare with
    https://claude.ai/artifact/13BthbakcasCgCQk8Zed7B#artboard-Poc7Ghostty
    side by side and note every difference.
    Claude Code version:
    Result: pending

56. **No coach status line under the prompt.**
    Setup: the pane docked on the Coach view with a nudge in the slot.
    Expected: no `⚠ cctop: ◐… ○… ○…` line under the prompt at any width.
    Claude Code version:
    Result: pending

57. **The pane has the session's background, not a grey one.**
    Setup: `/cctop-pane`, docked, then seated inline at a narrow width.
    Expected: the pane's body has the same background as the transcript
    beside it (the pane opens with `backgroundColor: "transparent"`), in
    the dark and the light theme; the coloured cells and gauges keep their
    own colours.
    Claude Code version:
    Result: pending

58. **A wide pane in iTerm2 keeps its charts** (#87).
    Setup: iTerm2 3.5 or later, not in tmux, a window of 180 or more
    columns, `/tui fullscreen`, a session with a context of 100k or more and
    several turns; `CCTOP_PANE_CHARTS=image`. Open `/cctop-pane` on the
    Overview, work for a few turns, then make the pane wider until the
    charts under the context chart stand side by side.
    Expected: the pane is never empty. Every chart is a smooth picture as
    long as the pane's body is at most 190 columns wide, also while the
    session sits idle for ten minutes. In a wider one some may be cells,
    and none changes between the two while nothing but values
    changes (a new turn or a new width may change one). Labels and values
    keep updating. No `cctop: render failed` line appears in the transcript.
    Claude Code version:
    Result: pending

59. **The same in Ghostty** (#87).
    Setup: Ghostty with item 47's settings, not in tmux, default charts
    (`CCTOP_PANE_CHARTS` unset); the rest as item 58.
    Expected: as item 58.
    Claude Code version:
    Result: pending

60. **Subagents do not change the pane's state** (#69).
    Setup: a logged-in session on a Claude Code that has `session.state`
    (2.1.353 does), a terminal narrower than 110 columns, so that the pane
    is drawn above the prompt and its first row shows the state. Open
    `/cctop-pane`. Ask for two small subagents one after the other in one
    turn, then for one in the background that outlives its turn.
    Expected: the row reads `● BUSY · turn N` from the prompt to the end of
    the turn. N does not move and the clock does not restart when a
    subagent starts or ends. A permission prompt shows `◆ WAITING`. While
    the background agent works on after the turn, the row stays `● BUSY`
    with `—` for the clock, then reads `○ IDLE`. Run `/reload-plugins` in
    the middle of a turn after a change to a plugin file: the row reads
    `● BUSY` again, with `—` for the clock.
    Claude Code version:
    Result: pending

61. **Auto-compact is expected where Claude Code compacts** (#95).
    Setup: a logged-in session on Claude Code 2.1.334 or later, on a current
    1M model (Opus 5.5, Sonnet 5.5, Haiku 5.5 or a Fable model), no
    `CLAUDE_CODE_AUTO_COMPACT_WINDOW`, no `--autocompact`, no saved size
    (`/autocompact` says auto). Open `/cctop-pane`, work one turn.
    Run `/autocompact` and `/context`; note the window and the buffer. Read
    `cctop query coach --session <id>`: the context light's `threshold` line.
    Expected: the threshold is window − buffer (≈367k at 400K) and the pane,
    the TUI (`cctop run`) and the query show the same figure; with the pane's
    breakdown written, without `≈`. Then `/autocompact 1M`, one more turn:
    967k everywhere.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-21, Claude Code 2.1.353, logged in (Claude
    Max), no turn: on Opus 5.5, Sonnet 5.5 and Haiku 5.5, with no user
    settings, no variable and no flag, `/autocompact` says `auto (400k
    tokens)` and `/context` shows `/400k tokens` and `Autocompact buffer:
    33k`, so Claude Code compacts at 367k, cctop's default for these models
    from 2.1.334. Logged out the same build names 1M. The pane, the TUI and
    `/autocompact 1M` above are still a person's check.

62. **An idle pane sends nothing between minutes** (#72).
    Setup: iTerm2, a live session idle after a turn on a 1 h cache,
    `/cctop-pane` open on the Overview, for 3 minutes. Then a session on a
    5 m cache, idle after a turn, until the cache is cold.
    Expected: the screen changes once a minute (counted from the last
    line), not every 10 s, and its ages read whole minutes (`IDLE <1m`,
    then `IDLE 1m` a minute after the turn), no seconds; with the 5 m cache
    the countdown moves in 5-second steps until it is cold, and from the
    moment it is cold it stays cold.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-21: `scripts/pane_e2e.py steady` (tmux, fixture
    A as a live session, 100 s) kept 11 answers; the 6 pairs asked inside one
    minute were byte-identical. The build before #72 differed in every pair.
    What iTerm2 draws is still a person's check.

63. **A hidden pane rests; a closed one is closed** (#73).
    Setup: iTerm2, a live session idle after a turn, `/cctop-pane` open,
    Activity Monitor filtered on `cctop`. `/diff` for 2 minutes, then `/diff`
    again. Then `/cctop-pane close` for 2 minutes, and `/cctop-pane` again.
    Expected: while hidden, no `cctop` process starts (one after a turn ends,
    if you run one); `!cctop pane status` says the pane is open and hidden,
    and `cctop split` refuses. On the second `/diff` the pane shows current
    figures within a second or two. While closed, no `cctop` process, and
    `cctop pane status` says closed. Reopened, it is current at once.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-21, Claude Code 2.1.354: `scripts/pane_e2e.py
    hidden --seconds 60` (tmux, fixture A): 0 queries in 60 s behind /diff,
    the marker open and hidden with an 8 s old heartbeat, a full round 0.2 s
    after the second /diff; the build before #73 ran 6 rounds in the 60 s and
    its full round came 10.1 s after. `pane_e2e.py quiet --seconds 60`: 0
    bytes to the pane's side and 1 render in 60 s idle, against 13 renders
    before #73. What iTerm2 and Activity Monitor show is still a person's
    check.

64. **Local iTerm2: pictures in the cells' proportion, as sharp as before** (#74).
    Setup: iTerm2 3.5+ on a Retina screen, not in tmux, a live session,
    `CCTOP_PANE_CHARTS=image` (iTerm2 draws cells without it since #78),
    `/cctop-pane` open on the Overview. Then the same with another font size
    (cmd-+ twice) and once more after a turn.
    Expected: the charts fill their boxes without letterboxing or stretched
    lines, and are as sharp as in 0.11.0; after the font change they redraw
    once in the new proportion.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-22, Claude Code 2.1.354: `$.state.get({ plugin:
    "engine", key: "cellPixels" })` answers no value inside tmux on 2.1.332 and
    2.1.354, so the harness draws 16 × 32 px a cell; `cellPx` and the
    pictures tests prove 15 × 32 for an 8 × 17 cell. What iTerm2 reports
    outside tmux, and how sharp it looks, is a person's check.

65. **Terminals off the list draw cells at once** (#74).
    Setup: WezTerm, Alacritty, and iTerm2 over `ssh localhost`, each with a
    live session and `/cctop-pane` open on the Overview.
    Expected: cells from the first frame, never placeholder text in a chart's
    box; `!cctop pane status` says `charts drawn as cells (terminal not on
    the picture list)`.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-22, Claude Code 2.1.354: `pane_e2e.py pictures
    --preset ghostty-tmux`: 0 pictures on the wire, the marker `cells,
    multiplexer`; the `auto-kitty` layout (kitty in a tmux without
    passthrough) ends as `cells, probe`.

66. **One data change sends each picture once** (#74).
    Setup: iTerm2 with `CCTOP_PANE_CHARTS=image` and `CCTOP_PANE_TRACE=1`,
    `claude --debug-file <file>`, `/cctop-pane` open on the Overview. One
    turn, then idle for a minute.
    Expected: per changed picture one `cctop: send` line in the debug file;
    while idle no `cctop: send` line; the iTerm2 CPU graph quiet while idle.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-22, Claude Code 2.1.354, `pane_e2e.py
    pictures` (tmux with passthrough and a stand-in outer terminal): kitty,
    mount 7 pictures, none twice but the probe's 92 bytes; one turn, the
    plugin sent 5 pictures once each and the terminal got 9 (4 re-sent by
    Claude Code when the render moved them); a resize in three steps, one
    pass. iTerm2: the same, Claude Code re-sending 2. The build before #74
    sent the first chart twice at mount.

67. **`cctop run` rests while idle** (#75).
    Setup: iTerm2 with its frame-rate meter on (Preferences › Advanced,
    "Show frame rate"), `cctop run` on a session idle after a turn, for
    60 s; then the same with the build before #75. Then Ghostty, a busy
    turn with `cctop run` beside it. Then Terminal.app, `cctop run` started.
    Expected: in iTerm2 the meter falls to 0 while idle and its CPU is
    lower than with the build before #75, which kept it drawing; the screen
    still changes once a minute (counted from the last line). In Ghostty no
    tearing while the turn updates the dashboard. Terminal.app shows no
    stray character at start (nothing queries the terminal).
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-22: `tests/tui_pty.rs` (the real binary in a
    pty, fixture A read as ended, 120 × 40) counted 0 bytes in 60 s idle; the
    build before #75 sent 5,325 bytes in the same minute, all colour resets
    and hide-cursor codes. Five lines appended to a copy of fixture B were
    on screen in 23–51 ms. A line appended 100 ms after a frame waits for
    the interval since that frame: 2.0 s at `+` to 2000 ms, 0.15 s at `-`
    to 100 ms (the interval is a cap counted from the last frame). What
    iTerm2, Ghostty and Terminal.app show is a person's check.

68. **No engine outlives its pane** (#76).
    Setup: iTerm2, a session with `/cctop-pane` open; in another terminal
    `ps -o pid,command | grep 'cctop serve'` after each of these steps:
    `/cctop-pane close`; reopen and `/exit`; reopen and `kill -9` the
    claude process; reopen and `/reload-plugins` (or edit the plugin under
    `--plugin-dir`); reopen and `/clear` after a turn; `cctop pane status`
    after reopening. Then a session of 80 MB or more with the pane open
    through a turn.
    Expected: no `cctop serve` left after each step (a reload's may take up
    to 60 s, the engine's lease), exactly one while the pane is open, and
    the status line says `data from one cctop serve process`. In the large
    session the figures follow within about 2 s, and
    `~/.claude/debug/latest` has no `timed out` line.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-22 (Claude Code 2.1.354 in the harness,
    `scripts/pane_e2e.py engine`, not a pass): one engine while open
    (RSS 17 MB on fixture B, 25 MB on an 83 MB session); close: gone at
    once; reopen: a new one; a hot reload (the plugin file edited): the old
    one gone, the restored pane's running; `kill -9` of Claude Code: gone
    within 5 s. `/clear` in a session without a turn keeps its id, so that
    step proved nothing there (`tests/pane/engine-pane.test.ts` covers a new
    id at a turn and one read while idle). 20 lines appended five times
    reached the screen in 166–387 ms on the 83 MB session (the build before
    #76, polling: 2,833–8,676 ms), 0 timeout lines. Fixture W (210
    subagents): RSS 24 MB after the first round, 40 MB after 30 fresh
    polls, 43 MB peak (`scripts/pane_e2e.py memory` measures it again).
    Figures in `docs/serve.md`.

69. **Charts come from the engine** (#77).
    Setup: kitty or Ghostty, and Terminal.app; each with
    `CCTOP_PANE_TRACE=1` set before `claude` starts and `/cctop-pane
    overview` open. Resize the window a few times, then let one turn run.
    Expected: the charts look as before (pictures in kitty and Ghostty,
    cells in Terminal.app), follow each resize, and change after the turn;
    every `cctop: charts pass` line in `~/.claude/debug/latest` says
    `wasm=0`.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-22 (Claude Code 2.1.354 in the harness,
    not a pass): `scripts/pane_e2e.py check` (all 11 layouts, on the
    engine) and `check --feed poll --env CCTOP_PANE_ENGINE=off --only cells`
    show `wasm=0` in every
    charts pass; the build before #77's `cctop` with this plugin shows
    `wasm=` above 0 (the fallback draws). `pictures --preset kitty`: one
    send per changed picture. A full redraw of the Overview cost Claude
    Code 0.072 s in cells and 0.073 s in pictures on the engine (0.237 s
    and 1.348 s before); figures in `docs/serve.md`.

70. **Local iTerm2 draws cells, and pictures on request** (#78).
    Setup: iTerm2 3.5+, not in tmux, `CCTOP_PANE_CHARTS` unset and no
    `[pane] charts` in the config, a session of several turns with
    `/cctop-pane` open on the Overview. Then the same with
    `CCTOP_PANE_CHARTS=image`. Then `cctop run` beside it.
    Expected: first cells: bars, areas and the countdown step in eighths of
    a cell, with no seam or gap between the cells of one shape and none
    between a full cell and the partial one on top of it; the checker (a
    rebuild, a failed call, the reserve) and the stripes (a helper agent)
    are told from a solid bar at a glance. `cctop pane status` says `charts
    drawn as cells (this terminal)`. With the variable set, smooth pictures
    in the same colours. `cctop run` draws the same cells in the same
    colours.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-22 (Claude Code 2.1.354 in the harness, not a
    pass): `pictures --preset iterm-default` (`TERM_PROGRAM=iTerm.app`,
    nothing else set): marker `cells`, `terminal`, 0 pictures on the wire;
    `--preset iterm` (with the variable): marker `image`, `override`, 5
    pictures at mount. Whether the font leaves seams is a person's check.

71. **The charts on a light theme and in Terminal.app** (#78).
    Setup: any terminal with the pane open on the Overview: `/theme`, a
    light mode, then back to a dark one. Then `auto` on a light terminal.
    Then Terminal.app: `echo $COLORTERM`, the pane, `cctop run`, and
    `NO_COLOR=1 cctop run`; `cctop run` once with `default-light`.
    Expected: the open pane's charts, key, view bar and context figure change
    with the theme within a second, and stay readable on it. `auto` on a
    light terminal shows the dark theme's colours (a known limit: Claude Code
    says only `auto`). In Terminal.app the colours look right in the pane and
    are the same in `cctop run`; note what `$COLORTERM` says. Under
    `NO_COLOR` no colour at all, and every chart still reads: a rebuilt turn,
    a turn without a call and a failed call have shapes of their own.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-22 (Claude Code 2.1.354 in the harness, not a
    pass): `scripts/pane_e2e.py theme`: in `dark` and `light`, at 256 colours
    and in truecolor, every chart and key glyph has a colour of the palette
    for that side; started with `auto` the pane is dark, and `/theme` to the
    light mode turned the open pane light in under a second, with no wasm
    call. `tests/tui_pty.rs`: `NO_COLOR` writes no colour and still draws
    `█`, `▚` and `━`.

72. **The Overview page in iTerm2** (#79).
    Setup: iTerm2 3.5+, not in tmux, `CCTOP_PANE_CHARTS` unset (cells).
    Open `/cctop-pane` on the Overview beside a session of several turns that
    has a nudge, then beside one of more than 30 turns. Once each at about 62
    and about 105 pane columns, in a dark and a light theme.
    Expected: the band stands first, three rows in one colour with no seam, its
    text and the three buttons under it readable; the first button puts the
    text into an empty prompt box and sends nothing. Context, cost, cache and
    tools share one row of turns: a turn's columns stand exactly under each
    other and over its number. `•` marks the turns past 300k and `━` the line
    itself, each one cell wide. In the long session one grey column stands in
    front of every chart, its label says how many turns it holds. A press on
    `3: Cache` opens the cache with how to avoid each rebuild,
    `0: overview` comes back; the pointer over a turn's number shows that turn
    in the last line. No seam between the cells of one column.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-23 (Claude Code 2.1.354 in the harness, not a
    pass, for this item and the five after it): the page at 62, 89 and 105 pane
    columns, dark and light, with 6 and with 56 turns: no broken line in the
    debug log, the four charts character for character what
    `cctop query overview --columns` draws, `•` and `━` one cell each. Every
    number opened its body and `0: overview` came back; the band's first
    button put its text in the prompt box and nothing was sent.
    `pictures --preset kitty`: the four charts and the probe at mount, none of
    them twice. `theme` and `quiet` pass. Not read: the pointer over a number,
    and any of these terminals.

73. **The Overview page in Ghostty** (#79).
    Setup: Ghostty, not in tmux (pictures).
    Open `/cctop-pane` on the Overview beside a session of several turns that
    has a nudge, then beside one of more than 30 turns. Once each at about 62
    and about 105 pane columns, in a dark and a light theme.
    Expected: the band stands first, three rows in one colour with no seam, its
    text and the three buttons under it readable; the first button puts the
    text into an empty prompt box and sends nothing. Context, cost, cache and
    tools share one row of turns: a turn's columns stand exactly under each
    other and over its number. `•` marks the turns past 300k and `━` the line
    itself, each one cell wide. In the long session one grey column stands in
    front of every chart, its label says how many turns it holds. A press on
    `3: Cache` opens the cache with how to avoid each rebuild,
    `0: overview` comes back; the pointer over a turn's number shows that turn
    in the last line. The context is a smooth area, and its
    turns stand over the cost bars below it; the grey column is a bar of its
    own beside the area.
    Claude Code version:
    Result: pending

74. **The Overview page in kitty** (#79).
    Setup: kitty, not in tmux (pictures).
    Open `/cctop-pane` on the Overview beside a session of several turns that
    has a nudge, then beside one of more than 30 turns. Once each at about 62
    and about 105 pane columns, in a dark and a light theme.
    Expected: the band stands first, three rows in one colour with no seam, its
    text and the three buttons under it readable; the first button puts the
    text into an empty prompt box and sends nothing. Context, cost, cache and
    tools share one row of turns: a turn's columns stand exactly under each
    other and over its number. `•` marks the turns past 300k and `━` the line
    itself, each one cell wide. In the long session one grey column stands in
    front of every chart, its label says how many turns it holds. A press on
    `3: Cache` opens the cache with how to avoid each rebuild,
    `0: overview` comes back; the pointer over a turn's number shows that turn
    in the last line. The context is a smooth area, and its
    turns stand over the cost bars below it; the grey column is a bar of its
    own beside the area.
    Claude Code version:
    Result: pending

75. **The Overview page in WezTerm** (#79).
    Setup: WezTerm, not in tmux (cells).
    Open `/cctop-pane` on the Overview beside a session of several turns that
    has a nudge, then beside one of more than 30 turns. Once each at about 62
    and about 105 pane columns, in a dark and a light theme.
    Expected: the band stands first, three rows in one colour with no seam, its
    text and the three buttons under it readable; the first button puts the
    text into an empty prompt box and sends nothing. Context, cost, cache and
    tools share one row of turns: a turn's columns stand exactly under each
    other and over its number. `•` marks the turns past 300k and `━` the line
    itself, each one cell wide. In the long session one grey column stands in
    front of every chart, its label says how many turns it holds. A press on
    `3: Cache` opens the cache with how to avoid each rebuild,
    `0: overview` comes back; the pointer over a turn's number shows that turn
    in the last line. No seam between the cells of one column.
    Claude Code version:
    Result: pending

76. **The Overview page in Terminal.app** (#79).
    Setup: Terminal.app (cells, 256 colours).
    Open `/cctop-pane` on the Overview beside a session of several turns that
    has a nudge, then beside one of more than 30 turns. Once each at about 62
    and about 105 pane columns, in a dark and a light theme.
    Expected: the band stands first, three rows in one colour with no seam, its
    text and the three buttons under it readable; the first button puts the
    text into an empty prompt box and sends nothing. Context, cost, cache and
    tools share one row of turns: a turn's columns stand exactly under each
    other and over its number. `•` marks the turns past 300k and `━` the line
    itself, each one cell wide. In the long session one grey column stands in
    front of every chart, its label says how many turns it holds. A press on
    `3: Cache` opens the cache with how to avoid each rebuild,
    `0: overview` comes back; the pointer over a turn's number shows that turn
    in the last line. The steps from sand to red are
    told apart by their height where two share a colour.
    Claude Code version:
    Result: pending

77. **The Overview page in the VS Code panel** (#79).
    Setup: the Claude Code panel in VS Code, narrow, as it opens.
    Open `/cctop-pane` on the Overview beside a session of several turns that
    has a nudge, then beside one of more than 30 turns, in a dark and a light
    theme. The panel's own width decides the layout: note about how many
    columns it has.
    Expected: the first 12 rows make sense alone: the nudge, the context with its
    figure and sentence, the cost with its figure. Nothing is cut in the
    middle of a word. Blank boxes where the charts would be are the known
    state until #82; note what is there instead.
    Claude Code version:
    Result: pending

78. **The Coach page in iTerm2** (#88).
    Setup: iTerm2 3.5+, not in tmux, `CCTOP_PANE_CHARTS` unset (cells).
    Open `/cctop-pane coach` beside a session of several turns past 300k of
    context whose last turn ended (the tip is to start fresh) with edits no test
    has checked, then beside one without a nudge. Once each at about 62 and
    about 105 pane columns, in a dark and a light theme; once at 62 columns in a
    window of 30 rows.
    Expected: the hill gets warmer to the right and stands on its own values;
    the large number and the words beside it cover no bar. The block after
    `/clear` stands at the scale of the hill, its value with `≈`. The band is
    three rows in one colour, its text readable. The first button puts the
    prompt into an empty prompt box and sends nothing; `Why?` opens the whole
    advice and the lights, `0: coach` comes back. A press anywhere on the
    `Tests` row puts its prompt in the box; after a test run its `›` is gone.
    With 30 rows the tip, its reason and its buttons are on screen without
    scrolling. No seam between the cells of one column.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-23 (Claude Code 2.1.357 in the harness, not a
    pass, for this item and the five after it): `scripts/pane_e2e.py coach` at
    62 pane columns in a terminal of 30 rows, at 80 and at 105: the whole page
    on screen without scrolling, both charts character for character what
    `cctop query coach --body coach` draws; the first button and the `Tests` row
    (pressed at both ends) put their text in the prompt box and nothing was
    sent; `Why?` and `0: coach` went there and back; an appended test run took
    the `›` away. `theme` read only palette colours in dark and light. In the
    harness's kitty the two pictures and the text over them were there; not
    read: how any of these terminals draws them.

79. **The Coach page in Ghostty** (#88).
    Setup: Ghostty, not in tmux (pictures).
    Open `/cctop-pane coach` beside a session of several turns past 300k of
    context whose last turn ended (the tip is to start fresh) with edits no test
    has checked, then beside one without a nudge. Once each at about 62 and
    about 105 pane columns, in a dark and a light theme; once at 62 columns in a
    window of 30 rows.
    Expected: the hill gets warmer to the right and stands on its own values;
    the large number and the words beside it cover no bar. The block after
    `/clear` stands at the scale of the hill, its value with `≈`. The band is
    three rows in one colour, its text readable. The first button puts the
    prompt into an empty prompt box and sends nothing; `Why?` opens the whole
    advice and the lights, `0: coach` comes back. A press anywhere on the
    `Tests` row puts its prompt in the box; after a test run its `›` is gone.
    With 30 rows the tip, its reason and its buttons are on screen without
    scrolling. The large number stands over the picture
    without a hole or a box around it, and the hill has no gap between turns.
    Claude Code version:
    Result: pending

80. **The Coach page in kitty** (#88).
    Setup: kitty, not in tmux (pictures).
    Open `/cctop-pane coach` beside a session of several turns past 300k of
    context whose last turn ended (the tip is to start fresh) with edits no test
    has checked, then beside one without a nudge. Once each at about 62 and
    about 105 pane columns, in a dark and a light theme; once at 62 columns in a
    window of 30 rows.
    Expected: the hill gets warmer to the right and stands on its own values;
    the large number and the words beside it cover no bar. The block after
    `/clear` stands at the scale of the hill, its value with `≈`. The band is
    three rows in one colour, its text readable. The first button puts the
    prompt into an empty prompt box and sends nothing; `Why?` opens the whole
    advice and the lights, `0: coach` comes back. A press anywhere on the
    `Tests` row puts its prompt in the box; after a test run its `›` is gone.
    With 30 rows the tip, its reason and its buttons are on screen without
    scrolling. The large number stands over the picture
    without a hole or a box around it, and the hill has no gap between turns.
    Claude Code version:
    Result: pending

81. **The Coach page in WezTerm** (#88).
    Setup: WezTerm, not in tmux (cells).
    Open `/cctop-pane coach` beside a session of several turns past 300k of
    context whose last turn ended (the tip is to start fresh) with edits no test
    has checked, then beside one without a nudge. Once each at about 62 and
    about 105 pane columns, in a dark and a light theme; once at 62 columns in a
    window of 30 rows.
    Expected: the hill gets warmer to the right and stands on its own values;
    the large number and the words beside it cover no bar. The block after
    `/clear` stands at the scale of the hill, its value with `≈`. The band is
    three rows in one colour, its text readable. The first button puts the
    prompt into an empty prompt box and sends nothing; `Why?` opens the whole
    advice and the lights, `0: coach` comes back. A press anywhere on the
    `Tests` row puts its prompt in the box; after a test run its `›` is gone.
    With 30 rows the tip, its reason and its buttons are on screen without
    scrolling. No seam between the cells of one column.
    Claude Code version:
    Result: pending

82. **The Coach page in Terminal.app** (#88).
    Setup: Terminal.app (cells, 256 colours).
    Open `/cctop-pane coach` beside a session of several turns past 300k of
    context whose last turn ended (the tip is to start fresh) with edits no test
    has checked, then beside one without a nudge. Once each at about 62 and
    about 105 pane columns, in a dark and a light theme; once at 62 columns in a
    window of 30 rows.
    Expected: the hill gets warmer to the right and stands on its own values;
    the large number and the words beside it cover no bar. The block after
    `/clear` stands at the scale of the hill, its value with `≈`. The band is
    three rows in one colour, its text readable. The first button puts the
    prompt into an empty prompt box and sends nothing; `Why?` opens the whole
    advice and the lights, `0: coach` comes back. A press anywhere on the
    `Tests` row puts its prompt in the box; after a test run its `›` is gone.
    With 30 rows the tip, its reason and its buttons are on screen without
    scrolling. The steps from sand to red are told apart by
    their height where two share a colour.
    Claude Code version:
    Result: pending

83. **The Coach page in the VS Code panel** (#88).
    Setup: the Claude Code panel in VS Code, narrow, as it opens.
    Open `/cctop-pane coach` beside a session with a nudge, in a dark and a
    light theme; note about how many columns the panel has.
    Expected: the tip, its three sentences and its buttons can be read and
    pressed. Blank boxes where the charts would be are the known state until
    #82; note what is there instead, and whether the large number stands alone.
    Claude Code version:
    Result: pending

84. **The Files page in iTerm2** (#91).
    Setup: iTerm2, not in tmux.
    Open `/cctop-pane files` beside a session in a git repository that read one
    file whole three times or more, changed several and has source edits no test
    has checked, then beside a session in a folder that is no repository. Once
    each at about 62 and about 105 pane columns, in a dark and a light theme.
    Expected: the file that stands out is on top with `◆`, and marked the same
    way in the first table, where its bar is the only amber one. The bars have
    no seams; the rest of a bar is visible but quiet. The button puts the prompt
    into an empty prompt box and sends nothing. A press on a line that ends with
    `›` lists every file, `0: files` comes back. Outside a repository the second
    table counts edits and says why.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-23 (Claude Code 2.1.357 in the harness, not a
    pass, for this item and the five after it): `scripts/pane_e2e.py files` at
    62, 80 and 105 pane columns: the page on screen with the counts of `git diff
    --numstat` and of `cctop query files-page`; the button filled the box and
    nothing was sent; every file and back; a changed file and an appended test
    run reached the pane; git's index was not written. Not read: how any of
    these terminals draws it.

85. **The Files page in Ghostty** (#91).
    Setup: Ghostty, not in tmux.
    Open `/cctop-pane files` beside a session in a git repository that read one
    file whole three times or more, changed several and has source edits no test
    has checked, then beside a session in a folder that is no repository. Once
    each at about 62 and about 105 pane columns, in a dark and a light theme.
    Expected: the file that stands out is on top with `◆`, and marked the same
    way in the first table, where its bar is the only amber one. The bars have
    no seams; the rest of a bar is visible but quiet. The button puts the prompt
    into an empty prompt box and sends nothing. A press on a line that ends with
    `›` lists every file, `0: files` comes back. Outside a repository the second
    table counts edits and says why.
    Claude Code version:
    Result: pending

86. **The Files page in kitty** (#91).
    Setup: kitty, not in tmux.
    Open `/cctop-pane files` beside a session in a git repository that read one
    file whole three times or more, changed several and has source edits no test
    has checked, then beside a session in a folder that is no repository. Once
    each at about 62 and about 105 pane columns, in a dark and a light theme.
    Expected: the file that stands out is on top with `◆`, and marked the same
    way in the first table, where its bar is the only amber one. The bars have
    no seams; the rest of a bar is visible but quiet. The button puts the prompt
    into an empty prompt box and sends nothing. A press on a line that ends with
    `›` lists every file, `0: files` comes back. Outside a repository the second
    table counts edits and says why.
    Claude Code version:
    Result: pending

87. **The Files page in WezTerm** (#91).
    Setup: WezTerm, not in tmux.
    Open `/cctop-pane files` beside a session in a git repository that read one
    file whole three times or more, changed several and has source edits no test
    has checked, then beside a session in a folder that is no repository. Once
    each at about 62 and about 105 pane columns, in a dark and a light theme.
    Expected: the file that stands out is on top with `◆`, and marked the same
    way in the first table, where its bar is the only amber one. The bars have
    no seams; the rest of a bar is visible but quiet. The button puts the prompt
    into an empty prompt box and sends nothing. A press on a line that ends with
    `›` lists every file, `0: files` comes back. Outside a repository the second
    table counts edits and says why.
    Claude Code version:
    Result: pending

88. **The Files page in Terminal.app** (#91).
    Setup: Terminal.app (256 colours).
    Open `/cctop-pane files` beside a session in a git repository that read one
    file whole three times or more, changed several and has source edits no test
    has checked, then beside a session in a folder that is no repository. Once
    each at about 62 and about 105 pane columns, in a dark and a light theme.
    Expected: the file that stands out is on top with `◆`, and marked the same
    way in the first table, where its bar is the only amber one. The bars have
    no seams; the rest of a bar is visible but quiet. The button puts the prompt
    into an empty prompt box and sends nothing. A press on a line that ends with
    `›` lists every file, `0: files` comes back. Outside a repository the second
    table counts edits and says why.
    Claude Code version:
    Result: pending

89. **The Files page in the VS Code panel** (#91).
    Setup: the Claude Code panel in VS Code, narrow, as it opens.
    Open `/cctop-pane files` beside a session as in item 84, in a dark and a
    light theme; note about how many columns the panel has.
    Expected: the page is text only, so all of it can be read; under 60 columns
    there are no bars. The button fills the box and sends nothing, a line that
    ends with `›` lists every file.
    Claude Code version:
    Result: pending

90. **The tip to slow down in the pane** (#109).
    Setup: an account with a 5-hour limit, `cctop install` done.
    Open `/cctop-pane coach` beside a session that works hard, and `cctop run`
    for the same session in another terminal.
    Expected: when `cctop run` says "Slow down before the 5-hour limit", the
    pane's Coach page says it within 10 seconds. A pane opened only then says it
    at once.
    Claude Code version:
    Result: pending

91. **The Tools page in iTerm2** (#89).
    Setup: iTerm2, not in tmux.
    Open `/cctop-pane tools` beside a session with a large file read, a test run
    with long output and a command that was denied, at about 62 and at about 105
    pane columns, in a dark and a light theme.
    Expected: the bars have no seams, and the part that is one large result is
    told apart from the rest. Each line starts under its bar and ends at its
    name. Both buttons put their prompt into an empty prompt box and send
    nothing. The last line opens the table of every tool, `0: tools` comes back.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-24 (Claude Code 2.1.357 in the harness, not a
    pass, for this item and the five after it): `scripts/pane_e2e.py tools` at
    62, 80 and 105 pane columns: every text of `cctop query tools-page` on
    screen; both buttons filled the box and nothing was sent; the table and
    back; an appended push that worked took the broken line away. Not read: how
    any of these terminals draws it.

92. **The Tools page in Ghostty** (#89).
    Setup: Ghostty, not in tmux.
    Open `/cctop-pane tools` beside a session with a large file read, a test run
    with long output and a command that was denied, at about 62 and at about 105
    pane columns, in a dark and a light theme.
    Expected: the bars have no seams, and the part that is one large result is
    told apart from the rest. Each line starts under its bar and ends at its
    name. Both buttons put their prompt into an empty prompt box and send
    nothing. The last line opens the table of every tool, `0: tools` comes back.
    Claude Code version:
    Result: pending

93. **The Tools page in kitty** (#89).
    Setup: kitty, not in tmux.
    Open `/cctop-pane tools` beside a session with a large file read, a test run
    with long output and a command that was denied, at about 62 and at about 105
    pane columns, in a dark and a light theme.
    Expected: the bars have no seams, and the part that is one large result is
    told apart from the rest. Each line starts under its bar and ends at its
    name. Both buttons put their prompt into an empty prompt box and send
    nothing. The last line opens the table of every tool, `0: tools` comes back.
    Claude Code version:
    Result: pending

94. **The Tools page in WezTerm** (#89).
    Setup: WezTerm.
    Open `/cctop-pane tools` beside a session with a large file read, a test run
    with long output and a command that was denied, at about 62 and at about 105
    pane columns, in a dark and a light theme.
    Expected: the bars have no seams, and the part that is one large result is
    told apart from the rest. Each line starts under its bar and ends at its
    name. Both buttons put their prompt into an empty prompt box and send
    nothing. The last line opens the table of every tool, `0: tools` comes back.
    Claude Code version:
    Result: pending

95. **The Tools page in Terminal.app** (#89).
    Setup: Terminal.app.
    Open `/cctop-pane tools` beside a session with a large file read, a test run
    with long output and a command that was denied, at about 62 and at about 105
    pane columns, in a dark and a light theme.
    Expected: the bars have no seams, and the part that is one large result is
    told apart from the rest. Each line starts under its bar and ends at its
    name. Both buttons put their prompt into an empty prompt box and send
    nothing. The last line opens the table of every tool, `0: tools` comes back.
    Claude Code version:
    Result: pending

96. **The Tools page in the VS Code panel** (#89).
    Setup: the VS Code panel.
    Open `/cctop-pane tools` beside a session with a large file read, a test run
    with long output and a command that was denied, at about 62 and at about 105
    pane columns, in a dark and a light theme.
    Expected: the bars have no seams, and the part that is one large result is
    told apart from the rest. Each line starts under its bar and ends at its
    name. Both buttons put their prompt into an empty prompt box and send
    nothing. The last line opens the table of every tool, `0: tools` comes back.
    Claude Code version:
    Result: pending

97. **The Agents page in iTerm2** (#90).
    Setup: iTerm2, not in tmux.
    Open `/cctop-pane agents` beside a session with a helper that failed, one
    that runs, a workflow run and a server that needs a login, at about 62 and
    at about 105 pane columns, in a dark and a light theme.
    Expected: the bars have no seams; Claude's own grey, the grey of the average,
    a helper's colour and the red of a failed one are told apart. Each line
    starts under its bar and ends at its name. The sums stand in one column. The
    button puts `/mcp` into an empty prompt box and sends nothing. The workflow's
    row opens its detail, the last line the list, and both have a way back.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-24 (Claude Code 2.1.357 in the harness, not a
    pass, for this item and the five after it): `scripts/pane_e2e.py agents` at
    62, 80 and 105 pane columns: every text of `cctop query agents-page` on
    screen; the button filled the box and nothing was sent; the run, the list
    and back; an appended result turned the running helper into a finished one.
    Not read: how any of these terminals draws it.

98. **The Agents page in Ghostty** (#90).
    Setup: Ghostty, not in tmux.
    Open `/cctop-pane agents` beside a session with a helper that failed, one
    that runs, a workflow run and a server that needs a login, at about 62 and
    at about 105 pane columns, in a dark and a light theme.
    Expected: the bars have no seams; Claude's own grey, the grey of the average,
    a helper's colour and the red of a failed one are told apart. Each line
    starts under its bar and ends at its name. The sums stand in one column. The
    button puts `/mcp` into an empty prompt box and sends nothing. The workflow's
    row opens its detail, the last line the list, and both have a way back.
    Claude Code version:
    Result: pending

99. **The Agents page in kitty** (#90).
    Setup: kitty, not in tmux.
    Open `/cctop-pane agents` beside a session with a helper that failed, one
    that runs, a workflow run and a server that needs a login, at about 62 and
    at about 105 pane columns, in a dark and a light theme.
    Expected: the bars have no seams; Claude's own grey, the grey of the average,
    a helper's colour and the red of a failed one are told apart. Each line
    starts under its bar and ends at its name. The sums stand in one column. The
    button puts `/mcp` into an empty prompt box and sends nothing. The workflow's
    row opens its detail, the last line the list, and both have a way back.
    Claude Code version:
    Result: pending

100. **The Agents page in WezTerm** (#90).
    Setup: WezTerm.
    Open `/cctop-pane agents` beside a session with a helper that failed, one
    that runs, a workflow run and a server that needs a login, at about 62 and
    at about 105 pane columns, in a dark and a light theme.
    Expected: the bars have no seams; Claude's own grey, the grey of the average,
    a helper's colour and the red of a failed one are told apart. Each line
    starts under its bar and ends at its name. The sums stand in one column. The
    button puts `/mcp` into an empty prompt box and sends nothing. The workflow's
    row opens its detail, the last line the list, and both have a way back.
    Claude Code version:
    Result: pending

101. **The Agents page in Terminal.app** (#90).
    Setup: Terminal.app.
    Open `/cctop-pane agents` beside a session with a helper that failed, one
    that runs, a workflow run and a server that needs a login, at about 62 and
    at about 105 pane columns, in a dark and a light theme.
    Expected: the bars have no seams; Claude's own grey, the grey of the average,
    a helper's colour and the red of a failed one are told apart. Each line
    starts under its bar and ends at its name. The sums stand in one column. The
    button puts `/mcp` into an empty prompt box and sends nothing. The workflow's
    row opens its detail, the last line the list, and both have a way back.
    Claude Code version:
    Result: pending

102. **The Agents page in the VS Code panel** (#90).
    Setup: the VS Code panel.
    Open `/cctop-pane agents` beside a session with a helper that failed, one
    that runs, a workflow run and a server that needs a login, at about 62 and
    at about 105 pane columns, in a dark and a light theme.
    Expected: the bars have no seams; Claude's own grey, the grey of the average,
    a helper's colour and the red of a failed one are told apart. Each line
    starts under its bar and ends at its name. The sums stand in one column. The
    button puts `/mcp` into an empty prompt box and sends nothing. The workflow's
    row opens its detail, the last line the list, and both have a way back.
    Claude Code version:
    Result: pending

103. **The Events page in iTerm2** (#92).
    Setup: iTerm2, not in tmux.
    Open `/cctop-pane events` beside a session with a failure that was solved
    later and a command that was denied, at about 62 and at about 105 pane
    columns, in a dark and a light theme.
    Expected: the bars have no seams; the calls that went well, those that failed
    and were solved and those still open (hatched, without seams of their own)
    are told apart. Each line starts under
    its bar and ends at its name, and the open one is red. `Put the prompt in the
    box` fills an empty prompt box and sends nothing. `All … events` opens the
    log, the press on its first row shows earlier events, `0: events` comes back.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-25 (Claude Code 2.1.357 in the harness, not a
    pass, for this item and the five after it): `scripts/pane_e2e.py events` at
    62, 80 and 105 pane columns: every text of `cctop query events-page` on
    screen; the button filled the box and nothing was sent; the log, earlier
    events and back; an appended push that worked left nothing open. Not read:
    how any of these terminals draws it.

104. **The Events page in Ghostty** (#92).
    Setup: Ghostty, not in tmux.
    Open `/cctop-pane events` beside a session with a failure that was solved
    later and a command that was denied, at about 62 and at about 105 pane
    columns, in a dark and a light theme.
    Expected: the bars have no seams; the calls that went well, those that failed
    and were solved and those still open (hatched, without seams of their own)
    are told apart. Each line starts under
    its bar and ends at its name, and the open one is red. `Put the prompt in the
    box` fills an empty prompt box and sends nothing. `All … events` opens the
    log, the press on its first row shows earlier events, `0: events` comes back.
    Claude Code version:
    Result: pending

105. **The Events page in kitty** (#92).
    Setup: kitty, not in tmux.
    Open `/cctop-pane events` beside a session with a failure that was solved
    later and a command that was denied, at about 62 and at about 105 pane
    columns, in a dark and a light theme.
    Expected: the bars have no seams; the calls that went well, those that failed
    and were solved and those still open (hatched, without seams of their own)
    are told apart. Each line starts under
    its bar and ends at its name, and the open one is red. `Put the prompt in the
    box` fills an empty prompt box and sends nothing. `All … events` opens the
    log, the press on its first row shows earlier events, `0: events` comes back.
    Claude Code version:
    Result: pending

106. **The Events page in WezTerm** (#92).
    Setup: WezTerm.
    Open `/cctop-pane events` beside a session with a failure that was solved
    later and a command that was denied, at about 62 and at about 105 pane
    columns, in a dark and a light theme.
    Expected: the bars have no seams; the calls that went well, those that failed
    and were solved and those still open (hatched, without seams of their own)
    are told apart. Each line starts under
    its bar and ends at its name, and the open one is red. `Put the prompt in the
    box` fills an empty prompt box and sends nothing. `All … events` opens the
    log, the press on its first row shows earlier events, `0: events` comes back.
    Claude Code version:
    Result: pending

107. **The Events page in Terminal.app** (#92).
    Setup: Terminal.app.
    Open `/cctop-pane events` beside a session with a failure that was solved
    later and a command that was denied, at about 62 and at about 105 pane
    columns, in a dark and a light theme.
    Expected: the bars have no seams; the calls that went well, those that failed
    and were solved and those still open (hatched, without seams of their own)
    are told apart. Each line starts under
    its bar and ends at its name, and the open one is red. `Put the prompt in the
    box` fills an empty prompt box and sends nothing. `All … events` opens the
    log, the press on its first row shows earlier events, `0: events` comes back.
    Claude Code version:
    Result: pending

108. **The Events page in the VS Code panel** (#92).
    Setup: the VS Code panel.
    Open `/cctop-pane events` beside a session with a failure that was solved
    later and a command that was denied, at about 62 and at about 105 pane
    columns, in a dark and a light theme.
    Expected: the bars have no seams; the calls that went well, those that failed
    and were solved and those still open (hatched, without seams of their own)
    are told apart. Each line starts under
    its bar and ends at its name, and the open one is red. `Put the prompt in the
    box` fills an empty prompt box and sends nothing. `All … events` opens the
    log, the press on its first row shows earlier events, `0: events` comes back.
    Claude Code version:
    Result: pending

109. **The Advisor page in iTerm2** (#93).
    Setup: iTerm2, not in tmux.
    Open `/cctop-pane advisor` beside a live session on a large context, where
    the tip is to start fresh, at about 62 and at about 105 pane columns, in a
    dark and a light theme.
    Expected: the large digits and the two bars have no seams, and the `$` reads
    as one sign. The words inside the second bar can be read. `Put the prompt in
    the box` fills an empty prompt box and sends nothing; `Snooze` takes the tip
    away and the next one, or `Nothing to save right now`, takes its place. The
    last row opens every tip with its evidence, and `0: advisor` comes back.
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-25 (Claude Code 2.1.357 in the harness, not a
    pass, for this item and the five after it): `scripts/pane_e2e.py advisor` at
    62, 80 and 105 pane columns: the digits and every text of `cctop query
    advisor-page` on screen; the button filled the box and nothing was sent; the
    list and back; the Coach page named the same dollars. Not read: how any of
    these terminals draws it, and `Snooze` in a live session.

110. **The Advisor page in Ghostty** (#93).
    Setup: Ghostty, not in tmux.
    Open `/cctop-pane advisor` beside a live session on a large context, where
    the tip is to start fresh, at about 62 and at about 105 pane columns, in a
    dark and a light theme.
    Expected: the large digits and the two bars have no seams, and the `$` reads
    as one sign. The words inside the second bar can be read. `Put the prompt in
    the box` fills an empty prompt box and sends nothing; `Snooze` takes the tip
    away and the next one, or `Nothing to save right now`, takes its place. The
    last row opens every tip with its evidence, and `0: advisor` comes back.
    Claude Code version:
    Result: pending

111. **The Advisor page in kitty** (#93).
    Setup: kitty, not in tmux.
    Open `/cctop-pane advisor` beside a live session on a large context, where
    the tip is to start fresh, at about 62 and at about 105 pane columns, in a
    dark and a light theme.
    Expected: the large digits and the two bars have no seams, and the `$` reads
    as one sign. The words inside the second bar can be read. `Put the prompt in
    the box` fills an empty prompt box and sends nothing; `Snooze` takes the tip
    away and the next one, or `Nothing to save right now`, takes its place. The
    last row opens every tip with its evidence, and `0: advisor` comes back.
    Claude Code version:
    Result: pending

112. **The Advisor page in WezTerm** (#93).
    Setup: WezTerm.
    Open `/cctop-pane advisor` beside a live session on a large context, where
    the tip is to start fresh, at about 62 and at about 105 pane columns, in a
    dark and a light theme.
    Expected: the large digits and the two bars have no seams, and the `$` reads
    as one sign. The words inside the second bar can be read. `Put the prompt in
    the box` fills an empty prompt box and sends nothing; `Snooze` takes the tip
    away and the next one, or `Nothing to save right now`, takes its place. The
    last row opens every tip with its evidence, and `0: advisor` comes back.
    Claude Code version:
    Result: pending

113. **The Advisor page in Terminal.app** (#93).
    Setup: Terminal.app.
    Open `/cctop-pane advisor` beside a live session on a large context, where
    the tip is to start fresh, at about 62 and at about 105 pane columns, in a
    dark and a light theme.
    Expected: the large digits and the two bars have no seams, and the `$` reads
    as one sign. The words inside the second bar can be read. `Put the prompt in
    the box` fills an empty prompt box and sends nothing; `Snooze` takes the tip
    away and the next one, or `Nothing to save right now`, takes its place. The
    last row opens every tip with its evidence, and `0: advisor` comes back.
    Claude Code version:
    Result: pending

114. **The Advisor page in the VS Code panel** (#93).
    Setup: the VS Code panel.
    Open `/cctop-pane advisor` beside a live session on a large context, where
    the tip is to start fresh, at about 62 and at about 105 pane columns, in a
    dark and a light theme.
    Expected: the large digits and the two bars have no seams, and the `$` reads
    as one sign. The words inside the second bar can be read. `Put the prompt in
    the box` fills an empty prompt box and sends nothing; `Snooze` takes the tip
    away and the next one, or `Nothing to save right now`, takes its place. The
    last row opens every tip with its evidence, and `0: advisor` comes back.
    Claude Code version:
    Result: pending

115. **The pointer over a turn, and moving charts, in iTerm2** (#80).
    Setup: iTerm2, not in tmux.
    1. On the Overview beside a live session, at about 62 and at about 105 pane
    columns, in a dark and a light theme, move the pointer over a turn.
    Expected: the turn's column lights in all four charts, with its number and
    the last line, all at once, and the bars on it stay readable. A press on the
    number (also with `ctrl+x tab`, `tab`, `enter`) keeps it, a second one lets go.
    2. Start Claude Code with `CCTOP_PANE_MOTION=on` (the setting alone does
    nothing here) and run a busy turn, then leave the
    session idle. Watch the terminal's CPU for a busy minute and an idle one, and
    the same with motion off.
    Expected: a changed bar grows in one short movement, nothing flickers or
    tears, and then the pane is still. Write down the four CPU figures: they
    decide whether motion is on by default here (#84).
    Claude Code version:
    Result: pending
    Automated reading, 2026-12-25 (Claude Code 2.1.357 in the harness, tmux
    3.6a, not a pass, for this item and the five after it): `scripts/pane_e2e.py
    hover` at 62, 80 and 105 pane columns, `append --motion on` and `motion`. Not
    read: how any of these terminals draws it, and what it costs them.

116. **The pointer over a turn, and moving charts, in Ghostty** (#80).
    Setup: Ghostty, not in tmux.
    1. On the Overview beside a live session, at about 62 and at about 105 pane
    columns, in a dark and a light theme, move the pointer over a turn.
    Expected: with pictures the turn's number lights and the last line says the
    turn; the pictures do not change. With `CCTOP_PANE_CHARTS=cells` the turn's
    column lights in all four charts too, with the number and the line, and the
    bars on it stay readable.
    2. Set `[pane] motion = "on"`, start Claude Code with
    `CCTOP_PANE_CHARTS=cells` (pictures never move) and run a busy turn, then leave the
    session idle. Watch the terminal's CPU for a busy minute and an idle one, and
    the same with motion off.
    Expected: a changed bar grows in one short movement, nothing flickers or
    tears, and then the pane is still. Write down the four CPU figures: they
    decide whether motion is on by default here (#84).
    Claude Code version:
    Result: pending

117. **The pointer over a turn, and moving charts, in kitty** (#80).
    Setup: kitty, not in tmux.
    1. On the Overview beside a live session, at about 62 and at about 105 pane
    columns, in a dark and a light theme, move the pointer over a turn.
    Expected: with pictures the turn's number lights and the last line says the
    turn; the pictures do not change. With `CCTOP_PANE_CHARTS=cells` the turn's
    column lights in all four charts too, with the number and the line, and the
    bars on it stay readable.
    2. Set `[pane] motion = "on"`, start Claude Code with
    `CCTOP_PANE_CHARTS=cells` (pictures never move) and run a busy turn, then leave the
    session idle. Watch the terminal's CPU for a busy minute and an idle one, and
    the same with motion off.
    Expected: a changed bar grows in one short movement, nothing flickers or
    tears, and then the pane is still. Write down the four CPU figures: they
    decide whether motion is on by default here (#84).
    Claude Code version:
    Result: pending

118. **The pointer over a turn, and moving charts, in WezTerm** (#80).
    Setup: WezTerm.
    1. On the Overview beside a live session, at about 62 and at about 105 pane
    columns, in a dark and a light theme, move the pointer over a turn.
    Expected: the turn's column lights in all four charts, with its number and
    the last line, all at once, and the bars on it stay readable. A press on the
    number (also with `ctrl+x tab`, `tab`, `enter`) keeps it, a second one lets go.
    2. Set `[pane] motion = "on"` and run a busy turn, then leave the
    session idle. Watch the terminal's CPU for a busy minute and an idle one, and
    the same with motion off.
    Expected: a changed bar grows in one short movement, nothing flickers or
    tears, and then the pane is still. Write down the four CPU figures: they
    decide whether motion is on by default here (#84).
    Claude Code version:
    Result: pending

119. **The pointer over a turn, and moving charts, in Terminal.app** (#80).
    Setup: Terminal.app.
    1. On the Overview beside a live session, at about 62 and at about 105 pane
    columns, in a dark and a light theme, move the pointer over a turn.
    Expected: the turn's column lights in all four charts, with its number and
    the last line, all at once, and the bars on it stay readable. A press on the
    number (also with `ctrl+x tab`, `tab`, `enter`) keeps it, a second one lets go.
    2. Set `[pane] motion = "on"` and run a busy turn, then leave the
    session idle. Watch the terminal's CPU for a busy minute and an idle one, and
    the same with motion off.
    Expected: a changed bar grows in one short movement, nothing flickers or
    tears, and then the pane is still. Write down the four CPU figures: they
    decide whether motion is on by default here (#84).
    Claude Code version:
    Result: pending

120. **The pointer over a turn, and moving charts, in the VS Code panel** (#80).
    Setup: the VS Code panel.
    1. On the Overview beside a live session, at about 62 and at about 105 pane
    columns, in a dark and a light theme, move the pointer over a turn.
    Expected: where the mouse is reported, the turn's column lights in all four
    charts, with its number and the last line, and the bars on it stay readable.
    Where it is not, a press on the number (`ctrl+x tab`, `tab`, `enter`) does
    the same.
    2. Set `[pane] motion = "on"` and run a busy turn, then leave the
    session idle. Watch the terminal's CPU for a busy minute and an idle one, and
    the same with motion off.
    Expected: a changed bar grows in one short movement, nothing flickers or
    tears, and then the pane is still. Write down the four CPU figures: they
    decide whether motion is on by default here (#84).
    Claude Code version:
    Result: pending

121. **Which picture protocol Claude Code picks in iTerm2** (#84).
    Setup: iTerm2, not in tmux. `claude --debug-file /tmp/caps.log`, then
    `/cctop-pane`, then quit.
    Expected: `grep -iE "terminal capabilities|images:" /tmp/caps.log` gives a line.
    Write it down in full: it names the picture protocol, or none.
    Claude Code version:
    iTerm2 version:
    Result: pending

122. **What pictures cost in iTerm2, against cells** (#84).
    Setup: iTerm2, not in tmux, on mains power. The same session resumed
    twice (`claude --resume`): once with `CCTOP_PANE_CHARTS=image`, once with
    `CCTOP_PANE_CHARTS=cells`, `/cctop-pane` on the Overview. Send the same
    prompt in both, one that takes at least a minute.
    Read: Activity Monitor's CPU time of `iTerm2` and of every process whose
    name begins with `iTerm` (one of them decodes the pictures) at the prompt
    and 60 s later. The difference is the cost.
    Expected: two figures written down. With pictures more than twice as
    much means the default stays cells.
    Claude Code version:
    iTerm2 version:
    Result: pending

123. **Whether an idle pane keeps iTerm2 awake** (#84).
    Setup: iTerm2, `"prefersReducedMotion": true` in Claude Code's settings,
    no turn running, on mains power, no other tab with output.
    Read: the CPU time of `iTerm2` over 60 s with the pane open, then over
    60 s with it closed (`ctrl+x x`).
    Expected: both figures written down, less than 1 s apart.
    Claude Code version:
    Result: pending
    Automated reading: `scripts/pane_e2e.py quiet` counts what the idle pane
    writes to the terminal. What iTerm2 does with it is a person's check.

124. **Whether a chart sent twice can be seen** (#84).
    Setup: Ghostty or kitty, `/cctop-pane` on the Overview, a turn with
    several tool calls.
    Expected: watch one chart for the whole turn: it changes from the old
    picture to the new one, without an empty box or a blink between them.
    Claude Code version:
    Terminal and version:
    Result: pending

125. **How fast a plugin's own code runs in a logged-in session** (#84).
    Setup: a folder with the probe plugin of this item: `.claude-plugin/plugin.json`
    with `{"name": "loop", "version": "0.0.1", "description": "loop"}`,
    `hooks/hooks.json` with `{"modules": ["./loop.ts"]}` and `hooks/loop.ts`:

    ```ts
    export const register = (on) => {
      on('session.start', async ($, e, next) => {
        const from = performance.now();
        let x = 0;
        for (let i = 0; i < 20_000_000; i++) x = (x + i * 7) % 1000003;
        $.ui.log(`loop ${Math.round(performance.now() - from)} ms ${x}`);
        return next(e);
      });
    };
    ```

    `CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1 claude --plugin-dir <folder>`, logged
    in. The same loop in `node -e` on the same machine.
    Expected: both times written down. Ten times slower or more than Node
    says that the plugin's code is interpreted, as the harness (logged out)
    found.
    Claude Code version:
    Result: pending

126. **Ghostty against iTerm2** (#84).
    Setup: the same session resumed in each, windows of the same size, on
    mains power, the pane on the Overview.
    Read: the terminal's CPU time over 60 s in four states: idle and in
    front, idle behind another window, a turn running and in front, a turn
    running behind.
    Expected: eight figures written down. They go into the page on terminals
    (#85).
    Claude Code version:
    Terminal versions:
    Result: pending

127. **Whether iTerm2 keeps drawing after output has ended** (#84).
    Setup: iTerm2 with its frame-rate meter on (Preferences › Advanced,
    "Show frame rate"), `cctop run` on a session where a turn just ended.
    Expected: the meter stands near 60 while output comes, and falls to 0
    about 3 s after the last change. Write down how long it takes.
    iTerm2 version:
    Result: pending

128. **A large session's share of iTerm2's CPU** (#84).
    Setup: iTerm2, a session of 50 MB or more (`ls -lhS ~/.claude/projects/*/*.jsonl | head`),
    resumed and idle.
    Read: the CPU time of `iTerm2`, of `claude` and of `cctop` over 60 s
    with the pane closed, then over 60 s with it open.
    Expected: six figures written down; `cctop` below 1 s in its minute.
    Claude Code version:
    Result: pending

129. **The colours of the ramp in Terminal.app** (#84).
    Setup: Terminal.app, `/cctop-pane` on the Overview with a session whose
    context has grown over many turns.
    Expected: the steps of the ramp are told apart, no two neighbours that
    mean different things have one colour, and nothing is unreadable. Say
    whether it shows 256 colours or truecolor (`echo $COLORTERM`).
    Claude Code version:
    macOS version:
    Result: pending

130. **The two columns of a wide dock** (#84).
    Setup: a window of 220 columns or more. Drag the pane's divider to the
    left, or press `ctrl+x left` until it stops.
    Expected: `!cctop pane status` says more than 90 columns, the Overview
    has two charts side by side, and the width is the same after Claude Code
    was started again.
    Claude Code version:
    Result: pending

131. **What still runs while the pane is hidden, and after it closed** (#84).
    Setup: `claude --debug-file /tmp/hidden.log` in a git repository with a
    change, `/cctop-pane`, a minute with the pane shown, `/diff` for a minute,
    `/diff` again, then `ctrl+x x` and one more minute.
    Read: `grep "ui.render settled" /tmp/hidden.log | grep "key=cctop" | cut -c12-16 | uniq -c`
    (renders by minute), and
    `pgrep -fl "cctop serve"` at the end of each minute.
    Expected: no render of the pane in the minute behind `/diff` and in the
    one after it closed; the engine is gone after closing.
    Claude Code version:
    Result: pending
    Automated reading: `scripts/pane_e2e.py hidden` finds no query and an
    engine with less than 0.05 s of CPU behind `/diff`.

#### Claude Desktop and VS Code (#81)

Checks 132 to 137 use a throwaway mod, `scripts/host-probe`, which is not part
of the plugin. To load it in the apps, add its folder to the `env` of
`~/.claude/settings.json`, start the app again and open a new local session
(take the line out afterwards):

    "env": { "CLAUDE_CODE_PLUGIN_DIRS": "/absolute/path/to/cctop/scripts/host-probe" }

In a terminal, `claude --plugin-dir scripts/host-probe` does the same. In each
session type `/host-probe`: a pane opens whose first line names the surface,
the placement and the room, with a button for each check. Where the command or
the pane does not come, write down what the app says instead: that is an answer
too. Read CPU in Activity Monitor, `% CPU` of the app's processes with View ›
All Processes, Hierarchically, averaged over half a minute.

132. **Can a mod start a program there?** (#81)
    Setup: the Code tab of Claude Desktop, then the VS Code panel.
    `/host-probe`, press `1a run`, then `1b open`.
    Expected: `1a process.run: exit 0, "hello"` and `1b process.open:
    {"stream":"stdout","text":"hello\n"}`, as in a terminal. Otherwise copy the
    error word for word. The pane's way to its data depends on this (#82, #83).
    Desktop version, and what it said:
    VS Code extension version, and what it said:
    Result: pending
    Automated reading: in a terminal both lines come (2.1.358, 2026-12-27).

133. **A still `Svg`, drawn again every 2 s, on Desktop** (#81).
    Setup: `/host-probe`, then `2 redraw every 2 s`.
    Expected: blue bars, 312 pixels wide, new ones every 2 s, without a flash
    between two drawings.
    Read: the app's CPU before the press, during, and after `stop`.
    Desktop version:
    CPU before / during / after:
    Result: pending

134. **An animation in an `Svg`** (#81).
    Setup: Desktop, then VS Code. `3a move once`, wait 10 s; `3b loop`, wait
    30 s; `stop`. Then once more with the system's reduced motion on.
    Expected: `3a` grows the bars for half a second and stands still, and the
    CPU is back at its value from before; `3b` moves for ever and shows what a
    loop costs; with reduced motion neither moves.
    Desktop: plays / CPU after 3a / during 3b / reduced motion:
    VS Code: plays / CPU after 3a / during 3b / reduced motion:
    Result: pending

135. **A region that ticks, on Desktop** (#81).
    Setup: `4 tick`, 30 s with the window in front, then 30 s with another app
    in front, then the pane hidden behind another one.
    Expected: the number goes up by one a second, and the line says `window has
    the focus`, then `has no focus`. Write down whether it went on counting
    while the pane was hidden.
    Desktop version:
    CPU in front / behind / hidden:
    Result: pending

136. **A local page in Desktop's Browser pane** (#81).
    Setup: `python3 -m http.server 8765 --bind 127.0.0.1 --directory scripts/host-probe/page`
    in a terminal, and `scripts/host-probe/page/launch.json` copied to
    `.claude/launch.json` of the project that is open. Start `host-probe` from
    the Browser pane's list.
    Expected: the page shows a number that goes up each second and `visible`.
    Hide the pane for 30 s and show it again: write down how far the number
    went on meanwhile, and the CPU while hidden. Claude takes no screenshot of
    the page by itself.
    Desktop version:
    Result: pending

137. **Where VS Code puts the pane** (#81).
    Setup: the VS Code panel wider than 800 pixels, `/host-probe`, then
    dragged below 800.
    Expected: the first line says `dock` while wide and `inline` with 12 rows
    below. Write down the line in both widths.
    VS Code extension version:
    Result: pending

Checks 138 to 140 need the plugin itself in the app (installed at user scope,
`/cctop-pane` in a new local session) and only make sense where check 132 says
that programs can be started.

138. **The charts on Claude Desktop** (#82).
    Setup: the Code tab, a session of ten turns or more, `/cctop-pane
    overview`, then `/cctop-pane coach`. Once in the light and once in the dark
    appearance.
    Expected: every chart is drawn, fills its box and lines up with the labels
    beside it (a tool's row with its name, the turn numbers under their
    columns); the band above the Overview is a closed box; the colours fit the
    background; a chart changes with a new turn without a flash. The large line
    over the Coach's chart is larger than the text.
    Desktop version:
    CPU of the app with the pane open and nothing going on:
    Result: pending

139. **The charts in VS Code** (#82).
    Setup: as 138, in the VS Code panel wider than 800 pixels.
    Expected: as 138. Below 800 pixels the pane is the short form, without charts.
    VS Code extension version:
    Result: pending

140. **One session in a terminal and in an app** (#82).
    Setup: a session in a terminal with the pane open, the same one opened in
    Claude Desktop, both windows on screen, at clearly different widths.
    Expected: each pane is laid out for its own width; with no turn running
    neither flickers, and `cctop pane status` shows the same width each time.
    Desktop version:
    Result: pending

141. **The minimised pane on Claude Desktop** (#83).
    Setup: as 138, then minimise the pane.
    Expected: a percentage and a gauge with the name Context, readable without a
    press; expanded again it is the pane as before.
    Desktop version:
    Result: pending

142. **`cctop split` in Ghostty** (#86).
    Setup: Ghostty 1.3 or later on macOS, not in tmux, two windows; Claude Code
    in the one that is not in front. In it `!sleep 5; cctop split`, and at once
    click the other window. macOS asks once whether Ghostty may be controlled.
    Expected: `cctop run` opens in the right half of the window with the
    session (1.4 or later; 1.3 splits the window in front), and `q` closes only
    that half.
    Ghostty version:
    Result: pending

### Run notes (automated, 2026-09-14)

An agent drove Claude Code 2.1.270 in a 162×45 tmux window
(`CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1 claude --plugin-dir ./plugin --debug`,
`tui: "fullscreen"` in settings) with `tmux send-keys` / `capture-pane`.
Observed, verbatim from the captures:

- items 1, 2, 5: `/cctop-pane` docked the pane beside the transcript on the
  first try; the reply was `cctop pane docked beside the transcript (71
  columns): click a view in its bar to switch (or ctrl+x tab, then tab and enter), ctrl+x x closes it.`
  (72-column dock, 1 for the grip). The debug log had the load line, `/cctop-pane
  listed`, and no `refused` or `hook failed` line.
- item 21: `/diff` answered `Diff panel shown`, the cctop pane vanished, and
  the status line `⚠ cctop: cctop pane hidden behind the /diff panel: run
  /diff to show it` appeared under the prompt within the next poll (≤ 12 s).
- item 22: `/cctop-pane tools` answered `cctop pane on Tools is open but not
  shown: the /diff panel holds the side dock. …`; `/diff` answered `Diff
  panel hidden` and the pane came back on the Tools view with the status
  line cleared.
- item 23: `!cctop pane status` printed seven `✓` lines including `terminal
  162 columns` (read from the session's TTY) and `pane open, docked (71
  columns)`; from a shell without the flag it printed the two `✗` lines with
  their actions and exited 2.

These are the agent's observations, not a person's `Result:` entries.

### Run notes (automated, 2026-09-14, second pass: look & feel, hotkeys)

Same setup at 140×45 (the maintainer's terminal width), `--plugin-dir
./plugin`, plugin 0.2.2:

- The pane draws the TUI's framed panels: `╭cctop ─ claude-opus-5 ─╮` with
  the `○ IDLE  turn 0  —` pill, `╭Context╮╭Tokens & Cost╮` and
  `╭Limits ─ 5h 3 % · 7d 11 %╮╭Turn╮` side by side and closing on one line,
  gauges `▇▁▁▁▁▁▁▁▁▁   11 %` coloured by band; the ANSI capture shows dim
  borders, bold titles and the `success` green from the Claude Code theme.
  No `refused` line in the debug log.
- Item 9 (hotkeys), resolved differently from the checklist's wording: the
  docked pane's keys never reach the plugin (`docs/claude-code-panels.md`
  §5.5). The bar now also sits in the band above the prompt; typing `1`, `5`,
  `2` into the empty composer switched the view each time (debug log:
  `ui.press cctop/overview in AbovePrompt from terminal: settled in 7.2ms`)
  and cleared the digit. After `ctrl+x ctrl+a` the band read `▸ plugin panel
  hidden · ctrl+x ctrl+a or click to show` and a typed `1` stayed in the
  composer; expanding it again re-armed the digits.
- `/reload-plugins` picked up the new module with the pane open; the view
  bar, band and frames came back at once.


### Run notes (automated, 2026-09-14, third pass: the view bar in the pane)

Same setup at 162×45, `--plugin-dir ./plugin --debug`, after the band above
the prompt was removed:

- Item 9 as reworded: the pane's first row read `cctop  Overview  Tools
  Agents  Files  Events  Advisor` with `Overview` inverse (ANSI `7m`); the
  plain Buttons without a hotkey drew as their bare labels. The frames read
  `╭1 Context╮╭2 Tokens & Cost╮`, `╭3 Limits╮╭4 Turn╮` and, on the Tools
  view, `╭5 Tools ─ 0 calls╮`. Nothing was drawn above the prompt.
- `ctrl+x tab`, `tab`, `enter` switched to Tools (debug log: `ui.press
  cctop/tools in Pane from terminal: settled in 1.1ms`) and the inverse
  moved to `Tools`; a `2` typed into the empty composer stayed there and
  switched nothing. No `refused` or `hook failed` line in the debug log.

### Run notes (2026-09-16, the person's own session, plugin 0.7.0)

The person ran Claude Code 2.1.273 (`claude --debug`, `tui: "fullscreen"`, a
221-column terminal, `pluginPanes.dockColumns: 74` in `~/.claude.json`) with
plugin 0.7.0 from the marketplace cache, session `28dc94bc`, and the agent
read the debug log (`~/.claude/debug/28dc94bc-….txt`, 21:46:49 – 21:52:43
UTC) and the marker from inside that session. Observed, verbatim:

- Item 25's log half, on the release build: 0 lines match `hook failed`,
  `Invalid Date` or `takes a non-negative`, and 0 match `refused`. Grep
  with `| grep -v auto-mode`: the auto-mode classifier echoes every Bash
  command into the log, so a grep for the pattern counts itself once. The
  load line reads `hooks module cctop loaded (worker, environment 1, tier
  user); events: session.start,turn.start,turn.complete,session.compact,tool.call,command.run,skill.prompt,ui.close,ui.render`
  — longer than section A's expected text, which predates `turn.*`,
  `session.compact`, `tool.call`, `skill.prompt` and `ui.close`. Then
  `$.command.register (cctop): /cctop-pane listed`, `session.start settled
  in 112.6ms`, `ui.open cctop cctop (unasked, 221 columns): placed` 660 ms
  after the load line (the persisted `{ open, view }` of item 14 reopening
  the pane), `fullscreen boot canary: healthy`. The known benign
  `userConfig` warning is present at 21:46:49.945.
- Item 13's log half: `ui.open … placed` at 21:46:50.945, the first
  `ui.render settled in 34.5ms` at 21:46:51.307; 486 renders in six
  minutes, 481 of them under 20 ms, the slowest 44.9 ms.
- Item 23: `!cctop pane status` printed seven `✓` lines including
  `terminal 221 columns` and `pane open, docked (73 columns)` and exited 0.
- Items 18 and 25's marker half: `{"version":"0.7.0", …, "loaded":true,
  "open":true, "visibility":"visible", "placement":"dock",
  "bodyColumns":73, "viewportColumns":147}` with ISO timestamps;
  `loadedAt` 21:46:50.784, `openedAt` 21:46:50.953 (169 ms apart),
  `heartbeatAt` moving.
- Item 31's arithmetic, a third and a fourth reading: `dockColumns` 74 →
  `min(221 − 70, max(24, 74))` = 74, body 73 (`dock − 1`), viewport 147
  (`columns − dock`); after a `ctrl+x` resize in the same session,
  `dockColumns` 133 → 133, body 132, viewport 88 — the same two rules as
  the hand-off's 137 and 81 readings, four for four. The default ladder is
  still unread (the key was set throughout).
- Items 28–30's pointer half: fourteen `ui.press cctop/… in Pane from
  terminal` lines settled in 0.4–3.8 ms — the view bar (`tools`, `agents`,
  `files`, `events`, `coach`, `overview`), five cells (`cell-context`,
  `cell-cache`, `cell-work`, `cell-tools`, `cell-cost`) and two act lines
  (`act-0-2`, `act-0-0`); twelve `$.ui.status (cctop)` lines, the first
  `○0% ○— ○— ○—`, the next `○5% ○2% ○59m ○ok`.
- A second session (`3113c1cc`) was heartbeating the same 73 / 147 from
  plugin **0.4.1**: it loaded its module at 21:14:31, eleven minutes before
  `installed_plugins.json`'s `lastUpdated` 21:25:53 moved the cache to
  0.7.0, and a hooks module is read once at session start. It had no debug
  log (no `--debug`); a restart is what moves it to 0.7.0.

These are the agent's readings of the log and the marker, not a person's
`Result:` entries; item 25's `Result:` stays pending until the person
confirms the header badge and the filled lights at the terminal.
