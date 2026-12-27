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
# A build that ships bytecode only (2.1.339 and later) has no constants to
# re-read, so past the limit it warns too. Only a clear "bytecode only" from
# the checker (exit 3) does that; when it cannot tell, this fails.
FACTS_MAX_LAG=${FACTS_MAX_LAG:-5}
facts=src/harness_facts.rs
facts_version=$(grep -oE 'READ_FROM: &str = "[0-9]+\.[0-9]+\.[0-9]+"' "$facts" | grep -oE '[0-9]+\.[0-9]+\.[0-9]+')
if [ -n "$facts_version" ] && [ "$(printf '%s\n%s\n' "$facts_version" "$claude_version" | sort -V | tail -1)" != "$facts_version" ]; then
  # The lag in patch releases when major.minor agree, else "many".
  facts_patch=${facts_version##*.}; claude_patch=${claude_version##*.}
  if [ "${facts_version%.*}" = "${claude_version%.*}" ]; then lag=$((claude_patch - facts_patch)); else lag=999; fi
  what="re-verify the constants: python3 scripts/check-harness-facts.py (autocompact arithmetic, /usage weights, /context thresholds, the model catalog's effort_cost_index, the teams module: docs/teams.md), re-read the first-seen map against the corpus, then bump READ_FROM"
  if [ "$lag" -gt "$FACTS_MAX_LAG" ]; then
    readable=0
    python3 scripts/check-harness-facts.py --readable >&2 || readable=$?
    if [ "$readable" -eq 3 ]; then
      echo "check-plugin-types: warning: the constants in $facts are UNVERIFIED since Claude Code $facts_version ($lag releases behind $claude_version): this build has no JavaScript to re-read them from. When cctop's numbers disagree with /usage or /context, suspect them first" >&2
      exit 0
    fi
    echo "check-plugin-types: $facts was read from Claude Code $facts_version, this machine has $claude_version ($lag releases behind, more than $FACTS_MAX_LAG) — $what" >&2
    exit 1
  fi
  echo "check-plugin-types: warning: $facts was read from Claude Code $facts_version, this machine has $claude_version ($lag release(s) behind; fails past $FACTS_MAX_LAG) — $what" >&2
else
  echo "check-plugin-types: $facts read from claude $facts_version (installed $claude_version)"
fi
