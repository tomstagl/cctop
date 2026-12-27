# Claude Code side panels: `/diff` and plugin panes

How Claude Code draws a panel beside the transcript, traced in the 2.1.270
binary (build `97ecbf7`, 2026-09-12), and what it means for the cctop pane.
Nothing here is documented upstream; every statement below was read out of
the bundled JavaScript (`strings` over the Bun-compiled executable, then the
chunk sources), so re-check it after a Claude Code update. Minified names are
quoted only where they help find the code again.

**The one finding that changes cctop's behaviour:** the `/diff` panel and a
plugin pane share the same dock and are mutually exclusive — while the diff
panel is open, an open plugin pane is not drawn at all (§5). Everything the
plugin says to the user about "opened" has to account for that.

## 1. Two panels, one slot

Claude Code's fullscreen renderer has one right-hand slot beside the
transcript. Two things can occupy it:

| Panel | Who draws it | Opened by |
|---|---|---|
| Diff panel | the engine (built in) | `/diff`, or automatically once the session touched a file |
| Plugin pane | a plugin's hooks module, through `ui.render` | `$.ui.open({ id, title })` from a function-hooks plugin |

Both exist only in the **fullscreen renderer**. In the classic renderer
`/diff` opens a modal dialog and a plugin pane draws *inline above the prompt*.

## 2. `/diff` end to end

### 2.1 Command dispatch

`/diff` is a `local-jsx` command (`{ name: "diff", immediate: (args, mode) => …,
thinClientDispatch: "control-request" }`). Its `call` picks one of two paths:

```
ORt(presentation, dispatchedAsImmediate) === "fullscreen"
  → ctx.toggleDiffPanel()      // side panel; the answer is printed as a system line
  else → <DiffDialog>          // the classic modal
```

`ORt` answers `"inline"` when the session is a thin client / remote viewer
(`$t()` = `Wn() || Zn() !== null`) or when the presentation is not
`"fullscreen"`; otherwise `"fullscreen"` when the kill switch is off
(`QZ()` = `!tengu_jazzy_ripple`) or the command was dispatched as immediate.
The answer text is one of `Diff panel shown`, `Diff panel hidden`, or a refusal.

### 2.2 The toggle (`Qmt` in chunk `ymycwj3s`)

```
if replTab === "diff"          → switch back to "convo"           (hidden)
if !QZ()                       → refused: "The diff panel isn't available right now — run /diff again…"
if !isGitRepo(cwd)             → refused: "The diff panel shows git changes — the current directory isn't in a git repository"
if columns < 110               → refused: "Resize your terminal to at least 110 columns to show the diff panel"
else                           → prefetch the diff (≤ 2 s wait), then replTab := "diff"   (shown)
```

Switching (`ne`) sets app state `{ replTab: "diff" | "convo", panelFileView: null }`
and **persists** `diffSidebarOpen: true | false` into `~/.claude.json`
(global config). That key is why a machine that once ran `/diff` keeps the
panel's auto-open armed (§2.4).

### 2.3 Where the toggle lives

`toggleDiffPanel` is a member of the tool-use context built by the REPL
controller; it calls `Qmt` with the live `columns`, `replTab`, the file-history
`trackSequence` and the settings store. `/diff` is therefore purely a UI
state flip — no transcript message, no model turn.

### 2.4 Auto-open

The sidebar component (`age`) arms a 150 ms timer whenever all of these hold:

- `replTab === "convo"` and `fileHistory.trackedFiles.size > 0` (the session
  edited or created a file) and that count changed since the panel was enabled;
- fullscreen (`Ja()`), not a thin client, main conversation focused;
- `Jdn(columns)`: `diffSidebarOpen !== false` in `~/.claude.json`, cwd is a git
  repo, and `columns ≥ 110` when `diffSidebarOpen === true` (the person opened
  it before) else `columns ≥ 144`.

The timer prefetches the diff, marks the open as `auto_open` for telemetry
(`tengu_repl_diff_panel_shown` with a width bucket `under_110 / 110_to_143 /
144_to_199 / 200_plus`) and sets `replTab := "diff"`. Auto-open does *not*
write `diffSidebarOpen`; only a manual toggle does.

### 2.5 What the panel shows

Three base modes, cycled with `ctrl+x b` while the panel is focused and
persisted as `diffSidebarBaseMode` (session settings):

| mode | meaning |
|---|---|
| `session` (default) | files this session touched (`fileHistory`), diffed against their pre-session state — the "No changes this session" screen when empty |
| `uncommitted` | `git diff` of the working tree |
| `branch` | the branch against its base |

Data comes from `git` in-process (`repl_diff_read` telemetry;
`git_diff_failed` / `git_hunks_failed` / `git_diff_threw` on errors), per-file
hunks capped at 400 changed lines ("… diff truncated (exceeded 400 line
limit)"), binaries and large files listed but not expanded. A thin client asks
the remote engine instead (`sendControlRequest({ subtype: "get_workspace_diff" })`),
falling back to "per-turn changes only" with a notice when the channel is
missing, times out, or the remote build is older.

Other keys: `ctrl+up` / `ctrl+down` (also `meta+…`) scroll the file list from
anywhere; `app:toggleDiffNoiseFilter` (hide tests) and `app:toggleDiffPreSession`
exist but have no default binding.

## 3. When is Claude Code "fullscreen"?

`Ja()` (chunk with `tengu_pewter_brook`), first match wins:

1. `CLAUDE_CODE_SESSION_KIND=bg` → fullscreen
2. screen-reader mode → classic
3. `CLAUDE_CODE_NO_FLICKER=0` or `CLAUDE_CODE_DISABLE_ALTERNATE_SCREEN` → classic
4. `CLAUDE_CODE_NO_FLICKER=1` → fullscreen
5. a previous fullscreen crash this version (`fullscreenAutoDisabled`) → classic
6. tmux control mode (`tmux -CC`, iTerm2 integration) → classic (logged)
7. Windows over SSH → classic (logged)
8. **`tui` in settings.json** (`"fullscreen"` / `"default"`; `/tui` writes it) or
   `CLAUDE_CODE_TUI_TRIAL=fullscreen` → as set
9. fresh install (first three starts) → fullscreen
10. GrowthBook `tengu_amber_creek` → fullscreen
11. GrowthBook `tengu_pewter_brook` → its value

On this machine (2026-09-14) `tui: "fullscreen"` is set in
`~/.claude/settings.json`, so step 8 decides; `tengu_pewter_brook` is `false`
in the cache and would otherwise have chosen the classic renderer.

## 4. Layout arithmetic

The fullscreen shell (`BN`) takes `sidebar` and `sidebarWidth`; the transcript
gets `max(1, columns − sidebarWidth)`. The REPL computes:

```
diffWidth = replTab === "diff" && canShowDiff ? p3(columns) : 0
canShowDiff = QZ() && fullscreen && !thinClient && mainFocused && columns ≥ 110 && gitRepo
p3(columns) = min(floor(columns × 0.45), 90, columns − 70)     // 162 cols → 72

dockWidth = fullscreen && mainFocused && diffWidth === 0 ? dockColumns(columns) : 0
dockColumns(columns) =
  columns < 110                → 0
  pluginPanes.dockColumns set  → min(columns − 70, max(24, dockColumns))
  else                         → p3(columns)                     // same default as /diff

sidebarWidth = diffWidth + (a plugin pane is open ? dockWidth : 0)
```

Constants: `DOCK_MIN_COLUMNS = 24`, `DOCK_GRIP_COLUMNS = 1` (the drag handle),
`DOCK_KEY_COLUMNS = 4` (keyboard resize step), `BORDER_COLUMNS = 4`,
`TAB_MIN_COLUMNS = 12` (tab strip when several panes are open). The 110 / 144
thresholds are shared constants (`x8`, `dBe` in chunk `x05j5gpv`).

## 5. Plugin panes (function hooks)

### 5.1 API surface

A plugin's hooks module (`hooks/hooks.json` → `"modules": ["./pane.tsx"]`,
`export const register = (on, options) => …`) gets `$` with, among others:

- `$.ui.open({ id, title?, focus? })` — `id` is 1–64 of `[A-Za-z0-9_-]`, at most
  8 panes per plugin, `focus` must be `true` or absent; opening an open id
  retitles it.
- `$.ui.close({ id })` — raises `ui.close` with `origin` `plugin` / `person` /
  `unload`.
- `on("ui.render", { component: "Pane" }, ($, e, next) => tree)` — `e.requestId`
  is the pane id; `e.props` = `{ title, isFocused, bodyColumns, placement:
  "dock" | "inline", scroll: { offset, bodyRows } }`; `e.viewport` =
  `{ columns, rows }` of the whole screen.
- `$.ui.invalidate("ui.render")` to redraw; `$.ui.toast`, `$.ui.status`,
  `$.ui.log` for messages.

`plugin/.claude/types/claude-code.d.ts` (written by `/plugin-types`) is the
full contract; 2.1.269 and 2.1.270 differ only in the header line.

### 5.2 The pane store

`panes: { open[], unplaced[], asked[], shownId, focusedId, focusRequest,
placements, closing[] }`. On `$.ui.open` the engine decides whether the pane is
*placed* now (`isPlacedAtOpen`):

```
placed = askedByPerson || columns === undefined || columns ≥ (hasAsked ? 110 : 144)
askedByPerson = the open ran inside a command.run hook whose origin is the person
```

So a pane opened from the plugin's own slash command (`/cctop-pane`) is placed
at once at any width; one opened from `skill.prompt`, a timer or `session.start`
waits in `unplaced` below 144 columns (110 once the plugin has asked before)
and is offered later. `placements` counts the surfaces currently able to seat a
pane.

### 5.3 Dock vs inline

- `PaneDock` (docked, `placement: "dock"`): rendered inside the same `sidebar`
  slot as the diff panel, with a 1-column drag grip; only when
  `dockWidth > 0` (§4).
- `InlinePanes` (`placement: "inline"`): a band above the prompt, used when
  the renderer is classic **or** fullscreen below 110 columns. Rows come from
  `pluginPanes.inlineRows` or a share of the screen.

Keys while a pane is focused (`ctrl+x tab` from the chat focuses / cycles
panes): `up/down/pageup/pagedown/home/end` scroll, `ctrl+x left|up` grow,
`ctrl+x right|down` shrink, `ctrl+x x` close, `tab`/`shift+tab` move between
buttons and fields, `enter` press, `esc` leave. A resize is persisted to
`pluginPanes: { dockColumns, inlineRows }` in `~/.claude.json`
(`plugin_function_hooks_pane_resize`).

`ctrl+x tab` is a toggle where one pane is open: from the chat it gives the
pane the keyboard, from the pane it gives it back to the chat. A click on a
Button of the pane presses it and leaves the keyboard where it is, in the chat
or in the pane. So after `ctrl+x tab` and a click, `tab` goes on in the pane,
and a second `ctrl+x tab` takes the keyboard away from it: `tab` and `enter`
then do nothing in the pane, which looks as if the click had broken it (issue
#106). Nothing on screen says who has the keyboard until `tab` marks a Button.
The steps of the issue, from a pane that has just opened, work: the failure
needs a pane that had the keyboard before the first of them.
Measured in the e2e harness on 2.1.354 and 2.1.358, at 140 columns, with six
orders of the keys and the click; the plugin as of #77 and today's behave the
same.

### 5.4 Mutual exclusion with `/diff`

From §4: `dockWidth` is computed only when `diffWidth === 0`, and
`InlinePanes` hides itself whenever the renderer is fullscreen and
`dockColumns(columns) > 0`. Put together, in a fullscreen session at ≥ 110
columns with the diff panel open:

- an open plugin pane is **neither docked nor inline** — it is invisible;
- no `ui.render` for it is requested, so the plugin only notices by the
  absence of renders;
- `/diff` (hide) brings the plugin pane back into the dock at once, and
  `/diff` (show) hides it again.

The engine emits no event for this. There is also no way for a plugin to read
`replTab`; the only observable is whether renders arrive.

Read on 2.1.354 (the e2e harness, 140 columns, fullscreen; issue #73): with
the diff panel open the dock shows two tabs, `cctop  Diff`, and
`$.ui.panes()` answers `{"id":"cctop","isShown":false,"isPlaced":true}` for
as long as the diff shows, then `isShown: true` again within 3 s of the
second `/diff`. So a plugin can read it after all, by asking `panes()` on its
own timer (the pane does every 10 s). A render came 10 ms after the second
`/diff`; an invalidate had been pending for 1.3 s then, so whether the engine
draws a returning pane with nothing pending is not shown. A pane that stops
invalidating while hidden should therefore not rely on a render to learn it
is back.

### 5.5 Hotkeys: only the band above the prompt

`Button.hotkey` (one digit or lowercase letter) is honoured by exactly one
site, the `AbovePrompt` band (`XRt`): it collects the hotkeys of the Buttons
it drew (`hotkeysOf`) and runs a digit-press hook (`mh`) on the composer —
when the input becomes that single digit it waits 400 ms, then clears the
input and raises `ui.press` for the Button; any further keystroke inside the
400 ms cancels it. While the band is focused (`ctrl+x tab`), digits and
letters press on keydown. A collapsed band (`ctrl+x ctrl+a`) draws no
Buttons, so its hotkeys are off.

The docked `Pane` site (`pce`) never reads `hotkey`: its bindings are
scroll, `tab`/`shift+tab` between focusables, `enter` press, `ctrl+x`
arrows resize, `ctrl+x x` close. A plugin that wants keyboard switching
would have to draw its Buttons in the band too (`on("ui.render", {
component: "AbovePrompt" }, …)`) with the same `onPress`. cctop did until
0.3.x and stopped: the band cost the transcript a row for six digits, so
the view bar now lives in the pane alone (click, or `ctrl+x tab` then
`tab` / `enter`).

### 5.6 Drawing: what the terminal honours

Plugin trees are checked before they draw (`kL`): Box props `borderStyle`
(one of Ink's `single double round bold singleDouble doubleSingle classic
arrow` plus `dashed quote`), `borderColor`, `borderDimColor`,
`backgroundColor`, `display`, and the flex/size/margin/padding set; Text and
Button props `color`, `backgroundColor`, `dimColor`, `bold`, `italic`,
`underline`, `strikethrough`, `inverse`. A colour is "a theme key, a name, or
hex" — theme keys (`text`, `inactive`, `subtle`, `suggestion`, `success`,
`warning`, `error`, `claude`, `rate_limit_fill`, `diffAdded`, …) resolve to
the person's Claude Code theme, which is how the cctop pane follows light and
dark. Limits: 2000 nodes and depth 32 per tree, 10 000 characters per text,
100 000 per tree. A Text may nest Texts for inline styling, so a whole row of
segments is one truncating Text.

### 5.7 Gates

- Function hooks load when `CLAUDE_CODE_ENABLE_FUNCTION_HOOKS` is set (any
  value the env parser reads as true) **or** GrowthBook `tengu_plugin_hooks_modules`
  is on (default off). `claude --debug` logs the source
  (`overridden by the CLAUDE_CODE_ENABLE_FUNCTION_HOOKS environment variable`,
  `from GrowthBook …`, `from the default …`).
- Also off under `--bare`, safe mode, `disableAllHooks`, or when the hooks
  worker (one Bun worker for all plugins) crashed three times in a session.
- The diff panel's kill switch is `tengu_jazzy_ripple` (absent → panel enabled).
- `CLAUDE_CODE_FORCE_SESSION_PERSISTENCE` has nothing to do with panels: it
  only forces transcript writing in a `CLAUDE_CODE_CHILD_SESSION` so
  `--resume` can find it.

### 5.8 Pictures on the wire

Read on Claude Code 2.1.354 with `scripts/pane_e2e.py pictures` (#74): the
real pane inside tmux, 140 columns, fixture B cut at line 700 as a live
session, `CCTOP_PANE_TRACE=1` on, every byte the pane writes counted.

- **Inside tmux, Claude Code writes pictures only for a known outer
  terminal.** It logs `tmux images: passthrough on, focus events on, kitty
  yes|no, iTerm2 yes|no` and takes the outer terminal from tmux, which learns
  it from the attached client's XTVERSION answer. A detached session, or
  passthrough off, gets the `Image`'s alt, and the blit answers a deny that
  names the alt; with no client attached it gives no `tmux-passthrough` fix.
  2.1.332 logs the same line, and writes pictures, with a kitty client attached.
- **Framing, kitty:** `ESC P tmux; ESC ESC _G a=T,U=1,q=2,f=100,i=<id>,c=<cols>,r=<rows>,p=1,m=1;<base64> ESC ESC \`,
  the base64 in `m=1` chunks, then an `a=p` placement without a payload.
  Unicode placeholders (`U=1`): every picture of the tree is transmitted,
  on screen or not. **iTerm2:** `ESC 7`, a cursor move, `ESC ] 1337 ;
  File=inline=1;size=<n>;width=<cols>;height=<rows>;preserveAspectRatio=1;doNotMoveCursor=1:<base64> BEL`,
  or `MultipartFile` + `FilePart`s + `FileEnd` for a large one. Only the
  pictures on screen are sent (at 50 rows, 3 of 5).
- **The payload is the plugin's base64, unchanged:** the SHA-256 of what the
  pane sends and of what reaches the terminal agree, so a trace line and a
  wire payload can be matched by hash.
- **At mount** each chart is sent once on this build. Before #74 the probe
  re-sent the first chart's PNG 124 to 155 ms after the mount, in every
  picture terminal. The 1-cell probe of #74 (inside tmux only) sends 92
  bytes twice: once in the tree, once as its blit on kitty; iTerm2 does not
  send a blit of an unchanged source again.
- **A blit right after a render is lost.** The tree a render hook returns is
  mounted at the surface's next frame, after the hook returned. A `$.ui.blit`
  that lands a few milliseconds behind the hook answers `{}`, and the tree's
  older cells or picture are then on screen until the next render (#108; read
  on 2.1.357 from the order of the calls, not from Claude Code's source).
  Nothing tells a plugin when a tree is mounted, so the pane draws the final cells of its charts
  in the tree, with the words of the same answer. It blits the probe, 200 ms
  after its render, and the steps in between of a chart that moves (below).
- **After one appended turn** the wire carries what the plugin sent: 4
  pictures for its 4, on kitty and on iTerm2 (2.1.357, two runs each). With
  the blits before #108 it carried 8: the other 4 were the pane's own older
  tree, which went out as well. This page used to call those Claude Code's
  re-sends.
- **A resize:** three steps 100 ms apart drew one pass of the plugin's
  (the 2 charts whose box changed), after the settle. Claude Code itself
  re-sent the pictures already shown on each render it drew meanwhile:
  5 on kitty, 9 on iTerm2 (3 pictures, 3 renders). With five steps 200 ms
  apart on kitty, the plugin again sent one pass (2 pictures, after the
  settle) and the wire carried 11: 9 re-sends at Claude Code's renders
  during the drag. How many depends on where those renders fall: the build
  before #74 showed the same re-sends on iTerm2, and none in one kitty run
  whose renders bunched after the drag. That part is Claude Code's.

- **Blits between two redraws are safe when a redraw has the last word** (#80,
  2.1.357 in the harness: tmux 3.6a, 180 columns, the Overview in cells).
  Motion runs in this order: a redraw with the new words and the old cells,
  50 ms, four steps of blits 50 ms apart, then a redraw with the final cells.
  A blit that the first tree paints over costs one step, not the end. In a
  throwaway build with 8 steps, the first blit 100, 50 or 1 ms after the
  render, 0 of 8 appends left the screen behind the answer and 0 of 119 blits
  were denied; as built, 0 of 8 and 0 of 34 (`scripts/pane_e2e.py append --motion on`).
- **A tree does not undo a blit where it gives a `Raster` the cells the tree
  before it gave it.** Those cells look unchanged to Claude Code, and the
  blit's stay on screen. So a burst that is cut off by an answer whose cells
  are those from before it needs one tree in between with other cells
  (`blitted` in `plugin/hooks/pane.tsx`).
- **What a burst costs Claude Code** (`scripts/pane_e2e.py motion`: CPU by
  `ps`, 25 appends a run, 22 of them with a burst, three runs without and
  three with motion, in turns; tmux 3.6a, Intel Mac):

  | | without motion | with motion | extra a burst |
  |---|---|---|---|
  | first measurement | 1.56, 1.50, 1.56 s | 2.50, 2.56, 2.46 s | 44 ms |
  | second, on the final code | 1.54, 1.29, 1.38 s | 1.93, 2.26, 2.44 s | 37 ms |

  Before it was built, 8 steps of 50 ms cost about 57 ms and 4 of 67 ms about
  44, so most of it is probably the second redraw. An idle pane sent 0 bytes in 120 s
  with motion on, with it off, and before #80. **The terminal's own CPU was not
  measured** (#84): motion is off by default for that reason.
- **A hover background and a `Raster`** (#80, pointer moves sent as SGR mouse
  events; the plugin rendered nothing for any of them):

  | Variant | Result |
  |---|---|
  | one `Raster` a turn, each in a Box with `hover.backgroundColor` | the background fills the empty cells; the bars keep their characters and colours |
  | one whole `Raster` under an absolute Box with a hover background | wipes the bars of that turn |
  | an absolute `Raster` shown on hover | works, but every cell is in the tree twice |

### 5.9 Colours, and what a plugin learns of the theme

Read on Claude Code 2.1.354 in the harness, no login (#78): a probe plugin
logged `$.config.list()` and drew 440 test colours.

- **The theme row:** `$.config.list()` has a row `key: "theme"` with the
  options `auto, dark, light, light-daltonized, dark-daltonized, light-ansi,
  dark-ansi`. An unset theme reports `dark`; `auto` reports `"auto"`, never
  what it resolved to, so a plugin cannot tell its side.
- **A change:** `/theme` raises `config.set` with `key: "theme"`. Right after
  `next(e)` the list still answers the old value; the result of `next(e)`
  (`{ value: "light" }`) is the new one.
- **`Raster` colours in truecolor** are kept to four bits a channel:
  `round(v / 17) * 17`. `#5F87AF` arrives as `#6688AA`.
- **`Raster` colours at 256** are the entry of the colour cube and the grey
  ramp nearest to that rounded colour, the later of two as near (438 of 440;
  the other two are near-neutral greys beside a tie).
- **`Text` colours at 256** follow another formula, `round(v / 51)` a channel,
  not rounded first: a swatch and its chart can land on two entries unless the
  colour is chosen for both (`a_swatch_and_its_mark_share_a_256_entry` in
  `crates/cctop-charts/src/theme.rs`).
- **Which depth:** 256 for Terminal.app without `COLORTERM`, for a plain
  `xterm-256color` and inside tmux; truecolor for iTerm2.
- The eighth blocks `▁▂▃▄▅▆▇█▏▎▍▌▋▊▉` pass a `Raster` unchanged.

## 6. Config keys touched (`~/.claude.json` unless noted)

| key | written by | read for |
|---|---|---|
| `diffSidebarOpen` | manual `/diff` toggle | auto-open eligibility and its width threshold |
| `diffSidebarBaseMode` (session settings) | `ctrl+x b` | which base the panel diffs against |
| `pluginPanes.dockColumns` / `.inlineRows` | pane resize keys / drag | plugin pane size |
| `tui` (`~/.claude/settings.json`) | `/tui` | fullscreen vs classic |
| `fullscreenAutoDisabled` | a fullscreen crash | classic until the next version |

## 7. What this means for cctop

The pane only ever docks when *all* of these hold, and each has a distinct
remedy the plugin and the skill now spell out (`cctop pane status`,
`/cctop-pane`'s reply):

1. Claude Code ≥ 2.1.269 with function hooks on —
   `"CLAUDE_CODE_ENABLE_FUNCTION_HOOKS": "1"` in the `env` block of
   `~/.claude/settings.json`, then restart Claude Code.
2. The installed cctop plugin ships the hooks module (≥ 0.2.0; `claude plugin
   update cctop`, or `claude --plugin-dir <checkout>/plugin` while developing)
   and works with this Claude Code: not a pair known to fail (plugin < 0.4.1
   on ≥ 2.1.271, issue #3 — `KNOWN_INCOMPATIBLE` in `src/pane.rs`), and a
   Claude Code no newer than the module's `TESTED_WITH` (else a warning: the
   contract is early access and moves between releases).
3. Fullscreen renderer (`/tui fullscreen`, persisted as `tui` in settings).
4. Terminal ≥ 110 columns (below that the pane is drawn inline above the prompt).
5. The diff panel closed (`/diff` toggles it; it takes the dock otherwise).

The engine tells the plugin about 3 and 4 through `e.props.placement` and
`e.viewport.columns` on the first `ui.render`; it never tells it about 5, so
the plugin infers "hidden" from a missing render after `$.ui.open`.
