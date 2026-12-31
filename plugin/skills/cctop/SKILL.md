---
name: cctop
description: Open the cctop dashboard in a right-hand pane beside this session. Use when the user types /cctop or asks to see the session dashboard, monitor, or "top" for Claude Code.
user-invocable: true
---

# /cctop

Open the live dashboard next to this session. Everything runs in a separate
pane; **never print dashboard output into the conversation**.

## Steps

1. Check the binary: `command -v cctop`. If missing, stop and tell the user:

   ```
   brew install tomstagl/tap/cctop     # or: cargo install --locked --git https://github.com/tomstagl/cctop cctop-tui
   ```

2. First run only — if `~/.cctop/installed` does not exist, ask once:
   "cctop can also install a status-line shim and hooks (exact rate limits,
   tool timings, permission waits). Run `cctop install` now? It shows a diff
   of ~/.claude/settings.json and backs the file up."
   - yes → run `cctop install --yes` and report the backup path it printed.
   - no → run `touch ~/.cctop/declined-install` and do not ask again; the
     dashboard works from the transcript alone.
   Skip the question when either marker file exists.

3. Ask where the pane stands: run `cctop pane status` (it finds this session
   through `$CLAUDE_CODE_SESSION_ID`). Every line is written for the user:
   one prerequisite each, `✓` in place, `✗` missing with the fix after `→`,
   `!` a warning, `?` unknown. Relay them **verbatim**, never summarise or
   reword them, and then act on the exit code:

   - exit 0: the function-hooks pane runs in this session. Say what the
     `pane` line says — open and docked, open but hidden behind the `/diff`
     panel (then tell the user to run `/diff`), or closed (then tell the
     user to run `/cctop-pane`). Do **not** run `cctop split`. Stop.
   - exit 2: the pane cannot dock in this session yet. After the status
     lines, open the fallback: `cctop split`. It resolves this session
     itself (from `$CLAUDE_CODE_SESSION_ID`, the tmux pane, or the working
     directory).
     - exit 0 → add "Meanwhile cctop is open in the right-hand terminal pane;
       press ? there for keys."
     - exit 3 → no terminal it can split (tmux, zellij, WezTerm, Kitty, iTerm2,
       Ghostty): relay the manual
       command it printed (`cctop run --session <id>`) for a second terminal.
     - other → relay the error text.
     Close with the status report's last line (`→ …`): it names the one thing
     to do next to get the pane inside Claude Code.

Do not run `cctop run` in the foreground of this session's shell: it is a
full-screen program and would block the tool call.
