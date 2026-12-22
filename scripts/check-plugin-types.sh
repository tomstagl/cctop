#!/usr/bin/env bash
# Guards the checked-in function-hooks contract against drift: line 1 of
# plugin/.claude/types/claude-code.d.ts names the Claude Code version it was
# generated from (`// Written by Claude Code 2.1.269.`); this compares that
# against the installed `claude --version` and fails loudly on a mismatch,
# rather than letting the pane silently typecheck against a stale API.
set -euo pipefail
cd "$(dirname "$0")/.."

dts=plugin/.claude/types/claude-code.d.ts
dts_version=$(sed -n '1p' "$dts" | grep -oE '[0-9]+\.[0-9]+\.[0-9]+')
if [ -z "$dts_version" ]; then
  echo "check-plugin-types: could not read a version from line 1 of $dts" >&2
  exit 1
fi

claude_version=$(claude --version | grep -oE '^[0-9]+\.[0-9]+\.[0-9]+')
if [ -z "$claude_version" ]; then
  echo "check-plugin-types: could not read a version from 'claude --version'" >&2
  exit 1
fi

if [ "$dts_version" != "$claude_version" ]; then
  echo "check-plugin-types: $dts is written for Claude Code $dts_version, but this machine has $claude_version" >&2
  echo "run: scripts/regen-dts.sh; then npm run typecheck names every call site" >&2
  exit 1
fi

echo "check-plugin-types: $dts matches claude $claude_version"

# The binary's constants (src/harness_facts.rs) carry the Claude Code
# version they were read from; a newer claude means they are unverified.
# A warning while the lag is small, a failure past FACTS_MAX_LAG patch
# releases (Claude Code ships about one a day): the re-verification is
# `scripts/check-harness-facts.py` (`make check-facts`), then the bump.
# Since 2.1.339 the native executable ships no source to read them from (that
# script exits 3): the lag cannot be closed, so past the limit it warns, as
# long as the one figure Claude Code still prints agrees with ours.
FACTS_MAX_LAG=${FACTS_MAX_LAG:-5}
facts=src/harness_facts.rs
facts_version=$(grep -oE 'READ_FROM: &str = "[0-9]+\.[0-9]+\.[0-9]+"' "$facts" | grep -oE '[0-9]+\.[0-9]+\.[0-9]+')
if [ -n "$facts_version" ] && [ "$(printf '%s\n%s\n' "$facts_version" "$claude_version" | sort -V | tail -1)" != "$facts_version" ]; then
  # The lag in patch releases when major.minor agree, else "many".
  facts_patch=${facts_version##*.}; claude_patch=${claude_version##*.}
  if [ "${facts_version%.*}" = "${claude_version%.*}" ]; then lag=$((claude_patch - facts_patch)); else lag=999; fi
  what="re-verify the constants: python3 scripts/check-harness-facts.py (autocompact arithmetic, /usage weights, /context thresholds, the model catalog's effort_cost_index, the teams module: docs/teams.md), re-read the first-seen map against the corpus, then bump READ_FROM"
  if [ "$lag" -gt "$FACTS_MAX_LAG" ]; then
    probe=$(python3 -I scripts/check-harness-facts.py 2>&1) && probe_exit=0 || probe_exit=$?
    if [ "$probe_exit" -eq 3 ]; then
      echo "check-plugin-types: warning: $facts was read from Claude Code $facts_version, this machine has $claude_version ($lag releases behind), which ships no source to re-read it from; the /context autocompact buffer still agrees, every other constant is unverified since $facts_version" >&2
      exit 0
    fi
    echo "$probe" | tail -5 >&2
    echo "check-plugin-types: $facts was read from Claude Code $facts_version, this machine has $claude_version ($lag releases behind, more than $FACTS_MAX_LAG) — $what" >&2
    exit 1
  fi
  echo "check-plugin-types: warning: $facts was read from Claude Code $facts_version, this machine has $claude_version ($lag release(s) behind; fails past $FACTS_MAX_LAG) — $what" >&2
else
  echo "check-plugin-types: $facts read from claude $facts_version (installed $claude_version)"
fi
