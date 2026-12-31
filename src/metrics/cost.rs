//! Dollar figures. Claude Code writes its own accounting (`cost-state`); cctop
//! prefers that and only estimates the calls made since it was written.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::agents::Agent;
use crate::transcript::{CacheTtl, CostState, Line, ModelUsage};

use super::usage::{Aggregate, Usage};

/// USD per million tokens for one model.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    #[serde(default)]
    pub cache_write_5m: Option<f64>,
    #[serde(default)]
    pub cache_write_1h: Option<f64>,
    #[serde(default)]
    pub cache_read: Option<f64>,
}

impl Price {
    pub fn cache_write_5m(&self) -> f64 {
        self.cache_write_5m.unwrap_or(self.input * 1.25)
    }
    pub fn cache_write_1h(&self) -> f64 {
        self.cache_write_1h.unwrap_or(self.input * 2.0)
    }
    pub fn cache_read(&self) -> f64 {
        self.cache_read.unwrap_or(self.input * 0.1)
    }

    /// Cost of `u` in USD.
    pub fn cost(&self, u: &Usage) -> f64 {
        (u.input as f64 * self.input
            + u.cache_write_5m as f64 * self.cache_write_5m()
            + u.cache_write_1h as f64 * self.cache_write_1h()
            + u.cache_read as f64 * self.cache_read()
            + u.output as f64 * self.output)
            / 1e6
    }
}

/// One model's row in the table. [`ModelPrice::at`] is the only way to a
/// price, so every caller says how long the prompt is.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct ModelPrice {
    #[serde(flatten)]
    price: Price,
    #[serde(default)]
    long_prompt: Option<LongPrompt>,
}

/// The second set of prices of a model priced by prompt length.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
struct LongPrompt {
    /// A request with more prompt tokens than this pays `price`.
    above_prompt_tokens: u64,
    #[serde(flatten)]
    price: Price,
}

impl ModelPrice {
    /// Whether a request with a prompt of `prompt_tokens` pays the second set.
    pub fn is_long(&self, prompt_tokens: u64) -> bool {
        self.long_prompt
            .is_some_and(|l| prompt_tokens > l.above_prompt_tokens)
    }

    /// What a request with a prompt of `prompt_tokens` pays: input, cache
    /// reads and cache writes together ([`Usage::total_input`]).
    pub fn at(&self, prompt_tokens: u64) -> &Price {
        match &self.long_prompt {
            Some(l) if self.is_long(prompt_tokens) => &l.price,
            _ => &self.price,
        }
    }
}

/// The usage of many requests to one model, the long-prompt ones apart.
#[derive(Debug, Clone, Copy, Default)]
struct Requests {
    short: Usage,
    long: Usage,
}

impl Requests {
    fn add(&mut self, u: &Usage, price: Option<&ModelPrice>) {
        let is_long = price.is_some_and(|p| p.is_long(u.total_input()));
        let sum = if is_long {
            &mut self.long
        } else {
            &mut self.short
        };
        sum.add(u);
    }

    fn total(&self) -> u64 {
        self.short.total() + self.long.total()
    }

    fn cost(&self, price: &ModelPrice) -> f64 {
        let long = price.long_prompt.map_or(0.0, |l| l.price.cost(&self.long));
        price.price.cost(&self.short) + long
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
struct PricingFile {
    #[serde(default)]
    models: BTreeMap<String, ModelPrice>,
}

/// Price table, bundled defaults merged with the user's overrides.
#[derive(Debug, Clone, Default)]
pub struct Pricing {
    models: BTreeMap<String, ModelPrice>,
}

const BUNDLED: &str = include_str!("../../pricing.toml");

impl Pricing {
    pub fn bundled() -> Pricing {
        let f: PricingFile = toml::from_str(BUNDLED).expect("bundled pricing.toml is valid");
        Pricing { models: f.models }
    }

    /// Bundled prices with `~/.config/cctop/pricing.toml` merged on top.
    pub fn load() -> Pricing {
        let mut p = Pricing::bundled();
        if let Some(home) = std::env::var_os("HOME") {
            let path = Path::new(&home).join(".config/cctop/pricing.toml");
            if let Ok(text) = std::fs::read_to_string(path) {
                p.merge_toml(&text);
            }
        }
        p
    }

    pub fn merge_toml(&mut self, text: &str) {
        if let Ok(f) = toml::from_str::<PricingFile>(text) {
            self.models.extend(f.models);
        }
    }

    /// A short stable digest of the table (FNV-1a over its rows), so a
    /// cost read at other prices can be told apart.
    pub fn fingerprint(&self) -> String {
        let text = format!("{:?}", self.models);
        let h = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
        format!("{h:016x}")
    }

    /// The row of `model`: the longest id that [`covers`] it.
    pub fn price(&self, model: &str) -> Option<&ModelPrice> {
        self.models
            .iter()
            .filter(|(k, _)| covers(k, model))
            .max_by_key(|(k, _)| k.len())
            .map(|(_, p)| p)
    }

    /// The cost of one request. `None` for an unknown model: show tokens,
    /// not dollars. Never pass a sum: the price can depend on the length of
    /// each prompt ([`Pricing::estimate_all`]).
    pub fn estimate(&self, u: &Usage, model: &str) -> Option<f64> {
        self.price(model).map(|p| p.at(u.total_input()).cost(u))
    }

    /// The cost of several requests to `model`, each at the price of its
    /// own prompt length.
    pub fn estimate_all<'a>(
        &self,
        requests: impl IntoIterator<Item = &'a Usage>,
        model: &str,
    ) -> Option<f64> {
        let price = self.price(model)?;
        let mut sum = Requests::default();
        for u in requests {
            sum.add(u, Some(price));
        }
        Some(sum.cost(price))
    }
}

/// What the session's last turn cost, and what a turn like it would cost right
/// after `/clear` (an estimate): the one place both come from, so the coach's
/// chart, its sentences and every other surface name the same saving.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FreshTurn {
    pub turn: usize,
    /// USD of the last turn, its helpers included.
    pub last: f64,
    /// USD of the same turn on a small context.
    pub fresh: f64,
}

impl FreshTurn {
    pub fn saving(&self) -> f64 {
        (self.last - self.fresh).max(0.0)
    }

    /// Whether the saving is worth a word: 5 cents and a tenth of the turn.
    pub fn worth_showing(&self) -> bool {
        self.saving() >= 0.05 && self.saving() >= self.last * 0.10
    }
}

/// The last turn again, started at `fresh_ctx` tokens of context. `calls` are
/// its own, in order; `last` is what it cost, its helpers included. Every
/// call reads as much less from the cache as the context was longer when the
/// turn began (never less than the fresh context: after a compaction in the
/// turn a call was short already), and pays the price of its own new length;
/// what it wrote, sent and answered, and its helpers, stay. `None` without a call or a price.
pub fn fresh_turn(
    p: &Pricing,
    model: &str,
    turn: usize,
    calls: &[Usage],
    last: f64,
    fresh_ctx: u64,
) -> Option<FreshTurn> {
    let short = shortened(calls, fresh_ctx)?;
    let own = p.estimate_all(calls, model)?;
    let saving = (own - p.estimate_all(&short, model)?).max(0.0);
    Some(FreshTurn {
        turn,
        last,
        fresh: (last - saving).max(0.0),
    })
}

/// Input tokens of a turn's calls, and of the same calls started at
/// `fresh_ctx` ([`fresh_turn`]); `None` without a call.
pub fn fresh_tokens(calls: &[Usage], fresh_ctx: u64) -> Option<(u64, u64)> {
    let short = shortened(calls, fresh_ctx)?;
    let sum = |calls: &[Usage]| calls.iter().map(Usage::total_input).sum();
    Some((sum(calls), sum(&short)))
}

/// The calls of a turn that starts at `fresh_ctx` tokens of context.
fn shortened(calls: &[Usage], fresh_ctx: u64) -> Option<Vec<Usage>> {
    // A call that names no input (a line without usage) says nothing.
    let start = calls.iter().map(Usage::total_input).find(|n| *n > 0);
    let less = match calls {
        [] => return None,
        _ => start.unwrap_or(0).saturating_sub(fresh_ctx),
    };
    let short = calls
        .iter()
        .map(|u| Usage {
            cache_read: u
                .cache_read
                .saturating_sub(less)
                .max(u.cache_read.min(fresh_ctx)),
            ..*u
        })
        .collect();
    Some(short)
}

/// Whether the row `id` is for `model`: the same id, or that id with a date
/// or a word after it (`-20251001`, `[1m]`). Another version number is
/// another model, whose price nobody knows yet: `claude-fable-5` is not for
/// `claude-fable-5-2`. An id that ends in no number (`my-proxy`) names no
/// version and is for everything that starts with it.
pub(crate) fn covers(id: &str, model: &str) -> bool {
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

/// Where a dollar figure comes from. The mark of a sum is the worst of its
/// parts: `Ledger` prints bare, `Priced` and `Mixed` print `≈`, `Unpriced`
/// prints `—` and the token count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Claude Code's own `cost-state` (main, subagents and the calls no
    /// transcript shows, up to the moment it was written).
    Ledger,
    /// cctop's estimate: usage × `pricing.toml`.
    Priced,
    /// A ledger plus priced calls after it.
    Mixed,
    /// Usage on a model the price table does not know: no dollars.
    Unpriced,
}

impl Source {
    /// The source of a sum of two figures.
    pub fn plus(self, other: Source) -> Source {
        use Source::*;
        match (self, other) {
            (Unpriced, _) | (_, Unpriced) => Unpriced,
            (Ledger, Ledger) => Ledger,
            (Priced, Priced) => Priced,
            _ => Mixed,
        }
    }
}

/// Cost figure with provenance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cost {
    pub usd: f64,
    /// True when any part of the figure is cctop's own estimate rather than
    /// Claude Code's `cost-state`.
    pub approx: bool,
    pub source: Source,
}

impl Cost {
    pub fn ledger(usd: f64) -> Cost {
        Cost {
            usd,
            approx: false,
            source: Source::Ledger,
        }
    }

    pub fn priced(usd: f64) -> Cost {
        Cost {
            usd,
            approx: true,
            source: Source::Priced,
        }
    }

    /// `self + other`, the source the worst of the two.
    pub fn plus(self, other: Cost) -> Cost {
        Cost {
            usd: self.usd + other.usd,
            approx: self.approx || other.approx,
            source: self.source.plus(other.source),
        }
    }
}

/// Claude Code's own accounting for one transcript: the latest `cost-state`
/// of every process that wrote one, keyed by its `startTime`. A `--resume`
/// beside the live session or a bridge appends a second process's running
/// total to the same file, so the last line alone can be a fraction of the
/// session — or `$0`, from a process that did nothing
/// (`harness_facts::cost_state::PER_PROCESS`).
#[derive(Debug, Clone, Default)]
pub struct Ledger {
    by_process: BTreeMap<Option<i64>, CostState>,
}

impl Ledger {
    pub fn push(&mut self, c: &CostState) {
        self.by_process.insert(c.start_time, c.clone());
    }

    pub fn is_empty(&self) -> bool {
        self.by_process.is_empty()
    }

    /// Processes that wrote a ledger.
    pub fn processes(&self) -> usize {
        self.by_process.len()
    }

    /// `totalCostUSD` summed over the processes.
    pub fn total_usd(&self) -> f64 {
        self.by_process.values().map(|c| c.total_cost_usd).sum()
    }

    /// `None` without a ledger.
    pub fn usd(&self) -> Option<f64> {
        (!self.is_empty()).then(|| self.total_usd())
    }

    /// Every process's `modelUsage`, in process order.
    pub fn model_usage(&self) -> impl Iterator<Item = (&String, &ModelUsage)> {
        self.by_process.values().flat_map(|c| c.model_usage.iter())
    }
}

/// A ledger below this share of what the transcript's own lines are worth
/// is missing a process (its ledger is still to come) and must not present
/// a confident figure: the priced estimate stands in, marked `≈`. Fixture
/// A's estimate is within 5 % of its ledger; the real gaps were 4× and ∞.
const LEDGER_COVERS: f64 = 1.10;

/// Running cost over a transcript: authoritative up to the last `cost-state`,
/// estimated after it.
#[derive(Debug, Clone, Default)]
pub struct CostTracker {
    pricing: Pricing,
    /// Latest `cost-state` line seen — one process's counters (retries,
    /// durations). The money is in `ledger`.
    pub authoritative: Option<CostState>,
    /// The latest `cost-state` per process.
    pub ledger: Ledger,
    /// The ledger's moment: the last line timestamp seen before the latest
    /// `cost-state` (the line itself carries none; it is written at session
    /// end or on a bridge, 1–5 lines after the last timestamped one).
    pub authoritative_at_ms: Option<i64>,
    /// Timestamp of the last timestamped line pushed.
    last_line_at_ms: Option<i64>,
    /// Usage (per model) of responses seen *after* the latest cost-state.
    since: BTreeMap<String, Requests>,
    /// Ids already attributed since the last cost-state (dedupe).
    seen: std::collections::HashSet<String>,
    /// True if any model since the last cost-state has no price.
    unknown_model: bool,
    /// Usage (per model) of every response in the transcript, never
    /// cleared: what the lines are worth, the floor under any ledger.
    all: BTreeMap<String, Requests>,
    /// Ids counted in `all`.
    all_seen: std::collections::HashSet<String>,
}

impl CostTracker {
    pub fn new(pricing: Pricing) -> CostTracker {
        CostTracker {
            pricing,
            ..Default::default()
        }
    }

    pub fn pricing(&self) -> &Pricing {
        &self.pricing
    }

    pub fn push(&mut self, line: &Line) {
        let at = match line {
            Line::User(u) => u.timestamp.as_deref(),
            Line::Assistant(a) => a.timestamp.as_deref(),
            Line::System(s) => s.timestamp.as_deref(),
            _ => None,
        }
        .and_then(parse_ts_ms);
        if let Some(at) = at {
            self.last_line_at_ms = Some(self.last_line_at_ms.map_or(at, |m| m.max(at)));
        }
        match line {
            Line::CostState(c) => {
                self.authoritative = Some(c.clone());
                self.ledger.push(c);
                self.authoritative_at_ms = self.last_line_at_ms;
                self.since.clear();
                self.seen.clear();
                self.unknown_model = false;
            }
            Line::Assistant(a) => {
                let u = Usage::from_api(&a.message.usage);
                let price = self.pricing.price(&a.message.model);
                if self.all_seen.insert(a.message.id.clone()) {
                    self.all
                        .entry(a.message.model.clone())
                        .or_default()
                        .add(&u, price);
                }
                if !self.seen.insert(a.message.id.clone()) {
                    return;
                }
                self.since
                    .entry(a.message.model.clone())
                    .or_default()
                    .add(&u, price);
                if price.is_none() {
                    self.unknown_model = true;
                }
            }
            _ => {}
        }
    }

    /// Estimated cost of everything since the last cost-state.
    fn since_usd(&self) -> f64 {
        self.usd_of(&self.since)
    }

    fn usd_of(&self, by_model: &BTreeMap<String, Requests>) -> f64 {
        by_model
            .iter()
            .filter_map(|(m, r)| self.pricing.price(m).map(|p| r.cost(p)))
            .sum()
    }

    /// Priced estimate of the whole transcript, ledger or not.
    fn all_usd(&self) -> f64 {
        self.usd_of(&self.all)
    }

    /// Best current figure for the main transcript: every process's ledger
    /// plus what came after the last one. A ledger that covers less than
    /// the transcript's own lines are worth (`LEDGER_COVERS`) is another
    /// process's, and the estimate stands in until this one's arrives —
    /// two readers of one file never disagree by a process. `None` when
    /// there is no cost-state and no priceable model at all.
    pub fn current(&self) -> Option<Cost> {
        let since = self.since_usd();
        let any_since = self.since.values().any(|u| u.total() > 0);
        match self.ledger.usd() {
            Some(ledgered) => {
                let mut c = Cost::ledger(ledgered);
                if any_since {
                    c = c.plus(Cost::priced(since));
                }
                let all = self.all_usd();
                if all > c.usd * LEDGER_COVERS {
                    return Some(Cost::priced(all));
                }
                Some(c)
            }
            None if any_since && !self.unknown_model => Some(Cost::priced(since)),
            None if any_since => Some(Cost::priced(since)).filter(|c| c.usd > 0.0),
            None => None,
        }
    }

    /// The priced main-transcript responses after the ledger (all of them
    /// without one); `None` when there are none.
    pub fn since(&self) -> Option<Cost> {
        let any = self.since.values().any(|u| u.total() > 0);
        any.then(|| Cost::priced(self.since_usd()))
    }

    /// The priced calls of the agents after the ledger's moment. The
    /// ledger already holds the agents' calls up to that moment
    /// (`harness_facts::cost_state`), so a call counts only when its own
    /// line timestamp is later; with no ledger every agent call counts. A
    /// call on a model the table does not know adds nothing; `None` when
    /// nothing was priced.
    pub fn agents_after<'a>(&self, agents: impl IntoIterator<Item = &'a Agent>) -> Option<Cost> {
        let mut usd = 0.0;
        let mut any = false;
        for a in agents {
            for c in &a.calls {
                let after = match (self.authoritative_at_ms, c.at_ms) {
                    (None, _) => true,
                    (Some(moment), Some(at)) => at > moment,
                    (Some(_), None) => false,
                };
                if !after {
                    continue;
                }
                if let Some(c) = self.pricing.estimate(&c.usage, &c.model) {
                    usd += c;
                    any = true;
                }
            }
        }
        any.then(|| Cost::priced(usd))
    }

    /// The session's whole spend: `current()` plus `agents_after` plus the
    /// team's part (`team::Team::cost`: each teammate's own ledger and
    /// priced tail, a second ledger that never overlaps this one). With no
    /// agents and no team this is `current()` exactly.
    pub fn combined<'a>(
        &self,
        agents: impl IntoIterator<Item = &'a Agent>,
        team: Option<Cost>,
    ) -> Option<Cost> {
        [self.current(), self.agents_after(agents), team]
            .into_iter()
            .flatten()
            .reduce(Cost::plus)
    }

    /// Per-model breakdown: every process's `modelUsage` cost plus estimates.
    pub fn by_model(&self) -> BTreeMap<String, f64> {
        let mut out = BTreeMap::new();
        for (m, mu) in self.ledger.model_usage() {
            *out.entry(m.clone()).or_insert(0.0) += mu.cost_usd;
        }
        for (m, r) in &self.since {
            if let Some(p) = self.pricing.price(m) {
                *out.entry(m.clone()).or_insert(0.0) += r.cost(p);
            }
        }
        out
    }
}

/// Trailing-window rates from turn timestamps.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rates {
    /// USD per hour over the trailing window (`None` without prices).
    pub usd_per_hour: Option<f64>,
    /// Input tokens per minute over the trailing window.
    pub input_tokens_per_min: f64,
    /// Window actually covered, minutes (≤ 15).
    pub window_min: f64,
}

/// Burn rate over the trailing 15 minutes ending at `now`: turns whose last
/// activity falls in the window. Cost = window cost × (60 / window minutes).
pub fn rates(agg: &Aggregate, pricing: &Pricing, now_ms: i64) -> Rates {
    const WINDOW_MS: i64 = 15 * 60 * 1000;
    let mut usd = 0.0;
    let mut priced = false;
    let mut tokens: u64 = 0;
    let mut earliest = now_ms;
    for t in &agg.turns {
        // A turn counts if its last activity falls in the window.
        let Some(at) = t
            .last_at
            .as_deref()
            .or(t.started_at.as_deref())
            .and_then(parse_ts_ms)
        else {
            continue;
        };
        if at < now_ms - WINDOW_MS || at > now_ms {
            continue;
        }
        let started = t
            .started_at
            .as_deref()
            .and_then(parse_ts_ms)
            .unwrap_or(at)
            .max(now_ms - WINDOW_MS);
        earliest = earliest.min(started);
        tokens += t.usage.total_input();
        for m in &t.models {
            if let Some(c) = pricing.estimate_all(agg.usages_of(t.number), m) {
                usd += c / t.models.len() as f64;
                priced = true;
            }
        }
    }
    let window_min = ((now_ms - earliest).max(60_000) as f64 / 60_000.0).min(15.0);
    Rates {
        usd_per_hour: priced.then_some(usd / window_min * 60.0),
        input_tokens_per_min: tokens as f64 / window_min,
        window_min,
    }
}

/// `2026-08-27T09:25:06.911Z` → epoch milliseconds. Only the ISO-8601 UTC
/// form Claude Code writes is accepted.
pub fn parse_ts_ms(s: &str) -> Option<i64> {
    let s = s.strip_suffix('Z')?;
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-').map(|x| x.parse::<i64>());
    let (y, mo, da) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let (hms, frac) = time.split_once('.').unwrap_or((time, "0"));
    let mut t = hms.split(':').map(|x| x.parse::<i64>());
    let (h, mi, se) = (t.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
    let ms: i64 = format!("{:0<3}", frac).get(..3)?.parse().ok()?;
    // Days from civil (Howard Hinnant's algorithm).
    let (y, mo) = if mo <= 2 {
        (y - 1, mo + 9)
    } else {
        (y, mo - 3)
    };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * mo + 2) / 5 + da - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some((((days * 24 + h) * 60 + mi) * 60 + se) * 1000 + ms)
}

/// What continuing costs at the current context: the price of one call and
/// of one turn, now and at 100 k.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gradient {
    /// One call at the current context, warm: `ctx × cache read + median
    /// output × output price`; cold: the context at the cache-write price.
    pub per_call: f64,
    /// `per_call × p50 calls per turn`.
    pub per_turn: f64,
    /// The same turn at 100 k of context.
    pub per_turn_at_100k: f64,
    pub next_30_calls: f64,
    /// The session's own p50 calls per turn (turns with ≥ 1 call), floor 1.
    pub calls_per_turn: f64,
    /// Priced at the cache-write price: the cache is cold (or was flipped).
    pub cold: bool,
}

/// The cost gradient for `model` at `ctx` tokens of context.
pub fn gradient(
    pricing: &Pricing,
    model: &str,
    ctx: u64,
    median_output: u64,
    calls_per_turn: f64,
    cold: bool,
    ttl: CacheTtl,
) -> Option<Gradient> {
    let p = pricing.price(model)?;
    let per_call = |c: u64| {
        let p = p.at(c);
        let read = if cold {
            cache_write_price(p, ttl)
        } else {
            p.cache_read()
        };
        (c as f64 * read + median_output as f64 * p.output) / 1e6
    };
    let cpt = calls_per_turn.max(1.0);
    Some(Gradient {
        per_call: per_call(ctx),
        per_turn: per_call(ctx) * cpt,
        per_turn_at_100k: per_call(100_000) * cpt,
        next_30_calls: per_call(ctx) * 30.0,
        calls_per_turn: cpt,
        cold,
    })
}

/// Median of the API calls per turn over turns that made a call.
pub fn p50_calls_per_turn(agg: &Aggregate) -> f64 {
    let mut v: Vec<usize> = agg
        .turns
        .iter()
        .filter(|t| t.api_calls > 0)
        .map(|t| t.api_calls)
        .collect();
    if v.is_empty() {
        return 1.0;
    }
    v.sort_unstable();
    v[v.len() / 2] as f64
}

/// Median output tokens per API call.
pub fn median_output(agg: &Aggregate) -> u64 {
    let mut v: Vec<u64> = agg.calls.iter().map(|c| c.usage.output).collect();
    if v.is_empty() {
        return 0;
    }
    v.sort_unstable();
    v[v.len() / 2]
}

/// `/usage`'s limit weight of one call: `(cached + uncached×10 +
/// cacheCreate×12.5 + output×50) × tier`.
pub fn limit_weight(u: &Usage, model: &str) -> f64 {
    use crate::harness_facts::usage_weight as w;
    (u.cache_read as f64
        + u.input as f64 * w::UNCACHED
        + u.cache_write() as f64 * w::CACHE_CREATE
        + u.output as f64 * w::OUTPUT)
        * w::tier(model)
}

/// `/usage`'s five behaviour flags over this session's calls, as shares
/// of the weighted usage; Claude Code shows a flag at ≥ 10 %.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BehaviourFlags {
    /// Share of weight in requests with > 100 k uncached tokens.
    pub cache_miss_pct: f64,
    pub cache_miss_count: usize,
    /// Share of weight in requests at > 150 k context.
    pub long_context_pct: f64,
    pub long_context_count: usize,
    /// Share of weight spent by subagents.
    pub subagent_pct: f64,
    /// ≥ 4 sessions were live at once.
    pub high_parallel: bool,
    /// The session has been active for ≥ 8 h.
    pub cron: bool,
    pub total_weight: f64,
}

impl BehaviourFlags {
    pub fn compute(
        agg: &Aggregate,
        agent_weight: f64,
        live_sessions: usize,
        active_ms: i64,
    ) -> BehaviourFlags {
        let mut f = BehaviourFlags::default();
        let mut miss = 0.0;
        let mut long = 0.0;
        for c in &agg.calls {
            let w = limit_weight(&c.usage, &c.model);
            f.total_weight += w;
            if c.usage.input > 100_000 {
                miss += w;
                f.cache_miss_count += 1;
            }
            if c.context() > 150_000 {
                long += w;
                f.long_context_count += 1;
            }
        }
        let total = f.total_weight + agent_weight;
        if total > 0.0 {
            f.cache_miss_pct = miss / total * 100.0;
            f.long_context_pct = long / total * 100.0;
            f.subagent_pct = agent_weight / total * 100.0;
        }
        f.high_parallel = live_sessions >= 4;
        f.cron = active_ms >= 8 * 3_600_000;
        f
    }

    /// Claude Code's own tip lines, for the flags at ≥ 10 %.
    pub fn tips(&self) -> Vec<String> {
        let mut out = Vec::new();
        let pct = |p: f64| p.round() as u64;
        if self.cache_miss_pct >= 10.0 {
            out.push(format!(
                "{}% of your usage hit a >100k-token cache miss",
                pct(self.cache_miss_pct)
            ));
        }
        if self.long_context_pct >= 10.0 {
            out.push(format!(
                "{}% of your usage was at >150k context",
                pct(self.long_context_pct)
            ));
        }
        if self.subagent_pct >= 10.0 {
            out.push(format!(
                "{}% of your usage came from subagent-heavy sessions",
                pct(self.subagent_pct)
            ));
        }
        if self.high_parallel {
            out.push("usage while 4+ sessions ran in parallel".to_string());
        }
        if self.cron {
            out.push("usage from a session active for 8+ hours".to_string());
        }
        out
    }
}

/// Epoch milliseconds → the ISO-8601 UTC form Claude Code writes
/// (`2026-08-27T09:25:06.911Z`); the inverse of [`parse_ts_ms`].
pub fn format_ts_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    // Civil from days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60
    )
}

/// Price to use for a cache write of a given TTL (helper for callers that
/// price a single call).
pub fn cache_write_price(p: &Price, ttl: CacheTtl) -> f64 {
    match ttl {
        CacheTtl::FiveMinutes => p.cache_write_5m(),
        CacheTtl::OneHour => p.cache_write_1h(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::parse_file;

    fn fixture() -> Vec<Line> {
        parse_file(Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-a.jsonl")).unwrap()
    }

    #[test]
    fn estimate_matches_cost_state_within_five_percent() {
        let lines = fixture();
        let pricing = Pricing::bundled();
        let cs = lines
            .iter()
            .find_map(|l| match l {
                Line::CostState(c) => Some(c),
                _ => None,
            })
            .unwrap();
        // Recompute from Claude Code's own per-model token counts: the price
        // table must reproduce its dollar figure.
        let mut total = 0.0;
        for (model, mu) in &cs.model_usage {
            let u = Usage {
                input: mu.input_tokens,
                cache_write_1h: mu.cache_creation_input_tokens,
                cache_read: mu.cache_read_input_tokens,
                output: mu.output_tokens,
                ..Default::default()
            };
            total += pricing.estimate(&u, model).unwrap();
        }
        let rel = (total - cs.total_cost_usd).abs() / cs.total_cost_usd;
        assert!(
            rel < 0.01,
            "estimate {total} vs {} ({rel:.3})",
            cs.total_cost_usd
        );
        // And from the deduplicated transcript usage itself (the cost-state was
        // written before the last few responses, so allow 5 %).
        let agg = Aggregate::from_lines(&lines);
        let from_lines = pricing.estimate(&agg.total, "claude-sonnet-5").unwrap();
        let rel = (from_lines - cs.total_cost_usd).abs() / cs.total_cost_usd;
        assert!(
            rel < 0.05,
            "from lines {from_lines} vs {} ({rel:.3})",
            cs.total_cost_usd
        );
    }

    #[test]
    fn ttl_selects_write_price() {
        let p = Pricing::bundled();
        let sonnet = p.price("claude-sonnet-5").unwrap().at(0);
        assert_eq!(sonnet.cache_write_5m(), 2.5);
        assert_eq!(sonnet.cache_write_1h(), 4.0);
        assert_eq!(sonnet.cache_read(), 0.2);
        assert_eq!(cache_write_price(sonnet, CacheTtl::FiveMinutes), 2.5);
        assert_eq!(cache_write_price(sonnet, CacheTtl::OneHour), 4.0);
        let five = Usage {
            cache_write_5m: 1_000_000,
            ..Default::default()
        };
        let hour = Usage {
            cache_write_1h: 1_000_000,
            ..Default::default()
        };
        assert_eq!(p.estimate(&five, "claude-sonnet-5"), Some(2.5));
        assert_eq!(p.estimate(&hour, "claude-sonnet-5"), Some(4.0));
        // Explicit override in the table wins over the multiplier.
        assert_eq!(
            p.price("claude-fable-5-1").unwrap().at(0).cache_read(),
            0.25
        );
    }

    #[test]
    fn unknown_model_is_none_and_prefix_match_works() {
        let p = Pricing::bundled();
        assert!(p.price("claude-mystery-9").is_none());
        assert_eq!(p.estimate(&Usage::default(), "claude-mystery-9"), None);
        assert_eq!(
            p.price("claude-haiku-4-5-20251001").unwrap().at(0).input,
            1.0
        );
        assert_eq!(p.price("claude-opus-5").unwrap().at(0).output, 25.0);
    }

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
    /// 2026-12-30: every row of "Model pricing", in its order.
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
            ("claude-opus-5-6",   0, [4.0, 5.0, 8.0, 0.20, 20.0]),
            ("claude-opus-5-5",   0, [4.0, 5.0, 8.0, 0.20, 20.0]),
            ("claude-opus-5",     0, [5.0, 6.25, 10.0, 0.50, 25.0]),
            ("claude-opus-4-8",   0, [5.0, 6.25, 10.0, 0.50, 25.0]),
            ("claude-opus-4-7",   0, [5.0, 6.25, 10.0, 0.50, 25.0]),
            ("claude-opus-4-6",   0, [5.0, 6.25, 10.0, 0.50, 25.0]),
            ("claude-opus-4-5",   0, [5.0, 6.25, 10.0, 0.50, 25.0]),
            ("claude-opus-4-1",   0, [15.0, 18.75, 30.0, 1.50, 75.0]),
            ("claude-opus-4",     0, [15.0, 18.75, 30.0, 1.50, 75.0]),
            ("claude-sonnet-5-6", 0, [2.0, 2.50, 4.0, 0.10, 10.0]),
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

    /// Prices move without a Claude Code release, so a person compares them
    /// before each of ours; the table says when that was last done.
    #[test]
    fn the_release_checklist_compares_the_table_with_the_price_list() {
        const LIST: &str = "https://platform.claude.com/docs/en/about-claude/pricing";
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(root.join("CLAUDE.md")).unwrap();
        let from = text.find("Release checklist").expect("the checklist");
        let list = &text[from..from + text[from..].find("\n## ").unwrap()];
        let step = list
            .lines()
            .find(|l| l.contains("`pricing.toml`"))
            .expect("a step for the prices");
        assert!(step.contains(LIST) && step.contains("every_model_has_the_price_lists_prices"));
        let header: String = BUNDLED.lines().take_while(|l| l.starts_with('#')).collect();
        assert!(header.contains(LIST));
        let day = header
            .split("read on")
            .nth(1)
            .and_then(|s| s.split_whitespace().find(|w| w.starts_with("20")));
        assert!(
            day.is_some_and(|d| parse_ts_ms(&format!("{d}T00:00:00Z")).is_some()),
            "{header}"
        );
    }

    #[test]
    fn a_new_version_has_no_price_until_it_has_a_row_and_a_dated_id_has_one() {
        let p = Pricing::bundled();
        for id in [
            "claude-fable-5-3",
            "claude-fable-5-3-20270101",
            "claude-opus-5-9",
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

    #[test]
    fn a_point_five_model_has_its_own_row_not_its_prefix() {
        // "claude-opus-5-5" starts with "claude-opus-5", which is another
        // model at another price.
        let p = Pricing::bundled();
        let opus = p.price("claude-opus-5-5").unwrap().at(0);
        assert_eq!(
            (opus.input, opus.output, opus.cache_read()),
            (4.0, 20.0, 0.20)
        );
        let sonnet = p.price("claude-sonnet-5-5").unwrap().at(0);
        assert_eq!(
            (sonnet.input, sonnet.output, sonnet.cache_read()),
            (2.0, 10.0, 0.10)
        );
        assert_eq!(p.price("claude-opus-5").unwrap().at(0).input, 5.0);
        assert_eq!(
            p.price("claude-mythos-5-1").unwrap().at(0).cache_read(),
            0.25
        );
    }

    #[test]
    fn user_override_merges_by_model() {
        let mut p = Pricing::bundled();
        p.merge_toml("[models.\"claude-sonnet-5\"]\ninput = 1.0\noutput = 2.0\n[models.\"my-proxy\"]\ninput = 0.5\noutput = 0.5\n");
        assert_eq!(p.price("claude-sonnet-5").unwrap().at(0).input, 1.0);
        assert_eq!(p.price("my-proxy-v2").unwrap().at(0).output, 0.5);
        assert_eq!(p.price("claude-opus-5").unwrap().at(0).input, 5.0);
    }

    #[test]
    fn tracker_prefers_cost_state_and_flags_estimates() {
        let lines = fixture();
        let mut t = CostTracker::new(Pricing::bundled());
        let idx = lines
            .iter()
            .position(|l| matches!(l, Line::CostState(_)))
            .unwrap();
        for l in &lines[..=idx] {
            t.push(l);
        }
        let at_cs = t.current().unwrap();
        assert!(!at_cs.approx);
        assert!((at_cs.usd - 9.9035).abs() < 1e-3);
        for l in &lines[idx + 1..] {
            t.push(l);
        }
        let end = t.current().unwrap();
        assert!(end.approx == (end.usd > at_cs.usd));
        assert!(end.usd >= at_cs.usd);
        let by = t.by_model();
        assert!(by.contains_key("claude-sonnet-5"));
        assert!(by.contains_key("claude-haiku-4-5-20251001"));
        // Before any cost-state: pure estimate, approx.
        let mut fresh = CostTracker::new(Pricing::bundled());
        for l in &lines[..idx] {
            fresh.push(l);
        }
        let c = fresh.current().unwrap();
        assert!(c.approx && c.usd > 1.0);
        assert_eq!(c.source, Source::Priced);

        // Fixture A's fork was taken from another session and the anonymiser
        // shifts each file on its own: its 7 own calls post-date the ledger's
        // moment, so the combined figure prices all of them on top of the
        // ledger and is `≈` (correct for what the files say).
        let agents =
            crate::agents::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-a"));
        let fork = &agents["a9a92645226d3a561"];
        let moment = t.authoritative_at_ms.unwrap();
        assert!(fork.calls.iter().all(|c| c.at_ms.unwrap() > moment));
        let all = t.combined(agents.values(), None).unwrap();
        let fork_usd = Pricing::bundled()
            .estimate(&fork.usage, &fork.model)
            .unwrap();
        assert!((all.usd - (end.usd + fork_usd)).abs() < 1e-9);
        assert_eq!(all.source, Source::Mixed);
        assert!(all.approx);
    }

    /// A main-transcript response of `out` output tokens on `model`.
    fn response(i: usize, model: &str, out: u64) -> Line {
        Line::parse(&format!(
            r#"{{"type":"assistant","timestamp":"2026-09-14T09:{:02}:00.000Z","message":{{"id":"m{i}","model":"{model}","content":[{{"type":"text","text":"x"}}],"usage":{{"output_tokens":{out}}}}}}}"#,
            i % 60
        ))
        .unwrap()
    }

    /// One process's `cost-state`: its own running total, its `startTime`.
    fn cost_state(start_time: i64, usd: f64) -> Line {
        Line::parse(&format!(
            r#"{{"type":"cost-state","totalCostUSD":{usd},"startTime":{start_time},"modelUsage":{{}}}}"#
        ))
        .unwrap()
    }

    /// `current().usd` of a reader that stopped after each line.
    fn readers(lines: &[Line]) -> Vec<Option<Cost>> {
        let mut t = CostTracker::new(Pricing::bundled());
        lines
            .iter()
            .map(|l| {
                t.push(l);
                t.current()
            })
            .collect()
    }

    /// PRD dashboard-v2 §3.2, as the corpus shows it (`harness_facts::
    /// cost_state::PER_PROCESS`): two processes append to one transcript
    /// and each writes its own ledger. Session `ab339470` on this machine
    /// ends on a $7.15 ledger after a $29.04 one — a reader past the last
    /// line said $7, a reader one line earlier said $29. The ledgers are
    /// summed, and no reader over the file reports less than an earlier one.
    #[test]
    fn two_processes_ledgers_are_summed_not_replaced() {
        let model = "claude-opus-5";
        let out = 20_000;
        let per_call = out as f64 * output_price(model);
        let mut lines: Vec<Line> = (0..8).map(|i| response(i, model, out)).collect();
        // Process A's ledger covers six of the eight calls; B's the other two.
        lines.push(cost_state(1, 6.0 * per_call));
        lines.push(cost_state(2, 2.0 * per_call));
        let seen = readers(&lines);

        // After A's ledger the file holds calls A never billed: the figure
        // stays the estimate of all eight, marked, not A's six confident.
        let after_a = seen[8].unwrap();
        assert!(after_a.approx);
        assert!((after_a.usd - 8.0 * per_call).abs() < 1e-9);
        // After B's ledger both are in: the sum, exact.
        let after_b = seen[9].unwrap();
        assert!(!after_b.approx);
        assert_eq!(after_b.source, Source::Ledger);
        assert!((after_b.usd - 8.0 * per_call).abs() < 1e-9);
        // No reader reports less than the reader one line before it.
        for w in seen.windows(2) {
            let (a, b) = (w[0].map_or(0.0, |c| c.usd), w[1].map_or(0.0, |c| c.usd));
            assert!(b + 1e-9 >= a, "{a} then {b}");
        }
        // The old reading: the last line alone.
        let mut t = CostTracker::new(Pricing::bundled());
        lines.iter().for_each(|l| t.push(l));
        assert_eq!(t.ledger.processes(), 2);
        assert!((t.authoritative.as_ref().unwrap().total_cost_usd - 2.0 * per_call).abs() < 1e-9);
    }

    /// The screenshot that opened the PRD: `$0.000` beside `≈$22.5`. A
    /// process that did nothing writes a `$0` ledger into a busy session's
    /// file (the three empty sessions in the corpus have exactly that line);
    /// the reader that consumed it must not go from `≈$22.5` to `$0.000`.
    #[test]
    fn a_do_nothing_process_ledger_does_not_zero_the_session() {
        let model = "claude-opus-5";
        let mut lines: Vec<Line> = (0..8).map(|i| response(i, model, 20_000)).collect();
        let before = readers(&lines)[7].unwrap();
        assert!(before.approx && before.usd > 1.0);
        lines.push(cost_state(2, 0.0));
        let after = readers(&lines)[8].unwrap();
        assert!(
            (after.usd - before.usd).abs() < 1e-9,
            "{} then {}",
            before.usd,
            after.usd
        );
        assert!(after.approx);
        // Its ledger is kept: the process's own $0 joins the sum when the
        // busy process's ledger arrives.
        lines.push(cost_state(1, before.usd));
        let end = readers(&lines)[9].unwrap();
        assert!(!end.approx);
        assert!((end.usd - before.usd).abs() < 1e-9);
    }

    /// An agent with one priced call per `(timestamp, output tokens)`.
    fn agent(model: &str, calls: &[(&str, u64)]) -> Agent {
        let mut a = Agent::new("x", crate::agents::Meta::default());
        for (i, (ts, out)) in calls.iter().enumerate() {
            let l = Line::parse(&format!(
                r#"{{"type":"assistant","timestamp":"{ts}","message":{{"id":"m{i}","model":"{model}","content":[{{"type":"text","text":"x"}}],"usage":{{"output_tokens":{out}}}}}}}"#
            ))
            .unwrap();
            a.push(&l);
        }
        a
    }

    fn output_price(model: &str) -> f64 {
        Pricing::bundled().price(model).unwrap().at(0).output / 1e6
    }

    #[test]
    fn combined_adds_agent_calls_after_the_ledgers_moment() {
        let ledger =
            Line::parse(r#"{"type":"cost-state","totalCostUSD":10.0,"modelUsage":{}}"#).unwrap();
        let main_line = |ts: &str, id: &str| -> Line {
            Line::parse(&format!(
                r#"{{"type":"assistant","timestamp":"{ts}","message":{{"id":"{id}","model":"claude-opus-5","content":[],"usage":{{"output_tokens":1000}}}}}}"#
            ))
            .unwrap()
        };
        let out = output_price("claude-opus-5");
        let eps = 1e-9;

        // No ledger: every part is priced, main and agents alike.
        let mut t = CostTracker::new(Pricing::bundled());
        t.push(&main_line("2026-01-01T00:00:00Z", "a"));
        let agents = [agent("claude-opus-5", &[("2026-01-01T00:00:05Z", 1000)])];
        let c = t.combined(&agents, None).unwrap();
        assert_eq!(c.source, Source::Priced);
        assert!(c.approx);
        assert!((c.usd - 2000.0 * out).abs() < eps);
        assert_eq!(t.authoritative_at_ms, None);

        // A ledger: its moment is the last timestamped line before it.
        t.push(&main_line("2026-01-01T00:01:00Z", "b"));
        t.push(&ledger);
        assert_eq!(
            t.authoritative_at_ms,
            parse_ts_ms("2026-01-01T00:01:00Z"),
            "the cost-state line has no timestamp of its own"
        );
        assert_eq!(t.current().unwrap(), Cost::ledger(10.0));
        // Agent calls before the moment are inside the ledger; after it they
        // are added; a call straddling it (same second) counts as before.
        let agents = [
            agent("claude-opus-5", &[("2026-01-01T00:00:30Z", 1000)]),
            agent(
                "claude-opus-5",
                &[
                    ("2026-01-01T00:01:00Z", 1000),
                    ("2026-01-01T00:02:00Z", 1000),
                ],
            ),
        ];
        let c = t.combined(&agents, None).unwrap();
        assert_eq!(c.source, Source::Mixed);
        assert!(c.approx);
        assert!((c.usd - (10.0 + 1000.0 * out)).abs() < eps, "{}", c.usd);
        // Only calls before it: the ledger stands alone, exact.
        let c = t.combined(&agents[..1], None).unwrap();
        assert_eq!(c, Cost::ledger(10.0));
        // Main calls after the ledger are priced too (`current()`).
        t.push(&main_line("2026-01-01T00:03:00Z", "c"));
        let c = t.combined(&agents, None).unwrap();
        assert!((c.usd - (10.0 + 2000.0 * out)).abs() < eps);
        assert_eq!(c.source, Source::Mixed);

        // An agent on a model the table does not know adds nothing and
        // does not change the mark.
        let unknown = [agent("claude-unknown-9", &[("2026-01-01T00:04:00Z", 1000)])];
        let with = t.combined(&unknown, None).unwrap();
        assert_eq!(with, t.current().unwrap());
        let mut fresh = CostTracker::new(Pricing::bundled());
        assert_eq!(
            fresh.combined(&unknown, None),
            None,
            "nothing priceable at all"
        );
        fresh.push(&main_line("2026-01-01T00:00:00Z", "a"));
        assert_eq!(fresh.combined(&unknown, None), fresh.current());

        // No agents: `current()` exactly (FR-6).
        assert_eq!(t.combined(&[], None), t.current());
        let mut none = CostTracker::new(Pricing::bundled());
        assert_eq!(none.combined(&[], None), None);
        none.push(&ledger);
        assert_eq!(none.combined(&[], None), Some(Cost::ledger(10.0)));
        // The team's part is a second ledger: exact stays exact, a priced
        // teammate marks the sum, and it counts with no main figure at all.
        assert_eq!(
            none.combined(&[], Some(Cost::ledger(2.5))),
            Some(Cost::ledger(12.5))
        );
        let with_team = none.combined(&[], Some(Cost::priced(0.5))).unwrap();
        assert!((with_team.usd - 10.5).abs() < 1e-9);
        assert_eq!(with_team.source, Source::Mixed);
        assert!(with_team.approx);
        assert_eq!(
            fresh.combined(&[], Some(Cost::priced(0.5))),
            fresh.current().map(|c| c.plus(Cost::priced(0.5)))
        );
        let none_at_all = CostTracker::new(Pricing::bundled());
        assert_eq!(
            none_at_all.combined(&[], Some(Cost::priced(0.5))),
            Some(Cost::priced(0.5)),
            "a team's figure stands on its own"
        );
        assert_eq!(
            none.authoritative_at_ms, None,
            "a ledger with no timestamped line before it has no moment"
        );
    }

    #[test]
    fn source_of_a_sum_is_the_worst_part() {
        use Source::*;
        assert_eq!(Ledger.plus(Ledger), Ledger);
        assert_eq!(Ledger.plus(Priced), Mixed);
        assert_eq!(Priced.plus(Priced), Priced);
        assert_eq!(Mixed.plus(Priced), Mixed);
        assert_eq!(Mixed.plus(Ledger), Mixed);
        assert_eq!(Ledger.plus(Unpriced), Unpriced);
        let c = Cost::ledger(1.0).plus(Cost::priced(0.5));
        assert_eq!(
            c,
            Cost {
                usd: 1.5,
                approx: true,
                source: Mixed
            }
        );
    }

    #[test]
    fn gradient_weight_and_flags() {
        let p = Pricing::bundled();
        // Opus 5: cache read $0.50/M, output $25/M (pricing.toml).
        let g = gradient(
            &p,
            "claude-opus-5",
            412_000,
            1_000,
            19.0,
            false,
            CacheTtl::OneHour,
        )
        .unwrap();
        let read = p.price("claude-opus-5").unwrap().at(0).cache_read();
        assert!((g.per_call - (412_000.0 * read + 1_000.0 * 25.0) / 1e6).abs() < 1e-9);
        assert!((g.per_turn - g.per_call * 19.0).abs() < 1e-9);
        assert!(g.per_turn_at_100k < g.per_turn);
        assert!((g.next_30_calls - g.per_call * 30.0).abs() < 1e-9);
        let cold = gradient(
            &p,
            "claude-opus-5",
            412_000,
            1_000,
            19.0,
            true,
            CacheTtl::OneHour,
        )
        .unwrap();
        assert!(
            cold.cold && cold.per_call > g.per_call * 5.0,
            "cold write ≫ warm read"
        );
        assert!(gradient(&p, "mystery", 1, 1, 1.0, false, CacheTtl::OneHour).is_none());
        let u = Usage {
            input: 100,
            cache_write_1h: 200,
            cache_read: 1000,
            output: 10,
            ..Default::default()
        };
        assert_eq!(
            limit_weight(&u, "claude-opus-5"),
            (1000.0 + 1000.0 + 2500.0 + 500.0) * 5.0
        );
        assert_eq!(limit_weight(&u, "claude-sonnet-5"), 5000.0 * 3.0);
        let agg = Aggregate::from_lines(&fixture());
        assert_eq!(agg.calls.len(), 143);
        assert!(p50_calls_per_turn(&agg) >= 1.0);
        assert!(median_output(&agg) > 0);
        let f = BehaviourFlags::compute(&agg, 0.0, 1, 3_600_000);
        assert!(
            f.long_context_pct > 50.0,
            "{f:?}: most of fixture A ran above 150k"
        );
        assert_eq!(f.cache_miss_count, 0);
        assert!(!f.high_parallel && !f.cron);
        assert!(f
            .tips()
            .iter()
            .any(|t| t.ends_with("of your usage was at >150k context")));
        let f = BehaviourFlags::compute(&agg, f.total_weight, 5, 9 * 3_600_000);
        assert!((f.subagent_pct - 50.0).abs() < 1e-6);
        assert!(f.high_parallel && f.cron);
        assert_eq!(f.tips().len(), 4);
    }

    #[test]
    fn timestamp_parsing_and_rates() {
        assert_eq!(parse_ts_ms("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(parse_ts_ms("1970-01-02T00:00:01Z"), Some(86_401_000));
        assert_eq!(
            parse_ts_ms("2026-08-27T09:25:06.911Z"),
            Some(1_787_822_706_911)
        );
        assert_eq!(parse_ts_ms("garbage"), None);
        for ts in [
            "2026-08-27T09:25:06.911Z",
            "1970-01-01T00:00:00.000Z",
            "2024-02-29T23:59:59.999Z",
            "2026-03-01T00:00:00.000Z",
        ] {
            assert_eq!(format_ts_ms(parse_ts_ms(ts).unwrap()), ts);
        }

        let lines = fixture();
        let agg = Aggregate::from_lines(&lines);
        let last = agg
            .turns
            .iter()
            .filter(|t| t.usage.total_input() > 0)
            .filter_map(|t| t.last_at.as_deref().and_then(parse_ts_ms))
            .max()
            .unwrap();
        let r = rates(&agg, &Pricing::bundled(), last + 1000);
        assert!(r.input_tokens_per_min > 0.0);
        assert!(r.usd_per_hour.unwrap() > 0.0);
        assert!(r.window_min > 0.0 && r.window_min <= 15.0);
        // Far in the future: nothing in the window.
        let r = rates(&agg, &Pricing::bundled(), last + 3_600_000);
        assert_eq!(r.input_tokens_per_min, 0.0);
        assert_eq!(r.usd_per_hour, None);
    }

    // -- #88: a turn after /clear -------------------------------------------

    fn read(cache_read: u64) -> Usage {
        Usage {
            cache_read,
            output: 1_000,
            ..Default::default()
        }
    }

    #[test]
    fn a_fresh_turn_reads_less_and_does_the_same_work() {
        let p = Pricing::bundled();
        let calls = [read(400_000), read(410_000)];
        let last = p.estimate_all(&calls, "claude-opus-5").unwrap();
        let f = fresh_turn(&p, "claude-opus-5", 7, &calls, last, 20_000).unwrap();
        // Opus 5: $0.50 per million read, $25 per million written.
        let by_hand = (20_000.0 + 30_000.0) * 0.5 / 1e6 + 2_000.0 * 25.0 / 1e6;
        assert!((f.fresh - by_hand).abs() < 1e-9, "{f:?} is not {by_hand}");
        assert_eq!((f.turn, f.last), (7, last));
        assert!((f.saving() - 0.38).abs() < 1e-9, "{f:?}");
        assert!(f.worth_showing());
    }

    #[test]
    fn fresh_tokens_are_the_priced_calls() {
        let p = Pricing::bundled();
        let model = "claude-opus-5";
        let of = |reads: &[u64]| -> Vec<Usage> {
            let call = |cache_read: &u64| Usage {
                input: 5,
                output: 10,
                cache_read: *cache_read,
                ..Usage::default()
            };
            reads.iter().map(call).collect()
        };
        // In the last one the chat was compacted after its second call.
        for reads in [
            &[400_000, 401_000, 402_000][..],
            &[30_000, 31_000],
            &[10_000],
            &[400_000, 410_000, 60_000, 61_000],
        ] {
            let calls = of(reads);
            let (last, fresh) = fresh_tokens(&calls, 20_000).unwrap();
            assert_eq!(last, reads.iter().map(|n| n + 5).sum::<u64>());
            assert!(fresh <= last, "{reads:?}");
            let read = p.price(model).unwrap().at(400_000).cache_read();
            let usd = (last - fresh) as f64 * read / 1e6;
            let f = fresh_turn(&p, model, 1, &calls, 10.0, 20_000).unwrap();
            assert!((usd - f.saving()).abs() < 0.01, "{reads:?}: {usd} {f:?}");
        }
        assert_eq!(fresh_tokens(&[], 20_000), None);
    }

    #[test]
    fn a_fresh_turn_is_never_dearer() {
        let p = Pricing::bundled();
        let writes = Usage {
            cache_write_5m: 300_000,
            output: 50,
            ..Default::default()
        };
        for calls in [
            vec![read(5_000)],
            vec![read(20_000), read(21_000)],
            vec![read(400_000)],
            vec![writes],
            vec![Usage::default()],
        ] {
            let last = p.estimate_all(&calls, "claude-opus-5").unwrap();
            let f = fresh_turn(&p, "claude-opus-5", 1, &calls, last, 20_000).unwrap();
            assert!(f.saving() >= 0.0 && f.fresh.is_finite(), "{f:?}");
            assert!(f.fresh <= last && f.fresh >= 0.0, "{f:?}");
        }
        let small = [read(5_000)];
        let f = fresh_turn(&p, "claude-opus-5", 1, &small, 0.03, 20_000).unwrap();
        assert!(!f.worth_showing() && f.saving() == 0.0);
        assert_eq!(fresh_turn(&p, "claude-opus-5", 1, &[], 0.0, 20_000), None);
    }

    /// A compaction in the turn: the calls after it were short already, and
    /// a fresh start does not make them shorter than itself.
    #[test]
    fn a_turn_compacted_midway_saves_only_on_its_long_calls() {
        let p = Pricing::bundled();
        let of = |reads: &[u64]| -> Vec<Usage> {
            let call = |r: &u64| Usage {
                cache_read: *r,
                output: 500,
                ..Default::default()
            };
            reads.iter().map(call).collect()
        };
        let m = "claude-opus-5";
        let calls = of(&[400_000, 50_000, 50_000, 50_000]);
        let last = p.estimate_all(&calls, m).unwrap();
        let f = fresh_turn(&p, m, 1, &calls, last, 20_000).unwrap();
        let least = p.estimate_all(&of(&[20_000; 4]), m).unwrap();
        assert!((f.fresh - least).abs() < 1e-9, "{} {least}", f.fresh);
        // A call that read less than the fresh context reads what it read.
        let f = fresh_turn(&p, m, 1, &of(&[400_000, 5_000]), 1.0, 20_000).unwrap();
        assert!(f.saving() < p.estimate_all(&of(&[400_000]), m).unwrap());
    }

    #[test]
    fn a_long_context_price_falls_away() {
        let p = Pricing::bundled();
        let m = "claude-haiku-5-5";
        let calls = [read(300_000)];
        let last = p.estimate_all(&calls, m).unwrap();
        let f = fresh_turn(&p, m, 1, &calls, last, 20_000).unwrap();
        let short = p.price(m).unwrap().at(20_000).cost(&read(20_000));
        assert!((f.fresh - short).abs() < 1e-12, "{f:?} is not {short}");
        assert!(p.price(m).unwrap().is_long(300_000));
    }

    #[test]
    fn helpers_stay_in_the_price() {
        let p = Pricing::bundled();
        let calls = [read(400_000)];
        let last = p.estimate_all(&calls, "claude-opus-5").unwrap() + 1.0;
        let f = fresh_turn(&p, "claude-opus-5", 1, &calls, last, 20_000).unwrap();
        assert!(f.fresh >= 1.0 && f.fresh < last, "{f:?}");
    }

    #[test]
    fn no_price_no_estimate() {
        let calls = [read(400_000)];
        let f = fresh_turn(&Pricing::bundled(), "no-such-model", 1, &calls, 1.0, 20_000);
        assert_eq!(f, None);
    }
}
