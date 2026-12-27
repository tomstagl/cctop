# Terminals and settings

What makes cctop, and Claude Code beside it, look right and stay light on the
processor. Each line says where it comes from:

- **measured**: by us; the numbers are at the end of this page.
- **documented**: the maker of the program says so, at the link.
- **source**: read in the program's own source, not measured.
- **not measured**: plausible, tried by nobody here.

## What each terminal shows

| Terminal | Charts | Change it |
|---|---|---|
| kitty 0.28+, Ghostty | pictures | `CCTOP_PANE_CHARTS=cells` |
| iTerm2 3.5+ | cells | `CCTOP_PANE_CHARTS=image` |
| kitty with tmux in it, `allow-passthrough` and `focus-events` on | pictures | `CCTOP_PANE_CHARTS=cells` |
| Ghostty or iTerm2 with tmux in it | cells | `CCTOP_PANE_CHARTS=image`, with the same two tmux options |
| every other terminal, zellij, GNU screen | cells | - |

`charts = "auto" | "image" | "cells"` under `[pane]` in
`~/.config/cctop/config.toml` does the same for good. Cells are the same
charts, drawn with block characters.

## iTerm2

- **Pictures need 3.7.8 or later.** Earlier versions keep every picture that
  was replaced: 17 GB in five minutes of a plugin that moved a map
  (reported with 3.7.7:
  [Claude Code #110459](https://github.com/anthropics/claude-code/issues/110459);
  the same plugin's author found it gone in 3.7.8:
  [lot-map #118](https://github.com/alexeyw/lot-map/issues/118)).
  cctop sends a picture only when a chart changed, so it would take far
  longer; update before you set `CCTOP_PANE_CHARTS=image` all the same.
- **The lower idle use of 3.7.10 is off in the stable version.** Its release
  notes say that the GPU renderer "uses much less CPU while a session sits
  idle" (documented: [changes](https://iterm2.com/appcasts/full_changes.txt)). The
  switch behind it, `MetalKeepWarmWithoutRedrawing`, is on by default only in
  beta builds (source, 3.7.10). It is in Settings › Advanced under "Keep GPU
  renderer warm without redrawing". What it saves: not measured.
- **Its Claude Code integration starts a program at ten events.** `it2
  handle-agent-hook` runs before and after every tool call, and Claude Code
  waits for it. In one busy session it started 94 to 111 times a minute and
  took about 5 % of a core (measured). Since 3.7.8 iTerm2 also hears the status
  from Claude Code directly; the integration adds only the "background" status
  and Claude's last message (documented:
  [notes for 3.7.8](https://github.com/gnachman/iTerm2/blob/v3.7.9/docs/notes-3.7.8.txt)).
  To see whether you have it: `/hooks` in Claude Code lists `it2
  handle-agent-hook`. If you do not need those two, remove the integration's
  entries there or in `~/.claude/settings.json`.

## tmux

- **Pictures** need 3.3 or later and, in `~/.tmux.conf`, `set -g
  allow-passthrough on` and `set -g focus-events on` (documented:
  [Claude Code, terminal setup](https://code.claude.com/docs/en/terminal-config)).
  cctop turns them on by itself only in kitty; elsewhere set
  `CCTOP_PANE_CHARTS=image`.
- **Updates without flicker** need 3.7 or later. Up to 3.6 tmux does not pass
  on the marks that hold a repaint together (documented:
  [Claude Code, fullscreen](https://code.claude.com/docs/en/fullscreen)). That is
  why cctop does not move a chart in an older tmux unless you force it.

## Ghostty

- **1.4 or later rests when nothing changes**: "the renderer's display link now
  sleeps when there's nothing to draw" (documented:
  [1.4 release notes](https://ghostty.org/docs/install/release-notes/1-4-0)). A
  focused window still draws about 1.7 times a second for its cursor (source).
- `cctop split` opens the terminal view in a split beside Claude Code
  (macOS, Ghostty 1.3 or later; [hosts](hosts.md)).

## Claude Code

These settings exist to have less on the screen move (documented:
[settings reference](https://code.claude.com/docs/en/settings-reference)). What each one saves in a
given terminal is not measured, unless it says so.

- `"prefersReducedMotion": true`: no shimmer and no spinner frames. cctop then
  does not move its charts either.
- `"terminalProgressBarEnabled": false`: no progress bar in the tab.
- `CLAUDE_CODE_DISABLE_TERMINAL_TITLE=1`: no title that changes while it works.
  Claude Code then does not report its status to the terminal either.
- Since 2.1.333 the spinner's words, its tips, the busy mark in the tab title
  and the progress bar are mods, which `/plugin` turns off one by one.

During a turn Claude Code's own spinner writes to the terminal about 15 times
a second (measured). So judge what cctop costs while nothing is running.

## Measurements

On 2026-12-27, an Intel Mac on mains power, Claude Code 2.1.358 in tmux
without a login, a session of 700 lines, `scripts/pane_e2e.py states`. CPU
seconds in 60 seconds, once idle and once with a line arriving every three
seconds; the bytes are what Claude Code wrote to the terminal while lines
arrived. Idle it wrote none in any state.

| | v0.11.0 idle | v0.11.0 busy | bytes | 0.12.0 idle | 0.12.0 busy | bytes |
|---|---|---|---|---|---|---|
| Plugin off | 0.90 | 0.33 | 0 | 0.39 | 1.00 | 0 |
| Pane closed | 0.70 | 0.70 | 0 | 1.33 | 0.16 | 0 |
| Pane open | 2.37 | 1.51 | 2,015 | 1.40 | 0.90 | 743 |
| Pane hidden | 1.66 | 0.88 | 0 | 1.03 | 0.31 | 0 |
| `cctop` started, a minute | 54 | 54 | | 0 | 0 | |
| `cctop` itself, pane open | not in the table | | | 0.08 | 0.24 | |

One run each, and Claude Code alone varies by 0.7 s between runs: read
nothing into a smaller difference. The processes and the bytes do not vary
like that. Each of v0.11.0's 54 starts took about 0.05 s of CPU on fixture B, so
about 2.6 s a minute on top of its rows above.

- **Pictures**: opening the Overview sends 6, a new turn 4, a resize none that
  did not change. No chart is sent twice.
- **Drawing a chart in `cctop`**: under 0.02 ms as cells, 0.2 to 13 ms as a
  picture for a Retina screen, under 0.6 ms as an SVG. The same cells in the
  plugin's own renderer take 0.02 to 0.3 ms under Node, and 13 to 34 times that
  inside Claude Code.
- **Building the pane** for one redraw takes the plugin about 15 ms, 42 ms at
  most (19 redraws each at 140 and 180 columns, cells). It hands 29 KB to
  Claude Code.
- **Memory of the engine**: 24 MB after the first round of a session with 210
  subagents, 41 MB after 30 more, 42 MB at most.
- **A plugin that hooks the transcript's rows** costs while you scroll: 3.5 to
  3.7 s of CPU for 27 s of steady scrolling, against 1.0 to 1.8 s without. That
  is why cctop hooks none; its notes in the transcript are placed once.
- **iTerm2 and `CLAUDE_CODE_FORCE_TERMINAL_IMAGES=1`**: Claude Code then sends
  kitty's picture protocol instead of iTerm2's own. Whether iTerm2 draws it
  well: not measured.

