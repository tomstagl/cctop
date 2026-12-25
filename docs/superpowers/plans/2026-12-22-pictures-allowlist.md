# Pictures Only Where They Work and Pay Off: Implementation Plan (issue #74)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax. Every task is test first: write the test, run it, watch it fail for the reason given, then make it pass.

**Goal:** The pane draws charts as pictures only in terminals known to show them: kitty and Ghostty, plus local iTerm2 until #78 ships. Every other terminal gets cells from the first frame, with no wasted PNG and no flash of placeholder text. zellij and GNU screen are checked first. tmux gets cells unless the outer terminal is kitty or the person forces pictures. One data change sends each picture at most once. A resize redraws once, after it settles. Pictures take their proportion from `cellPixels`. The base64 and hash loops in `charts.ts` give way to built-ins. The PRD and both READMEs say what the pane does.

**Architecture:** Most of the change is in `plugin/hooks/charts.ts` (pure) and `plugin/hooks/pane.tsx` (wiring), plus tests in `tests/pane/`. Three small changes sit outside the plugin:
- `crates/cctop-charts/src/wasm.rs` gets one export that takes a cell size in pixels, so `plugin/hooks/charts.wasm` is rebuilt (`make wasm`).
- `src/pane.rs` gets the wording for the new `why` values.
- `scripts/pane_e2e.py` gets a `pictures` check.

**Tech Stack:** TypeScript (Node ≥ 22, `node --test`), Rust (wasm32 for the charts crate), Python 3 and tmux for the harness. No new dependency.

**Spec:** issue #74; rules for every ticket in #66. The maintainer decided on 2026-12-22 (#66 decision 3, comment on #74): iTerm2 gets cells by default, shipped together with #78. #74 builds the allowlist now and keeps local iTerm2 on pictures, and `CCTOP_PANE_CHARTS=image` keeps pictures available. This plan builds on #71 (contract 2.1.353, where `cellPixels` exists), #87 (`imagePlan`, `pngBound`), #72 and #73 (an unchanged tree sends nothing; the `quiet` and byte counter of `scripts/pane_e2e.py`).

## Global Constraints

- Worktree `/Users/tom/code/cctop/.claude/worktrees/fluid`, branch `fluid-0.12.0`, base `c8b1bc605685d30500c39bb8032662a8426f7f38`. Local commits only. Never push, open or merge a PR, or post to GitHub.
- Never start Claude Code with a login or a model call: no `claude -p`, no `BUN_BE_BUN`. Run Claude Code only through `scripts/pane_e2e.py`, with at most two panes at once. `check` opens four in parallel, so run it as `--only` slices. Never touch `~/.claude` or `~/.cctop`. Remove every temporary folder you made, including the harness's `cctop-e2e-*` folders from your own runs. Never kill a process you did not start.
- Run `make check` and `npm test` one after the other, never side by side. Run long or timing checks and every `pane_e2e.py` run under `caffeinate -s -i`.
- No local paths, session ids or email in commits. Each commit must pass `npm run typecheck`, `npm test`, `claude plugin validate --strict ./plugin` and `make check`. Commit subjects are prose (`Charts: …`, `Pane: …`, `Harness: …`, `Docs: …`, `Tests: …`) with ` (#74)` at the end and the session's attribution lines in the body.
- The plugin keeps running on Claude Code 2.1.332. `$.state.get` exists there (`tests/contract/claude-code-2.1.332.d.ts:4484`), but `EngineState` and `cellPixels` do not. The read goes through a cast, with a fallback to today's cell size. `npm run typecheck` (`tsconfig.oldest.json`) proves the types, and Task 0 proves the load.
- Validator rules (`CLAUDE.md`):
  - Write every variable as a literal `$.env.get("NAME")` in `pane.tsx`, and `$.state.get` with a literal `plugin` and `key`.
  - Keep module state in module-scope `let`s.
  - Pass `$` only into top-level functions.
  - Never name a local `h` or `Fragment`.
- `plugin/hooks/charts.wasm` is a generated artefact: rebuild it with `make wasm`, never by hand. `tests/wasm_fresh.rs` fails when it is stale.
- Live-terminal checks go into `docs/verification/pane.md` as `Result: pending`. Never mark them passed.
- No version change. 0.12.0 and plugin 0.14.0 belong to the release commit.
- Do **not** raise PNG compression (#77). Do **not** switch local iTerm2 to cells: that is a one-line flip that ships with #78 (Decision 2).

## What the base does (read for this plan)

- **The decision.** `chartsChoice(env, probe)` (`plugin/hooks/charts.ts:47`) applies these steps in order:
  1. The override, then the config.
  2. `CELL_TERMINALS` (`Apple_Terminal`, `vscode`) give cells.
  3. A denied probe gives cells.
  4. Everything else gives `image`: `why: 'terminal'` for kitty, Ghostty, `iTerm.app` or `ITERM_SESSION_ID`, otherwise `why: 'unknown'`.

  So WezTerm, Alacritty, Warp, Zed, JetBrains, Windows Terminal, zellij, screen and every tmux get pictures first. `readChartsEnv` (`pane.tsx:658`) reads `CCTOP_PANE_CHARTS`, `TERM_PROGRAM`, `KITTY_WINDOW_ID`, `TMUX` and `ITERM_SESSION_ID`. It does not read `TERM`, `ZELLIJ` or `STY`.
- **The probe.** After a render that mounted an `Image` while `probe === 'unknown'`, `probeAfterRender` (`pane.tsx:591`) waits `PROBE_AFTER_MS` (200 ms). `probeCharts` (`pane.tsx:721`) then blits the **same PNG** to the same key, up to `PROBE_TRIES` (5) times while the answer says nothing. That is the double send at mount in every picture terminal, known ones included.
- **Drawing.** `refreshCharts` (`pane.tsx:505`) handles each job whose `pictureHash` (a hand-written FNV loop over the spec JSON, `charts.ts:364`) moved:
  - It draws the job with one wasm call.
  - It blits the job when the job is mounted at the same kind and size.
  - Otherwise it sets `redraw` and asks for a render.

  When one job needs a redraw and another was blitted in the same pass, the render carries the blitted picture as well. That can be a second send of the same picture, our own.
- **Resize.** `noteRender` (`pane.tsx:304`) runs `scheduleCharts` on every new `bodyColumns`, after `$.clock.after(1)`. A drag through ten widths draws every chart ten times. Each pass is a wasm call per chart and, in image mode, a PNG per chart. A changed `maxTurnsFor` also starts an overview query.
- **Pixels.** `PNG_SCALE = 2` assumes an 8 × 16 px cell, so every PNG is `cols·16 × rows·32` px (`charts.ts:245`). `pngBound(cols, rows)` charges that size against the 2 MiB budget. The wasm `render(kind, ptr, len, cols, rows, scale, mode)` (`crates/cctop-charts/src/wasm.rs:47`) only knows whole multiples of 8 × 16.
- **Loops.** These run in the plugin, where nothing is JIT-compiled (#66: JS loops are 78× slower than in Node):
  - `toBase64` (`charts.ts:120`): a hand-written loop over every PNG byte.
  - `fromBase64` (`charts.ts:319`): one `indexOf` per character.
  - `cells()` (`charts.ts:185`): one string concatenation per byte.
  - `pictureHash` (`charts.ts:364`): one loop step per JSON character.
- **The marker.** `chartsMarker` writes `{mode, why, wasm, fix?}`. `src/pane.rs:230` turns `why` into words, so a `why` it does not know prints `default`.
- **The harness** runs Claude Code in a private tmux (`-f /dev/null`, so `allow-passthrough` is off) with `TMUX` set. It counts terminal bytes through `pipe-pane -O` (`bytes=True`). Today it cannot show an image escape sequence: passthrough is off, so Claude Code draws the alt.
- **Runtime facts from the d.ts:**
  - `Uint8Array.prototype.toBase64` and `Uint8Array.fromBase64` are used in the examples of both the 2.1.332 and the 2.1.353 d.ts (`RasterProps` example, `$.fs.write` example).
  - The 2.1.353 d.ts declares `atob`, `btoa`, `TextDecoder` and `crypto.subtle.digest` among its globals (`claude-code.d.ts:24354`, `24394`).
  - Node 22 has `btoa`, `atob` and `TextDecoder`, but not `toBase64` or `fromBase64`. So both paths need tests in Node.
  - `cellPixels` is `EngineState.cellPixels` (`claude-code.d.ts:7427`): `{width, height} | undefined`, "`undefined` where none said, as in tmux". It is read with `$.state.get({ plugin: "engine", key: "cellPixels" })`.

## Decisions (Proposed; the maintainer may object)

1. **The allowlist, in this order.** `chartsChoice(env, probe, opts)`:
   1. `CCTOP_PANE_CHARTS` = `image` | `cells` → that (`why: 'override'`).
   2. `[pane] charts` = `image` | `cells` → that (`why: 'config'`).
   3. `ZELLIJ` or `STY` is set → cells (`why: 'multiplexer'`). These come before any terminal name, because both inherit the outer terminal's variables.
   4. `TMUX` is set:
      - with `KITTY_WINDOW_ID` → image (`why: 'terminal'`), and the probe stays: tmux may hold pictures back. A denied probe → cells (`why: 'probe'`).
      - otherwise → cells (`why: 'multiplexer'`). tmux rewrites `TERM_PROGRAM`, so Ghostty and iTerm2 cannot be recognised inside it.
   5. kitty (`KITTY_WINDOW_ID`, or `TERM=xterm-kitty`) or Ghostty (`TERM_PROGRAM=ghostty`, or `TERM=xterm-ghostty`) → image (`why: 'terminal'`). Matching on `TERM` also covers both terminals over SSH, where `TERM` is forwarded and both protocols pass through.
   6. Local iTerm2 (`TERM_PROGRAM=iTerm.app`) → image while `ITERM_PICTURES` is true, otherwise cells (`why: 'terminal'` either way). Over SSH `TERM_PROGRAM` does not arrive, so iTerm2 there falls to step 8.
   7. `TERM_PROGRAM` = `Apple_Terminal` | `vscode` → cells (`why: 'terminal'`). Kept so `cctop pane status` can say "this terminal".
   8. Anything else → cells (`why: 'unknown'`). Nothing is tried.

   `ITERM_SESSION_ID` is no longer read: it only made iTerm2 inside tmux a picture terminal, and tmux now means cells. `LC_TERMINAL` (forwarded by macOS `ssh` through `SendEnv LC_*`) is deliberately **not** read. Pictures over SSH to iTerm2 stay an opt-in through `CCTOP_PANE_CHARTS=image`.
2. **The iTerm2 switch** is one exported constant, `ITERM_PICTURES = true`, in `charts.ts`. #78 flips it to `false`. `chartsChoice` takes `opts.itermPictures` (default: the constant), so the table test proves both sides today.
3. **The probe** runs only when `needsProbe(info)` holds: mode `image`, `env.tmux`, `probe === 'unknown'` and the wasm loaded. Outside tmux every picture terminal is known, so no probe runs and nothing is sent twice at mount. Inside tmux the probe no longer re-sends a chart. It mounts a 1 × 1-cell `Image` with key `cctop-probe` and a fully transparent 1 × 1 px PNG (`PROBE_PNG`, under 100 bytes of base64) at the bottom of the docked pane, then blits the same tiny source to it after `PROBE_AFTER_MS`. Once the answer is known (or `PROBE_TRIES` ran out) the row is gone at the next render. A forced `image` inside tmux also probes. The override still wins whatever the probe says, but a denial still records `fix: tmux-passthrough` for `cctop pane status`.
4. **One send per picture per change.** In `refreshCharts`, if any job of the pass needs a redraw, nothing in that pass is blitted. Every changed picture goes out in the one render. A pass in which every changed picture is mounted at its size only blits. The render that follows a blit-only pass (if the model asks for one) carries the same source that was blitted. Whether Claude Code then sends it again is measured in Task 9 and, if so, documented as Claude Code's (Decision 7).
5. **Resize settles first.** A new `bodyColumns` starts or restarts `resizeTimer` (`RESIZE_SETTLE_MS = 300`). Until it fires, `refreshCharts` and the overview query for the new `maxTurnsFor` are held, and any trigger that arrives meanwhile folds into the one refresh after the settle. Renders during the settle draw the pictures already rendered at their old sizes, clipped by the site. That sends nothing new. Claude Code itself redraws everything on a resize, and that part is Claude Code's.
6. **Pixel size from `cellPixels`: the proportion, not the density.** A picture is `cols·cw × rows·ch` px, with `ch = 32` and `cw = clamp(round(32 · width / height), 12, 16)`. When `cellPixels` is undefined (tmux, 2.1.332, a read that fails) the cell is 16 × 32, as today.
   - The ratio does not care whether iTerm2 reports points or device pixels, so the Retina question does not change the drawing.
   - Sharpness stays today's 32 px a row, a live check for a person.
   - The clamp keeps every picture at or below today's bytes, so #87's budget and the "every chart a picture up to 190 columns" guarantee still hold.

   The cell size is read once per `refreshCharts` and is part of the picture key, so a font change redraws once the next refresh runs.
7. **The send trace.** `CCTOP_PANE_TRACE=1` (literal `$.env.get`, read at `session.start`) logs one `$.ui.log` line per send leaving the plugin:
   - `cctop: send blit <key> <bytes>B <sha8> <epoch ms>` for every `$.ui.blit`.
   - `cctop: send tree <key> <bytes>B <sha8> <epoch ms>` for every `Image` in a returned tree whose source differs from what that key last carried.

   `sha8` is the first 8 hex digits of `crypto.subtle.digest('SHA-256', …)`, a built-in that runs only while tracing. With the variable unset nothing is hashed or logged. Task 9 sets the trace beside the harness's byte count, so a double can be pinned on the plugin or on Claude Code.
8. **Built-ins instead of loops** (each feature-detected, so the code keeps working on a runtime without the built-in, and in Node 22):
   - `toBase64`: `bytes.toBase64()`, else `btoa` over `String.fromCharCode.apply` in 32 KiB chunks, else the old loop.
   - `fromBase64`: `Uint8Array.fromBase64`, else `atob` plus `Uint8Array.from(…, c => c.charCodeAt(0))`, else the old loop. Bad input is `null` on every path.
   - `cells()`: `new TextDecoder().decode(bytes)`. The output is ASCII base64, so it is identical.
   - `pictureHash` goes away. The key is the text itself, `pictureKey(job, mode, cell) = \`${JSON.stringify(spec)}|${cols}x${rows}|${mode}|${cw}x${ch}\``, and string comparison is native. Seven keys of a few KB each are kept.

## Riskiest assumption: test it first (Task 0)

**The real pane, run through the harness, can show what reaches the terminal as image escape sequences.** The second Done-when line ("each picture at most once, or the remaining cause documented as Claude Code's") needs a count of sends that the plugin does not make itself. Everything else can be proven in `node --test`. This assumption has three parts:
- (a) In the private tmux with `allow-passthrough on` and `focus-events on`, and `KITTY_WINDOW_ID=1` or `TERM_PROGRAM=iTerm.app` with `CCTOP_PANE_CHARTS=image`, Claude Code writes image sequences (`ESC ] 1337 ; File=` or `ESC _ G`, maybe wrapped in `ESC P tmux;`) that `pipe-pane -O` captures.
- (b) On the base build, those sequences show the double at mount: the same payload twice, about 200 ms apart.
- (c) `$.state.get({ plugin: "engine", key: "cellPixels" })` passes `claude plugin validate --strict`, does not stop the module loading on 2.1.332 or 2.1.354, and resolves (`undefined` inside tmux, per the d.ts).

If (a) fails, run Claude Code in a plain pty instead: Python `pty.fork()`, `TERM_PROGRAM=iTerm.app`, keys written to the master, every byte read logged with its time, the pane opened by typing `/cctop-pane`. Task 9 then uses that runner. If that fails too, the send count is proven only on the plugin's side (trace plus tests), and the Claude Code side becomes verification item 66 for a person. If (c) fails to load on 2.1.332, the read moves behind a `$.plugin`/version check (`TESTED_WITH` style), or is dropped for 16 × 32 always, and Decision 6 is reported as not done.

## File Structure

| File | Change |
|---|---|
| `plugin/hooks/charts.ts` | `ChartsEnv` gains `term`, `zellij`, `screen` and loses `iterm`; `ChartsWhy` gains `'multiplexer'`; `chartsChoice(env, probe, opts?)` allowlist; `ITERM_PICTURES`; `needsProbe`; `PROBE_KEY`, `PROBE_PNG`; `CellPx`, `DEFAULT_CELL`, `cellPx(pixels)`; `pngBound(cols, rows, cell?)`; `imagePlan(jobs, mode, cell?)`; `ChartRenderer.png(spec, cols, rows, cell)`; `drawPicture(renderer, job, mode, cell?)`; `toBase64`/`fromBase64` on built-ins; `pictureKey` replaces `pictureHash`; `cells()` via `TextDecoder` |
| `plugin/hooks/pane.tsx` | `readChartsEnv` reads `TERM`, `ZELLIJ`, `STY` (drops `ITERM_SESSION_ID`); probe only by `needsProbe`, on the 1-cell probe Image; `readCellPixels($)`; `refreshCharts` takes the cell, does no blit in a redraw pass, uses `pictureKey`; `resizeTimer` and `RESIZE_SETTLE_MS`; `CCTOP_PANE_TRACE` and `traceSend`; resets in `register` and `paneClosed` |
| `crates/cctop-charts/src/wasm.rs` | new export `render_cell_px(kind, ptr, len, cols, rows, cell_w, cell_h, mode)`; `render` delegates to it with `8·scale`, `16·scale` |
| `plugin/hooks/charts.wasm`, `charts.wasm.inputs` | `make wasm` |
| `src/pane.rs` | `charts_check` words for `multiplexer` and the new `unknown`; its test |
| `tests/pane/harness.ts` | fake `$.state.get` (`state: { values, fail }`), with `cellPixels` settable |
| `tests/pane/charts.test.ts` | the terminal table; probe, key, base64 and pixel tests |
| `tests/pane/pictures.test.ts` (new) | sends per change, the resize settle, `cellPixels`, the trace |
| `tests/pane/overview-charts.test.ts`, `tests/pane/image-budget.test.ts` | adjusted to the new probe and to `cell` |
| `scripts/pane_e2e.py` | `Pane(..., passthrough=False)` writes a tmux config with both options; `IMAGE` parser; `pictures` check; one `auto` layout with `KITTY_WINDOW_ID` |
| `tasks/prd-cctop-mod-pane.md`, `README.md`, `plugin/README.md`, `docs/claude-code-panels.md`, `docs/verification/pane.md` | Task 10 |

## Tasks

### Task 0: Spike the riskiest assumption (no commit)

- [ ] `cargo build --release`. Copy `scripts/pane_e2e.py` to the scratchpad, and in the copy give `Pane.__enter__` a tmux config: write `set -g allow-passthrough on` and `set -g focus-events on` to `<dir>/tmux.conf` and start with `-f <dir>/tmux.conf`.
- [ ] Under `caffeinate -s -i`, open one pane on the **base** build: 140 columns, fixture B, `env={"KITTY_WINDOW_ID": "1", "CCTOP_PANE_CHARTS": "image"}`, `bytes=True`. Start the byte counter **before** `/cctop-pane`: move the `pipe-pane` line above the typed command in the copy. Click Overview and wait 5 s. Then:
  - Count the occurrences of `\x1b_G`, `\x1b]1337;File=` and `\x1bPtmux;` in `bytes.log`.
  - Group the payloads by SHA-256 and write down the exact framing Claude Code uses: chunked (`m=1`) or not, escaped `ESC` inside the tmux wrapper, image id or placement fields.
- [ ] Do the same with `{"TERM_PROGRAM": "iTerm.app", "CCTOP_PANE_CHARTS": "image"}`.
- [ ] If neither shows a sequence, write the plain-pty runner (Risk (a) fallback) in the scratchpad and repeat outside tmux with `TERM_PROGRAM=iTerm.app`.
- [ ] Record per payload: how many sends at mount, and the gap between them. Expected on the base: the first chart's payload twice, about 200 ms apart (the probe).
- [ ] Add `void $.state.get({ plugin: "engine", key: "cellPixels" } as never).then((r) => $.ui.log(\`cctop: cellPixels ${JSON.stringify(r)}\`))` to a scratch copy of `plugin/`. Run `claude plugin validate --strict` on it. Load it through the harness on 2.1.354, and on 2.1.332 (from npm `@anthropic-ai/claude-code-darwin-x64@2.1.332`, first on `PATH`). Record what it answers and whether `self-check` still appears in the debug log.
- [ ] Write the readings into "Task 0 readings" at the end of this plan. Delete the scratch copies and every `cctop-e2e-*` folder of these runs.

### Task 1: The terminal allowlist (`charts.ts`)

- [ ] Test first, in `tests/pane/charts.test.ts`. Replace `decideCharts: override, then config, then the terminal, then the probe` with:
  - `test('the allowlist: pictures only in kitty and Ghostty (and local iTerm2 until #78), cells everywhere else')`. A table of `[name, ChartsEnv, Probe, {itermPictures}, mode, why]`; assert `chartsChoice(env, probe, opts)` deep-equals `{mode, why}` for each row. Rows (`t` = `term`, `tp` = `termProgram`):
    - kitty `{kitty: true, t: 'xterm-kitty'}` → image/terminal
    - kitty over SSH `{t: 'xterm-kitty'}` → image/terminal
    - Ghostty `{tp: 'ghostty', t: 'xterm-ghostty'}` → image/terminal
    - Ghostty over SSH `{t: 'xterm-ghostty'}` → image/terminal
    - kitty inside tmux `{kitty: true, tmux: true, tp: 'tmux', t: 'tmux-256color'}`, probe unknown → image/terminal
    - the same, probe `ok` → image/terminal; probe `denied` → cells/probe
    - local iTerm2 `{tp: 'iTerm.app', t: 'xterm-256color'}` with `itermPictures: true` → image/terminal; with `false` → cells/terminal
    - iTerm2 over SSH `{t: 'xterm-256color'}` → cells/unknown
    - iTerm2 inside tmux `{tp: 'tmux', tmux: true, t: 'tmux-256color'}` → cells/multiplexer
    - WezTerm `{tp: 'WezTerm', t: 'xterm-256color'}` → cells/unknown
    - Alacritty `{t: 'alacritty'}` → cells/unknown
    - Warp `{tp: 'WarpTerminal', t: 'xterm-256color'}` → cells/unknown
    - Zed `{tp: 'zed', t: 'xterm-256color'}` → cells/unknown
    - JetBrains `{t: 'xterm-256color'}` → cells/unknown
    - Windows Terminal `{t: 'xterm-256color'}` → cells/unknown
    - Terminal.app `{tp: 'Apple_Terminal', t: 'xterm-256color'}` → cells/terminal
    - VS Code `{tp: 'vscode', t: 'xterm-256color'}` → cells/terminal
    - Ghostty inside tmux `{tp: 'tmux', tmux: true, t: 'tmux-256color'}` → cells/multiplexer
    - Ghostty inside a tmux that kept `TERM_PROGRAM` `{tp: 'ghostty', tmux: true}` → cells/multiplexer
    - zellij in Ghostty `{zellij: true, tp: 'ghostty', t: 'xterm-ghostty'}` → cells/multiplexer
    - zellij in kitty `{zellij: true, kitty: true}` → cells/multiplexer
    - screen in kitty `{screen: true, kitty: true, t: 'screen'}` → cells/multiplexer
    - unknown `{}` → cells/unknown
    - an unknown terminal whose probe said `ok` stays cells/unknown (nothing is tried)
    - override image in screen → image/override
    - override image in tmux → image/override
    - override cells in kitty → cells/override
    - config image in WezTerm → image/config
    - override `auto` falls to config cells → cells/config
    - config typo `pictures` in Ghostty → image/terminal
  - `test('ITERM_PICTURES is on until #78 ships')`: `assert.equal(ITERM_PICTURES, true)` and the default `opts` follow it. #78 flips this assertion.
  - `test('needsProbe: only pictures inside tmux, until the answer is known')`. True for `{env: {kitty, tmux}, probe: 'unknown', wasm: 'ok'}` and for an `image` override in tmux. False for Ghostty outside tmux, for any cells mode, after `ok`/`denied`, and for `wasm: 'failed'`.
  - Update `chartsChoice says which step decided` to the new `why`s, and `the marker follows the order` (in `charts.test.ts:162`): `{}` → `{mode: 'cells', why: 'unknown'}`, `KITTY_WINDOW_ID` → image/terminal, `ZELLIJ` + `TERM_PROGRAM=ghostty` → cells/multiplexer.
- [ ] Run `npm test`. It fails: the rows for WezTerm, unknown, tmux, zellij and screen still give `image`.
- [ ] Implement Decision 1 and 2 in `charts.ts`: `ChartsEnv` gets `term?`, `zellij?`, `screen?` and loses `iterm`; add `ITERM_PICTURES`, `needsProbe`, and `opts` with a default. Keep `decideCharts` as `chartsChoice(...).mode`.
- [ ] In `pane.tsx` `readChartsEnv`, add literal `$.env.get("TERM")`, `$.env.get("ZELLIJ")`, `$.env.get("STY")` and remove `ITERM_SESSION_ID`.
- [ ] In `src/pane.rs` `charts_check`, map `Some("multiplexer")` to `"zellij, screen or tmux: cells unless forced"` and `Some("unknown")` to `"terminal not on the picture list"`. Add both to `status_prints_the_charts_choice_the_marker_carries` (`assert_eq!(c.text, "charts drawn as cells (zellij, screen or tmux: cells unless forced)")`, and the `unknown` text).
- [ ] Green: `npm run typecheck`, `npm test`, `cargo test pane::`, `claude plugin validate --strict ./plugin`. Commit `Charts: pictures only in terminals known to show them (#74)`.

### Task 2: No probe outside tmux, a tiny one inside (`pane.tsx`)

- [ ] Test first, in `tests/pane/overview-charts.test.ts`:
  - Rewrite `pictures in a picture terminal: Images, the first one probed once it is mounted` as `test('Ghostty: every chart mounted as an Image once, and no probe blit')`. Boot with `TERM_PROGRAM=ghostty`, render, `advance(1000)`. Assert `$.ui.blits.length === 0`, `all(tree, 'Image').length === pictureJobs(B(), 122).length`, and no `Image` with key `cctop-probe`.
  - `test('kitty in tmux: the probe is a 1-cell picture, never a chart')`. Boot with `{KITTY_WINDOW_ID: '1', TMUX: '…'}` and render. The tree has an `Image` with key `PROBE_KEY`, `columns 1`, `rows 1`, `source.png === PROBE_PNG`. After `advance(200)`, exactly one blit: `{requestId: 'cctop', key: PROBE_KEY, source: {png: PROBE_PNG}}`. `PROBE_PNG.length < 120`. After the answer `{}` and one more render, no probe `Image` is drawn and no further blit comes in `advance(2000)`.
  - Keep `a denied probe turns the session to cells…` and `a denied probe at a wide pane…`, booted with `{KITTY_WINDOW_ID: '1', TMUX: …}` instead of Ghostty in tmux (which is cells now). Their assertions stay. The second keeps `renders + images` (only the pictures are drawn again).
  - Keep `a probe denied for a reason that is not the alt keeps pictures and tries again on a later render` on kitty in tmux, with blits keyed `PROBE_KEY`.
  - In `charts.test.ts`, change `the probe blit: a deny switches the session to cells…` to boot kitty in tmux. `the probe blit: a taken source keeps pictures` boots `{KITTY_WINDOW_ID: '1', TMUX: …}` and expects image/terminal.
  - `test('PROBE_PNG is a valid 1×1 PNG')`: decode it with `fromBase64`, check the 8-byte signature, IHDR width 1 and height 1.
- [ ] Run `npm test`. It fails: Ghostty still probes with the chart's PNG, and no probe Image exists.
- [ ] Implement Decision 3:
  - `charts.ts` exports `PROBE_KEY = 'cctop-probe'` and `PROBE_PNG` (a transparent 1×1 RGBA PNG, written as a literal and checked by the test above).
  - In `buildPane`, under the dock branch, the last child is `{probeShown() && <Box><Image key={PROBE_KEY} source={{ png: PROBE_PNG }} columns={1} rows={1} alt=" " /></Box>}`, terminal surface only. `probeShown()` is `model.charts !== null && needsProbe(model.charts) && probeTries < PROBE_TRIES && overviewShown(model)`.
  - `probeAfterRender` probes `PROBE_KEY` with `PROBE_PNG` only when `probeShown()` and the probe Image was in the last tree. `probeCharts` keeps its signature.
- [ ] Green, then commit `Pane: no probe where the terminal is known, a 1-cell one inside tmux (#74)`.

### Task 3: Built-ins instead of loops (`charts.ts`)

- [ ] Test first, in `tests/pane/charts.test.ts`. Keep a `refBase64(bytes)` and a `refFromBase64(text)` in the test file: today's loops, copied, as the reference.
  - `test('toBase64 takes the built-in when the runtime has one')`. On a `Uint8Array` with an own `toBase64` that returns `'X'` and counts its calls, `toBase64(bytes) === 'X'` and it was called once.
  - `test('toBase64 without the built-in equals the old loop')`. For lengths 0…300 and one 1 MiB buffer of seeded random bytes, `toBase64(b) === refBase64(b)` (Node 22 has no `toBase64`, so this is the `btoa` path). Run once more with `globalThis.btoa` removed for the call (restored in `finally`): the loop path, same output.
  - `test('fromBase64 takes Uint8Array.fromBase64 when present, else atob, and answers null for bad input on every path')`. Install a counting `Uint8Array.fromBase64` for the call (restored in `finally`) and check it is used. Without it, round-trip the same 301 buffers. `fromBase64('a')`, `fromBase64('@@@@')` and `fromBase64('ab=c')` are `null` on all three paths.
  - `test('cells() gives the same text as before, through TextDecoder')`. On the real wasm, for every chart kind of fixture B at 46 × 8, `renderer.cells(spec, 46, 8) === refLatin1(rawBytes)` (raw bytes from a direct `render` call in the test).
  - `test('pictureKey is the text the picture is drawn from')`. Same job and cell → equal keys. Spec value, `cols`, `rows`, `mode` or `cell` changed → a different key. `pictureKey(job, 'image', DEFAULT_CELL) === \`${JSON.stringify(job.spec)}|${job.cols}x${job.rows}|image|16x32\``. For a `cells` job the mode part reads `cells`.
- [ ] Run `npm test`. It fails: there is no `pictureKey`, and `toBase64` ignores the built-in.
- [ ] Implement Decision 8. Type the built-ins through local types (`type WithToBase64 = Uint8Array & { toBase64?: () => string }`, and `globalThis as { btoa?: …; atob?: …; TextDecoder?: … }`), because neither `lib: es2023` nor the 2.1.332 d.ts declares them. Replace `pictureHash` in `pane.tsx` with `pictureKey` and rename `{ hash }` to `{ key }` in `pictures`.
- [ ] Green, then commit `Charts: base64 and picture keys from built-ins, not loops (#74)`.

### Task 4: One export that takes the cell's pixels (`crates/cctop-charts`)

- [ ] Test first, in `crates/cctop-charts/src/wasm.rs` `#[cfg(test)] mod tests`:
  - `render_cell_px_is_cols_times_cell_wide()`. `draw_px(kind_bars, spec_json, 10, 3, 14, 32, 0)` gives a PNG whose IHDR is 140 × 96. Read big-endian `u32` at offsets 16 and 20.
  - `render_is_render_cell_px_at_eight_by_sixteen_times_scale()`. `draw(…, scale 2, mode 0) == draw_px(…, 16, 32, 0)`, byte for byte.
  - `render_cell_px_refuses_a_zero_or_huge_cell()`. A cell of 0 or more than 64 px on either side gives `None`.
- [ ] Run `cargo test -p cctop-charts`. It fails: there is no `draw_px`.
- [ ] Implement `draw_px(kind, json, cols, rows, cell_w, cell_h, mode)`. Make `draw` call it with `8·scale`, `16·scale`. Add `#[no_mangle] pub unsafe extern "C" fn render_cell_px(kind, spec_ptr, spec_len, cols, rows, cell_w, cell_h, mode) -> *mut u8` with the same output framing as `render`.
- [ ] `make wasm`, then `cargo test --test wasm_fresh`.
- [ ] In `charts.ts`, require `render_cell_px` in `instantiateCharts`'s export check. `png(spec, cols, rows, cell: CellPx)` calls it. `cells()` keeps `render`. Update `the wrapper draws every chart kind as a PNG and as Raster cells through the real wasm` to pass `DEFAULT_CELL`, and add `assert.deepEqual(ihdr(png), [cols * 16, rows * 32])`.
- [ ] Green (`make check`, then `npm test`). Commit `Charts: the wasm draws a picture at any cell size (#74)` with the rebuilt `charts.wasm` and `charts.wasm.inputs`.

### Task 5: Pictures in the cell's proportion (`charts.ts`, `pane.tsx`, `harness.ts`)

- [ ] Test first.
  - `charts.test.ts`, `test('cellPx keeps 32 px a row and takes the width from the cell's proportion')`:
    - `cellPx(undefined)` → `{w: 16, h: 32}`
    - `{width: 8, height: 17}` → `{w: 15, h: 32}`
    - `{width: 16, height: 34}` → 15
    - `{width: 7, height: 16}` → 14
    - `{width: 10, height: 10}` → 16 (clamped)
    - `{width: 4, height: 20}` → 12 (clamped)
    - `{width: 0, height: 0}` → the default
    - non-finite values → the default
  - `image-budget.test.ts`:
    - Make `pngBound is never below a real PNG…` loop over `cell` in `[DEFAULT_CELL, {w: 12, h: 32}, {w: 15, h: 32}]` and pass it to `drawPicture` and `pngBound`.
    - New: `test('no cell size draws a larger picture than 16×32: the budget and the 190-column rule hold for every cell')`. For cell widths 12…16 and every fixture and width 60…190, `imagePlan(jobs, 'image', cell).size === jobs.length`, and `pngBound(c, r, cell) <= pngBound(c, r)`.
  - `tests/pane/harness.ts`: add `state: { values: Map<string, unknown>; fail: boolean }` to `FakeExtras`, and `$.state.get(ref)` that answers `{ value: values.get(\`${ref.plugin}/${ref.key}\`), version: 0 }` or rejects when `fail`. Every call is recorded in `state.gets`.
  - New `tests/pane/pictures.test.ts`:
    - `test('cellPixels 8×17: every Image is drawn 15×32 px a cell')`. Boot Ghostty with `state.values.set('engine/cellPixels', {width: 8, height: 17})`, render, and decode each `Image` source's IHDR: `[cols·15, rows·32]`.
    - `test('no cellPixels: 16×32 px a cell, as before')`.
    - `test('a state.get that fails is no cellPixels, logged once per session')`. With `fail = true`, after three refreshes the IHDRs are 16×32 and exactly one log line contains `cellPixels`.
    - `test('a new cell size redraws every picture once')`. Change the value and trigger one refresh with a new overview answer: `renders` grows by `jobs.length`, and one render request is made.
- [ ] Run `npm test`. It fails: no `cellPx`, and `pngBound` has no `cell`.
- [ ] Implement Decision 6:
  - `charts.ts`: `CellPx`, `DEFAULT_CELL`, `cellPx`; `pngBound(cols, rows, cell = DEFAULT_CELL)` with `raw = rows·cell.h·(cols·cell.w + 1)`; `imagePlan` and `drawPicture` take `cell`; remove `PNG_SCALE` or keep it only as `DEFAULT_CELL`'s comment.
  - `pane.tsx`: a top-level `async function readCellPixels($): Promise<CellPx>` built on `$.state.get({ plugin: "engine", key: "cellPixels" } as never)`, with the result read through a local type and a module `let cellFailureLogged`. `refreshCharts` awaits it **before** taking the plan, then computes every picture of the pass with that one cell. The key includes the cell.
- [ ] Green, then commit `Pane: pictures in the proportion of the terminal's cells (#74)`.

### Task 6: One send per picture per change (`pane.tsx`)

- [ ] Test first, in `tests/pane/pictures.test.ts`. A helper `sendsSince(before)` returns, per key, the blits since `before` plus each `Image`/`Raster` in the next rendered tree whose source or cells differ from the previous tree's.
  - `test('one data change: every changed picture leaves the pane once, by blit or by tree, never both')`. Ghostty at `CROWDED` (some images, some rasters), five value-only updates as in `an update with the same boxes…`. For each update, every key has `sends ≤ 1`, and the changed keys have exactly 1.
  - `test('a change that resizes one chart and moves another: one render carries both, no blit')`. Change `cost_per_turn`'s values and the number of tool-call series (a new row height) in one answer. Then `$.ui.blits` does not grow, `invalidates['ui.render']` grows by 1, and both new sources are in the next tree.
  - `test('a blit-only change: the next tree carries exactly what was blitted')`. After a values-only update, the `Image` source in the next render equals the last blit's `source.png` for that key.
- [ ] Run `npm test`. The second test fails: the base blits the unchanged-size chart and redraws the other.
- [ ] Implement Decision 4 in `refreshCharts`. Collect `{job, picture, shown}` first. If any needs a redraw, set every `pictures` entry and `requestRender` once without blits. Otherwise blit all of them.
- [ ] Green, then commit `Pane: a change that needs a redraw sends every picture in it once (#74)`.

### Task 7: A resize draws once, after it settles (`pane.tsx`)

- [ ] Test first, in `tests/pane/pictures.test.ts`:
  - `test('a resize in steps draws the charts once, after the last step settles')`. Cells mode, 122 columns, rendered. Render at 115, 108, 101 and 99, each followed by `advance(100)`. Until 300 ms after the 99 render: `renders` unchanged, no overview query at 115/108/101/99, `invalidates['ui.render']` unchanged by the charts. After `advance(300)`: `renders` grew by exactly `pictureJobs(B(), 99).length`, one overview query at `OVERVIEW_ARGV(99)` and none at the other widths, one chart render request.
  - `test('a data change during a resize waits for the settle and is drawn with it')`. A new overview answer arrives at +150 ms. No blit and no wasm call before the settle, one pass after it.
  - `test('a render at the same width starts no settle')`. Re-render at 122: `$.clock.pending()` is unchanged and nothing is drawn.
  - Keep `a new width redraws the overview at the TUI's sizes for it and reads the turns that fit`, with `advance(RESIZE_SETTLE_MS)` added before its assertions.
  - In `tests/pane/lifecycle.test.ts` (or wherever reload cancels timers), extend the timer-cancel test: `register` again and `paneClosed` cancel `resizeTimer` (`$.clock.pending()` back to its count before).
- [ ] Run `npm test`. It fails: the base draws at every width.
- [ ] Implement Decision 5. Add a module `let resizeTimer: Timer | null`. `noteRender` on a width change sets `chartsQuery` (when the turns that fit moved) and (re)arms `resizeTimer = $.clock.after(RESIZE_SETTLE_MS, …)`, which calls `scheduleCharts`. `scheduleCharts` returns early while `resizeTimer !== null`, but keeps `chartsAgain`-style intent, so the settle runs one pass. `stopChartTimers` cancels it.
- [ ] Green, then commit `Pane: a resize redraws the charts once, after it settles (#74)`.

### Task 8: The send trace (`pane.tsx`)

- [ ] Test first, in `tests/pane/pictures.test.ts`:
  - `test('CCTOP_PANE_TRACE=1 logs every send once, with its size and hash')`. Boot Ghostty with `CCTOP_PANE_TRACE=1`, render, then make one value change. Every `$.ui.blits` entry has one `cctop: send blit <key> ` log line, and every new `Image` source in a returned tree has one `cctop: send tree <key> ` line. Each line matches `/^cctop: send (blit|tree) \S+ \d+B [0-9a-f]{8} \d{13}$/`, and two sends of the same bytes carry the same hash.
  - `test('without CCTOP_PANE_TRACE nothing is traced')`. No `cctop: send` line.
- [ ] Run `npm test`. It fails.
- [ ] Implement Decision 7: `readTraceEnv($)` with literal `$.env.get("CCTOP_PANE_TRACE")` at `session.start`, beside `readNotifyEnv`. A top-level `traceSend($, how, key, png)` that is a no-op when off. `lastTreeSources: Map<string, string>`, updated in the render hook after the tree is built, compared there. The hash runs off the render hook (`void` promise).
- [ ] Green, `claude plugin validate --strict ./plugin`. Commit `Pane: a trace of every picture sent, for finding doubles (#74)`.

### Task 9: The harness counts pictures on the wire (`scripts/pane_e2e.py`)

- [ ] Add `passthrough=False` to `Pane`. When true, write `<dir>/tmux.conf` with `set -g allow-passthrough on` and `set -g focus-events on`, and start tmux with `-f` on it instead of `/dev/null`. With `bytes=True`, start the counter before `/cctop-pane` when `count_open=True`.
- [ ] Add `images(chunks)`. It unwraps `ESC P tmux; … ESC \` (with doubled `ESC`), joins kitty chunks (`m=1`), and yields `(ms, protocol, sha256(payload)[:8], len)`. Use the framing recorded in Task 0.
- [ ] Add `check_pictures(tree, binary, session, env)` (one pane, 140 columns, live fixture B cut at line 700, `passthrough=True`, `bytes=True`, `env` + `CCTOP_PANE_TRACE=1`). It reports:
  1. Mount: payloads sent more than once in the first 5 s after Overview opens. Expected: none.
  2. One data change: append fixture B lines 700…766 (one turn), wait 15 s, and count payload repeats after the append. Compare with the plugin's `cctop: send` lines in the debug log: the plugin sends `P`, the terminal receives `T`. Any payload in `T` more than once while `P` has it once is reported as `Claude Code re-sent <n>`, not as a failure.
  3. Resize: `tmux resize-window -x 150`, then 160, then 170, 100 ms apart. After 3 s, count the `cctop: send` passes after the resize (the pass's sends within 50 ms of each other) and the renders: expected one pass.
  4. No broken log lines.

  `main` gets `what == "pictures"` with `--charts`-style env presets: `kitty` (`KITTY_WINDOW_ID=1`), `iterm` (`TERM_PROGRAM=iTerm.app`, `CCTOP_PANE_CHARTS=image`) and `ghostty-tmux` (`TERM_PROGRAM=ghostty`, expected cells, zero image sequences).
- [ ] Add `(140, "auto-kitty", "large", None)` to `LAYOUTS`, mapping `charts == "auto-kitty"` to `env {"KITTY_WINDOW_ID": "1"}`. With passthrough off this proves end to end that the probe turns kitty-in-tmux to cells (`cctop pane status`'s marker `why: probe`, `fix: tmux-passthrough`). Note in the docstring that `auto` layouts are cells now, because the harness runs inside tmux.
- [ ] Run under `caffeinate -s -i`, one pane at a time: `pictures --preset kitty`, `--preset iterm` and `--preset ghostty-tmux` on this build, and `--preset kitty` on the base build (`--tree` on a `git worktree add` of `c8b1bc6` in the scratchpad, removed afterwards). Then `check --only "140 columns, charts auto-kitty"`, and `check` in `--only` slices of at most two. Record the numbers in "Task 0 readings / Task 9 readings" below and in `docs/verification/pane.md` run notes.
- [ ] Commit `Harness: count the pictures that reach the terminal, per change and per resize (#74)`.

### Task 10: Docs

- [ ] `tasks/prd-cctop-mod-pane.md`:
  - Goal line 34: "Smooth charts in Ghostty and kitty (iTerm2 until #78); legible cell charts everywhere else, tmux, zellij and screen included."
  - US-006 step 3: the allowlist of Decision 1, with "Unknown → cells; nothing is tried".
  - Step 4: "Inside tmux only, a 1-cell probe picture: a `{ deny }` naming the alt switches to cells".
  - Mark the reversal: "Changed by #74 (2026-12-22): iTerm2 switches to cells with #78; `CCTOP_PANE_CHARTS=image` opts in."
  - FR-4: "override, then config, then multiplexers, then the terminal allowlist; a probe only inside tmux."
  - Line 210's open question is answered by the allowlist.
- [ ] `README.md:76` and `plugin/README.md:103`, one paragraph each. Pictures on kitty and Ghostty, and on iTerm2 3.5+ in this release (cells from the next, `CCTOP_PANE_CHARTS=image` keeps pictures). Inside tmux only from kitty, with passthrough and focus events on. zellij, screen, tmux from other terminals, and every other terminal (WezTerm, Alacritty, Warp, Zed, JetBrains, Windows Terminal, Terminal.app, VS Code) get cells, with no attempt. iTerm2 over SSH gets cells. `CCTOP_PANE_CHARTS=image` forces pictures anywhere. The 2 MiB and 190-column sentences stay. README line 76 is outside the `make site` blocks: check that `make site` shows no diff.
- [ ] `docs/claude-code-panels.md`: new §5.8 "Pictures on the wire". What Task 0 and Task 9 measured: the framing, sends at mount and per change, whether Claude Code re-sends a blitted source on the next render, and what a resize costs. Each statement carries the version it was read on.
- [ ] `docs/verification/pane.md`, three new items, each `Claude Code version:` empty and `Result: pending`, with the automated reading of Task 9 under it:
  - **64. Local iTerm2: pictures in the cells' proportion, as sharp as before** (#74). iTerm2 3.5+ on a Retina screen, not in tmux, Overview open. Expected: the charts fill their boxes without letterboxing or stretched lines, and are as sharp as 0.11.0.
  - **65. Terminals off the list draw cells at once** (#74). WezTerm, Alacritty, and iTerm2 over `ssh localhost`. Expected: cells from the first frame, never placeholder text, `cctop pane status` says `terminal not on the picture list`.
  - **66. One data change sends each picture once** (#74). iTerm2 with `CCTOP_PANE_CHARTS=image` and `CCTOP_PANE_TRACE=1`, `claude --debug-file`. One turn: per picture one `cctop: send` line, and the iTerm2 CPU graph while idle.
- [ ] Commit `Docs: which terminals get pictures, and what a picture costs on the wire (#74)`.

### Task 11: Full checks

- [ ] Under `caffeinate -s -i`, one after the other: `make check`, `npm run typecheck`, `npm test`, `claude plugin validate --strict ./plugin`, `make check-contract`. Then `scripts/pane_e2e.py check` in `--only` slices of two, and `pictures` for the three presets. Remove every `cctop-e2e-*` folder of these runs.
- [ ] Confirm `git status` is clean apart from the untracked files that were there at the base. Confirm `git log c8b1bc6..HEAD` holds no local path, session id or email (`git log -p c8b1bc6..HEAD | grep -nE '/Users/|session_|@' ` shows only attribution lines and test fixtures).

## How each "Done when" line is proven

| Done when | Proof |
|---|---|
| The table test (pictures for kitty, Ghostty, kitty in tmux; cells for iTerm2 over SSH, WezTerm, Alacritty, Warp, Zed, JetBrains, Windows Terminal, Terminal.app, VS Code, Ghostty in tmux, zellij, screen, unknown; local iTerm2 both sides of the switch) | `charts.test.ts` `the allowlist: …` (Task 1), one row per named terminal, plus `ITERM_PICTURES is on until #78 ships`. End to end: the `auto-kitty` layout (probe in tmux) and `pictures --preset ghostty-tmux` (zero image sequences), Task 9. A person: item 65. |
| One data change sends each picture at most once, or the remaining cause is documented as Claude Code's | Plugin side: `pictures.test.ts` `one data change: … never both`, `a change that resizes one chart …`, `a blit-only change …` (Task 6), and `Ghostty: … no probe blit` / `kitty in tmux: the probe is a 1-cell picture` (Task 2) for the mount. Wire side: `pane_e2e.py pictures` (Task 9) counts payloads on the terminal against the plugin's trace, on the base and on this build. A payload the plugin sent once but the terminal got twice goes into `docs/claude-code-panels.md` §5.8 as Claude Code's, with the version. A person: item 66. |
| A resize causes one redraw, after it settles | `pictures.test.ts` `a resize in steps draws the charts once, after the last step settles`, `a data change during a resize waits …`, `a render at the same width starts no settle` (Task 7). Wire side: `pictures` step 3 (Task 9). Claude Code's own full redraw on a resize is documented in §5.8, not counted against the plugin. |
| The PRD (US-006, FR-4) and both READMEs match the behaviour | Task 10's edits, reviewed against `chartsChoice` and the table. The wording is checked by reading: the review step of the ticket workflow compares each sentence with a table row. |

Not in "Done when" but in "Do", and proven as follows:
- `cellPixels`: `cellPx` and the `pictures.test.ts` tests (Task 5), the IHDR test in the crate (Task 4), and item 64 for Retina sharpness.
- Built-ins: Task 3's tests, which prove the built-in path is taken and gives the same bytes. The speed inside Claude Code is not measured here. If Task 9's trace shows it, record the pass time from the trace timestamps, as an estimate only.
- No PNG compression change: the diff touches no `encode_png*`.

## Definition of done

- **Automated checks that must pass:** `make check`, `npm run typecheck`, `npm test`, `claude plugin validate --strict ./plugin`, `make check-contract`, `cargo test --test wasm_fresh`, `scripts/pane_e2e.py check` (all layouts, in slices) and `pane_e2e.py pictures` for the three presets.
- **Live behaviour observed, and how:** the harness's wire counts (Task 9) on this build against the base, and the marker's `charts` per preset (`why: terminal` / `multiplexer` / `probe`).
- **Only the maintainer can confirm:** items 64–66 at real terminals (iTerm2 on Retina, WezTerm, Alacritty, iTerm2 over SSH), and the #78 flip of `ITERM_PICTURES`.
- **Riskiest assumption:** Task 0 (a)–(c), run first. Report each item as proven, failed or not checked, with the evidence.

## Task 0 readings

Read on 2026-12-22, base c8b1bc6, Claude Code 2.1.354 unless said otherwise, 140 columns, fixture B, `CCTOP_PANE_CHARTS=image`, Overview clicked, 6 s.

- **(a) Passthrough alone is not enough.** With `allow-passthrough on` and `focus-events on` but the harness's detached tmux, Claude Code logs `tmux images: passthrough on, focus events on, kitty no, iTerm2 no` and `kittyGraphics=no (probe: tmux passthrough on, but tmux does not know which terminal is outside)`: zero image sequences. It learns the outer terminal from the attached client. With a client attached through a pty (`TERM=xterm-256color`; `xterm-kitty` has no terminfo here, so tmux refuses it) that answers tmux's XTVERSION query (`CSI > q`) with `DCS >| kitty(0.35.2) ST` or `DCS >| iTerm2 3.5.10 ST`, it logs `kitty yes` / `iTerm2 yes` and writes pictures, which `pipe-pane -O` captures. **Proven, with the fake outer terminal.**
- **Framing, kitty:** each picture is `ESC P tmux; ESC ESC _G a=T,U=1,q=2,f=100,i=<id>,c=<cols>,r=<rows>,p=1,m=1;<base64> ESC ESC \ …` chunked (`m=1` until the last), then `a=p,U=1,q=2,i=<id>,c=…,r=…,p=1` (a placement, no payload). Unicode placeholders (`U=1`). Image ids change per send.
- **Framing, iTerm2:** `ESC P tmux; ESC ESC 7 ESC ESC [row;colH ESC ESC ]1337;File=inline=1;size=<n>;width=<cols>;height=<rows>;preserveAspectRatio=1;doNotMoveCursor=1:<base64> BEL …`; a large picture is `]1337;MultipartFile=…` then `]1337;FilePart=<base64>` parts then `]1337;FileEnd`.
- **(b) The double at mount, base:** kitty: 7 pictures at mount (+0 to +17 ms), then the first (`da06fb14`, 60 × 1 cells, 25 792 B of base64) again at +155 ms. iTerm2: the same payload at +0 and +124 ms. That is the probe re-sending the first chart. **Proven.**
- **(c) `$.state.get({ plugin: "engine", key: "cellPixels" } as never)`:** `claude plugin validate --strict` passes. Loaded through the harness inside tmux it answers `{"version":0}` (no value, as the d.ts says for tmux) on 2.1.354 and on 2.1.332 (npm `@anthropic-ai/claude-code-darwin-x64@2.1.332`), and `self-check ok` follows on both. **Proven.**

## Task 9 readings

Read on 2026-12-22, Claude Code 2.1.354, `scripts/pane_e2e.py pictures` (tmux with passthrough and a stand-in outer terminal on a pty, answering XTVERSION and DA1), 140 columns, fixture B cut at 700, live.

| preset | mount (charts twice) | one turn: P sends / T pictures / Claude Code re-sends | resize: passes / renders / T pictures |
|---|---|---|---|
| kitty, this build | 7 on the wire, 0 twice (the probe's 92 B twice, by design) | 5 / 9 / 4 | 1 (2 sends) / 3 / 7 (5 re-sends) |
| iterm, this build | 4 on the wire (only on-screen ones), 0 twice | 5 / 5 / 2 | 1 (2 sends) / 3 / 11 (9 re-sends) |
| ghostty-tmux, this build | 0, marker `cells, multiplexer` | 0 / 0 / 0 | 0 / 4 / 0 |
| kitty, base c8b1bc6 (plugin of the base, this binary) | 6 on the wire, **1 twice** (`2ccbf10b`, the first chart, re-sent by the probe) | no trace / 7 / - | no trace / 4 / 5 |

- One earlier kitty run on this build showed the plugin sending one payload twice in a turn (`d8b8b376`, spend): a spec that moves without moving its picture was drawn and blitted again with the same bytes. Fixed in e1ebe9c (an identical picture is not sent); not seen in three runs since.
- The trace's hashes equal the wire's: the payload is the plugin's base64 unchanged.
- `check`: all 11 layouts ok in slices of at most two, `auto-kitty` included. Claude Code without an attached client denies the probe with the alt and **no** `tmux-passthrough` fix, so the layout expects `cells, probe` without one (the plan expected the fix).
