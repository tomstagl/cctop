//! The request chain: each main-thread `api-request` paired with the
//! assistant line that answers it, and one located cause named for every
//! cache miss. Only sizes, hashes, names and counts are kept (FR-1).

use std::collections::HashMap;

use crate::advisor::rules::token::MISS_TOKENS;
use crate::metrics::cost::parse_ts_ms;
use crate::transcript::{ApiRequest, AttachmentKind, Line, ShapeFacts, SystemKind};

/// Why a request missed the cache, in the order the causes are checked.
#[derive(Debug, Clone, PartialEq)]
pub enum LocatedCause {
    ParamsChanged {
        field: &'static str,
        from: Option<String>,
        to: Option<String>,
    },
    ToolsChanged {
        added: Vec<String>,
        removed: Vec<String>,
        /// Tools whose schema + description size changed, with the change.
        resized: Vec<(String, i64)>,
    },
    /// `block` is the 0-based index (as in a breakpoint's `system/<n>` path).
    SystemChanged {
        block: usize,
        delta_chars: i64,
    },
    PrefixRewritten {
        from: usize,
        of: usize,
    },
    Expired {
        gap_ms: u64,
        ttl_ms: u64,
    },
    /// Claude Code dropped thinking blocks from this request (a
    /// `thinking_drop` attachment with the same request id): the prefix it
    /// re-sent no longer matched. `kinds` is its `clientChange.kinds`.
    ThinkingDrop {
        kinds: Vec<String>,
    },
    Unlocated,
}

/// `messagesHistoryChanged` → `history changed`; an unknown kind stays as
/// written.
pub fn change_kind_text(kind: &str) -> String {
    match kind {
        "messagesHistoryChanged" => "history changed".to_string(),
        "systemPromptChanged" => "system prompt changed".to_string(),
        "toolSchemasChanged" => "tool schemas changed".to_string(),
        other => other.to_string(),
    }
}

/// The kinds of a thinking drop, mapped and joined: `history changed, …`.
pub fn change_kinds_text(kinds: &[String]) -> String {
    kinds
        .iter()
        .map(|k| change_kind_text(k))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `+1.2k` / `-340`: a signed count, thousands with one decimal.
pub(crate) fn signed(n: i64) -> String {
    let sign = if n < 0 { '-' } else { '+' };
    let a = n.unsigned_abs();
    if a >= 1000 {
        format!("{sign}{:.1}k", a as f64 / 1000.0)
    } else {
        format!("{sign}{a}")
    }
}

fn duration(ms: u64) -> String {
    if ms >= 3_600_000 && ms % 3_600_000 == 0 {
        format!("{}h", ms / 3_600_000)
    } else if ms >= 60_000 {
        format!("{}m", ms / 60_000)
    } else {
        format!("{}s", ms / 1000)
    }
}

impl LocatedCause {
    pub fn kind(&self) -> &'static str {
        match self {
            LocatedCause::ParamsChanged { .. } => "params_changed",
            LocatedCause::ToolsChanged { .. } => "tools_changed",
            LocatedCause::SystemChanged { .. } => "system_changed",
            LocatedCause::PrefixRewritten { .. } => "prefix_rewritten",
            LocatedCause::Expired { .. } => "expired",
            LocatedCause::ThinkingDrop { .. } => "thinking_drop",
            LocatedCause::Unlocated => "unlocated",
        }
    }

    /// The headline form: what changed in few cells — the first changed
    /// tool name (`+` added before `−` removed) and a count of the rest.
    pub fn compact(&self) -> String {
        match self {
            LocatedCause::ToolsChanged { added, removed, .. } => {
                let names: Vec<String> = added
                    .iter()
                    .map(|n| format!("+{n}"))
                    .chain(removed.iter().map(|n| format!("−{n}")))
                    .collect();
                match names.as_slice() {
                    [] => "tool schema resized".to_string(),
                    [one] => one.clone(),
                    [first, rest @ ..] => format!("{first} +{} more", rest.len()),
                }
            }
            LocatedCause::PrefixRewritten { from, of } => format!("prefix from msg {from}/{of}"),
            LocatedCause::Expired { .. } => "cache expired".to_string(),
            _ => self.short(),
        }
    }

    /// The one-line form every surface draws.
    pub fn short(&self) -> String {
        match self {
            LocatedCause::ParamsChanged { field, from, to } => {
                if *field == "betas" {
                    "betas changed".to_string()
                } else {
                    let f = |v: &Option<String>| v.clone().unwrap_or_else(|| "none".into());
                    format!("{field} {}→{}", f(from), f(to))
                }
            }
            LocatedCause::ToolsChanged { added, removed, .. } => {
                let list = |v: &Vec<String>| {
                    if v.is_empty() {
                        "0".to_string()
                    } else {
                        v.join(",")
                    }
                };
                format!("tools changed: +{} −{}", list(added), list(removed))
            }
            LocatedCause::SystemChanged { block, delta_chars } => {
                format!("system block {block} {} chars", signed(*delta_chars))
            }
            LocatedCause::PrefixRewritten { from, of } => {
                format!("prefix re-sent from msg {from}/{of}")
            }
            LocatedCause::Expired { gap_ms, ttl_ms } => {
                format!(
                    "cache expired ({} gap > {} TTL)",
                    duration(*gap_ms),
                    duration(*ttl_ms)
                )
            }
            LocatedCause::ThinkingDrop { kinds } => match kinds.first() {
                Some(k) => format!("{} (thinking drop)", change_kind_text(k)),
                None => "thinking dropped".to_string(),
            },
            LocatedCause::Unlocated => "unlocated".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocatedMiss {
    pub message_id: String,
    /// The API request id (`requestId` of the response line), which a
    /// `thinking_drop` attachment names too.
    pub request_id: Option<String>,
    pub turn: Option<usize>,
    pub at: Option<String>,
    /// The miss's cache write, in tokens.
    pub tokens: u64,
    /// The whole prompt of the response that wrote them, which decides the
    /// price on a model priced by prompt length.
    pub prompt_tokens: u64,
    /// The part of `tokens` written at the 1-hour and 5-minute TTLs (both 0
    /// on a transcript too old to split them).
    pub tokens_1h: u64,
    pub tokens_5m: u64,
    /// The model of the response that wrote them.
    pub model: String,
    pub cause: LocatedCause,
    /// The API's own `diagnostics.cache_miss_reason.type`, kept beside the
    /// located cause.
    pub api_reason: Option<String>,
    /// The `source` of the `ConfigChange` hook this request is the first
    /// request after, when it missed and the cause is not an expired TTL
    /// (set by `State::mark_config_changes`).
    pub after_config_change: Option<String>,
}

/// A request paired with its response.
#[derive(Debug, Clone)]
pub struct Closed {
    pub request: ApiRequest,
    pub message_id: String,
    pub cache_read: u64,
    pub cache_creation: u64,
    /// The response line's timestamp.
    pub at: Option<String>,
    /// Messages (keep + tail) in the main-thread request sent immediately
    /// before this one, paired or not: `keep` counts what was reused from
    /// the last request sent.
    pub prior_sent: Option<usize>,
}

/// The cache TTL a request asked for: its message-content breakpoint's,
/// else the caller's default.
fn ttl_ms(req: &ApiRequest, default_ttl_ms: u64) -> u64 {
    req.cache_breakpoints
        .iter()
        .filter(|b| b.path.starts_with("messages"))
        .find_map(|b| match b.ttl.as_deref() {
            Some("1h") => Some(3_600_000),
            Some("5m") => Some(300_000),
            _ => None,
        })
        .unwrap_or(default_ttl_ms)
}

fn params_changed(prev: &ApiRequest, cur: &ApiRequest) -> Option<LocatedCause> {
    let (p, c) = (&prev.params, &cur.params);
    let some = |s: &str| Some(s.to_string());
    let change = |field, from: Option<String>, to: Option<String>| {
        Some(LocatedCause::ParamsChanged { field, from, to })
    };
    if p.model != c.model {
        return change("model", some(&p.model), some(&c.model));
    }
    if p.effort != c.effort {
        return change("effort", p.effort.clone(), c.effort.clone());
    }
    if p.betas_hash != c.betas_hash {
        return change("betas", None, None);
    }
    if p.thinking_type != c.thinking_type {
        return change("thinking", p.thinking_type.clone(), c.thinking_type.clone());
    }
    if p.max_tokens != c.max_tokens {
        return change(
            "max_tokens",
            p.max_tokens.map(|n| n.to_string()),
            c.max_tokens.map(|n| n.to_string()),
        );
    }
    if p.edits != c.edits {
        return change("edits", Some(p.edits.join(",")), Some(c.edits.join(",")));
    }
    None
}

fn tools_changed(a: &ShapeFacts, b: &ShapeFacts) -> Option<LocatedCause> {
    let size = |t: &crate::transcript::ToolFacts| (t.schema_chars + t.description_chars) as i64;
    let old: HashMap<&str, i64> = a.tools.iter().map(|t| (t.name.as_str(), size(t))).collect();
    let new: HashMap<&str, i64> = b.tools.iter().map(|t| (t.name.as_str(), size(t))).collect();
    let added: Vec<String> = b
        .tools
        .iter()
        .filter(|t| !old.contains_key(t.name.as_str()))
        .map(|t| t.name.clone())
        .collect();
    let removed: Vec<String> = a
        .tools
        .iter()
        .filter(|t| !new.contains_key(t.name.as_str()))
        .map(|t| t.name.clone())
        .collect();
    let resized: Vec<(String, i64)> = b
        .tools
        .iter()
        .filter_map(|t| {
            let o = *old.get(t.name.as_str())?;
            (o != size(t)).then(|| (t.name.clone(), size(t) - o))
        })
        .collect();
    if added.is_empty() && removed.is_empty() && resized.is_empty() {
        return None;
    }
    Some(LocatedCause::ToolsChanged {
        added,
        removed,
        resized,
    })
}

fn system_changed(a: &ShapeFacts, b: &ShapeFacts) -> Option<LocatedCause> {
    let n = a.system.len().max(b.system.len());
    let at = |s: &ShapeFacts, i: usize| s.system.get(i).copied().unwrap_or(0) as i64;
    (0..n).find_map(|i| {
        let d = at(b, i) - at(a, i);
        (d != 0).then_some(LocatedCause::SystemChanged {
            block: i,
            delta_chars: d,
        })
    })
}

/// The one cause for the miss `cur`, given the request before it.
pub fn locate(
    prev: &Closed,
    cur: &Closed,
    shapes: &HashMap<String, ShapeFacts>,
    default_ttl_ms: u64,
) -> LocatedCause {
    let (p, c) = (&prev.request, &cur.request);
    // Departs from PRD §3.2's order: a lost cache entry explains the miss
    // whatever else changed (ruled 2026-11-27 after fixture R showed a 6-day
    // gap labelled "betas changed" while a betas change elsewhere held the
    // cache), so Expired is checked first when the gap exceeds the TTL.
    let started = prev.at.as_deref().or(p.timestamp.as_deref());
    if let (Some(a), Some(b)) = (
        started.and_then(parse_ts_ms),
        c.timestamp.as_deref().and_then(parse_ts_ms),
    ) {
        let ttl = ttl_ms(c, default_ttl_ms);
        let gap = (b - a).max(0) as u64;
        if gap > ttl {
            return LocatedCause::Expired {
                gap_ms: gap,
                ttl_ms: ttl,
            };
        }
    }
    if let Some(cause) = params_changed(p, c) {
        return cause;
    }
    if p.shape_hash != c.shape_hash {
        if let (Some(a), Some(b)) = (shapes.get(&p.shape_hash), shapes.get(&c.shape_hash)) {
            if let Some(cause) = tools_changed(a, b) {
                return cause;
            }
            if let Some(cause) = system_changed(a, b) {
                return cause;
            }
        }
    }
    let prev_total = cur.prior_sent.unwrap_or(p.keep + p.tail_len);
    if c.keep < prev_total {
        return LocatedCause::PrefixRewritten {
            from: c.keep,
            of: prev_total,
        };
    }
    LocatedCause::Unlocated
}

fn is_main_thread(source: &str) -> bool {
    source.starts_with("repl_main_thread") || source == "sdk"
}

#[derive(Debug, Clone, Default)]
pub struct RequestChain {
    shapes: HashMap<String, ShapeFacts>,
    /// The newest shape line, whoever sent it.
    latest_shape: Option<String>,
    /// The `shape_hash` of the newest main-thread request.
    main_shape: Option<String>,
    pending: Option<ApiRequest>,
    /// keep + tail of the last main-thread request sent, paired or not.
    last_sent: Option<usize>,
    /// `last_sent` as it was when `pending` was sent.
    pending_prior: Option<usize>,
    prev: Option<Closed>,
    /// The newest main-thread reply's cache read and write, kept even when
    /// `prev` is dropped at a gap: a miss is still seen, only not located.
    last_usage: Option<(u64, u64)>,
    misses: Vec<LocatedMiss>,
    by_id: HashMap<String, usize>,
    /// Every main-thread response closed, hit or miss: its message id and
    /// timestamp. `State::mark_config_changes` finds the first request after
    /// a settings change here.
    responses: Vec<(String, Option<String>)>,
    /// `thinking_drop` attachments by request id → `clientChange.kinds`:
    /// the record lands before the response it belongs to, so a miss closing
    /// later finds it here, and one already closed is filled when it lands.
    drops: HashMap<String, Vec<String>>,
}

impl RequestChain {
    pub fn apply(&mut self, line: &Line, turn: Option<usize>, default_ttl_ms: u64) {
        match line {
            Line::ApiRequestShape(s) => {
                self.latest_shape = Some(s.shape_hash.clone());
                self.shapes.insert(s.shape_hash.clone(), s.clone());
            }
            Line::ApiRequest(r) if is_main_thread(&r.query_source) => {
                self.main_shape = Some(r.shape_hash.clone());
                self.pending_prior = self.last_sent;
                self.last_sent = Some(r.keep + r.tail_len);
                self.pending = Some(r.clone());
            }
            Line::Assistant(a) if !a.is_sidechain && a.request_id.is_some() => {
                if a.is_api_error_message {
                    return;
                }
                // A straggler line of the response just closed.
                if self
                    .prev
                    .as_ref()
                    .is_some_and(|p| p.message_id == a.message.id)
                {
                    return;
                }
                // A reply with no request waiting (its request line could
                // not be read): the chain has a gap it cannot see, so the
                // next miss must not be compared across it.
                let usage = &a.message.usage;
                let prior_usage = self.last_usage.replace((
                    usage.cache_read_input_tokens,
                    usage.cache_creation_input_tokens,
                ));
                let Some(request) = self.pending.take() else {
                    self.prev = None;
                    return;
                };
                let cur = Closed {
                    request,
                    message_id: a.message.id.clone(),
                    cache_read: usage.cache_read_input_tokens,
                    cache_creation: usage.cache_creation_input_tokens,
                    at: a.timestamp.clone(),
                    prior_sent: self.pending_prior,
                };
                self.responses
                    .push((cur.message_id.clone(), a.timestamp.clone()));
                let reason = a.cache_miss_reason().map(|r| r.kind.clone());
                let shrank = prior_usage.is_some_and(|(read, creation)| {
                    (read + creation).saturating_sub(cur.cache_read) >= MISS_TOKENS
                });
                // `unavailable` says the API could not tell: a miss only if
                // the prefix also shrank.
                let named = reason.as_deref().is_some_and(|r| r != "unavailable");
                if named || shrank {
                    let mut cause = match &self.prev {
                        Some(p) => locate(p, &cur, &self.shapes, default_ttl_ms),
                        None => LocatedCause::Unlocated,
                    };
                    if cause == LocatedCause::Unlocated {
                        if let Some(kinds) = a.request_id.as_ref().and_then(|r| self.drops.get(r)) {
                            cause = LocatedCause::ThinkingDrop {
                                kinds: kinds.clone(),
                            };
                        }
                    }
                    self.by_id.insert(cur.message_id.clone(), self.misses.len());
                    self.misses.push(LocatedMiss {
                        message_id: cur.message_id.clone(),
                        request_id: a.request_id.clone(),
                        turn,
                        at: a.timestamp.clone(),
                        tokens: cur.cache_creation,
                        prompt_tokens: crate::metrics::Usage::from_api(usage).total_input(),
                        tokens_1h: usage.cache_creation.ephemeral_1h_input_tokens,
                        tokens_5m: usage.cache_creation.ephemeral_5m_input_tokens,
                        model: a.message.model.clone(),
                        cause,
                        api_reason: reason,
                        after_config_change: None,
                    });
                }
                self.prev = Some(cur);
            }
            Line::Attachment(att) => {
                if let AttachmentKind::ThinkingDrop {
                    request_id: Some(id),
                    change_kinds,
                    ..
                } = att.kind()
                {
                    // The response may have closed first (order is not
                    // guaranteed): fill its miss if it is still unlocated.
                    if let Some(m) = self
                        .misses
                        .iter_mut()
                        .rev()
                        .find(|m| m.request_id.as_deref() == Some(id.as_str()))
                    {
                        if m.cause == LocatedCause::Unlocated {
                            m.cause = LocatedCause::ThinkingDrop {
                                kinds: change_kinds.clone(),
                            };
                        }
                    }
                    self.drops.insert(id, change_kinds);
                }
            }
            // A main-thread request line that did not parse: whatever is
            // pending is not what the next reply answers.
            Line::Unknown(v)
                if v.get("type").and_then(serde_json::Value::as_str) == Some("api-request")
                    && v.get("querySource")
                        .and_then(serde_json::Value::as_str)
                        .is_none_or(is_main_thread) =>
            {
                self.pending = None;
                self.pending_prior = None;
                self.last_sent = None;
            }
            Line::System(s) if s.kind() == SystemKind::CompactBoundary => self.reset(),
            Line::ContinuedIn(_) => self.reset(),
            _ => {}
        }
    }

    fn reset(&mut self) {
        self.pending = None;
        self.last_sent = None;
        self.pending_prior = None;
        self.prev = None;
        self.last_usage = None;
    }

    pub fn misses(&self) -> &[LocatedMiss] {
        &self.misses
    }

    /// The shape of the newest main-thread request; a subagent's shape line
    /// never stands in for it. Before any main-thread request, the newest
    /// shape line.
    pub fn latest_shape(&self) -> Option<&ShapeFacts> {
        self.main_shape
            .as_ref()
            .and_then(|h| self.shapes.get(h))
            .or_else(|| {
                if self.main_shape.is_some() {
                    return None;
                }
                self.latest_shape.as_ref().and_then(|h| self.shapes.get(h))
            })
    }

    /// Every closed main-thread response as (message id, timestamp).
    pub fn responses(&self) -> &[(String, Option<String>)] {
        &self.responses
    }

    pub fn misses_len(&self) -> usize {
        self.misses.len()
    }

    pub fn misses_mut(&mut self) -> &mut [LocatedMiss] {
        &mut self.misses
    }

    pub fn miss_for(&self, message_id: &str) -> Option<&LocatedMiss> {
        self.by_id.get(message_id).map(|&i| &self.misses[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(v: serde_json::Value) -> Line {
        Line::parse(&v.to_string()).unwrap()
    }

    fn req(shape: &str, keep: usize, tail: usize, effort: &str, ts: &str) -> Line {
        req_src("repl_main_thread", shape, keep, tail, effort, ts)
    }

    fn req_src(src: &str, shape: &str, keep: usize, tail: usize, effort: &str, ts: &str) -> Line {
        parse(json!({
            "type": "api-request", "querySource": src, "shapeHash": shape,
            "params": {"model": "m", "betas": ["b"], "max_tokens": 64000,
                "output_config": {"effort": effort}},
            "keep": keep, "tail": vec!["h"; tail],
            "cacheControl": [], "timestamp": ts
        }))
    }

    fn shape(hash: &str, system: &[usize], tools: &[(&str, usize)]) -> Line {
        parse(json!({
            "type": "api-request-shape", "shapeHash": hash,
            "shape": {
                "system": system.iter().map(|n| json!({"type":"text","text":"x".repeat(*n)})).collect::<Vec<_>>(),
                "tools": tools.iter().map(|(n, d)| json!({"name": n, "description": "d".repeat(*d), "input_schema": {}})).collect::<Vec<_>>()
            },
            "timestamp": "2026-11-27T10:00:00Z"
        }))
    }

    fn reply(id: &str, read: u64, create: u64, ts: &str, reason: Option<&str>) -> Line {
        let mut m = json!({"id": id, "model": "m", "content": [],
            "usage": {"input_tokens": 1, "cache_read_input_tokens": read,
                "cache_creation_input_tokens": create}});
        if let Some(r) = reason {
            m["diagnostics"] = json!({"cache_miss_reason": {"type": r}});
        }
        parse(
            json!({"type": "assistant", "timestamp": ts, "requestId": format!("r-{id}"), "message": m}),
        )
    }

    const T0: &str = "2026-11-27T10:00:00Z";
    const T1: &str = "2026-11-27T10:00:30Z";
    const T7: &str = "2026-11-27T10:07:00Z";

    fn run(lines: &[Line]) -> RequestChain {
        let mut c = RequestChain::default();
        for l in lines {
            c.apply(l, Some(1), 300_000);
        }
        c
    }

    /// First request warm, second a miss (prefix shrank by 30k).
    fn miss_pair(second: Line, extra: Vec<Line>) -> RequestChain {
        let mut lines = extra;
        lines.push(req("s1", 10, 2, "high", T0));
        lines.push(reply("a", 0, 40_000, T0, None));
        lines.push(second);
        lines.push(reply("b", 5_000, 30_000, T1, None));
        run(&lines)
    }

    #[test]
    fn compact_forms() {
        let t = |a: &[&str], r: &[&str], z: &[(&str, i64)]| LocatedCause::ToolsChanged {
            added: a.iter().map(|x| x.to_string()).collect(),
            removed: r.iter().map(|x| x.to_string()).collect(),
            resized: z.iter().map(|(n, d)| (n.to_string(), *d)).collect(),
        };
        assert_eq!(
            t(&["mcp__x__search"], &[], &[]).compact(),
            "+mcp__x__search"
        );
        assert_eq!(
            t(&["mcp__a__b", "c", "d"], &[], &[]).compact(),
            "+mcp__a__b +2 more"
        );
        assert_eq!(t(&[], &["WebSearch"], &[]).compact(), "−WebSearch");
        assert_eq!(t(&["a"], &["b"], &[]).compact(), "+a +1 more");
        assert_eq!(
            t(&[], &[], &[("Bash", 40)]).compact(),
            "tool schema resized"
        );
        let sys = LocatedCause::SystemChanged {
            block: 2,
            delta_chars: 1200,
        };
        assert_eq!(sys.compact(), sys.short());
        assert_eq!(sys.compact(), "system block 2 +1.2k chars");
        assert_eq!(
            LocatedCause::PrefixRewritten { from: 4, of: 9 }.compact(),
            "prefix from msg 4/9"
        );
        assert_eq!(
            LocatedCause::Expired {
                gap_ms: 400_000,
                ttl_ms: 300_000
            }
            .compact(),
            "cache expired"
        );
        let p = LocatedCause::ParamsChanged {
            field: "effort",
            from: Some("high".into()),
            to: Some("max".into()),
        };
        assert_eq!(p.compact(), "effort high→max");
    }

    /// A reply whose request line could not be read breaks the chain: the
    /// next miss is never compared against the request before the gap.
    #[test]
    fn an_unread_request_breaks_the_chain() {
        let c = run(&[
            req("s1", 10, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            // `keep` is not a number: the line is Line::Unknown.
            parse(
                json!({"type": "api-request", "querySource": "repl_main_thread", "keep": "x", "timestamp": T7}),
            ),
            reply("b", 40_000, 500, T7, None),
            req("s1", 12, 1, "high", "2026-11-27T10:07:30Z"),
            reply("c", 5_000, 30_000, "2026-11-27T10:07:30Z", None),
        ]);
        let m = &c.misses()[0];
        assert_eq!(m.message_id, "c");
        // Against `a` (7.5 min earlier) this would read "cache expired".
        assert_eq!(m.cause, LocatedCause::Unlocated);
    }

    #[test]
    fn params_changed() {
        let c = miss_pair(req("s1", 12, 1, "max", T1), vec![]);
        let m = &c.misses()[0];
        assert_eq!(m.cause.kind(), "params_changed");
        assert_eq!(m.cause.short(), "effort high→max");
        assert_eq!(m.tokens, 30_000);
    }

    #[test]
    fn tools_changed() {
        let c = miss_pair(
            req("s2", 12, 1, "high", T1),
            vec![
                shape("s1", &[10], &[("Bash", 5)]),
                shape("s2", &[10], &[("Bash", 5), ("mcp__x__search", 9)]),
            ],
        );
        let m = &c.misses()[0];
        assert_eq!(m.cause.short(), "tools changed: +mcp__x__search −0");
        assert_eq!(m.cause.kind(), "tools_changed");
    }

    #[test]
    fn system_changed() {
        let c = miss_pair(
            req("s2", 12, 1, "high", T1),
            vec![
                shape("s1", &[10, 20, 30], &[("Bash", 5)]),
                shape("s2", &[10, 20, 1230], &[("Bash", 5)]),
            ],
        );
        assert_eq!(c.misses()[0].cause.short(), "system block 2 +1.2k chars");
    }

    #[test]
    fn prefix_rewritten() {
        // prev: keep 50 + tail 2 = 52; cur keeps 48.
        let lines = [
            req("s1", 50, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            req("s1", 48, 1, "high", T1),
            reply("b", 5_000, 30_000, T1, None),
        ];
        let c = run(&lines);
        assert_eq!(
            c.misses()[0].cause,
            LocatedCause::PrefixRewritten { from: 48, of: 52 }
        );
        assert_eq!(c.misses()[0].cause.short(), "prefix re-sent from msg 48/52");
    }

    #[test]
    fn keep_compares_with_the_unpaired_request_before() {
        // A paired (keep 40 + 2), B unpaired (47 + 3 = 50), C keeps 48.
        let lines = [
            req("s1", 40, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            req("s1", 47, 3, "high", T1),
            req("s1", 48, 2, "high", T1),
            reply("c", 5_000, 30_000, T1, None),
        ];
        let c = run(&lines);
        assert_eq!(
            c.misses()[0].cause,
            LocatedCause::PrefixRewritten { from: 48, of: 50 }
        );
    }

    #[test]
    fn expired() {
        let lines = [
            req("s1", 10, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            req("s1", 12, 1, "high", T7),
            reply("b", 5_000, 30_000, T7, None),
        ];
        let c = run(&lines);
        assert_eq!(
            c.misses()[0].cause.short(),
            "cache expired (7m gap > 5m TTL)"
        );
    }

    #[test]
    fn long_gap_beats_params() {
        let lines = [
            req("s1", 10, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            req("s1", 12, 1, "max", T7),
            reply("b", 5_000, 30_000, T7, None),
        ];
        let c = run(&lines);
        assert_eq!(c.misses()[0].cause.kind(), "expired");
    }

    #[test]
    fn unavailable_reason_needs_a_shrunk_prefix() {
        let held = [
            req("s1", 10, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            req("s1", 12, 1, "high", T1),
            reply("b", 40_000, 100, T1, Some("unavailable")),
        ];
        assert!(run(&held).misses().is_empty());
        let shrank = [
            req("s1", 10, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            req("s1", 12, 1, "high", T1),
            reply("b", 5_000, 30_000, T1, Some("unavailable")),
        ];
        let c = run(&shrank);
        assert_eq!(c.misses().len(), 1);
        assert_eq!(c.misses()[0].api_reason.as_deref(), Some("unavailable"));
    }

    #[test]
    fn straggler_of_the_closed_response_is_ignored() {
        let lines = [
            req("s1", 10, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            req("s1", 12, 1, "high", T1),
            reply("a", 5_000, 30_000, T1, None), // second block of "a"
            reply("b", 5_000, 30_000, T1, None),
        ];
        let c = run(&lines);
        // The straggler did not close the pending request; "b" did.
        assert_eq!(c.misses().len(), 1);
        assert_eq!(c.misses()[0].message_id, "b");
    }

    #[test]
    fn unlocated() {
        let c = miss_pair(req("s1", 12, 1, "high", T1), vec![]);
        assert_eq!(c.misses()[0].cause, LocatedCause::Unlocated);
        assert_eq!(c.misses()[0].cause.short(), "unlocated");
    }

    fn drop_line(request_id: &str, kinds: &str) -> Line {
        parse(
            json!({"type": "attachment", "timestamp": T1, "attachment": {
            "type": "thinking_drop", "requestId": request_id,
            "thinkingBlocksSent": 4, "thinkingTurnsSent": 4,
            "newlyDropped": {"blockCount": 4, "turnCount": 4, "reason": "prefix_mismatch"},
            "clientChange": {"kinds": kinds, "firstChangedMessageIndex": 0}}}),
        )
    }

    /// An unlocated miss `b` (request id `r-b`), with the drop landing at
    /// `at`: 0 before the request, 1 between request and response, 2 after.
    fn drop_chain(at: usize, request_id: &str) -> RequestChain {
        let mut lines = vec![
            req("s1", 10, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            req("s1", 12, 1, "high", T1),
            reply("b", 5_000, 30_000, T1, None),
        ];
        let at = [0, 2, 4][at];
        lines.insert(at, drop_line(request_id, "messagesHistoryChanged"));
        run(&lines)
    }

    #[test]
    fn unlocated_miss_filled_by_thinking_drop() {
        // The drop lands before the response closes it, or after.
        for at in [0, 1, 2] {
            let c = drop_chain(at, "r-b");
            let m = &c.misses()[0];
            assert_eq!(m.cause.kind(), "thinking_drop", "order {at}");
            assert_eq!(m.cause.short(), "history changed (thinking drop)");
            assert_eq!(m.request_id.as_deref(), Some("r-b"));
        }
        // Another request's drop names nothing here.
        assert_eq!(
            drop_chain(0, "r-x").misses()[0].cause,
            LocatedCause::Unlocated
        );
        assert_eq!(
            drop_chain(2, "r-x").misses()[0].cause,
            LocatedCause::Unlocated
        );
    }

    #[test]
    fn thinking_drop_does_not_override_a_located_cause() {
        let mut lines = vec![
            req("s1", 10, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            drop_line("r-b", "messagesHistoryChanged"),
            req("s1", 12, 1, "max", T1),
            reply("b", 5_000, 30_000, T1, None),
        ];
        assert_eq!(run(&lines).misses()[0].cause.kind(), "params_changed");
        let drop = lines.remove(2);
        lines.push(drop);
        assert_eq!(run(&lines).misses()[0].cause.kind(), "params_changed");
    }

    #[test]
    fn thinking_drop_forms() {
        let two = LocatedCause::ThinkingDrop {
            kinds: vec!["systemPromptChanged".into(), "toolSchemasChanged".into()],
        };
        assert_eq!(two.short(), "system prompt changed (thinking drop)");
        assert_eq!(
            LocatedCause::ThinkingDrop { kinds: vec![] }.short(),
            "thinking dropped"
        );
        assert_eq!(
            change_kinds_text(&["systemPromptChanged".into(), "toolSchemasChanged".into()]),
            "system prompt changed, tool schemas changed"
        );
    }

    #[test]
    fn latest_shape_follows_the_main_thread_request() {
        let mut c = RequestChain::default();
        for l in [
            shape("main", &[10], &[("Bash", 5)]),
            req("main", 0, 1, "high", "2026-10-24T19:00:00.000Z"),
            shape("side", &[3], &[("Read", 1)]),
            req_src("agent:x", "side", 0, 1, "high", "2026-10-24T19:00:01.000Z"),
        ] {
            c.apply(&l, None, 300_000);
        }
        assert_eq!(c.latest_shape().unwrap().shape_hash, "main");
    }

    #[test]
    fn order_params_beat_shape() {
        let c = miss_pair(
            req("s2", 12, 1, "max", T1),
            vec![
                shape("s1", &[10], &[("Bash", 5)]),
                shape("s2", &[10], &[("Bash", 5), ("T", 1)]),
            ],
        );
        assert_eq!(c.misses()[0].cause.kind(), "params_changed");
    }

    #[test]
    fn pairs_by_order() {
        let lines = [
            req("s1", 10, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            req("s1", 12, 1, "high", T1), // dropped unpaired
            req("s1", 13, 1, "max", T1),
            reply("b", 5_000, 30_000, T1, None),
        ];
        let c = run(&lines);
        assert_eq!(c.misses()[0].message_id, "b");
        assert_eq!(c.misses()[0].cause.short(), "effort high→max");
    }

    #[test]
    fn compact_resets_chain() {
        let boundary = parse(json!({"type": "system", "subtype": "compact_boundary",
            "timestamp": T1}));
        let lines = [
            req("s1", 10, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            boundary,
            req("s1", 2, 1, "high", T1),
            reply("b", 0, 30_000, T1, Some("messages_changed")),
        ];
        let c = run(&lines);
        // No previous request: the miss is kept, unlocated.
        assert_eq!(c.misses().len(), 1);
        assert_eq!(c.misses()[0].cause, LocatedCause::Unlocated);
    }

    #[test]
    fn missing_shape_falls_through() {
        let lines = [
            req("s1", 50, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            req("s9", 48, 1, "high", T1),
            reply("b", 5_000, 30_000, T1, None),
        ];
        let c = run(&lines);
        assert_eq!(c.misses()[0].cause.kind(), "prefix_rewritten");
    }

    #[test]
    fn api_reason_kept_beside() {
        let lines = [
            req("s1", 10, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            req("s1", 12, 1, "high", T1),
            reply("b", 40_000, 100, T1, Some("tools_changed")),
        ];
        let c = run(&lines);
        let m = c.miss_for("b").unwrap();
        assert_eq!(m.api_reason.as_deref(), Some("tools_changed"));
        assert_eq!(m.cause, LocatedCause::Unlocated);
    }

    #[test]
    fn not_a_miss_when_prefix_held() {
        let lines = [
            req("s1", 10, 2, "high", T0),
            reply("a", 0, 40_000, T0, None),
            req("s1", 12, 1, "high", T1),
            reply("b", 40_000, 30_000, T1, None),
        ];
        assert!(run(&lines).misses().is_empty());
    }

    #[test]
    fn sidechain_requests_are_not_chained() {
        let lines = [
            req_src("agent:general", "s1", 10, 2, "high", T0),
            reply("a", 0, 40_000, T0, Some("tools_changed")),
        ];
        assert!(run(&lines).misses().is_empty());
    }

    #[test]
    fn linear_time() {
        let mut lines = Vec::new();
        for i in 0..10_000 {
            lines.push(req("s1", i, 1, "high", T0));
            lines.push(reply(&format!("m{i}"), 1000, 10, T0, None));
        }
        let t = std::time::Instant::now();
        let c = run(&lines);
        assert!(c.misses().is_empty());
        if !cfg!(debug_assertions) {
            assert!(t.elapsed().as_millis() < 200, "{:?}", t.elapsed());
        }
    }
}

#[cfg(test)]
mod fixture_tests {
    #[test]
    fn fixture_r_located() {
        let path = std::path::Path::new("fixtures/session-r.jsonl");
        let info = crate::ui::state::SessionInfo::from_fixture(path);
        let state = crate::load::state_from(path, info);
        // Pinned from the run. PrefixRewritten is covered by the synthetic
        // unit test only: no real session has it beside a shape miss.
        let misses = state.requests.misses();
        let ids: Vec<(&str, &str)> = misses
            .iter()
            .map(|m| (m.message_id.as_str(), m.cause.kind()))
            .collect();
        assert_eq!(
            ids,
            [
                ("msg_011CgMcApk8Wt1XX5BxnZmun", "tools_changed"),
                ("msg_011CgYPRTTRGbJ4Rrtfi1Prt", "expired"),
                ("msg_011CgYRZof3gtWbRy45bcbgt", "expired"),
            ]
        );
        assert!(state.requests.latest_shape().is_some());
    }
}
