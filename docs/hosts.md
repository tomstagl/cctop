# Side-by-side hosts

`cctop split [--size N]` resolves the session first, then asks the terminal
multiplexer to open a right-hand pane running `cctop run --session <id>`.
The host spawns the pane process, so cctop is never a child of Claude Code
and quitting it (`q`) cannot signal the session.

When the session isn't running inside a multiplexer, there is no existing
pane to split — the current terminal window belongs to Claude Code itself.
In that case `split` falls back to opening a *new window* in the detected
terminal app (Terminal.app or iTerm2 on macOS; on Linux the first emulator
of `$TERMINAL`, `x-terminal-emulator`, `gnome-terminal`, `konsole`,
`alacritty`, `kitty`, `xterm` that `which` resolves) instead of a pane, so
the dashboard is still one command away rather than requiring the user to
manually open a second terminal.

Idempotency: `cctop run` writes `~/.cctop/run/<session>.pid` on start and
removes it on exit. `cctop split` for a session whose pid file names a live
process (`kill(pid, 0)` semantics, as the registry's `is_alive`) prints
`cctop already running for this session (pid N)` and exits 0 without opening
anything; a stale pid file (process gone) is ignored. The function-hooks
pane's marker (`~/.cctop/pane/<session>.json`, checked first) short-circuits
the same way.

| Host | Detected by | Command issued | Verified |
|---|---|---|---|
| tmux | `$TMUX` | `tmux split-window -h -l 45% -t $TMUX_PANE cctop run --session <id>` | **yes** — 2026-09-11, tmux 3.x on macOS: 132×40 window → panes 72×40 + 59×40; pane process parent is the tmux server; `q` closed only the cctop pane, the neighbour survived |
| zellij | `$ZELLIJ` | `zellij action new-pane -d right -- cctop run --session <id>` | not yet — zellij is not installed on the dev machine; command shape unit-tested only |
| WezTerm | `$WEZTERM_PANE` | `wezterm cli split-pane --right --percent 45 -- cctop run --session <id>` | not yet — WezTerm is not installed on the dev machine; command shape unit-tested only |
| Kitty | `$KITTY_LISTEN_ON` | `kitten @ launch --location=vsplit cctop run --session <id>` | not yet (needs `allow_remote_control yes`) |
| iTerm2 (inside a session) | `$ITERM_SESSION_ID` | `osascript -e 'tell application "iTerm2" … split vertically with default profile'` | not yet |
| Ghostty 1.3+ (macOS) | `$TERM_PROGRAM=ghostty`, no multiplexer | `osascript -e 'tell application "Ghostty" … split target direction right with configuration cfg'`; the split is of the terminal whose `tty` is the session's (1.4), else the focused one, and always in half: Ghostty takes no size | Verified: pending (check 142 in docs/verification/pane.md) |
| iTerm2 (new window) | `$TERM_PROGRAM=iTerm.app`, no `$ITERM_SESSION_ID` split context | `osascript -e 'tell application "iTerm2" to tell (create window with default profile) … write text'` | not yet |
| Terminal.app (new window) | `$TERM_PROGRAM=Apple_Terminal` | writes `~/.cctop/run/<id>.command` (`exec cctop run --session <id>`), `open -na Terminal ~/.cctop/run/<id>.command`, then `osascript -e 'tell application "Terminal" … set bounds of front window to …'` to butt the new window against the old one | Verified: pending (see docs/verification/pane.md) |
| Linux, `$TERMINAL` | Linux, no multiplexer, `$TERMINAL` set and on `PATH` | `$TERMINAL -e cctop run --session <id>` (`--` instead of `-e` if it is gnome-terminal; kitty's shape if it is kitty) | Verified: pending |
| Linux, x-terminal-emulator | Linux, no multiplexer, `x-terminal-emulator` on `PATH` (Debian alternatives) | `x-terminal-emulator -e cctop run --session <id>` | Verified: pending |
| Linux, gnome-terminal | Linux, no multiplexer, `gnome-terminal` on `PATH` | `gnome-terminal -- cctop run --session <id>` | Verified: pending |
| Linux, konsole | Linux, no multiplexer, `konsole` on `PATH` | `konsole -e cctop run --session <id>` | Verified: pending |
| Linux, alacritty | Linux, no multiplexer, `alacritty` on `PATH` | `alacritty -e cctop run --session <id>` | Verified: pending |
| Linux, kitty | Linux, no multiplexer, `kitty` on `PATH` | `kitten @ launch --type=os-window cctop run --session <id>` when `$KITTY_LISTEN_ON` is set (in practice `$KITTY_LISTEN_ON` already selects the Kitty split row above), else `kitty -e cctop run --session <id>` | Verified: pending |
| Linux, xterm | Linux, no multiplexer, `xterm` on `PATH` | `xterm -e cctop run --session <id>` | Verified: pending |
| none | — | prints the manual command (naming the Linux fallbacks), exit code 3 | yes |

Reproduce the tmux check without a live Claude Code session:

```
tmux new-session -d -s t -x 132 -y 40 'sleep 120'
SOCK=$(tmux display-message -p -t t '#{socket_path}')
PANE=$(tmux list-panes -t t -F '#{pane_id}' | head -1)
TMUX="$SOCK,1,0" TMUX_PANE=$PANE cctop split --session fixtures/session-a
tmux list-panes -t t -F '#{pane_index} #{pane_width}x#{pane_height} #{pane_current_command}'
tmux kill-server
```

Minimum useful pane width is 40 columns (panels collapse below ~50); 45 % of
a 132-column window gives 59, which fits the narrow layout.

## Beside every window: `kitten panel`

kitty 0.42 and later on macOS (0.34 on Wayland) can dock a program at the edge
of the screen, outside every terminal window:

```
kitten panel --edge=right --columns=80 cctop run --session <id>
```

cctop does not start this itself: it holds a part of the whole screen, for one
session. It is not tried here; the options are in
[kitty's documentation](https://sw.kovidgoyal.net/kitty/kittens/panel/).

## Windows

There is no build for Windows. cctop reads other processes, terminal modes,
signals and file locks through Unix calls in a dozen modules, and its hooks
are shell scripts. A build that compiles would not be one that works, and
there is no Windows machine to find out on. In WSL the Linux build runs.
