# `query lineage --lines` Honours the Cut: Implementation Plan (issue #105)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or superpowers:subagent-driven-development to implement this plan. The failing test comes first.

**Goal:** `cctop query lineage --lines N` reads only the first N transcript lines of the session, like every other verb and like `query round`.

**Architecture:** One argument in the query dispatch. The lineage arm in `src/main.rs` loads with `load_state`, which drops `--lines`; it must load with `load_state_lines`, as the arms beside it do.

**Spec:** issue #105; rules for every ticket in #66.

## Global constraints

- Worktree `/Users/tom/code/cctop/.claude/worktrees/fluid`, branch `fluid-0.12.0`, base `02ab4cb7be0ffd5ac471e5a2598cca5955ccd223`. Local commits only: no push, no PR, nothing posted to GitHub.
- Never start Claude Code with a login or a model call. Never touch `~/.claude` or `~/.cctop`: run the binary by hand only with `HOME` set to a temporary folder, and remove that folder. Kill only processes you started.
- No local paths, session ids or email in commits. This plan holds a local path: leave it uncommitted, like the plans beside it.
- Long checks under `caffeinate -s -i`.

## What the base does

- `query()` in `src/main.rs`, line 792: `QueryWhat::Lineage => qy::lineage(&load_state(&q.attach))`. `load_state` is `load_state_lines(attach, None)`.
- `query round` goes through the `what =>` arm, which calls `load_state_lines(&q.attach, q.lines)`, then `query::lineage(state)`: the same function on a state that was cut.
- Reproduced on the base, fixture B, `--lines 100`: the verb says `chain_cost_usd` 18.75 with one descendant, the round 1.65 with none.
- Fixture B has 799 lines; its one `continued-in` line is number 798. That gives an exact edge: 797 has no descendant, 798 has it.
- The other verbs already agree with the round at a cut (tested below for all 15). `explain` and `config` read no session. `cctop mcp` and `cctop serve` take no line cut.

## Riskiest assumption, already tested

That one argument is enough, and that no pinned answer moves. The test and the fix below were built in a scratch copy of the base:

- without the fix, the new test fails with `lineage at 100 lines`, 1.65 against 18.75;
- with it, `query_round` 5 of 5, `query_compat` 3 of 3 with untouched pins, `mcp_kept` 1 of 1; fmt and clippy clean.

## Files

| File | Change |
|---|---|
| `tests/query_round.rs` | one new test |
| `src/main.rs` | the lineage arm of `query()` |

Not changed:

- `src/lineage.rs` and `docs/query.md`: they say `--lines` does not apply to **relatives**. That stays true; a relative is still read whole.
- `tests/query_compat.pins`: it pins whole-session answers only.
- `plugin/`, generated files, snapshots. No new function and no changed signature.

Leave the lineage arm on its own rather than moving it into the shared `what =>` arm: that arm also calls `take_advice`, which lineage does not need.

### Task 1: The verb feeds only the first N lines

- [ ] **Step 1, the failing test.** In `tests/query_round.rs`, before `a_verb_this_version_lacks_reports_its_error_and_the_others_answer`:

```rust
/// A point in time: `--lines` reaches each verb on its own as it does a
/// round. Fixture B names the session it continued in on line 798 of 799.
#[test]
fn a_cut_answers_the_same_for_each_verb_and_a_round() {
    let home = Home::new("cut");
    let b = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
    let lineage_at = |n: &str| {
        let round = home.json(&["round", "--verbs", &VERBS.join(","), "--lines", n], &b);
        assert_eq!(round["errors"], serde_json::json!({}), "{n}");
        for verb in VERBS {
            assert_eq!(
                round["answers"][verb],
                home.json(&[verb, "--lines", n], &b),
                "{verb} at {n} lines"
            );
        }
        round["answers"]["lineage"].clone()
    };
    let whole = home.json(&["lineage"], &b);
    assert_eq!(whole["descendants"].as_array().unwrap().len(), 1);

    let early = lineage_at("100");
    assert_eq!(early["descendants"], serde_json::json!([]));
    assert_eq!(early["missing"], 0);
    let usd = |v: &Value| v["chain_cost_usd"].as_f64().unwrap();
    assert!(0.0 < usd(&early) && usd(&early) < usd(&whole) / 2.0);

    // One line before the link, and with it.
    assert_eq!(lineage_at("797")["descendants"], serde_json::json!([]));
    assert_eq!(lineage_at("798")["descendants"], whole["descendants"]);
}
```

  | Asserts | Catches |
  |---|---|
  | for all 15 verbs at 100, 797 and 798 lines, the single verb equals the round | this bug, and the same bug in any other verb |
  | at 100 lines: no descendant, `missing` 0, a cost above 0 and below half of the whole | both sides ignoring the cut together |
  | the descendant is absent at 797 and present at 798 | a cut that is off by one, or that drops the link altogether |

- [ ] **Step 2, see it fail:** `cargo test --test query_round a_cut`. Expected: `lineage at 100 lines`, left 1.6503805, right 18.745904999999997.

- [ ] **Step 3, the fix,** in `query()` in `src/main.rs`:

```diff
-        QueryWhat::Lineage => qy::lineage(&load_state(&q.attach)),
+        QueryWhat::Lineage => qy::lineage(&load_state_lines(&q.attach, q.lines)),
```

  `load_state` stays: `advise` uses it.

- [ ] **Step 4, see it pass:** `cargo test --test query_round --test query_compat --test mcp_kept`, without `CCTOP_PINS_UPDATE`. Then `git diff --exit-code -- tests/query_compat.pins tests/query_compat.shapes`.

- [ ] **Step 5, commit** test and fix together: `Query: lineage honours --lines, as the round does (#105)`, ending with the session's attribution lines.

### Task 2: Checks

- [ ] `caffeinate -s -i make check`, then `caffeinate -s -i npm test`, one after the other. Known flaky under load: the team test (#45) and the 100 ms chart test; rerun one alone before blaming the change.
- [ ] The ticket's two commands on a release build (`cargo build --release`), with `HOME` set to a temporary folder. Expected: with `--lines 100` a cost of 1.65 and no descendant; without it 18.75 and one.
- [ ] Without `--lines` the answer is byte-identical to the base's: the untouched pins prove it for every fixture.

No real-pane check belongs to this ticket: the pane never asks for `lineage`, never passes `--lines`, and nothing under `plugin/` changes. Nothing here needs a person at a terminal, so `docs/verification/pane.md` gets no entry.

## Done when

| Ticket line | Proof |
|---|---|
| A test compares the single verb with the round at a cut on fixture B | `a_cut_answers_the_same_for_each_verb_and_a_round`: fails before step 3, passes after |
| `tests/query_compat.pins` is updated only if a pinned answer moves because of this | none moves: `every_verb_answers_what_the_previous_binary_printed` passes with the file unchanged (`git diff --exit-code` in step 4) |
| #66: `make check && npm test` green | Task 2 |
