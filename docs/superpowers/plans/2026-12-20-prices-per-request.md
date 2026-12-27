# Prices per Request, and No Price Borrowed from an Older Version: Implementation Plan (issue #94)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** cctop's own estimates match Anthropic's price list of 2026-12-20. Haiku 5.5 is priced per request by the length of its prompt. A new version of a model has no price until it has a row.

**Architecture:** `pricing.toml` gets the list's rows, and one row can hold a second set of prices. `Pricing::price(model)` returns a `ModelPrice`, whose rates are reachable only through `.at(prompt_tokens)`, so the compiler finds every caller that has to know the length. Sums (a turn, an agent, the session) go through `Pricing::estimate_all`, which takes the single requests.

**Tech Stack:** Rust (MSRV 1.85), serde, toml. No new dependency. No change under `plugin/`.

**Spec:** issue #94 (rules for every ticket: #66). Price list: https://platform.claude.com/docs/en/about-claude/pricing

## Global Constraints

- Branch `fluid-0.12.0`, base 0e838e0. Local commits only: no push, no PR, nothing posted.
- Never start Claude Code with a login or a model call. The harness (`scripts/pane_e2e.py`) is the way to run it, at most two panes at once. Remove your own temporary folders: the harness can leave its folder behind when Claude Code still writes while it is deleted.
- Tests never read or write the real `~/.claude`, `~/.cctop` or `~/.config/cctop`.
- No local paths, session ids or email in commits. Each commit builds and passes `make check`.
- A session on a model whose price did not change shows the same numbers as before, to the last digit.
- Generated files are regenerated, never hand-edited. No version change here: 0.12.0 is the release commit's.

## What was found for this plan

The code below was built and tested in a scratch copy of the base: `cargo test --workspace` and clippy pass, and `npm test` passes (319). **Not run there:** `make check-contract`, `make check-pane`, the regenerated docs of Task 6, and the tasks as separate commits (the copy had everything at once).

**Prices.** The ticket's table agrees with the list read on 2026-12-20. The list has five more rows that cctop lacks: Opus 4.5, 4.1 and 4, Sonnet 4.5 and 4. They go in too, because old transcripts use them. The list also says that a Haiku 5.5 prompt counts cache reads and writes, that "over 100,000" is the dear side, and that each request is priced on its own.

**Window of Haiku 5.5: 1,000,000.** Measured with the harness on Claude Code 2.1.353, logged out, no model call:

| Question | Answer for `claude-haiku-5-5` | For `claude-opus-5-5` |
|---|---|---|
| `context_window.context_window_size` on the status line | 1000000 | 1000000 |
| `/autocompact` | "1m tokens (default for this model)" | the same |

`effectiveWindow=380000` in the ticket is a different thing: the **auto-compact window** less the 20,000 output reserve. Claude Code's model page (https://code.claude.com/docs/en/model-config) says that from 2.1.334 the `auto` setting is 400K on every current 1M model, and the changelog says the change is being rolled out. 400,000 - 20,000 = 380,000. The logged-out run did not get that setting, so it depends on the account and cannot be read from a transcript.

**Unchanged models.** Old and new binary, nine `cctop query` verbs on all ten fixtures: byte-identical except fixtures R, S and T, which run on Sonnet 5.5 (its cache read halves). No file in `tests/pane/fixtures` changes.

**A Haiku 5.5 session.** Fixture R with its model id replaced: the base says "No price for this model" and "147k of 200k", with the false alarm "compacts on its own in about 8 turns". The new build says ≈$0.53 and "147k of 1M". A separate calculation from the raw file (45 requests, 37 of them over 100,000) gives the same $0.531783895.

## Decisions

1. **`Pricing::price` returns a type without rates.** A caller must write `.at(prompt_tokens)`. A wrong sum still compiles, so `estimate` says in its comment that it takes one request, and Task 4's test covers the surfaces.
2. **Long and short requests are added up apart, then priced once each.** Pricing every request and adding the dollars would change the last digits of every model.
3. **What counts as another version:** after an id that ends in a digit, a number of one to three digits (`-2`, `.6`, `0`). A number of four or more digits after a separator is a date. Everything else (`[1m]`, `@20251001`, `-latest`) is the same model. An id that ends in no digit (`my-proxy`, `claude-opus`) names no version and still matches everything that starts with it, so a user's own family row keeps working.
4. **A user's row replaces the whole bundled row,** the second set included. Someone who already added a flat `claude-haiku-5-5` row keeps the flat price until they remove it. This goes into the release note.
5. **A turn is still priced at its first model** and an agent at its last one, as today. Only the length is now taken per request.
6. **The coach's "about $X" uses the session's present prompt length,** not the number of tokens it talks about: rule A17 passes the prefix times the calls per turn, which is the sum of several prompts.
7. **`default_window`: the two Haiku lines go.** Haiku 4.5 and 3.x are caught by the line below them, and an unknown new Haiku is 1M, as Claude Code assumes since it stopped assuming 200K for unknown ids.

## Not in this ticket

Report these as open; do not fix them here.

- **The auto-compact threshold is 967k for every 1M model**, also where Claude Code 2.1.334+ compacts near 367k. After this ticket that includes Haiku 5.5 (before: 167k, also wrong). It needs its own ticket, because it changes every current model, depends on the account, and has exceptions (a resumed session past 400K, a raised window). `metrics::context::bands` also leaves out the 20,000 reserve for a configured window: 400K gives 387k there, the docs say about 367k. The numbers are the same with the status line installed, because it reports the window and not the threshold.
- `EFFORT_COST_INDEX` gives Fable 5.2 the values of Fable 5 in the same silent way. The values for 5.2 cannot be read: the builds have no JavaScript since 2.1.339.
- Rule A14 compares with Sonnet 5, although `sonnet` is now Sonnet 5.5.
- Fast mode (double price) and US-only inference (1.1x) are not in any estimate.

## Files

| File | Change |
|---|---|
| `pricing.toml` | the list of 2026-12-20, the rule for ids, `long_prompt` |
| `src/metrics/cost.rs` | `ModelPrice`, `LongPrompt`, `Requests`, `covers`, `estimate_all`; `CostTracker`, `rates`, `gradient` |
| `src/metrics/usage.rs`, `src/agents.rs` | `calls_of`, `usages_of`, `usages` |
| `src/verdict.rs`, `src/ledger.rs`, `src/team.rs`, `src/agent_ledger.rs`, `src/ui/state.rs`, `src/ui/panels/tokens.rs`, `src/advisor/rules/token.rs` | sums through `estimate_all` |
| `src/advisor/rules/mod.rs`, `src/coach.rs`, `src/requests.rs` | single prices at a prompt length |
| `src/metrics/context.rs` | `default_window` |
| `src/metrics/registry.rs`, `docs/metrics.md`, `README.md`, `site/`, `CLAUDE.md` | words and the release checklist |
| two snapshots (`overview_r`, `overview_t_122`) | Sonnet 5.5's cheaper cache reads |

**Interfaces**

```rust
// src/metrics/cost.rs
pub struct ModelPrice { /* private */ }
impl ModelPrice {
    pub fn is_long(&self, prompt_tokens: u64) -> bool;
    pub fn at(&self, prompt_tokens: u64) -> &Price;
}
impl Pricing {
    pub fn price(&self, model: &str) -> Option<&ModelPrice>;              // was Option<&Price>
    pub fn estimate(&self, u: &Usage, model: &str) -> Option<f64>;        // one request, never a sum
    pub fn estimate_all<'a>(&self, requests: impl IntoIterator<Item = &'a Usage>, model: &str) -> Option<f64>;
}
fn covers(id: &str, model: &str) -> bool;
// src/metrics/usage.rs, impl Aggregate
pub fn calls_of(&self, number: usize) -> &[CallRecord];
pub fn usages_of(&self, number: usize) -> impl Iterator<Item = &Usage>;
// src/agents.rs, impl Agent
pub fn usages(&self) -> impl Iterator<Item = &Usage>;
// src/requests.rs
pub struct LocatedMiss { /* as today */ pub prompt_tokens: u64 }
// tests: src/advisor/rules/witness.rs
pub(crate) fn spent(a: &mut Agent, cache_read: u64, output: u64);
```

## Review Focus

1. Any `estimate(` that gets a sum: `rg "estimate\(" src` must show only single requests (`agents_after`, `workflow_runs::` overhead) outside tests.
2. Exactly 100,000 is the cheap side everywhere (`>`, not `>=`).
3. `calls_of` needs `calls` ordered by turn. `Aggregate::push` only appends to the last turn.
4. The tracker decides long or short when a line arrives. Its price table never changes after `new`.
5. `covers`: a user's row with an id of another vendor (`gpt-4-0613`) still works: four digits are a date.

---

### Task 1: The table is the price list

**Files:** `pricing.toml`, `src/metrics/cost.rs` (tests), two snapshots.

- [ ] **Step 1: Failing test** in `cost::tests`. At this point leave out the two `claude-haiku-5-5` rows and the last loop (Task 3 adds them), and in `row` write `p.price(model)?` without `.at(prompt)`.

```rust
    const MILLION: u64 = 1_000_000;

    /// `[input, 5-minute write, 1-hour write, cache read, output]` per
    /// million tokens, as the price list names its columns, at a prompt of
    /// `prompt` tokens.
    fn row(p: &Pricing, model: &str, prompt: u64) -> Option<[f64; 5]> {
        let p = p.price(model)?.at(prompt);
        let one = |u: Usage| p.cost(&u);
        Some([
            one(Usage {
                input: MILLION,
                ..Default::default()
            }),
            one(Usage {
                cache_write_5m: MILLION,
                ..Default::default()
            }),
            one(Usage {
                cache_write_1h: MILLION,
                ..Default::default()
            }),
            one(Usage {
                cache_read: MILLION,
                ..Default::default()
            }),
            one(Usage {
                output: MILLION,
                ..Default::default()
            }),
        ])
    }

    /// https://platform.claude.com/docs/en/about-claude/pricing, read on
    /// 2026-12-20: every row of "Model pricing", in its order.
    #[test]
    fn every_model_has_the_price_lists_prices() {
        #[rustfmt::skip]
        let list: &[(&str, u64, [f64; 5])] = &[
            ("claude-fable-5-2",  0, [8.0, 10.0, 16.0, 0.20, 40.0]),
            ("claude-mythos-5-2", 0, [8.0, 10.0, 16.0, 0.20, 40.0]),
            ("claude-fable-5-1",  0, [10.0, 12.50, 20.0, 0.25, 50.0]),
            ("claude-mythos-5-1", 0, [10.0, 12.50, 20.0, 0.25, 50.0]),
            ("claude-fable-5",    0, [10.0, 12.50, 20.0, 1.0, 50.0]),
            ("claude-mythos-5",   0, [10.0, 12.50, 20.0, 1.0, 50.0]),
            ("claude-opus-5-5",   0, [4.0, 5.0, 8.0, 0.20, 20.0]),
            ("claude-opus-5",     0, [5.0, 6.25, 10.0, 0.50, 25.0]),
            ("claude-opus-4-8",   0, [5.0, 6.25, 10.0, 0.50, 25.0]),
            ("claude-opus-4-7",   0, [5.0, 6.25, 10.0, 0.50, 25.0]),
            ("claude-opus-4-6",   0, [5.0, 6.25, 10.0, 0.50, 25.0]),
            ("claude-opus-4-5",   0, [5.0, 6.25, 10.0, 0.50, 25.0]),
            ("claude-opus-4-1",   0, [15.0, 18.75, 30.0, 1.50, 75.0]),
            ("claude-opus-4",     0, [15.0, 18.75, 30.0, 1.50, 75.0]),
            ("claude-sonnet-5-5", 0, [2.0, 2.50, 4.0, 0.10, 10.0]),
            ("claude-sonnet-5",   0, [2.0, 2.50, 4.0, 0.20, 10.0]),
            ("claude-sonnet-4-6", 0, [3.0, 3.75, 6.0, 0.30, 15.0]),
            ("claude-sonnet-4-5", 0, [3.0, 3.75, 6.0, 0.30, 15.0]),
            ("claude-sonnet-4",   0, [3.0, 3.75, 6.0, 0.30, 15.0]),
            ("claude-haiku-5-5",  100_000, [0.10, 0.125, 0.20, 0.01, 0.50]),
            ("claude-haiku-5-5",  100_001, [0.50, 0.625, 1.0, 0.05, 2.50]),
            ("claude-haiku-4-5",  0, [1.0, 1.25, 2.0, 0.10, 5.0]),
        ];
        let p = Pricing::bundled();
        for (model, prompt, want) in list {
            let got = row(&p, model, *prompt).unwrap_or_else(|| panic!("{model} has no price"));
            for (g, w) in got.iter().zip(want) {
                assert!(
                    (g - w).abs() < 1e-9,
                    "{model}: {got:?}, the list has {want:?}"
                );
            }
        }
        // The table holds nothing the list does not.
        let listed: std::collections::BTreeSet<&str> = list.iter().map(|r| r.0).collect();
        assert!(p.models.keys().map(String::as_str).eq(listed));
        // Only Haiku 5.5 is priced by prompt length.
        for (id, m) in &p.models {
            assert_eq!(m.is_long(MILLION), id == "claude-haiku-5-5", "{id}");
        }
    }
```

In `a_point_five_model_has_its_own_row_not_its_prefix`, Sonnet 5.5 becomes `(2.0, 10.0, 0.10)`.

Run `cargo test --lib every_model_has`. Expected: FAIL on `claude-fable-5-2`.

- [ ] **Step 2: Replace `pricing.toml`** with this, without the paragraph about versions in the header (Task 2), and without the paragraph about `long_prompt` and the two Haiku 5.5 tables (Task 3):

```toml
# USD per million tokens. Anthropic first-party API list prices, read on
# 2026-12-20 from https://platform.claude.com/docs/en/about-claude/pricing
# cache_write_5m / cache_write_1h / cache_read default to 1.25× / 2× / 0.1× input
# when omitted. Override per model in ~/.config/cctop/pricing.toml.
#
# A row is for one version of a model and its dated ids: "claude-haiku-4-5" also
# prices "claude-haiku-4-5-20251001", but "claude-fable-5" does not price
# "claude-fable-5-2". A version without a row has no price.
#
# [models."<id>".long_prompt] holds a second set of prices, for each request whose
# prompt (input, cache reads and cache writes) is over above_prompt_tokens.

[models."claude-fable-5-2"]
input = 8.0
output = 40.0
cache_read = 0.20

[models."claude-mythos-5-2"]
input = 8.0
output = 40.0
cache_read = 0.20

[models."claude-fable-5-1"]
input = 10.0
output = 50.0
cache_read = 0.25

[models."claude-mythos-5-1"]
input = 10.0
output = 50.0
cache_read = 0.25

[models."claude-fable-5"]
input = 10.0
output = 50.0

[models."claude-mythos-5"]
input = 10.0
output = 50.0

[models."claude-opus-5-5"]
input = 4.0
output = 20.0
cache_read = 0.20

[models."claude-opus-5"]
input = 5.0
output = 25.0

[models."claude-opus-4-8"]
input = 5.0
output = 25.0

[models."claude-opus-4-7"]
input = 5.0
output = 25.0

[models."claude-opus-4-6"]
input = 5.0
output = 25.0

[models."claude-opus-4-5"]
input = 5.0
output = 25.0

[models."claude-opus-4-1"]
input = 15.0
output = 75.0

[models."claude-opus-4"]
input = 15.0
output = 75.0

[models."claude-sonnet-5-5"]
input = 2.0
output = 10.0
cache_read = 0.10

[models."claude-sonnet-5"]
input = 2.0
output = 10.0

[models."claude-sonnet-4-6"]
input = 3.0
output = 15.0

[models."claude-sonnet-4-5"]
input = 3.0
output = 15.0

[models."claude-sonnet-4"]
input = 3.0
output = 15.0

[models."claude-haiku-5-5"]
input = 0.10
output = 0.50

[models."claude-haiku-5-5".long_prompt]
above_prompt_tokens = 100_000
input = 0.50
output = 2.50

[models."claude-haiku-4-5"]
input = 1.0
output = 5.0
```

- [ ] **Step 3: Snapshots.** `INSTA_UPDATE=always cargo test`, strip `assertion_line:`, delete `*.snap.new`. Only `overview_r` (`$2.70` to `$2.20`) and `overview_t_122` (`$9.23` to `$6.41`) may change. Any other changed snapshot is a bug.
- [ ] **Step 4:** `make check`, commit `Prices: the table matches the price list of 2026-12-20 (#94)`.

### Task 2: A new version has no price until it has a row

- [ ] **Step 1: Failing test** (without `.at(0)` until Task 3):

```rust
    #[test]
    fn a_new_version_has_no_price_until_it_has_a_row_and_a_dated_id_has_one() {
        let p = Pricing::bundled();
        for id in [
            "claude-fable-5-3",
            "claude-fable-5-3-20270101",
            "claude-opus-5-6",
            "claude-opus-50",
            "claude-opus-5.6",
            "claude-sonnet-4-7",
            "claude-haiku-5-5-1",
            "claude-haiku-6",
            "claude-mystery-9",
        ] {
            assert!(p.price(id).is_none(), "{id}");
        }
        for (id, input) in [
            ("claude-haiku-4-5-20251001", 1.0),
            ("claude-haiku-4-5@20251001", 1.0),
            ("claude-opus-4-1-20250805", 15.0),
            ("claude-opus-4-20250514", 15.0),
            ("claude-opus-5[1m]", 5.0),
            ("claude-fable-5-2-20261101", 8.0),
            ("claude-fable-5-20260601", 10.0),
        ] {
            let price = p.price(id).unwrap_or_else(|| panic!("{id} has no price"));
            assert_eq!(price.at(0).input, input, "{id}");
        }
    }
```

Run `cargo test --lib a_new_version_has_no_price`. Expected: FAIL on `claude-fable-5-3`, which takes the price of Fable 5. Write the family half of `a_users_row_can_name_a_family_or_a_second_set_of_prices` here too (`my-proxy-2`); it passes before and after.

- [ ] **Step 2: Implement.** `Pricing::price` filters with `covers(k, model)` instead of `model.starts_with(k)`.

```rust
/// Whether the row `id` is for `model`: the same id, or that id with a date
/// or a word after it (`-20251001`, `[1m]`). Another version number is
/// another model, whose price nobody knows yet: `claude-fable-5` is not for
/// `claude-fable-5-2`. An id that ends in no number (`my-proxy`) names no
/// version and is for everything that starts with it.
fn covers(id: &str, model: &str) -> bool {
    let Some(rest) = model.strip_prefix(id) else {
        return false;
    };
    if !id.ends_with(|c: char| c.is_ascii_digit()) {
        return true;
    }
    let after = rest.strip_prefix(['-', '.']);
    let digits = after
        .unwrap_or(rest)
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    digits == 0 || (after.is_some() && digits >= 4)
}
```

- [ ] **Step 3:** add the header paragraph to `pricing.toml`, `make check`, commit `Cost: a new version of a model has no price until it has a row (#94)`. Release note in the body: a row in `~/.config/cctop/pricing.toml` whose id ends in a version number no longer prices later versions.

### Task 3: Haiku 5.5, by the length of the prompt

- [ ] **Step 1: Failing tests.** Add the two Haiku rows and the last loop to Task 1's test, then:

```rust
    /// Cached tokens count in the prompt's length: each of these requests
    /// has only 10 000 fresh ones.
    #[test]
    fn a_haiku_request_is_priced_by_the_length_of_its_whole_prompt() {
        let p = Pricing::bundled();
        let at = Usage {
            input: 10_000,
            cache_write_5m: 20_000,
            cache_write_1h: 30_000,
            cache_read: 40_000,
            output: 1_000,
            ..Default::default()
        };
        assert_eq!(at.total_input(), 100_000);
        let usd = p.estimate(&at, "claude-haiku-5-5").unwrap();
        // 0.001 + 0.0025 + 0.006 + 0.0004 + 0.0005
        assert!((usd - 0.0104).abs() < 1e-12, "{usd}");
        let above = Usage {
            cache_read: 40_001,
            ..at
        };
        let usd = p.estimate(&above, "claude-haiku-5-5").unwrap();
        // 0.005 + 0.0125 + 0.03 + 0.00200005 + 0.0025
        assert!((usd - 0.052_000_05).abs() < 1e-12, "{usd}");
        // The output does not count.
        let wordy = Usage {
            output: 100_000,
            ..at
        };
        let usd = p.estimate(&wordy, "claude-haiku-5-5").unwrap();
        assert!((usd - 0.0599).abs() < 1e-12, "{usd}");
    }

    /// Two requests of 60 000 tokens are two short prompts, not one long one.
    #[test]
    fn requests_are_priced_one_by_one_never_as_their_sum() {
        let p = Pricing::bundled();
        let short = Usage {
            input: 60_000,
            ..Default::default()
        };
        let long = Usage {
            input: 200_000,
            ..Default::default()
        };
        let usd = p.estimate_all([&short, &short], "claude-haiku-5-5");
        assert!((usd.unwrap() - 0.012).abs() < 1e-12, "{usd:?}");
        let usd = p.estimate_all([&short, &long, &short], "claude-haiku-5-5");
        assert!((usd.unwrap() - 0.112).abs() < 1e-12, "{usd:?}");
        assert_eq!(p.estimate_all([&short], "claude-mystery-9"), None);
        // A model with one set of prices costs exactly what its sum costs.
        let mut sum = short;
        sum.add(&long);
        assert_eq!(
            p.estimate_all([&short, &long], "claude-opus-5-5"),
            p.estimate(&sum, "claude-opus-5-5")
        );
    }

    #[test]
    fn a_users_row_can_name_a_family_or_a_second_set_of_prices() {
        let mut p = Pricing::bundled();
        p.merge_toml(
            r#"
            [models."my-proxy"]
            input = 1
            output = 2
            [models."claude-haiku-5-5"]
            input = 3.0
            output = 4.0
            [models."tiered"]
            input = 1.0
            output = 2.0
            long_prompt = { above_prompt_tokens = 10, input = 5.0, output = 6.0, cache_read = 0.5 }
            "#,
        );
        // No version number in the key: every id that starts with it.
        assert_eq!(p.price("my-proxy-2").unwrap().at(0).input, 1.0);
        // The user's row replaces the whole bundled one.
        let haiku = p.price("claude-haiku-5-5").unwrap();
        assert_eq!(haiku.at(MILLION).input, 3.0);
        let tiered = p.price("tiered").unwrap();
        assert_eq!(tiered.at(10).input, 1.0);
        assert_eq!(tiered.at(11).input, 5.0);
        assert_eq!(tiered.at(11).cache_read(), 0.5);
        assert_eq!(tiered.at(11).cache_write_1h(), 10.0);
    }

    /// The tracker, a turn and the burn rate price each response by its own
    /// prompt, whatever the responses add up to.
    #[test]
    fn a_haiku_sessions_spend_is_the_sum_of_its_requests() {
        let call = |id: &str, read: u64| {
            Line::parse(&format!(
                r#"{{"type":"assistant","timestamp":"2026-12-20T10:00:0{}.000Z","message":{{"id":"{id}","model":"claude-haiku-5-5","content":[],"usage":{{"cache_read_input_tokens":{read},"output_tokens":1000}}}}}}"#,
                &id[1..]
            ))
            .unwrap()
        };
        let prompt = Line::parse(r#"{"type":"user","timestamp":"2026-12-20T10:00:00.000Z","message":{"role":"user","content":"go"}}"#).unwrap();
        let lines = [
            prompt,
            call("m1", 60_000),
            call("m2", 100_000),
            call("m3", 100_001),
        ];
        // 60 000 and 100 000 at $0.01 + 2 000 out at $0.50; 100 001 at $0.05
        // + 1 000 out at $2.50.
        let want = 0.0016 + 0.001 + 0.005_000_05 + 0.0025;
        let mut t = CostTracker::new(Pricing::bundled());
        lines.iter().for_each(|l| t.push(l));
        let c = t.current().unwrap();
        assert!((c.usd - want).abs() < 1e-12, "{}", c.usd);
        assert_eq!(c.source, Source::Priced);
        assert!((t.by_model()["claude-haiku-5-5"] - want).abs() < 1e-12);
        let agg = Aggregate::from_lines(&lines);
        assert_eq!(agg.usages_of(1).count(), 3);
        assert_eq!(agg.usages_of(2).count(), 0);
        let now = parse_ts_ms("2026-12-20T10:01:00Z").unwrap();
        let rate = rates(&agg, &Pricing::bundled(), now).usd_per_hour.unwrap();
        assert!((rate - want * 60.0).abs() < 1e-9, "{rate}");
    }

    #[test]
    fn the_gradient_prices_each_context_by_its_own_length() {
        let p = Pricing::bundled();
        let g = |ctx, cold| {
            gradient(
                &p,
                "claude-haiku-5-5",
                ctx,
                1_000,
                2.0,
                cold,
                CacheTtl::OneHour,
            )
            .unwrap()
        };
        let warm = g(200_000, false);
        assert!((warm.per_call - (0.01 + 0.0025)).abs() < 1e-12);
        assert!((warm.per_turn_at_100k - 2.0 * (0.001 + 0.0005)).abs() < 1e-12);
        assert!((g(200_000, true).per_call - (0.2 + 0.0025)).abs() < 1e-12);
        assert!((g(100_000, false).per_call - 0.0015).abs() < 1e-12);
    }
```

In `src/advisor/rules/mod.rs`, extend `a_miss_is_priced_at_the_model_and_ttl_that_wrote_it` and add `the_coach_prices_tokens_at_the_prompt_they_are_sent_in`, both in the diff below. Expected: compile errors on `estimate_all`, `at`, `prompt_tokens`. With the types in place but `at` always returning the first set, the tests fail on the amounts above 100,000.

- [ ] **Step 2: `src/metrics/cost.rs`.** This diff is against the base, so it also holds Task 2's `covers`.

```diff
+++ b/src/metrics/cost.rs
@@ -47,8 +47,72 @@ impl Price {
 }
 
+/// One model's row in the table. [`ModelPrice::at`] is the only way to a
+/// price, so every caller says how long the prompt is.
+#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
+pub struct ModelPrice {
+    #[serde(flatten)]
+    price: Price,
+    #[serde(default)]
+    long_prompt: Option<LongPrompt>,
+}
+
+/// The second set of prices of a model priced by prompt length.
+#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
+struct LongPrompt {
+    /// A request with more prompt tokens than this pays `price`.
+    above_prompt_tokens: u64,
+    #[serde(flatten)]
+    price: Price,
+}
+
+impl ModelPrice {
+    /// Whether a request with a prompt of `prompt_tokens` pays the second set.
+    pub fn is_long(&self, prompt_tokens: u64) -> bool {
+        self.long_prompt
+            .is_some_and(|l| prompt_tokens > l.above_prompt_tokens)
+    }
+
+    /// What a request with a prompt of `prompt_tokens` pays: input, cache
+    /// reads and cache writes together ([`Usage::total_input`]).
+    pub fn at(&self, prompt_tokens: u64) -> &Price {
+        match &self.long_prompt {
+            Some(l) if self.is_long(prompt_tokens) => &l.price,
+            _ => &self.price,
+        }
+    }
+}
+
+/// The usage of many requests to one model, the long-prompt ones apart.
+#[derive(Debug, Clone, Copy, Default)]
+struct Requests {
+    short: Usage,
+    long: Usage,
+}
+
+impl Requests {
+    fn add(&mut self, u: &Usage, price: Option<&ModelPrice>) {
+        let is_long = price.is_some_and(|p| p.is_long(u.total_input()));
+        let sum = if is_long {
+            &mut self.long
+        } else {
+            &mut self.short
+        };
+        sum.add(u);
+    }
+
+    fn total(&self) -> u64 {
+        self.short.total() + self.long.total()
+    }
+
+    fn cost(&self, price: &ModelPrice) -> f64 {
+        let long = price.long_prompt.map_or(0.0, |l| l.price.cost(&self.long));
+        price.price.cost(&self.short) + long
+    }
+}
+
 #[derive(Debug, Clone, Default, Deserialize)]
 struct PricingFile {
     #[serde(default)]
-    models: BTreeMap<String, Price>,
+    models: BTreeMap<String, ModelPrice>,
 }
 
@@ -56,5 +120,5 @@ struct PricingFile {
 #[derive(Debug, Clone, Default)]
 pub struct Pricing {
-    models: BTreeMap<String, Price>,
+    models: BTreeMap<String, ModelPrice>,
 }
 
@@ -95,19 +159,57 @@ impl Pricing {
     }
 
-    /// Longest model-id prefix match, so dated ids resolve to their family.
-    pub fn price(&self, model: &str) -> Option<&Price> {
+    /// The row of `model`: the longest id that [`covers`] it.
+    pub fn price(&self, model: &str) -> Option<&ModelPrice> {
         self.models
             .iter()
-            .filter(|(k, _)| model.starts_with(k.as_str()))
+            .filter(|(k, _)| covers(k, model))
             .max_by_key(|(k, _)| k.len())
             .map(|(_, p)| p)
     }
 
-    /// `None` for an unknown model: show tokens, not dollars.
+    /// The cost of one request. `None` for an unknown model: show tokens,
+    /// not dollars. Never pass a sum: the price can depend on the length of
+    /// each prompt ([`Pricing::estimate_all`]).
     pub fn estimate(&self, u: &Usage, model: &str) -> Option<f64> {
-        self.price(model).map(|p| p.cost(u))
+        self.price(model).map(|p| p.at(u.total_input()).cost(u))
+    }
+
+    /// The cost of several requests to `model`, each at the price of its
+    /// own prompt length.
+    pub fn estimate_all<'a>(
+        &self,
+        requests: impl IntoIterator<Item = &'a Usage>,
+        model: &str,
+    ) -> Option<f64> {
+        let price = self.price(model)?;
+        let mut sum = Requests::default();
+        for u in requests {
+            sum.add(u, Some(price));
+        }
+        Some(sum.cost(price))
     }
 }
 
+/// Whether the row `id` is for `model`: the same id, or that id with a date
+/// or a word after it (`-20251001`, `[1m]`). Another version number is
+/// another model, whose price nobody knows yet: `claude-fable-5` is not for
+/// `claude-fable-5-2`. An id that ends in no number (`my-proxy`) names no
+/// version and is for everything that starts with it.
+fn covers(id: &str, model: &str) -> bool {
+    let Some(rest) = model.strip_prefix(id) else {
+        return false;
+    };
+    if !id.ends_with(|c: char| c.is_ascii_digit()) {
+        return true;
+    }
+    let after = rest.strip_prefix(['-', '.']);
+    let digits = after
+        .unwrap_or(rest)
+        .bytes()
+        .take_while(u8::is_ascii_digit)
+        .count();
+    digits == 0 || (after.is_some() && digits >= 4)
+}
+
 /// Where a dollar figure comes from. The mark of a sum is the worst of its
 /// parts: `Ledger` prints bare, `Priced` and `Mixed` print `≈`, `Unpriced`
@@ -241,5 +343,5 @@ pub struct CostTracker {
     last_line_at_ms: Option<i64>,
     /// Usage (per model) of responses seen *after* the latest cost-state.
-    since: BTreeMap<String, Usage>,
+    since: BTreeMap<String, Requests>,
     /// Ids already attributed since the last cost-state (dedupe).
     seen: std::collections::HashSet<String>,
@@ -248,5 +350,5 @@ pub struct CostTracker {
     /// Usage (per model) of every response in the transcript, never
     /// cleared: what the lines are worth, the floor under any ledger.
-    all: BTreeMap<String, Usage>,
+    all: BTreeMap<String, Requests>,
     /// Ids counted in `all`.
     all_seen: std::collections::HashSet<String>,
@@ -287,6 +389,10 @@ impl CostTracker {
             Line::Assistant(a) => {
                 let u = Usage::from_api(&a.message.usage);
+                let price = self.pricing.price(&a.message.model);
                 if self.all_seen.insert(a.message.id.clone()) {
-                    self.all.entry(a.message.model.clone()).or_default().add(&u);
+                    self.all
+                        .entry(a.message.model.clone())
+                        .or_default()
+                        .add(&u, price);
                 }
                 if !self.seen.insert(a.message.id.clone()) {
@@ -296,6 +402,6 @@ impl CostTracker {
                     .entry(a.message.model.clone())
                     .or_default()
-                    .add(&u);
-                if self.pricing.price(&a.message.model).is_none() {
+                    .add(&u, price);
+                if price.is_none() {
                     self.unknown_model = true;
                 }
@@ -307,7 +413,11 @@ impl CostTracker {
     /// Estimated cost of everything since the last cost-state.
     fn since_usd(&self) -> f64 {
-        self.since
+        self.usd_of(&self.since)
+    }
+
+    fn usd_of(&self, by_model: &BTreeMap<String, Requests>) -> f64 {
+        by_model
             .iter()
-            .filter_map(|(m, u)| self.pricing.estimate(u, m))
+            .filter_map(|(m, r)| self.pricing.price(m).map(|p| r.cost(p)))
             .sum()
     }
@@ -315,8 +425,5 @@ impl CostTracker {
     /// Priced estimate of the whole transcript, ledger or not.
     fn all_usd(&self) -> f64 {
-        self.all
-            .iter()
-            .filter_map(|(m, u)| self.pricing.estimate(u, m))
-            .sum()
+        self.usd_of(&self.all)
     }
 
@@ -404,7 +511,7 @@ impl CostTracker {
             *out.entry(m.clone()).or_insert(0.0) += mu.cost_usd;
         }
-        for (m, u) in &self.since {
-            if let Some(e) = self.pricing.estimate(u, m) {
-                *out.entry(m.clone()).or_insert(0.0) += e;
+        for (m, r) in &self.since {
+            if let Some(p) = self.pricing.price(m) {
+                *out.entry(m.clone()).or_insert(0.0) += r.cost(p);
             }
         }
@@ -454,5 +561,5 @@ pub fn rates(agg: &Aggregate, pricing: &Pricing, now_ms: i64) -> Rates {
         tokens += t.usage.total_input();
         for m in &t.models {
-            if let Some(c) = pricing.estimate(&t.usage, m) {
+            if let Some(c) = pricing.estimate_all(agg.usages_of(t.number), m) {
                 usd += c / t.models.len() as f64;
                 priced = true;
@@ -522,10 +629,13 @@ pub fn gradient(
 ) -> Option<Gradient> {
     let p = pricing.price(model)?;
-    let read = if cold {
-        cache_write_price(p, ttl)
-    } else {
-        p.cache_read()
+    let per_call = |c: u64| {
+        let p = p.at(c);
+        let read = if cold {
+            cache_write_price(p, ttl)
+        } else {
+            p.cache_read()
+        };
+        (c as f64 * read + median_output as f64 * p.output) / 1e6
     };
-    let per_call = |c: u64| (c as f64 * read + median_output as f64 * p.output) / 1e6;
     let cpt = calls_per_turn.max(1.0);
     Some(Gradient {
```

Existing tests that read `price(..).unwrap().input` and the like get `.at(0)`.

- [ ] **Step 3: The calls behind a turn and an agent, and the single prices**

```diff
+++ b/src/advisor/rules/mod.rs
@@ -175,7 +175,10 @@ pub(crate) fn human_turns_since(state: &State, turn: usize) -> usize {
 }
 
-/// USD for `tokens` at the current model's price of `kind`.
+/// USD for `tokens` at the current model's price of `kind`, in prompts as
+/// long as the session's last one. `tokens` says nothing about that length:
+/// it can be the sum of several requests (A17: the prefix × calls per turn).
 pub(crate) fn usd(state: &State, tokens: u64, kind: PriceKind) -> Option<f64> {
-    let p = state.cost.pricing().price(state.model()?)?;
+    let prompt = state.agg.context_size();
+    let p = state.cost.pricing().price(state.model()?)?.at(prompt);
     let per_m = match kind {
         PriceKind::CacheRead => p.cache_read(),
@@ -195,5 +198,9 @@ pub(crate) fn usd(state: &State, tokens: u64, kind: PriceKind) -> Option<f64> {
 pub(crate) fn miss_usd(state: &State, m: &crate::requests::LocatedMiss) -> Option<f64> {
     let own = Some(m.model.as_str()).filter(|s| !s.is_empty() && !s.starts_with('<'));
-    let p = state.cost.pricing().price(own.or(state.model())?)?;
+    let p = state
+        .cost
+        .pricing()
+        .price(own.or(state.model())?)?
+        .at(m.prompt_tokens);
     if m.tokens_1h + m.tokens_5m == 0 {
         let per_m = match state.agg.observed_ttl {
@@ -341,4 +348,5 @@ mod tests {
             at: None,
             tokens: 1_000_000,
+            prompt_tokens: 1_000_000,
             tokens_1h: t1h,
             tokens_5m: t5m,
@@ -357,4 +365,29 @@ mod tests {
         assert!((own - 1.25).abs() < 1e-9, "{own}");
         assert_eq!(miss_usd(&state, &miss("no-such-model", 0, 1)), None);
+        // Haiku 5.5 pays by the whole prompt, not by the part it wrote.
+        let mut part = miss("claude-haiku-5-5", 0, 50_000);
+        part.tokens = 50_000;
+        part.prompt_tokens = 100_000;
+        let short = miss_usd(&state, &part).unwrap();
+        assert!((short - 0.00625).abs() < 1e-12, "{short}");
+        part.prompt_tokens = 100_001;
+        let long = miss_usd(&state, &part).unwrap();
+        assert!((long - 0.03125).abs() < 1e-12, "{long}");
+    }
+
+    #[test]
+    fn the_coach_prices_tokens_at_the_prompt_they_are_sent_in() {
+        let at = |context: u64| {
+            let mut s = State::new(crate::metrics::Pricing::bundled());
+            s.apply(&crate::transcript::Line::parse(&format!(
+                r#"{{"type":"assistant","timestamp":"2026-12-20T10:00:00Z","message":{{"id":"m","model":"claude-haiku-5-5","content":[],"usage":{{"cache_read_input_tokens":{context},"output_tokens":1}}}}}}"#
+            )).unwrap());
+            s
+        };
+        let read = |s: &State, tokens| usd(s, tokens, PriceKind::CacheRead).unwrap();
+        assert!((read(&at(100_000), 20_000) - 0.0002).abs() < 1e-12);
+        assert!((read(&at(100_001), 20_000) - 0.001).abs() < 1e-12);
+        // Six reads of a 50 000 prompt are no long prompt.
+        assert!((read(&at(50_000), 300_000) - 0.003).abs() < 1e-12);
     }
 
+++ b/src/agents.rs
@@ -232,4 +232,9 @@ impl Agent {
     }
 
+    /// The usage of each of its own calls, in order.
+    pub fn usages(&self) -> impl Iterator<Item = &Usage> {
+        self.calls.iter().map(|c| &c.usage)
+    }
+
     pub fn push(&mut self, line: &Line) {
         let at = match line {
+++ b/src/coach.rs
@@ -778,4 +778,5 @@ pub fn cache_light(state: &State) -> Light {
             .pricing()
             .price(state.model().unwrap_or(""))
+            .map(|p| p.at(rewrite))
             .map(|p| format!(" ≈{}", usd_short(rewrite as f64 * p.cache_write_5m() / 1e6)))
             .unwrap_or_default()
+++ b/src/metrics/usage.rs
@@ -478,4 +478,16 @@ impl Aggregate {
     }
 
+    /// The calls of turn `number`, in order (`calls` is ordered by turn).
+    pub fn calls_of(&self, number: usize) -> &[CallRecord] {
+        let start = self.calls.partition_point(|c| c.turn < number);
+        let end = self.calls.partition_point(|c| c.turn <= number);
+        &self.calls[start..end]
+    }
+
+    /// The usage of each call of turn `number`.
+    pub fn usages_of(&self, number: usize) -> impl Iterator<Item = &Usage> {
+        self.calls_of(number).iter().map(|c| &c.usage)
+    }
+
     /// Context size the model last saw (0 before any call).
     pub fn context_size(&self) -> u64 {
+++ b/src/requests.rs
@@ -174,4 +174,7 @@ pub struct LocatedMiss {
     /// The miss's cache write, in tokens.
     pub tokens: u64,
+    /// The whole prompt of the response that wrote them, which decides the
+    /// price on a model priced by prompt length.
+    pub prompt_tokens: u64,
     /// The part of `tokens` written at the 1-hour and 5-minute TTLs (both 0
     /// on a transcript too old to split them).
@@ -450,4 +453,5 @@ impl RequestChain {
                         at: a.timestamp.clone(),
                         tokens: cur.cache_creation,
+                        prompt_tokens: crate::metrics::Usage::from_api(usage).total_input(),
                         tokens_1h: usage.cache_creation.ephemeral_1h_input_tokens,
                         tokens_5m: usage.cache_creation.ephemeral_5m_input_tokens,
```

`src/ledger.rs` (`cost_at_100k_usd`, at 100,000), `src/agent_ledger.rs` (`cold_start_usd`) and `State::reread_tax` stop compiling too. Their change is in Task 4's diff; make it here.

- [ ] **Step 4:** add the Haiku tables and the `long_prompt` paragraph to `pricing.toml`, `make check`, commit `Cost: Haiku 5.5, each request at the price of its own prompt length (#94)`.

### Task 4: Turns and agents add up their requests

- [ ] **Step 1: Failing test** in `ui::state::tests`: `every_figure_of_a_haiku_session_prices_each_request_by_its_own_prompt` (in the diff). It puts fixture B on Haiku 5.5 and asserts that the tracker, the sum of `verdict::turn_costs`, the sum of the ledger rows and the re-read tax all equal the sum over the single requests. Expected: FAIL on the turns. (Tried: with `estimate(&t.usage, ..)` back in `turn_costs` the test fails.)

Add to `agent_ledger::tests`:

```rust
/// Two requests of 60 000 tokens: an agent's cost is not its sum's.
#[test]
fn an_agents_cost_is_the_sum_of_its_requests() {
    let mut s = State::new(crate::metrics::Pricing::bundled());
    let call = |id: &str| {
        crate::transcript::Line::parse(&format!(
            r#"{{"type":"assistant","timestamp":"2026-12-20T10:00:00Z","message":{{"id":"{id}","model":"claude-haiku-5-5","content":[],"usage":{{"cache_read_input_tokens":60000,"output_tokens":1000}}}}}}"#
        ))
        .unwrap()
    };
    let a = Agent::from_lines("x", crate::agents::Meta::default(), &[call("1"), call("2")]);
    s.agents.insert("x".into(), a);
    let want = 2.0 * (60_000.0 * 0.01 + 1_000.0 * 0.50) / 1e6;
    let got = row(&s, &s.agents["x"]).cost.usd;
    assert!((got - want).abs() < 1e-12, "{got}");
    assert!((s.agents_cost().unwrap().0 - want).abs() < 1e-12);
    // Before the fix both said 120 000 × $0.05 + 2 000 × $2.50 = $0.011.
}
```

- [ ] **Step 2: Implement**

```diff
+++ b/src/advisor/rules/token.rs
@@ -1149,7 +1149,7 @@ impl Rule for SubagentModel {
             .max_by_key(|a| a.usage.total())?;
         let pricing = state.cost.pricing();
-        let opus = pricing.estimate(&ag.usage, &ag.model).unwrap_or(0.0);
+        let opus = pricing.estimate_all(ag.usages(), &ag.model).unwrap_or(0.0);
         let sonnet = pricing
-            .estimate(&ag.usage, "claude-sonnet-5")
+            .estimate_all(ag.usages(), "claude-sonnet-5")
             .unwrap_or(0.0);
         // At $5/MTok input-equivalent.
@@ -2526,6 +2526,5 @@ mod tests {
         for id in ["0000000000000000a", "0000000000000000b"] {
             let mut a = mk(id);
-            a.usage.cache_read = 40_000;
-            a.usage.output = 500;
+            crate::advisor::rules::witness::spent(&mut a, 40_000, 500);
             cheap.agents.insert(id.into(), a);
         }
+++ b/src/advisor/rules/witness.rs
@@ -270,6 +270,5 @@ fn agent(id: &str, kind: &str) -> crate::agents::Agent {
 pub(crate) fn search_agent(id: &str, kind: &str, tools: &[(&str, usize)]) -> crate::agents::Agent {
     let mut a = agent(id, kind);
-    a.usage.cache_read = 400_000;
-    a.usage.output = 5_000;
+    spent(&mut a, 400_000, 5_000);
     for (t, n) in tools {
         a.tools_by_name.insert((*t).into(), *n);
@@ -302,9 +301,22 @@ pub(crate) fn notify(s: &mut State, id: &str, status: &str, result: &str) {
 pub(crate) fn costly_agent(id: &str) -> crate::agents::Agent {
     let mut a = agent(id, "Explore");
-    a.usage.cache_read = 1_500_000;
-    a.usage.output = 20_000;
+    spent(&mut a, 1_500_000, 20_000);
     a
 }
 
+/// `a` made one call that read and wrote this much.
+pub(crate) fn spent(a: &mut crate::agents::Agent, cache_read: u64, output: u64) {
+    a.usage = crate::metrics::Usage {
+        cache_read,
+        output,
+        ..Default::default()
+    };
+    a.calls = vec![crate::agents::AgentCall {
+        at_ms: None,
+        model: a.model.clone(),
+        usage: a.usage,
+    }];
+}
+
 /// Four costly agents that all returned: nothing wasted yet.
 pub(crate) fn a48_returned() -> State {
+++ b/src/agent_ledger.rs
@@ -320,5 +320,5 @@ fn row_with(state: &State, journal: &JournalWord, a: &Agent) -> AgentRow {
     let now = state.clock_ms();
     let pricing = state.cost.pricing();
-    let cost = match pricing.estimate(&a.usage, &a.model) {
+    let cost = match pricing.estimate_all(a.usages(), &a.model) {
         Some(usd) => Cost::priced(usd),
         None => Cost {
@@ -398,5 +398,8 @@ fn row_with(state: &State, journal: &JournalWord, a: &Agent) -> AgentRow {
     let cold_start_usd = if cold_start {
         first
-            .and_then(|c| pricing.price(&c.model).map(|p| (p, c)))
+            .and_then(|c| {
+                let p = pricing.price(&c.model)?;
+                Some((p.at(c.usage.total_input()), c))
+            })
             .map(|(p, c)| {
                 (c.usage.cache_write_5m as f64 * p.cache_write_5m()
@@ -1078,5 +1081,5 @@ mod tests {
         assert!(cold.cold_start);
         let p = crate::metrics::Pricing::bundled();
-        let expected = 50_000.0 * p.price("claude-opus-5").unwrap().cache_write_5m() / 1e6;
+        let expected = 50_000.0 * p.price("claude-opus-5").unwrap().at(0).cache_write_5m() / 1e6;
         assert!((cold.cold_start_usd - expected).abs() < 1e-12);
         assert_eq!(cold.waste, None);
+++ b/src/ledger.rs
@@ -125,5 +125,6 @@ pub fn rows(state: &State) -> Vec<Row> {
     let price = state
         .model()
-        .and_then(|m| state.cost.pricing().price(m).copied());
+        .and_then(|m| state.cost.pricing().price(m))
+        .map(|p| *p.at(100_000));
     state
         .agg
@@ -165,8 +166,8 @@ pub fn rows(state: &State) -> Vec<Row> {
                 .collect::<Vec<_>>()
                 .join(" ");
-            let cost_usd = t
-                .models
-                .first()
-                .and_then(|m| state.cost.pricing().estimate(&t.usage, m));
+            let cost_usd = t.models.first().and_then(|m| {
+                let calls = state.agg.usages_of(t.number);
+                state.cost.pricing().estimate_all(calls, m)
+            });
             Row {
                 turn: t.number,
@@ -277,4 +278,5 @@ mod tests {
             at: None,
             tokens: 30_000,
+            prompt_tokens: 1_000_000,
             tokens_1h: 0,
             tokens_5m: 0,
+++ b/src/team.rs
@@ -288,5 +288,8 @@ impl Teammate {
             .map(String::as_str)
             .unwrap_or(self.model.as_str());
-        self.cost.pricing().estimate(&t.usage, model).unwrap_or(0.0)
+        self.cost
+            .pricing()
+            .estimate_all(self.agg.usages_of(t.number), model)
+            .unwrap_or(0.0)
     }
 
+++ b/src/ui/panels/tokens.rs
@@ -215,5 +215,8 @@ impl Panel for Tokens {
                 .models
                 .iter()
-                .filter_map(|m| state.cost.pricing().estimate(&t.usage, m))
+                .filter_map(|m| {
+                    let calls = state.agg.usages_of(t.number);
+                    state.cost.pricing().estimate_all(calls, m)
+                })
                 .collect();
             if let Some(c) = priced.first() {
+++ b/src/ui/state.rs
@@ -2572,14 +2572,21 @@ impl State {
     pub fn reread_tax(&self, call: &crate::tools::Call) -> Option<(usize, f64)> {
         let at = call.finished_at?;
-        let rereads = self
-            .agg
-            .calls
-            .iter()
-            .filter(|c| c.at_ms.is_some_and(|t| t > at))
-            .count();
-        let price = self.cost.pricing().price(self.model()?)?.cache_read();
+        let price = self.cost.pricing().price(self.model()?)?;
+        let (mut short, mut long) = (0, 0);
+        for c in &self.agg.calls {
+            if c.at_ms.is_some_and(|t| t > at) {
+                if price.is_long(c.context()) {
+                    long += 1;
+                } else {
+                    short += 1;
+                }
+            }
+        }
+        let usd = |rereads: usize, p: &crate::metrics::Price| {
+            call.result_tokens_est as f64 * rereads as f64 * p.cache_read() / 1e6
+        };
         Some((
-            rereads,
-            call.result_tokens_est as f64 * rereads as f64 * price / 1e6,
+            short + long,
+            usd(short, price.at(0)) + usd(long, price.at(u64::MAX)),
         ))
     }
@@ -2788,5 +2795,5 @@ impl State {
         let mut any = false;
         for a in self.agents.values() {
-            if let Some(c) = pricing.estimate(&a.usage, &a.model) {
+            if let Some(c) = pricing.estimate_all(a.usages(), &a.model) {
                 usd += c;
                 any = true;
@@ -3058,4 +3065,50 @@ mod tests {
     }
 
+    /// Fixture `name` as if every response came from Haiku 5.5, and Claude
+    /// Code had written no ledger.
+    fn on_haiku(name: &str) -> State {
+        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
+        let text = std::fs::read_to_string(path.join(format!("{name}.jsonl"))).unwrap();
+        let mut s = State::new(Pricing::bundled());
+        for l in text.lines().filter(|l| !l.contains("\"cost-state\"")) {
+            let l = l.replace("claude-opus-5", "claude-haiku-5-5");
+            let l = l.replace("claude-sonnet-5", "claude-haiku-5-5");
+            s.apply(&crate::transcript::Line::parse(&l).unwrap());
+        }
+        s
+    }
+
+    #[test]
+    fn every_figure_of_a_haiku_session_prices_each_request_by_its_own_prompt() {
+        let s = on_haiku("session-b");
+        let row = s.cost.pricing().price("claude-haiku-5-5").unwrap();
+        let long = s.agg.calls.iter().filter(|c| c.context() > 100_000).count();
+        assert!(long > 0 && long < s.agg.calls.len(), "both sides: {long}");
+        let want: f64 = s
+            .agg
+            .calls
+            .iter()
+            .map(|c| row.at(c.context()).cost(&c.usage))
+            .sum();
+        assert!((s.cost.current().unwrap().usd - want).abs() < 1e-9);
+        let turns: f64 = crate::verdict::turn_costs(&s).iter().map(|t| t.1).sum();
+        assert!((turns - want).abs() < 1e-9, "{turns} {want}");
+        let rows: f64 = crate::ledger::rows(&s)
+            .iter()
+            .filter_map(|r| r.cost_usd)
+            .sum();
+        assert!((rows - want).abs() < 1e-9, "{rows} {want}");
+        // The re-read tax: each later call at that call's price.
+        let call = s.tools.top_ctx(1)[0];
+        let (n, usd) = s.reread_tax(call).unwrap();
+        let after = s.agg.calls.iter().filter(|c| c.at_ms > call.finished_at);
+        let want: f64 = after
+            .clone()
+            .map(|c| call.result_tokens_est as f64 * row.at(c.context()).cache_read() / 1e6)
+            .sum();
+        assert_eq!(n, after.count());
+        assert!((usd - want).abs() < 1e-9, "{usd} {want}");
+    }
+
     #[test]
     fn cache_clock_prefers_a_fresh_shim_sample_and_falls_back_marked_approx() {
+++ b/src/verdict.rs
@@ -1369,5 +1369,5 @@ pub fn agent_costs(state: &State) -> std::collections::BTreeMap<usize, f64> {
         let (Some(turn), Some(usd)) = (
             a.launched_turn,
-            state.cost.pricing().estimate(&a.usage, &a.model),
+            state.cost.pricing().estimate_all(a.usages(), &a.model),
         ) else {
             continue;
@@ -1402,5 +1402,9 @@ pub fn turn_costs(state: &State) -> Vec<(usize, f64)> {
         .filter(|t| t.api_calls > 0)
         .filter_map(|t| {
-            let own = state.cost.pricing().estimate(&t.usage, t.models.first()?)?;
+            let calls = state.agg.usages_of(t.number);
+            let own = state
+                .cost
+                .pricing()
+                .estimate_all(calls, t.models.first()?)?;
             Some((
                 t.number,
```

`witness::spent` is needed because those test agents had usage but no calls, which no real agent has.

- [ ] **Step 3:** no snapshot and no generated file may change here. `make check`, commit `Cost: turns and agents add up the price of each request (#94)`.

### Task 5: The window of Haiku 5.5

- [ ] **Step 1: Failing test:** in `overrides_and_learned_threshold` add the lines of this diff. Expected: FAIL, 200000 instead of 1000000.
- [ ] **Step 2: Implement**

```diff
+++ b/src/metrics/context.rs
@@ -9,6 +9,4 @@ use super::usage::{Aggregate, DropMark};
 pub fn default_window(model: Option<&str>) -> u64 {
     match model {
-        Some(m) if m.contains("haiku-4-5") => 200_000,
-        Some(m) if m.contains("haiku") => 200_000,
         Some(m) if m.contains("-3-") || m.contains("-4-5") || m.contains("-4-1") => 200_000,
         _ => 1_000_000,
@@ -281,4 +279,6 @@ mod tests {
         );
         assert_eq!(default_window(Some("claude-haiku-4-5-20251001")), 200_000);
+        assert_eq!(default_window(Some("claude-3-5-haiku-20241022")), 200_000);
+        assert_eq!(default_window(Some("claude-haiku-5-5")), 1_000_000);
         assert_eq!(default_window(Some("claude-opus-5")), 1_000_000);
         assert_eq!(default_window(None), 1_000_000);
```

Add to the comment of `default_window`: the size is the model's context window, as `context_window_size` on the status line (2.1.353: 1,000,000 for Haiku 5.5); the `effectiveWindow` of the debug log is the auto-compact window less the output reserve (from 2.1.334 `auto` can be 400,000 on a 1M model: 380,000), which is not this.

- [ ] **Step 3: Repeat the measurement.** Run a harness pane with `ANTHROPIC_MODEL=claude-haiku-5-5` and a `statusLine` command in its `config/settings.json` that saves its stdin. Expected: `"context_window_size":1000000`. Type `/autocompact`: it names the same window.
- [ ] **Step 4:** `make check`, commit `Context: Haiku 5.5 has a window of 1M, as in Claude Code (#94)`.

### Task 6: The checklist and the words

- [ ] **Step 1: Failing test** in `cost::tests`:

```rust
/// Prices move without a Claude Code release, so a person compares them
/// before each of ours; the table says when that was last done.
#[test]
fn the_release_checklist_compares_the_table_with_the_price_list() {
    const LIST: &str = "https://platform.claude.com/docs/en/about-claude/pricing";
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("CLAUDE.md")).unwrap();
    let from = text.find("Release checklist").expect("the checklist");
    let list = &text[from..from + text[from..].find("\n## ").unwrap()];
    let step = list.lines().find(|l| l.contains("`pricing.toml`")).expect("a step for the prices");
    assert!(step.contains(LIST) && step.contains("every_model_has_the_price_lists_prices"));
    let header: String = BUNDLED.lines().take_while(|l| l.starts_with('#')).collect();
    assert!(header.contains(LIST));
    let day = header.split("read on").nth(1).and_then(|s| s.split_whitespace().find(|w| w.starts_with("20")));
    assert!(day.is_some_and(|d| parse_ts_ms(&format!("{d}T00:00:00Z")).is_some()), "{header}");
}
```

It passes with Step 2's text and fails without it.

- [ ] **Step 2: `CLAUDE.md`,** a new step 4 in the release checklist; today's step 4 becomes 5:

> 4. Compare `pricing.toml` with the price list (https://platform.claude.com/docs/en/about-claude/pricing: "Model pricing" and "Long context pricing"), row by row, also when no model is new: prices change. Correct the table and the list in the test `every_model_has_the_price_lists_prices` (`src/metrics/cost.rs`), and put the day you read it in the table's header. A new model also needs a look at `default_window` (`src/metrics/context.rs`).

- [ ] **Step 3: `src/metrics/registry.rs`.** The caveat of `cost` gets: "Each request is priced by the length of its own prompt (Haiku 5.5 costs more above 100 k tokens); a model version without a row in the price table has no price." The caveat of `exceeds_200k_tokens` claims a higher price above 200 k tokens, which the list does not have. Replace that sentence with: "Not a price limit: at list price only Haiku 5.5 costs more for a long prompt, from 100 k tokens"; keep the half about `long_context_pct`.
- [ ] **Step 4: Regenerate:** `cargo run -- metrics --md > docs/metrics.md`, `cargo run -- metrics --readme README.md`, `make site`. The diff must hold only these sentences.
- [ ] **Step 5:** `make check && npm test`, commit `Docs: the release checklist compares the prices with the price list (#94)`.

---

## How each "Done when" line is proven

| Line | Proof |
|---|---|
| Every model above is priced with input, output, cache read and both cache writes | `every_model_has_the_price_lists_prices`: all five columns for all 21 models of the list; Haiku 5.5 at both lengths |
| One Haiku 5.5 request at exactly 100,000 and one above, cached tokens counted | `a_haiku_request_is_priced_by_the_length_of_its_whole_prompt`: 10,000 fresh and 90,000 cached tokens cost $0.0104; one more cached token, $0.05200005 |
| An unknown newer version has no price, a dated id has one | `a_new_version_has_no_price_until_it_has_a_row_and_a_dated_id_has_one` |
| The window of Haiku 5.5 is checked and `default_window` matches | the measurement above, repeated in Task 5, and `overrides_and_learned_threshold` |
| The release checklist includes the comparison | `the_release_checklist_compares_the_table_with_the_price_list` |

## Final checks

Under `caffeinate -s -i`: `make check`, `npm run typecheck`, `npm test`, `make check-contract`, `cargo build --release` (about 6 minutes), `make check-pane`.

In the real pane, with a build of the base beside it. Make the Haiku session in a temporary folder and do not commit it:

```
sed 's/claude-sonnet-5-5/claude-haiku-5-5/g' fixtures/session-r.jsonl > "$tmp/haiku.jsonl"
```

1. **Haiku 5.5 shows spend.** Open `Pane(tree, binary, 140, 50, "$tmp/haiku.jsonl")` from `scripts/pane_e2e.py` and click Overview. New build: `Spend  $0.53` and `147k of 1M`. Base: `No price for this model` and `147k of 200k`.
2. **The pane equals `cctop query`** on the same file (`summary`, `overview`, `dashboard`): $0.531783895 in full. The amount per hour depends on the clock, so compare that only with `CCTOP_FAKE_NOW` set the same on both sides.
3. **Unchanged models:** with `CCTOP_FAKE_NOW` fixed, `summary dashboard overview tools files agents advice coach events` on fixtures A to E, W and W-live are byte-identical between the two builds. Fixtures R, S and T differ, because they run on Sonnet 5.5.
4. `scripts/pane-fixtures.sh` with all its arguments leaves `git status` clean.

No new live-terminal check is needed: nothing under `plugin/` changes. If one is added anyway, it stays `Result: pending`.
