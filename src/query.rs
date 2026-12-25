//! `cctop query`: every number the TUI shows, as JSON. Values carry their
//! unit and metric id so a caller (or the `cctop-insights` skill) can look
//! them up in `docs/metrics.md`; absent optional sources say so explicitly.

use serde_json::{json, Value};

use crate::advisor;
use crate::ledger;
use crate::metrics::{cost, registry};
use crate::overview::Palette;
use crate::pane_draw::PaneDraw;
use crate::ui::fmt;
use crate::ui::State;
use crate::workflow_runs;

/// A measured value with provenance.
pub fn m(value: impl Into<Value>, unit: &str, metric_id: &str, approx: bool) -> Value {
    json!({"value": value.into(), "unit": unit, "metric_id": metric_id, "approx": approx})
}

/// A dollar value with its provenance (`source`: ledger / priced / mixed /
/// unpriced — agent PRD §4.1), the shape `m` gives plus `source`.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct CostValue {
    pub value: f64,
    pub unit: &'static str,
    pub metric_id: &'static str,
    pub approx: bool,
    pub source: cost::Source,
}

impl CostValue {
    pub fn new(c: cost::Cost, metric_id: &'static str) -> CostValue {
        CostValue {
            value: c.usd,
            unit: "USD",
            metric_id,
            approx: c.approx,
            source: c.source,
        }
    }
}

/// An optional source that is not on disk.
pub fn missing(hint: &str) -> Value {
    json!({"source": "missing", "hint": hint})
}

const INSTALL_HINT: &str = "run cctop install";

pub fn summary(state: &State) -> Value {
    let mut v = summary_object(state);
    // The team's part only for a session that leads one: a session without
    // a team prints exactly what it did before the team PRD.
    if let Some(team) = state.team_cost_share().map(|(usd, share, read, members)| {
        json!({
            "usd": serde_json::to_value(CostValue::new(state.team_cost().unwrap_or(cost::Cost::priced(usd)), "team_cost")).unwrap_or(Value::Null),
            "share": m(share, "ratio", "team_cost", true),
            "read": read,
            "members": members,
        })
    }) {
        if let Some(o) = v.as_object_mut() {
            o.insert("team_cost".into(), team);
        }
    }
    // The budget of a `--max-budget-usd` run, only when there is one.
    if state.budget_usd.is_some() {
        if let Some(o) = v.as_object_mut() {
            o.insert("budget_usd".into(), budget_value(state));
        }
    }
    // The status line's extra facts only once a sample carried any, so a
    // session without a status line prints exactly what it did before.
    if state.status_facts != Default::default() {
        if let Some(o) = v.as_object_mut() {
            o.insert("status".into(), status_object(state));
        }
    }
    v
}

fn summary_object(state: &State) -> Value {
    let ctx = state.context();
    let u = state.agg.total;
    let rates = cost::rates(&state.agg, state.cost.pricing(), state.minute_ms());
    let cost_v = match state.cost.current() {
        Some(c) => m(c.usd, "USD", "cost", c.approx),
        None => missing("no priced model or cost-state yet"),
    };
    // `cost` keeps today's meaning (the ledger plus the main responses
    // after it) for one release; `cost_combined` adds the agents' calls
    // after the ledger's moment and the team's own figures, and says where
    // the figure comes from.
    let cost_combined = match state.cost_combined() {
        Some(c) => serde_json::to_value(CostValue::new(c, "cost_combined")).unwrap_or(Value::Null),
        None => missing("no priced model or cost-state yet"),
    };
    let limits = match &state.limits {
        Some(l) => json!({
            "five_hour": m(l.five_hour_pct, "%", "limit_5h", false),
            "seven_day": m(l.seven_day_pct, "%", "limit_7d", false),
            "five_hour_resets_at_ms": l.five_hour_resets_at_ms,
            "exhaustion_ms": l.exhaustion_ms.map(|e| m(e, "epoch_ms", "limit_exhaustion", true)),
            "exhaustion_in_active_hours": l.exhaustion_in_active_hours,
            "other_live_sessions": state.other_live_sessions,
        }),
        None => missing(INSTALL_HINT),
    };
    let current = state.agg.current_turn();
    let mut v = json!({
        "session": {
            "name": state.session.name,
            "session_id": state.session.session_id,
            "pid": state.session.pid,
            "cwd": state.session.cwd,
            "version": state.session.version,
            "model": state.model(),
            "alive": state.session.alive,
            "permission_mode": state.session.permission_mode,
            "effort": state.agg.turns.iter().rev().find_map(|t| t.effort.clone()),
            "plan": state.session.tier.clone().map(|t| m(t, "enum", "plan_tier", false)).unwrap_or_else(|| missing("no ~/.claude.json tier")),
            "session_name": state.status_facts.session_name,
            "thinking": state.status_facts.thinking_enabled,
            "fast_mode": state.status_facts.fast_mode,
            "pr": state.status_facts.pr_number.or(state.agg.pr_number),
            "title": state.agg.title,
        },
        "cache": cache_object(state),
        "turns": m(state.agg.human_turns(), "count", "turn_number", false),
        "machine_turns": m(state.agg.turns.len() - state.agg.human_turns(), "count", "turn_number", false),
        "api_calls": m(state.agg.api_calls(), "count", "api_calls", false),
        "current_turn_elapsed": current.and_then(|t| t.elapsed_ms(state.clock_ms())).map(|e| m(e, "ms", "turn_elapsed", false)),
        "context": {
            "size": m(ctx.size, "tokens", "context_size", !ctx.window_exact),
            "window": m(ctx.window, "tokens", "context_window", !ctx.window_exact),
            "ratio": m(ctx.ratio(), "ratio", "context_size", !ctx.window_exact),
            "prefix": m(ctx.prefix, "tokens", "context_prefix", false),
            "velocity": m(ctx.velocity, "tokens/turn", "context_velocity", false),
            "turns_until_compaction": ctx.turns_until_compaction().map(|n| m(n, "turns", "turns_until_compaction", !ctx.threshold_known())),
            "compactions": m(ctx.compactions.len(), "count", "compactions", false),
        },
        "tokens": {
            "cache_read": m(u.cache_read, "tokens", "cache_read", false),
            "cache_write": m(u.cache_write(), "tokens", "cache_write", false),
            "fresh_input": m(u.input, "tokens", "fresh_input", false),
            "output": m(u.output, "tokens", "output", false),
            "thinking": m(u.thinking, "tokens", "thinking", false),
            "cache_hit_ratio": u.cache_hit_ratio().map(|r| m(r, "ratio", "cache_hit_ratio", false)),
            "cache_ttl": state.agg.observed_ttl.map(|t| format!("{t:?}")),
        },
        "cost": cost_v,
        "cost_combined": cost_combined,
        "cost_by_model": state.cost.by_model(),
        "cost_gradient": state.gradient().map(|g| json!({
            "per_call": m(g.per_call, "USD", "cost_per_call", true),
            "per_turn": m(g.per_turn, "USD", "cost_per_turn", true),
            "per_turn_at_100k": m(g.per_turn_at_100k, "USD", "cost_per_turn", true),
            "next_30_calls": m(g.next_30_calls, "USD", "cost_per_turn", true),
            "calls_per_turn": g.calls_per_turn,
            "cold": g.cold,
        })),
        "attribution": state.attribution_top(5).iter().map(|(k, s)| json!({"owner": k, "share": m(*s, "ratio", "attribution", false)})).collect::<Vec<_>>(),
        "agents_cost": state.agents_cost().map(|(usd, share)| json!({"usd": m(usd, "USD", "agents_cost", true), "share": m(share, "ratio", "agents_cost", true)})),
        "limit_weight_tier": state.model().map(crate::harness_facts::usage_weight::tier),
        "behaviour_flags": behaviour_flags(state),
        "burn_rate": rates.usd_per_hour.map(|h| m(h, "USD/h", "burn_rate", true)),
        "input_rate": m(rates.input_tokens_per_min, "tokens/min", "input_rate", false),
        "limits": limits,
        "tool_calls": m(state.tools.calls.len(), "count", "tool_calls", false),
        "tokens_to_ctx": m(state.tools.tokens_to_ctx(), "tokens", "tokens_to_ctx", true),
        "agents": m(state.agents.len(), "count", "agent_state", false),
        "hooks_installed": state.session.hooks_installed,
        "hooks_missing": state.hooks_missing,
        "permission_waits": if state.session.hooks_installed {
            json!({"count": state.session.permission_waits, "total": m(state.session.permission_wait_ms, "ms", "permission_wait", true)})
        } else {
            missing(INSTALL_HINT)
        },
        "queued_prompts": m(state.agg.queued_prompts, "count", "queued_prompts", false),
        "advice_count": state.advice.len(),
        "advice_primary": state.advice.first().filter(|_| state.advice_view.has_occupant).map(|a| a.rule),
        "insights": match &state.insights {
            Some(i) => json!({
                "computed_at_ms": i.computed_at_ms,
                "sessions": i.sessions.len(),
                "project": i.project(&state.session.cwd),
                "start_line": state.start_line(),
            }),
            None => missing("no ~/.claude/usage-data (run /insights), or a fixture"),
        },
        "otel": match &state.otel {
            Some(o) => json!({
                "tokens": o.tokens,
                "cost": m(o.cost_usd, "USD", "cost", false),
                "lines_added": o.lines_added,
                "lines_removed": o.lines_removed,
                "active_time_s": o.active_time_s,
                "api_requests": o.api_requests.len(),
                "api_errors": o.api_errors,
                "ttft_ms": o.last_ttft_ms().map(|t| m(t, "ms", "api_time", false)),
                "tool_results": o.tool_results.len(),
            }),
            None => missing("run cctop with --otlp and export telemetry (cctop install --otel)"),
        },
    });
    // The clock the ages above were read at (src/clock.rs) and the moment
    // the current turn's elapsed time counts from (#72).
    v["clock"] = json!({
        "now_ms": state.clock_ms(),
        "step_ms": crate::clock::step_ms(state),
        "from_ms": state.clock_from_ms(),
    });
    v["current_turn_started_at_ms"] = current
        .and_then(|t| t.started_at.as_deref())
        .and_then(cost::parse_ts_ms)
        .into();
    v
}

/// What the status line carries beyond the numbers: the workspace (the
/// added directories as a count, never paths; the remote id never), the spend
/// limit in dollars (gateway accounts with an overage) and the long-context
/// flag. Absent facts are `null`.
fn status_object(state: &State) -> Value {
    let f = &state.status_facts;
    let w = f.workspace.as_ref();
    let repo = w
        .and_then(|w| w.repo.as_ref())
        .and_then(|r| Some(format!("{}/{}", r.owner.as_deref()?, r.name.as_deref()?)));
    let spend = f.spend_limit_usd.map(|(used, limit)| {
        json!({
            "used_usd": m(used, "USD", "spend_limit_usd", false),
            "limit_usd": limit.map(|l| m(l, "USD", "spend_limit_usd", false)),
            "period": f.spend_limit_period,
            "resets_at_ms": f.spend_limit_resets_at_ms,
        })
    });
    json!({
        "workspace": {
            "repo": repo,
            "worktree": w.and_then(|w| w.git_worktree.clone()),
            "added_dirs": w.map(|w| m(w.added_dirs.len(), "count", "workspace_added_dirs", false)),
            "output_style": f.output_style.as_ref().map(|s| m(s.clone(), "enum", "output_style", false)),
            "agent": f.agent_name,
            "remote": f.remote_session_id.is_some(),
        },
        "spend_limit": spend,
        "pr": (f.pr_url.is_some() || f.pr_kind.is_some()).then(|| json!({
            "url": f.pr_url,
            "kind": f.pr_kind,
        })),
        "exceeds_200k_tokens": m(f.exceeds_200k_tokens, "bool", "exceeds_200k_tokens", false),
    })
}

/// `/usage`'s behaviour flags for the session.
fn behaviour_flags(state: &State) -> Value {
    let f = state.behaviour_flags();
    json!({
        "cache_miss_pct": m(f.cache_miss_pct, "%", "behaviour_flags", false),
        "long_context_pct": m(f.long_context_pct, "%", "behaviour_flags", false),
        "subagent_pct": m(f.subagent_pct, "%", "behaviour_flags", false),
        "high_parallel": f.high_parallel,
        "cron": f.cron,
        "tips": f.tips(),
    })
}

/// The cache block of `summary`: Claude Code's own diagnosis when the shim
/// is installed, the transcript's observation otherwise.
pub fn cache_object(state: &State) -> Value {
    let c = &state.cache;
    let clock = state.cache_clock();
    let approx = clock.is_none_or(|k| k.approx);
    let ttl = match state.cache_ttl_ms() {
        3_600_000 => "1h",
        _ => "5m",
    };
    let mut v = json!({
        "source": if c.from_shim { "status_line" } else { "transcript" },
        "warm": state.cache_warm().map(|(w, a)| m(w, "bool", "cache_warm", a)),
        "ttl": m(ttl, "enum", "cache_ttl", !c.from_shim),
        "expires_in": clock.map(|k| m(k.remaining_ms, "ms", "cache_expires_in", k.approx)),
        "expires_at_ms": state.cache_expires_at_ms(),
        "recache_tokens_if_cold": if c.from_shim { m(c.recache_tokens_if_cold, "tokens", "cache_recache_if_cold", false) } else { m(state.context().size, "tokens", "cache_recache_if_cold", true) },
        "misses": if c.from_shim { m(c.misses, "count", "cache_misses", false) } else { missing(INSTALL_HINT) },
        "expected_rebuilds": c.from_shim.then_some(c.expected_rebuilds),
        "last_miss_cause": c.last_miss_cause,
        "miss_causes": c.miss_causes,
        "hit_ratio": c.hit_ratio.or_else(|| state.agg.total.cache_hit_ratio()).map(|r| m(r, "ratio", "cache_hit_ratio", approx)),
    });
    // What the status line counts and diagnoses beyond the headline figures;
    // shim only, so a transcript-sourced block has none of these keys.
    if c.from_shim {
        v["requests"] = m(c.requests, "count", "cache_requests", false);
        v["cache_write_tokens"] = m(c.cache_write_tokens, "tokens", "cache_write_shim", false);
        v["miss_recache_tokens"] = m(c.miss_recache_tokens, "tokens", "cache_miss_recache", false);
        v["last_miss_tools_added"] = c
            .last_miss_tools_added
            .map(|n| m(n, "count", "cache_miss_tools_delta", false))
            .into();
        v["last_miss_tools_removed"] = c
            .last_miss_tools_removed
            .map(|n| m(n, "count", "cache_miss_tools_delta", false))
            .into();
        v["last_miss_system_char_delta"] = c
            .last_miss_system_delta
            .map(|n| m(n, "chars", "cache_miss_system_delta", false))
            .into();
    }
    // Absent on transcripts before 2.1.302 (no request lines), so their output is unchanged.
    let located = located_misses(state);
    if located.as_array().is_some_and(|a| !a.is_empty()) {
        v["located_misses"] = located;
    }
    v
}

/// Every cache miss the request chain could pair with its response, with
/// what changed (`located.kind` / `located.detail`).
fn located_misses(state: &State) -> Value {
    Value::Array(
        state
            .requests
            .misses()
            .iter()
            .map(|l| {
                let mut row = json!({
                    "turn": l.turn,
                    "at": l.at,
                    "message_id": l.message_id,
                    "tokens": m(l.tokens, "tokens", "cache_write", false),
                    "api_reason": l.api_reason,
                    // `words`: the overview's own phrasing, which the pane's placed row uses too.
                    "located": {
                        "kind": l.cause.kind(),
                        "detail": l.cause.short(),
                        "words": crate::overview::cause_words(&l.cause).trim_start_matches("of "),
                    },
                });
                // What re-writing those tokens cost at the cache-write price
                // of the model that wrote them; absent when unpriced.
                if let Some(usd) = crate::advisor::rules::miss_usd(state, l) {
                    row["cost"] = m(usd, "USD", "cache_miss_cost", true);
                }
                // The `ConfigChange` source this request followed (PRD 5).
                if let Some(src) = &l.after_config_change {
                    row["after_config_change"] = json!(src);
                }
                row
            })
            .collect(),
    )
}

pub fn ledger_json(state: &State, last: Option<usize>) -> Value {
    let rows = ledger::rows(state);
    let skip = last.map(|n| rows.len().saturating_sub(n)).unwrap_or(0);
    Value::Array(
        rows.iter()
            .skip(skip)
            .map(|r| {
                let mut row = json!({
                    "turn": r.turn,
                    "started_at_ms": r.started_at_ms,
                    "duration": r.duration_ms.map(|d| m(d, "ms", "turn_duration", false)),
                    "api_calls": m(r.api_calls, "count", "api_calls", false),
                    "cache_read": m(r.usage.cache_read, "tokens", "cache_read", false),
                    "cache_write": m(r.usage.cache_write(), "tokens", "cache_write", false),
                    "fresh_input": m(r.usage.input, "tokens", "fresh_input", false),
                    "output": m(r.usage.output, "tokens", "output", false),
                    "thinking": m(r.usage.thinking, "tokens", "thinking", false),
                    "cost": r.cost_usd.map(|c| m(c, "USD", "cost", true)),
                    "tools": r.tools,
                    "compaction": r.compaction,
                    "effort": r.effort,
                    "model": r.model,
                    "human": r.human,
                    "tool_calls": m(r.tool_calls, "count", "tool_calls", false),
                    "tool_errors": m(r.tool_errors, "count", "tool_errors", false),
                    "prompt_chars": r.prompt_chars,
                    "harness_tokens": m(r.harness_tokens, "tokens", "harness_tokens", true),
                    "miss_cause": r.miss_cause,
                    "phase_mix": r.phase_mix,
                    "cost_at_100k": r.cost_at_100k_usd.map(|c| m(c, "USD", "cost_per_turn", true)),
                    "api_errors": r.api_errors,
                    "steers": r.steers,
                    "interrupted": r.interrupted,
                });
                // Only on a turn Claude Code dropped thinking in (2.1.308+).
                if r.thinking_dropped > 0 {
                    row["thinking_dropped"] =
                        m(r.thinking_dropped, "count", "thinking_dropped", false);
                }
                row
            })
            .collect(),
    )
}

pub fn tools(state: &State) -> Value {
    let by = state.tools.by_name();
    let mut rows: Vec<Value> = by
        .values()
        .map(|t| {
            json!({
                "tool": t.name,
                "calls": m(t.calls, "count", "tool_calls", false),
                "errors": m(t.errors, "count", "tool_errors", false),
                "running": t.running,
                "p50": t.p50_ms.map(|v| m(v, "ms", "tool_p50", t.approx)),
                "p95": t.p95_ms.map(|v| m(v, "ms", "tool_p95", t.approx)),
                "last_call_at_ms": t.last_call_at,
                "tokens_to_ctx": m(t.tokens_to_ctx, "tokens", "tokens_to_ctx", true),
            })
        })
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r["calls"]["value"].as_u64().unwrap_or(0)));
    let top: Vec<Value> = state
        .tools
        .top_ctx(5)
        .iter()
        .map(|c| json!({"tool": c.name, "input": c.input_summary, "turn": c.turn, "tokens": m(c.result_tokens_est, "tokens", "top_ctx", true), "truncated": c.truncated, "persisted_bytes": c.persisted_output_size, "reread_tax": state.reread_tax(c).map(|(n, usd)| json!({"rereads": n, "usd": m(usd, "USD", "reread_tax", true)}))}))
        .collect();
    let bash: Vec<Value> = state
        .tools
        .bash_by_class()
        .iter()
        .map(|(k, n, e)| json!({"class": k.label(), "calls": n, "errors": e}))
        .collect();
    let errors: Vec<Value> = state
        .tools
        .errors_by_class()
        .iter()
        .map(|(k, n)| json!({"class": k.label(), "count": n}))
        .collect();
    let input: Vec<Value> = state
        .tools
        .input_chars_by_name()
        .iter()
        .map(
            |(n, c)| json!({"tool": n, "tokens": m(*c as u64 / 4, "tokens", "input_tokens", true)}),
        )
        .collect();
    let skill_shell: Vec<Value> = state
        .skill_shell
        .iter()
        .map(|(n, c)| json!({"skill": n, "count": c}))
        .collect();
    let mut out = json!({"tools": rows, "top_ctx": top, "bash_by_class": bash, "errors_by_class": errors, "input_to_ctx": input, "tool_search_loads": state.tools.tool_search_loads});
    // Only once a skill ran a shell command (`PreSkillShellCommand` hook).
    if !skill_shell.is_empty() {
        out["skill_shell"] = Value::Array(skill_shell);
    }
    out
}

pub fn files(state: &State) -> Value {
    let mut rows: Vec<&crate::files::FileStats> = state.files.files.values().collect();
    rows.sort_by_key(|f| std::cmp::Reverse(f.last_touch_ms));
    Value::Array(
        rows.iter()
            .map(|f| {
                json!({
                    "path": f.path,
                    "reads": f.reads,
                    "edits": f.edits,
                    "writes": f.writes,
                    "touches": m(f.touches(), "count", "file_touches", false),
                    "lines_added": f.lines_added.map(|v| m(v, "lines", "file_lines", false)).unwrap_or_else(|| missing("not a git repo or no diff")),
                    "lines_removed": f.lines_removed.map(|v| m(v, "lines", "file_lines", false)).unwrap_or_else(|| missing("not a git repo or no diff")),
                    "reread_warning": f.reread_warning(),
                })
            })
            .collect(),
    )
}

/// The Tools page (`crate::tools_page`), as `cctop run` and the pane draw it.
pub fn tools_page(state: &State) -> Value {
    serde_json::to_value(crate::tools_page::page(state)).unwrap_or(Value::Null)
}

/// The Files page (`crate::files_page`), as `cctop run` and the pane draw it.
pub fn files_page(state: &State) -> Value {
    serde_json::to_value(crate::files_page::page(state)).unwrap_or(Value::Null)
}

/// The Agents page (`crate::agents_page`), as `cctop run` and the pane draw it.
pub fn agents_page(state: &State) -> Value {
    serde_json::to_value(crate::agents_page::page(state)).unwrap_or(Value::Null)
}

/// The Events page (`crate::events_page`), as `cctop run` and the pane draw it.
pub fn events_page(state: &State) -> Value {
    serde_json::to_value(crate::events_page::page(state)).unwrap_or(Value::Null)
}

pub fn agents(state: &State) -> Value {
    use crate::agent_ledger::{self, Sort};
    let rows = agent_ledger::rows(state, Sort::Spend, false);
    let totals = agent_ledger::totals(&rows);
    let agents: Vec<Value> = rows
        .iter()
        .map(|r| {
            let a = &state.agents[&r.id];
            json!({
                "id": r.id,
                "type": r.agent_type,
                "description": r.description,
                "model": r.model,
                "state": format!("{:?}", r.state).to_lowercase(),
                "status": r.status.as_ref().map(|s| json!({"value": s.as_str(), "unit": "enum", "metric_id": "agent_status", "approx": false})),
                "elapsed": r.elapsed_ms.map(|e| m(e, "ms", "agent_state", false)),
                "started_at_ms": r.started_at,
                "tokens": m(r.tokens, "tokens", "agent_tokens", false),
                "cost": CostValue::new(r.cost, "agent_cost"),
                "returned_tokens": r.returned_tokens.map(|t| m(t, "tokens", "agent_returned", true)),
                "waste": r.waste.map(|w| json!({
                    "usd": CostValue::new(crate::metrics::cost::Cost { usd: w.usd, ..r.cost }, "agent_waste"),
                    "reason": w.reason,
                    "idle_ms": w.idle_ms,
                })),
                "cold_start": r.cold_start,
                "launched_turn": r.launched_turn,
                "workflow": r.workflow,
                // A fork's inherited context in tokens (its first own call's
                // cache read); `fork_context_messages` is what
                // `fork-context-ref.contextLength` says, which is not tokens.
                "inherited_context": r.inherited_context,
                "fork_context_messages": a.inherited_context_len,
                "depth": a.spawn_depth,
            })
        })
        .collect();
    let waste_by_reason: serde_json::Map<String, Value> = crate::agent_ledger::WasteReason::ALL
        .iter()
        .zip(totals.waste_by_reason.iter())
        .map(|(r, usd)| {
            (
                r.label().replace(' ', "_"),
                m(*usd, "USD", "agents_waste", true),
            )
        })
        .collect();
    let totals_v = json!({
        "cost": CostValue::new(totals.cost, "agents_cost"),
        "waste": m(totals.waste_usd, "USD", "agents_waste", true),
        "waste_by_reason": waste_by_reason,
        "classified": totals.classified,
        "cold_starts": m(totals.cold_starts, "count", "agents_cold_starts", false),
        "cold_start_usd": m(totals.cold_start_usd, "USD", "agents_cold_starts", true),
        "returned_ratio": totals.returned_ratio.map(|r| m(r, "ratio", "agents_return_ratio", true)),
    });
    let mcp: Vec<Value> = state
        .procs
        .mcp
        .iter()
        .map(|s| {
            json!({"name": s.name, "pid": s.pid, "rss": m(s.rss_bytes, "bytes", "mcp_rss", false), "restarts": s.restarts,
                   "calls": m(state.tools.by_name().get(&format!("mcp:{}", s.name)).map(|t| t.calls).unwrap_or(0), "count", "mcp_calls", false)})
        })
        .collect();
    let tasks: Vec<Value> = state
        .tasks
        .iter()
        .map(|t| json!({"id": t.id, "kind": t.kind, "description": t.description, "started_at_ms": t.started_at_ms, "status": t.status}))
        .collect();
    let workflows: Vec<Value> = agent_ledger::workflow_groups(state, &rows)
        .iter()
        .map(|g| {
            let v = &g.verdict;
            json!({
                "run": g.run,
                "launched": g.launched,
                "done": g.done,
                "failed": g.failed,
                "empty_result": g.empty_result,
                "agents": g.agents,
                "cost": CostValue::new(g.cost, "agents_cost"),
                "waste": m(g.waste_usd, "USD", "agents_waste", true),
                "name": g.name,
                "state": v.state,
                "failed_usd": m(v.failed_usd, "USD", "workflow_failed_usd", true),
                "waste_pct": v.waste_pct.map(|p| m(p * 100.0, "%", "workflow_waste_pct", true)),
                "overhead": v.overhead.map(|o| m(o, "ratio", "workflow_overhead", true)),
                "cold_start_pct": v.cold_start_pct.map(|p| m(p * 100.0, "%", "workflow_cold_start_pct", true)),
                "phases": v.phases.iter().map(|p| json!({
                    "title": p.title,
                    "started": p.started,
                    "results": p.results,
                    "failed": p.failed,
                    "failed_usd": m(p.failed_usd, "USD", "workflow_failed_usd", true),
                    "waste_pct": p.waste_pct.map(|w| m(w * 100.0, "%", "workflow_waste_pct", true)),
                    "causes": p.causes,
                    "pointer": p.pointer,
                    "pointer_stale": p.pointer_stale,
                })).collect::<Vec<_>>(),
                "fixes": v.fixes.iter().map(|f| json!({
                    "cause": f.cause,
                    "agents": f.agents,
                    "text": f.text,
                    "phase": f.phase,
                    "pointer": f.pointer,
                    "pointer_stale": f.pointer_stale,
                    "script_path": f.script_path,
                })).collect::<Vec<_>>(),
                "row": workflow_runs::group_text(g),
                "detail": workflow_runs::detail_lines(g, workflow_runs::DETAIL_WIDE),
                "detail_narrow": workflow_runs::detail_lines(g, workflow_runs::DETAIL_NARROW),
            })
        })
        .collect();
    // The team's rows (team PRD §4.5) when the session leads one; else the
    // config's member list as before (a solo session's directory names
    // the lead alone).
    let team_rows = agent_ledger::teammate_rows(state, Sort::Spend, false);
    let team_totals = agent_ledger::team_totals(state, &team_rows);
    let teammates: Vec<Value> = match &team_totals {
        Some(_) => team_rows.iter().map(teammate_json).collect(),
        None => state
            .teammates
            .iter()
            .map(|t| json!({"name": t.name, "type": t.agent_type}))
            .collect(),
    };
    let mut out = json!({
        "agents": agents,
        "totals": totals_v,
        "depth": state.agent_depth(),
        "limits": state
            .pane_facts
            .as_ref()
            .and_then(|f| f.agent_limits.as_ref())
            .map(|l| json!({
                "concurrent": m(l.concurrent, "count", "agent_limits", false),
                "depth": m(l.depth, "count", "agent_limits", false),
                "background": l.is_background_enabled,
                "line": crate::ui::agents_view::limits_text(totals.running, l),
            })),
        "workflows": workflows,
        "teammates": teammates,
        "mcp": if state.session.pid.is_some() { Value::Array(mcp) } else { missing("no live process (fixture)") },
        "mcp_needs_auth": state.mcp_needs_auth,
        "mcp_failed": state.mcp_failed,
        "tool_search_loads": state.tools.tool_search_loads,
        "tasks": tasks,
    });
    // Only where there is one: older readers know no such key.
    if !state.procs.mcp_stopped.is_empty() {
        out["mcp_stopped"] = json!(state.procs.mcp_stopped);
    }
    if let Some(t) = team_totals {
        let waste_by_reason: serde_json::Map<String, Value> = crate::team::WasteReason::ALL
            .iter()
            .zip(t.waste_by_reason.iter())
            .map(|(r, usd)| (r.label().to_string(), m(*usd, "USD", "team_waste", true)))
            .collect();
        out["team"] = json!({
            "name": t.name,
            "source": t.source,
            "members": t.members,
            "read": t.read,
            "active": t.active,
            "missing": t.missing,
            "looked_in": t.looked_in,
            "cost": t.cost.map(|c| CostValue::new(c, "team_cost")),
            "waste": m(t.waste_usd, "USD", "team_waste", true),
            "waste_by_reason": waste_by_reason,
        });
    }
    out
}

/// One teammate's row as JSON (team PRD §4.5).
fn teammate_json(r: &crate::agent_ledger::TeammateRow) -> Value {
    json!({
        "name": r.name,
        "type": r.agent_type,
        "model": r.model,
        "session_id": r.session_id,
        "path": r.path,
        "state": r.state,
        "elapsed": r.elapsed_ms.map(|e| m(e, "ms", "teammate_state", false)),
        "started_at_ms": r.started_at,
        "context": r.path.is_some().then(|| m(r.context, "tokens", "teammate_context", false)),
        "tokens": r.path.is_some().then(|| m(r.tokens, "tokens", "teammate_tokens", false)),
        "cost": r.cost.map(|c| CostValue::new(c, "teammate_cost")),
        "turns": r.path.is_some().then(|| json!({
            "human": m(r.turns.0, "count", "teammate_turns", false),
            "machine": m(r.turns.1, "count", "teammate_turns", false),
        })),
        "waste": r.waste.map(|w| json!({
            "usd": m(w.usd, "USD", "teammate_waste", true),
            "reason": w.reason,
            "idle_ms": w.idle_ms,
        })),
        "status": r.status_word(),
    })
}

/// One advice item as JSON: the one-line fields, then the full words
/// (`name`, `body`, `evidence_rows`, `fix_prompt`, `actions`, `foot`).
pub fn advice_item(x: &advisor::Advice) -> Value {
    json!({
        "rule": x.rule,
        "name": x.name,
        "family": x.family,
        "class": x.urgency.label(),
        "headline": x.headline,
        "body": x.body,
        "evidence_rows": x.evidence_rows,
        "fix_prompt": x.fix_prompt,
        "actions": x.actions,
        "foot": x.foot,
        "evidence": x.evidence,
        "action": x.action,
        "action_text": x.action_text,
        "action_kind": x.action_kind.label(),
        "saving": x.worth.short(),
        "since_turn": x.since_turn,
        "window_turns": x.window_turns,
        "retires_on": x.retires_on,
        "doc_key": x.doc_key,
        "explain": advisor::rules::explain(x.doc_key),
    })
}

/// `cctop query advice`: schema 2 — the slot occupant (`primary`) first,
/// then the ranked queue in `items`, plus what the engine holds back.
pub fn advice(state: &State) -> Value {
    let engine = advisor::Engine::for_state(state);
    advice_of(&engine)
}

/// The Advisor page (`crate::advisor_page`), as `cctop run` and the pane draw it.
pub fn advisor_page(state: &State) -> Value {
    let engine = advisor::Engine::for_state(state);
    let tips = crate::advisor_page::Tips::of_engine(&engine);
    serde_json::to_value(crate::advisor_page::page(state, &tips)).unwrap_or(Value::Null)
}

/// `cctop query coach`: the coach object (state line, four lights, the
/// nudge, next, snoozed, recent), every one-line form cut at 52 cells and
/// the nudge's full words (name, body, evidence, fix prompt, actions,
/// foot) uncut. `snooze`
/// applies (or queues, while the dashboard runs) a snooze first.
pub fn coach(state: &State, snooze: Option<(&str, bool)>) -> Value {
    coach_drawn(state, snooze, None)
}

/// [`coach`] with its page at the pane's width when a [`PaneDraw`] is given
/// and, while that screen is open, its charts drawn (#88).
pub fn coach_drawn(
    state: &State,
    snooze: Option<(&str, bool)>,
    draw: Option<&mut PaneDraw>,
) -> Value {
    let mut engine = advisor::Engine::for_state(state);
    let mut message = None;
    if let Some((rule, session_wide)) = snooze {
        message = Some(match engine.rule_id(rule) {
            Some(id) => {
                engine.snooze_request(id, session_wide, state.agg.human_turns(), state.clock_ms())
            }
            None => format!("{rule}: no such rule"),
        });
        engine.evaluate(state);
    }
    let columns = draw.as_ref().map(|d| d.columns());
    let mut coach = crate::coach::snapshot_at(state, &engine, columns);
    if let Some(draw) = draw.filter(|d| d.screen().verb() == "coach") {
        draw.draw_coach(&mut coach.page);
    }
    let mut v = serde_json::to_value(coach).unwrap_or(Value::Null);
    if let Some(m) = message {
        v["snooze"] = json!(m);
    }
    v
}

/// `cctop query dashboard`: Console (schema 2) — the header, six cells,
/// the act line and eight bodies of tagged segments, full length; each
/// surface cuts at its own width.
pub fn dashboard(state: &State) -> Value {
    let engine = advisor::Engine::for_state(state);
    let mut v =
        serde_json::to_value(crate::dashboard::snapshot(state, &engine)).unwrap_or(Value::Null);
    // The window's composition, lifted out of the context cell: `composition[]`
    // and where it was read from (PRD context-breakdown §3.3).
    if let Some(c) = crate::dashboard::Composition::of(state) {
        v["composition"] = c
            .items
            .iter()
            .map(|(name, tokens)| json!({"name": name, "tokens": tokens}))
            .collect();
        v["composition_source"] = json!(c.source);
        v["composition_note"] = json!(crate::dashboard::composition_note(state));
        v["composition_metric_id"] = json!("context_composition");
    }
    // Absent for a session without a `--max-budget-usd` budget.
    if state.budget_usd.is_some() {
        v["budget_usd"] = budget_value(state);
    }
    // Absent until Claude Code (2.1.308+) drops thinking from a request.
    let td = &state.agg.thinking_dropped;
    if td.blocks > 0 || td.turns > 0 {
        v["thinking_dropped"] = json!({
            "blocks": td.blocks,
            "turns": td.turns,
            "by_kind": td.by_kind,
            "metric_id": "thinking_dropped",
        });
    }
    // Absent until an MCP server has asked the person something.
    let ew = &state.elicitation_waits;
    if ew.count > 0 || !state.elicitations.is_empty() {
        v["elicitation_waits"] = json!({
            "count": ew.count,
            "total_wait_ms": ew.total_wait_ms,
            "accept": ew.accept,
            "decline": ew.decline,
            "cancel": ew.cancel,
            "open": state.elicitations.values().map(|q| q.len()).sum::<usize>(),
            "metric_id": "elicitation_wait",
        });
    }
    // Absent without OpenTelemetry trace spans.
    if let Some((total, by_event)) = state.hook_overhead() {
        v["hook_overhead"] = json!({
            "total_ms": total,
            "by_event": by_event,
            "metric_id": "hook_overhead",
        });
    }
    v
}

/// `cctop query overview`: the overview object (mod-pane US-002) — per
/// chart its title, figure, verdict, chart spec, readouts and legend; the
/// per-turn charts keep the last `max_turns` turns. A derived session's
/// chain cost (PRD 4) is [`State::chain_usd`]: the caller reads the
/// ancestors first ([`State::refresh_lineage`]).
pub fn overview(state: &State, max_turns: usize) -> Value {
    overview_drawn(state, max_turns, Palette::Dark, None)
}

/// [`overview`] with each chart on the screen also drawn at the pane's box
/// (`drawn`, `bar_drawn`) when a [`PaneDraw`] is given (`cctop query --columns`,
/// `cctop serve`, #77); `palette` is what `fallback_cells` are drawn in.
pub fn overview_drawn(
    state: &State,
    max_turns: usize,
    palette: Palette,
    draw: Option<&mut PaneDraw>,
) -> Value {
    let mut o = crate::overview::build_with(
        state,
        &crate::overview::Options {
            max_turns,
            // At a known width the page keeps the turns that fit it.
            page_slots: draw
                .as_ref()
                .map(|d| crate::ui::overview_page::page_turns(d.columns())),
            chain_usd: state.chain_usd(),
            fallback_cells: true,
            palette,
        },
    );
    if let Some(draw) = draw.filter(|d| d.screen().verb() == "overview") {
        draw.draw(&mut o);
    }
    serde_json::to_value(o).unwrap_or(Value::Null)
}

/// The engine's word on the state, as `summary` counts it.
pub fn take_advice(state: &mut State) {
    let engine = advisor::Engine::for_state(state);
    state.advice = engine.current.clone();
    state.advice_view.has_occupant = engine.occupant.is_some();
}

/// Every verb [`answer`] knows. A verb answers only when it is here, so the
/// tests that read this list (`tests/clock_steps.rs` compares every verb 10 s
/// apart, `clock::FIELDS` may name only these) cannot miss a new one.
pub const VERBS: [&str; 19] = [
    "summary",
    "ledger",
    "dashboard",
    "overview",
    "coach",
    "tools-page",
    "tools",
    "files",
    "files-page",
    "agents-page",
    "agents",
    "advisor-page",
    "advice",
    "events-page",
    "events",
    "prefix",
    "sources",
    "lineage",
    "baseline",
];

/// What a verb without arguments answers. The overview shows the chain's cost
/// only when its ancestors were read ([`State::refresh_lineage`]).
pub fn answer(state: &State, verb: &str, max_turns: usize) -> Result<Value, String> {
    answer_drawn(state, verb, max_turns, Palette::Dark, None)
}

/// [`answer`], the overview or the coach drawn by `draw` when given
/// ([`overview_drawn`], [`coach_drawn`]).
pub fn answer_drawn(
    state: &State,
    verb: &str,
    max_turns: usize,
    palette: Palette,
    draw: Option<&mut PaneDraw>,
) -> Result<Value, String> {
    if !VERBS.contains(&verb) {
        return Err(format!("{verb}: no such verb in this cctop version"));
    }
    Ok(match verb {
        "summary" => summary(state),
        "ledger" => ledger_json(state, None),
        "tools-page" => tools_page(state),
        "tools" => tools(state),
        "files" => files(state),
        "files-page" => files_page(state),
        "agents-page" => agents_page(state),
        "agents" => agents(state),
        "advisor-page" => advisor_page(state),
        "advice" => advice(state),
        "dashboard" => dashboard(state),
        "overview" => overview_drawn(state, max_turns, palette, draw),
        "coach" => coach_drawn(state, None, draw),
        "prefix" => prefix(state),
        "sources" => sources(state),
        "lineage" => lineage(state),
        "events-page" => events_page(state),
        "events" => events(state, None),
        "baseline" => baseline(state.baseline.as_ref()),
        _ => unreachable!("{verb} is in VERBS but has no answer"),
    })
}

/// `cctop query round`: several verbs over one load. `answers` holds what each
/// verb prints on its own, `errors` why one did not answer.
pub fn round(verbs: &[String], mut answer: impl FnMut(&str) -> Result<Value, String>) -> Value {
    let (mut answers, mut errors) = (serde_json::Map::new(), serde_json::Map::new());
    for verb in verbs {
        // A verb that panics costs only itself, as when it ran on its own.
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| answer(verb))) {
            Ok(Ok(v)) => answers.insert(verb.clone(), v),
            Ok(Err(e)) => errors.insert(verb.clone(), json!(e)),
            Err(_) => errors.insert(verb.clone(), json!("panicked")),
        };
    }
    json!({"schema": 1, "answers": answers, "errors": errors})
}

/// Several verbs over one state, as `cctop query round` prints them: the
/// lineage is read once, before the overview, and only when it is asked.
/// `cctop query round` and `cctop serve` both answer through this.
pub fn answer_round(state: &mut State, verbs: &[String], max_turns: usize) -> Value {
    answer_round_with(state, verbs, max_turns, State::refresh_lineage)
}

/// [`answer_round`] with the open screen drawn by `draw` when given
/// ([`answer_drawn`]): `cctop query round --columns` and `cctop serve`.
pub fn answer_round_drawn(
    state: &mut State,
    verbs: &[String],
    max_turns: usize,
    palette: Palette,
    draw: Option<&mut PaneDraw>,
) -> Value {
    answer_round_drawn_with(
        state,
        verbs,
        max_turns,
        palette,
        draw,
        State::refresh_lineage,
    )
}

/// [`answer_round`] with the lineage read given (tests read a folder of their own).
pub fn answer_round_with(
    state: &mut State,
    verbs: &[String],
    max_turns: usize,
    read_lineage: impl FnMut(&mut State),
) -> Value {
    answer_round_drawn_with(state, verbs, max_turns, Palette::Dark, None, read_lineage)
}

fn answer_round_drawn_with(
    state: &mut State,
    verbs: &[String],
    max_turns: usize,
    palette: Palette,
    mut draw: Option<&mut PaneDraw>,
    mut read_lineage: impl FnMut(&mut State),
) -> Value {
    if verbs.iter().any(|v| v == "overview") {
        read_lineage(state);
    }
    let state = &*state;
    round(verbs, |verb| {
        answer_drawn(state, verb, max_turns, palette, draw.as_deref_mut())
    })
}

/// The `--max-budget-usd` budget with its ratio and halt ETA (`null` without one).
fn budget_value(state: &State) -> Value {
    let (Some((used, total, remaining)), Some((text, ratio, eta))) =
        (state.budget_usd, crate::dashboard::budget_line(state))
    else {
        return Value::Null;
    };
    json!({
        "used": m(used, "USD", "budget_usd", false),
        "total": m(total, "USD", "budget_usd", false),
        "remaining": m(remaining, "USD", "budget_usd", false),
        "ratio": ratio,
        "text": text,
        "halt_eta": eta.map(|e| json!({"text": e, "metric_id": "budget_halt_eta", "estimate": true})),
    })
}

/// `cctop query coach --line`: the one-line form at `columns`.
pub fn coach_line(state: &State, columns: usize) -> String {
    let engine = advisor::Engine::for_state(state);
    crate::coach::snapshot(state, &engine).line(columns)
}

pub fn advice_of(engine: &advisor::Engine) -> Value {
    let items: Vec<Value> = engine.current.iter().map(advice_item).collect();
    let primary = engine.occupant.as_ref().map(|o| {
        let mut v = advice_item(&engine.current[0]);
        v["acting"] = json!(o.acting);
        v["fired_at_ms"] = json!(o.fired_at_ms);
        v
    });
    let next = engine
        .next_up()
        .map(|(a, cond)| json!({"rule": a.rule, "class": a.urgency.label(), "headline": a.headline, "promotes": cond}));
    json!({
        "schema": 2,
        "session_mode": engine.session_mode.label(),
        "primary": primary,
        "next": next,
        "items": items,
        "snoozed": engine.snoozed().iter().map(|(r, until)| json!({"rule": r, "until_turn": until})).collect::<Vec<_>>(),
        "suppressed": engine.suppressed.iter().map(|(r, why)| json!({"rule": r, "why": why})).collect::<Vec<_>>(),
        "recent": engine.recent.iter().map(|l| json!({"rule": l.rule, "what": l.what, "detail": l.detail, "at_ms": l.at_ms})).collect::<Vec<_>>(),
    })
}

/// The session's chain: ancestors, descendants and the chain's cost. This
/// session from `state` (live), its relatives from the transcripts under
/// `~/.claude/projects` through `~/.cctop/lineage-cache.json`.
pub fn lineage(state: &State) -> Value {
    let root = crate::baseline::default_projects_dir().unwrap_or_default();
    let mut cache = crate::lineage::Cache::open(crate::lineage::default_cache_file());
    serde_json::to_value(crate::lineage::chain(state, &root, &mut cache)).unwrap_or(Value::Null)
}

pub fn prefix(state: &State) -> Value {
    let ctx = state.context();
    let rows: Vec<Value> = state
        .prefix
        .rows(ctx.prefix, state.requests.latest_shape())
        .iter()
        .map(|r| json!({"kind": format!("{:?}", r.kind).to_lowercase(), "name": r.name, "bytes": r.bytes, "tokens": m(r.tokens_est, "tokens", "context_prefix", true), "count": r.count, "exact": r.exact, "in_total": r.name != crate::prefix::DEFERRED_ROW}))
        .collect();
    json!({"total": m(ctx.prefix, "tokens", "context_prefix", false), "rows": rows})
}

/// What is in the window right now and what put it there (registry
/// `context_sources`): the rows the `m` inspector draws, the per-file list,
/// the reference and the mode.
pub fn sources(state: &State) -> Value {
    use crate::metrics::context::{Mode, Reference};
    let v = state.context();
    let r = state.residency();
    let since = match &r.since {
        Reference::SessionStart => {
            json!({"kind": "session-start", "metric_id": "context_reference"})
        }
        Reference::Boundary { kind, call, delta } => {
            json!({"kind": kind.label(), "call": call, "delta": delta, "metric_id": "context_reference"})
        }
    };
    let mode = match r.mode {
        Mode::Estimated => json!("estimated"),
        Mode::Calibrated { turn } => json!({"calibrated_at_turn": turn}),
    };
    let share = |t: u64| {
        if r.size > 0 {
            t as f64 / r.size as f64
        } else {
            0.0
        }
    };
    let rows: Vec<Value> = r
        .rows()
        .iter()
        .map(|(label, tokens, exact)| {
            json!({"source": label, "tokens": m(*tokens, "tokens", "source_tokens", !exact), "share": share(*tokens)})
        })
        .collect();
    let files: Vec<Value> = r
        .files
        .iter()
        .map(|f| {
            json!({"path": f.path, "read": m(f.tokens, "tokens", "file_tokens", true), "written": m(f.written, "tokens", "file_tokens", true), "reads": f.reads})
        })
        .collect();
    json!({
        "size": m(r.size, "tokens", "context_size", state.context_size_exact.is_none()),
        "window": m(v.window, "tokens", "context_window", !v.window_exact),
        "prefix": m(r.prefix, "tokens", "context_prefix", matches!(r.mode, Mode::Estimated)),
        "prefix_share": share(r.prefix),
        "prefix_tightened": r.prefix_tightened,
        "mode": mode,
        "since": since,
        "calls_since": r.calls_since,
        "rows": rows,
        "files": files,
        "thinking_known": r.thinking_known,
        "reconciled": m(r.reconciled, "tokens", "source_tokens", true),
        "overflow_raw": m(r.overflow_raw, "tokens", "source_tokens", true),
        "model_switch_kept": r.model_switch_kept.as_ref().map(|(from, to, delta)| json!({"from": from, "to": to, "delta": delta})),
    })
}

pub fn events(state: &State, since_ms: Option<i64>) -> Value {
    let cutoff = since_ms.map(|s| state.clock_ms() - s).unwrap_or(i64::MIN);
    Value::Array(
        state
            .events
            .iter()
            .filter(|e| e.at >= cutoff)
            .map(|e| json!({"at_ms": e.at, "kind": e.kind.label(), "text": e.text}))
            .collect(),
    )
}

pub fn baseline(b: Option<&crate::baseline::Baseline>) -> Value {
    match b {
        Some(b) => serde_json::to_value(b).unwrap_or(Value::Null),
        None => missing("no transcripts in the last 7 days"),
    }
}

/// `cctop query config`: the config the pane reads (`[pane] charts` and `motion`).
pub fn config(config: &crate::config::Config) -> Value {
    json!({"schema": 1, "pane": {"charts": config.pane.charts, "motion": config.pane.motion}})
}

pub fn explain(metric_id: &str) -> Value {
    match registry::get(metric_id) {
        Some(mt) => {
            json!({"id": mt.id, "panel": mt.panel, "name": mt.name, "unit": mt.unit, "formula": mt.formula, "sources": mt.sources, "caveats": mt.caveats, "estimate_when": mt.estimate_when})
        }
        None => {
            json!({"error": format!("unknown metric {metric_id}"), "known": registry::METRICS.iter().map(|m| m.id).collect::<Vec<_>>()})
        }
    }
}

/// `10m`, `2h`, `90s` → milliseconds.
pub fn parse_since(s: &str) -> Option<i64> {
    let (num, unit) = s.trim().split_at(s.trim().len().checked_sub(1)?);
    let n: i64 = num.parse().ok()?;
    Some(match unit {
        "s" => n * 1000,
        "m" => n * 60_000,
        "h" => n * 3_600_000,
        "d" => n * 86_400_000,
        "w" => n * 7 * 86_400_000,
        _ => return None,
    })
}

/// Human-friendly label for a saving/rate in text output.
pub fn tokens_label(v: u64) -> String {
    fmt::tokens(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_names_the_panes_motion() {
        let mut c = crate::config::Config::default();
        c.pane.motion = "off".into();
        assert_eq!(
            config(&c),
            json!({"schema": 1, "pane": {"charts": "auto", "motion": "off"}})
        );
    }
    use crate::ui::state::tests_support::fixture_state;

    fn state() -> State {
        let mut s = fixture_state();
        s.session = crate::ui::state::SessionInfo::from_fixture(std::path::Path::new(
            "fixtures/session-a.jsonl",
        ));
        s.session.ended_at_ms = s.last_line_at_ms;
        s.agents = crate::agents::load(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("fixtures/session-a")
                .as_path(),
        );
        s
    }

    /// A round reads the lineage only when the overview is asked, and once,
    /// before it; each answer is what the verb answers on its own.
    #[test]
    fn answer_round_reads_the_lineage_only_for_the_overview() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-s.jsonl");
        let load = || {
            crate::load::state_from(&path, crate::ui::state::SessionInfo::from_transcript(&path))
        };
        let root = std::env::temp_dir().join(format!("cctop-round-lineage-{}", std::process::id()));
        let read =
            |s: &mut State| s.refresh_lineage_with(&root, &mut crate::lineage::Cache::in_memory());
        let mut s = load();
        assert!(s.lineage_due().is_some(), "fixture S is derived");
        let v = answer_round_with(&mut s, &["summary".into()], 50, read);
        assert!(s.ancestors_usd.is_none());
        assert_eq!(v["answers"]["summary"], answer(&s, "summary", 50).unwrap());
        assert_eq!(v["schema"], 1);
        let mut reads = 0;
        let v = answer_round_with(&mut s, &["summary".into(), "overview".into()], 50, |s| {
            reads += 1;
            read(s)
        });
        assert_eq!(reads, 1);
        assert!(s.ancestors_usd.is_some());
        assert!(s.lineage_due().is_none());
        assert_eq!(
            v["answers"]["overview"],
            answer(&s, "overview", 50).unwrap()
        );
        assert_eq!(v["answers"]["summary"], answer(&s, "summary", 50).unwrap());
        assert!(v["errors"].as_object().unwrap().is_empty());
    }

    /// Every listed verb has an answer, and nothing else answers.
    #[test]
    fn every_listed_verb_answers_and_no_other() {
        let s = state();
        for verb in VERBS {
            assert!(answer(&s, verb, 20).is_ok(), "{verb}");
        }
        assert!(answer(&s, "round", 20).is_err());
        assert!(answer(&s, "nope", 20).is_err());
    }

    /// `summary.clock` and the epoch moments beside the ages (#72).
    #[test]
    fn summary_carries_the_clock_and_the_moments_beside_its_ages() {
        use crate::clock::tests_support::{dead, line_ms, settled_at};
        let int = |v: &Value| v.as_i64().unwrap_or_else(|| panic!("{v}"));
        let r = "fixtures/session-r.jsonl";
        let v = summary(&settled_at(r, usize::MAX, line_ms(r, usize::MAX) + 30_000));
        assert_eq!(v["clock"]["step_ms"], 5000);
        assert_eq!(
            int(&v["cache"]["expires_at_ms"]) - int(&v["clock"]["now_ms"]),
            int(&v["cache"]["expires_in"]["value"])
        );
        let b = "fixtures/session-b.jsonl";
        let v = summary(&settled_at(b, 214, line_ms(b, 214) + 20_000));
        assert_eq!(v["clock"]["step_ms"], 1000);
        assert_eq!(
            int(&v["current_turn_started_at_ms"]) + int(&v["current_turn_elapsed"]["value"]),
            int(&v["clock"]["now_ms"])
        );
        let s = dead(b);
        let v = summary(&s);
        assert!(v["clock"]["step_ms"].is_null(), "{}", v["clock"]);
        assert_eq!(int(&v["clock"]["now_ms"]), s.last_line_at_ms.unwrap());
    }

    /// Every agent and teammate row names its start beside its elapsed time.
    #[test]
    fn agent_rows_carry_their_start() {
        use crate::clock::tests_support::{line_ms, settled_at};
        let int = |v: &Value| v.as_i64().unwrap_or_else(|| panic!("{v}"));
        let mut running = 0;
        for name in [
            "fixtures/session-d.jsonl",
            "fixtures/session-c.jsonl",
            "fixtures/session-w.jsonl",
        ] {
            let s = settled_at(name, usize::MAX, line_ms(name, usize::MAX) + 20_000);
            let now = s.clock_ms();
            let v = agents(&s);
            let rows = v["agents"]
                .as_array()
                .into_iter()
                .chain(v["teammates"].as_array())
                .flatten();
            for row in rows {
                if row["elapsed"].is_null() {
                    continue;
                }
                let start = int(&row["started_at_ms"]);
                let elapsed = int(&row["elapsed"]["value"]);
                assert!(start + elapsed <= now, "{name}: {row}");
                if start + elapsed == now {
                    running += 1;
                }
            }
        }
        assert!(running > 0, "no running row to check against the clock");
    }

    #[test]
    fn a_verb_that_panics_or_fails_costs_only_itself() {
        let verbs = ["tools", "files", "agents"].map(String::from);
        let mut asked = Vec::new();
        let r = round(&verbs, |verb| {
            asked.push(verb.to_string());
            match verb {
                "tools" => panic!("a bug in one verb"),
                "files" => Err("no files".into()),
                _ => Ok(json!({"n": 1})),
            }
        });
        assert_eq!(asked, verbs);
        assert_eq!(
            r,
            json!({"schema": 1, "answers": {"agents": {"n": 1}},
                "errors": {"tools": "panicked", "files": "no files"}})
        );
    }

    /// The no-prose rule (mod-pane US-001): a session whose prompt and tool
    /// output carry distinctive text; none of it reaches `cctop query coach`
    /// or `cctop query advice`, while the full words do.
    #[test]
    fn coach_and_advice_carry_no_prose() {
        use crate::transcript::Line;
        let mut s = State::new(crate::metrics::Pricing::bundled());
        s.session.alive = true;
        s.apply(&Line::parse(r#"{"type":"user","timestamp":"2026-01-01T10:00:00Z","promptSource":"typed","message":{"role":"user","content":"SECRET-PROMPT-xyz open the PR and push"}}"#).unwrap());
        // The tool inputs carry secrets too: an env assignment, arguments.
        let out = [
            (
                "TOKEN=SECRET-INPUT-def gh pr view SECRET-ARG",
                "no pull requests found for branch SECRET-OUTPUT-abc",
            ),
            (
                "gh pr view --json url",
                "no pull requests found for branch SECRET-OUTPUT-abc",
            ),
            (
                "git push sekritbranch SECRET-ARG",
                "! [rejected] SECRET-OUTPUT-abc (non-fast-forward)",
            ),
        ];
        for (i, (cmd, text)) in out.iter().enumerate() {
            let ts = format!("2026-01-01T10:0{}:00Z", i + 1);
            s.apply(&Line::parse(&format!(
                r#"{{"type":"assistant","timestamp":"{ts}","message":{{"id":"m{i}","model":"claude-opus-5","content":[{{"type":"text","text":"SECRET-MODEL-qrs"}},{{"type":"tool_use","id":"t{i}","name":"Bash","input":{{"command":"{cmd}"}}}}],"usage":{{"input_tokens":2,"cache_read_input_tokens":300000,"output_tokens":10}}}}}}"#
            )).unwrap());
            s.apply(&Line::parse(&format!(
                r#"{{"type":"user","timestamp":"{ts}","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"t{i}","content":"{text}","is_error":true}}]}},"toolUseResult":{{"stdout":"","stderr":"{text}","interrupted":false,"is_error":true}}}}"#
            )).unwrap());
        }
        s.now_ms = crate::metrics::cost::parse_ts_ms("2026-01-01T10:04:00Z").unwrap();
        let coach = coach(&s, None);
        let n = &coach["nudge"];
        assert_eq!(n["id"], "A38", "{coach:#}");
        assert_eq!(n["name"], "Claude is stuck retrying");
        assert!(n["body"]
            .as_str()
            .unwrap()
            .contains("there is no PR for this branch yet"));
        assert_eq!(
            n["evidence"][1],
            "gh pr · there is no PR for this branch yet"
        );
        assert!(n["fix_prompt"]
            .as_str()
            .unwrap()
            .ends_with("then open the PR with gh pr create --fill."));
        assert_eq!(n["actions"][0]["kind"], "key");
        assert_eq!(n["actions"][1]["kind"], "prompt");
        assert!(n["foot"].as_str().is_some_and(|f| !f.is_empty()));
        assert!(n["line3"].as_str().unwrap().contains("NOW"));
        // The headline (uncut) and the one-line forms name commands by shape:
        // `git push`, never its lowercase argument, which a word-like
        // subcommand filter alone would let through.
        assert_eq!(
            n["headline"], "3 fails in a row: gh pr ×2, git push",
            "{coach:#}"
        );
        for field in [
            &n["headline"],
            &n["line1"],
            &n["line2"],
            &coach["lines"]["l0"],
            &coach["lines"]["l1"],
            &coach["lines"]["l2"],
        ] {
            let f = field.as_str().unwrap();
            for secret in ["sekrit", "SECRET", "TOKEN="] {
                assert!(!f.contains(secret), "{secret} in {f}");
            }
        }
        // The page's sentences are among what is searched.
        assert_eq!(coach["page"]["tip"]["title"], "Stop the retries");
        for (verb, v) in [("coach", coach.clone()), ("advice", advice(&s))] {
            let text = v.to_string();
            for secret in [
                "SECRET-PROMPT",
                "SECRET-OUTPUT",
                "SECRET-MODEL",
                "SECRET-INPUT",
                "SECRET-ARG",
                "TOKEN=",
                "sekrit",
                "open the PR and push",
            ] {
                assert!(!text.contains(secret), "{verb} leaks {secret}: {text}");
            }
        }
    }

    #[test]
    fn the_deferred_prefix_row_is_marked_outside_the_total() {
        let path = std::path::Path::new("fixtures/session-r.jsonl");
        let info = crate::ui::state::SessionInfo::from_fixture(path);
        let s = crate::load::state_from(path, info);
        let rows = prefix(&s)["rows"].as_array().unwrap().clone();
        let outside: Vec<&str> = rows
            .iter()
            .filter(|r| r["in_total"] == false)
            .map(|r| r["name"].as_str().unwrap())
            .collect();
        assert_eq!(outside, [crate::prefix::DEFERRED_ROW]);
        assert!(rows.iter().all(|r| r["in_total"].is_boolean()));
    }

    #[test]
    fn located_misses_on_fixture_r() {
        let path = std::path::Path::new("fixtures/session-r.jsonl");
        let info = crate::ui::state::SessionInfo::from_fixture(path);
        let s = crate::load::state_from(path, info);
        let v = cache_object(&s);
        let kinds: Vec<&str> = v["located_misses"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["located"]["kind"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["tools_changed", "expired", "expired"]);
        let first = &v["located_misses"][0];
        assert!(first["located"]["detail"]
            .as_str()
            .unwrap()
            .starts_with("tools changed"));
        assert_eq!(first["message_id"], "msg_011CgMcApk8Wt1XX5BxnZmun");
        assert_eq!(first["tokens"]["metric_id"], "cache_write");
        // Priced at the cache-write price when the model is known.
        if let Some(usd) = first["cost"]["value"].as_f64() {
            assert!(usd > 0.0);
            assert_eq!(first["cost"]["metric_id"], "cache_miss_cost");
            assert_eq!(
                crate::metrics::registry::get("cache_miss_cost").map(|m| m.unit),
                Some("USD")
            );
        }
        // The overview's phrasing of the cause, which the pane's placed row uses.
        assert!(first["located"]["words"]
            .as_str()
            .unwrap()
            .starts_with("a new "));
        assert!(first.get("after_config_change").is_none());
    }

    #[test]
    fn query_summary_status_keys() {
        // No status sample: no key, nothing moves.
        let s = state_b();
        assert!(summary(&s).get("status").is_none());
        let mut s = s;
        s.status_facts.workspace = Some(crate::status::Workspace {
            added_dirs: vec!["/secret/a".into(), "/secret/b".into()],
            git_worktree: Some("feat".into()),
            repo: Some(crate::status::Repo {
                host: None,
                owner: Some("acme".into()),
                name: Some("shop".into()),
            }),
            ..Default::default()
        });
        s.status_facts.output_style = Some("Concise".into());
        s.status_facts.agent_name = Some("reviewer".into());
        s.status_facts.remote_session_id = Some("r-secret".into());
        s.status_facts.exceeds_200k_tokens = true;
        s.status_facts.spend_limit_usd = Some((412.0, Some(500.0)));
        s.status_facts.spend_limit_period = Some("monthly".into());
        s.status_facts.spend_limit_resets_at_ms = Some(1_790_000_000_000);
        let v = summary(&s);
        let st = &v["status"];
        assert_eq!(st["workspace"]["repo"], "acme/shop");
        assert_eq!(st["workspace"]["worktree"], "feat");
        assert_eq!(st["workspace"]["added_dirs"]["value"], 2);
        assert_eq!(
            st["workspace"]["added_dirs"]["metric_id"],
            "workspace_added_dirs"
        );
        assert_eq!(st["workspace"]["output_style"]["value"], "Concise");
        assert_eq!(st["workspace"]["output_style"]["metric_id"], "output_style");
        assert_eq!(st["workspace"]["agent"], "reviewer");
        assert_eq!(st["workspace"]["remote"], true);
        assert_eq!(st["spend_limit"]["used_usd"]["value"], 412.0);
        assert_eq!(
            st["spend_limit"]["used_usd"]["metric_id"],
            "spend_limit_usd"
        );
        assert_eq!(st["spend_limit"]["limit_usd"]["value"], 500.0);
        assert_eq!(st["spend_limit"]["period"], "monthly");
        assert_eq!(st["spend_limit"]["resets_at_ms"], 1_790_000_000_000i64);
        assert_eq!(st["exceeds_200k_tokens"]["value"], true);
        assert_eq!(
            st["exceeds_200k_tokens"]["metric_id"],
            "exceeds_200k_tokens"
        );
        // Paths and the remote id are never in the object.
        let text = v.to_string();
        assert!(
            !text.contains("/secret/") && !text.contains("r-secret"),
            "{text}"
        );
        // Without spend, the key is null.
        s.status_facts.spend_limit_usd = None;
        assert!(summary(&s)["status"]["spend_limit"].is_null());
        // The PR's link and kind: present with them, null without.
        assert!(summary(&s)["status"]["pr"].is_null());
        s.status_facts.pr_url = Some("https://github.com/acme/shop/pull/142".into());
        s.status_facts.pr_kind = Some("github".into());
        let pr = &summary(&s)["status"]["pr"];
        assert_eq!(pr["url"], "https://github.com/acme/shop/pull/142");
        assert_eq!(pr["kind"], "github");
    }

    #[test]
    fn cache_object_carries_the_shims_counters_only_from_the_shim() {
        let mut s = state_b();
        let v = cache_object(&s);
        for k in [
            "requests",
            "cache_write_tokens",
            "miss_recache_tokens",
            "last_miss_tools_added",
            "last_miss_tools_removed",
            "last_miss_system_char_delta",
        ] {
            assert!(v.get(k).is_none(), "{k} without a shim sample");
        }
        s.cache.from_shim = true;
        s.cache.requests = 49;
        s.cache.cache_write_tokens = 257_729;
        s.cache.miss_recache_tokens = 95_700;
        s.cache.last_miss_tools_added = Some(2);
        s.cache.last_miss_tools_removed = Some(0);
        s.cache.last_miss_system_delta = Some(-800);
        let v = cache_object(&s);
        for (k, val, id) in [
            ("requests", 49, "cache_requests"),
            ("cache_write_tokens", 257_729, "cache_write_shim"),
            ("miss_recache_tokens", 95_700, "cache_miss_recache"),
            ("last_miss_tools_added", 2, "cache_miss_tools_delta"),
            ("last_miss_tools_removed", 0, "cache_miss_tools_delta"),
            (
                "last_miss_system_char_delta",
                -800,
                "cache_miss_system_delta",
            ),
        ] {
            assert_eq!(v[k]["value"], val, "{k}");
            assert_eq!(v[k]["metric_id"], id, "{k}");
            assert!(crate::metrics::registry::get(id).is_some(), "{id}");
        }
        // A shim sample whose miss carried no deltas: the keys are null.
        s.cache.last_miss_tools_added = None;
        assert!(cache_object(&s)["last_miss_tools_added"].is_null());
    }

    #[test]
    fn summary_and_ledger_snapshots() {
        let s = state();
        insta::assert_snapshot!(
            "query_summary",
            serde_json::to_string_pretty(&summary(&s)).unwrap()
        );
        insta::assert_snapshot!(
            "query_ledger_last3",
            serde_json::to_string_pretty(&ledger_json(&s, Some(3))).unwrap()
        );
    }

    /// Fixture B folded into a state, as `cctop query --session` would.
    fn state_b() -> State {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
        let mut s = State::new(crate::metrics::Pricing::bundled());
        s.session = crate::ui::state::SessionInfo::from_fixture(&path);
        for l in crate::transcript::parse_file(&path).unwrap() {
            s.apply(&l);
        }
        s.session.ended_at_ms = s.last_line_at_ms;
        s
    }

    fn state_d() -> State {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-d.jsonl");
        crate::load::state_from(&path, crate::ui::state::SessionInfo::from_fixture(&path))
    }

    #[test]
    fn team_cost_is_in_the_combined_figure_and_named_only_with_a_team() {
        let d = state_d();
        let s = summary(&d);
        let team = &s["team_cost"];
        assert_eq!(team["read"], 2);
        assert_eq!(team["members"], 3);
        assert_eq!(team["usd"]["metric_id"], "team_cost");
        assert_eq!(
            team["usd"]["source"], "mixed",
            "one ledger, one priced tail"
        );
        assert_eq!(team["usd"]["approx"], true);
        let team_usd = team["usd"]["value"].as_f64().unwrap();
        let main = s["cost"]["value"].as_f64().unwrap();
        let combined = s["cost_combined"]["value"].as_f64().unwrap();
        assert!(
            (combined - (main + team_usd)).abs() < 1e-9,
            "{combined} = {main} + {team_usd}"
        );
        assert_eq!(s["cost"]["approx"], false, "the lead's own ledger is exact");
        assert_eq!(
            s["cost_combined"]["approx"], true,
            "the team's part marks it"
        );
        assert_eq!(s["cost_combined"]["source"], "mixed");
        assert!(s["agents_cost"].is_null(), "D has no subagents");
        // Console's cost body carries the same words as Panel 2.
        let dash = dashboard(&d);
        let detail: String = dash["bodies"][3]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|row| row.as_array().unwrap().iter())
            .filter_map(|seg| seg["text"].as_str())
            .collect();
        assert!(
            detail.contains("team ≈$0.48 (5 %, 2 of 3 read)"),
            "{detail}"
        );
        assert_eq!(dash["cost_combined"]["source"], "mixed");
        // No team: no key at all, so A's and B's output is what it was.
        for st in [state(), state_b()] {
            let s = summary(&st);
            assert!(s.get("team_cost").is_none(), "{}", s["team_cost"]);
        }
    }

    #[test]
    fn query_agents_carries_the_limits_only_with_the_pane_facts() {
        let mut st = state_d();
        assert!(agents(&st)["limits"].is_null());
        st.pane_facts = Some(crate::pane::PaneFacts {
            agent_limits: Some(crate::pane::AgentLimits {
                concurrent: 10,
                depth: 2,
                is_background_enabled: false,
            }),
            ..Default::default()
        });
        let l = &agents(&st)["limits"];
        assert_eq!(l["concurrent"]["value"], 10);
        assert_eq!(l["concurrent"]["metric_id"], "agent_limits");
        assert_eq!(l["depth"]["value"], 2);
        assert_eq!(l["background"], false, "a plain bool, no metric tag");
        let running = agents(&st)["agents"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["state"] == "running")
            .count();
        assert_eq!(
            l["line"],
            format!("{running} / 10 running · depth ≤ 2 · no background")
        );
    }

    #[test]
    fn query_agents_exports_the_team_only_when_there_is_one() {
        let d = state_d();
        let a = agents(&d);
        let team = &a["team"];
        assert_eq!(team["name"], "session-afd065d3");
        assert_eq!(team["source"], "config");
        assert_eq!(team["members"], 3);
        assert_eq!(team["read"], 2);
        assert_eq!(team["active"], 1);
        assert_eq!(team["missing"], json!(["diff-pane-research-3"]));
        assert_eq!(team["looked_in"].as_array().unwrap().len(), 1);
        assert_eq!(team["cost"]["metric_id"], "team_cost");
        assert_eq!(team["cost"]["source"], "mixed");
        assert_eq!(team["waste"]["metric_id"], "team_waste");
        assert!(team["waste_by_reason"]["idle"].is_object());
        assert!(team["waste_by_reason"]["errored"].is_object());
        let rows = a["teammates"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        let real = &rows[0];
        assert_eq!(real["name"], "diff-pane-research");
        assert_eq!(real["state"], "ended");
        assert_eq!(real["status"], "ended");
        assert_eq!(real["cost"]["source"], "ledger");
        assert_eq!(real["cost"]["approx"], false);
        assert_eq!(real["context"]["metric_id"], "teammate_context");
        assert_eq!(real["tokens"]["metric_id"], "teammate_tokens");
        assert_eq!(real["turns"]["machine"]["value"], 1);
        assert_eq!(real["turns"]["human"]["metric_id"], "teammate_turns");
        assert!(real["path"].as_str().unwrap().ends_with(".jsonl"));
        assert_eq!(rows[1]["state"], "active");
        assert_eq!(rows[1]["cost"]["source"], "priced");
        assert!(rows[1]["status"].is_null());
        let missing = &rows[2];
        assert_eq!(missing["state"], "missing");
        assert_eq!(missing["status"], "no transcript");
        assert!(missing["cost"].is_null() && missing["tokens"].is_null());
        assert!(missing["path"].is_null());
        // A, B and C: no `team` key, `teammates` the config's list as before.
        for st in [state(), state_b()] {
            let a = agents(&st);
            assert!(a.get("team").is_none());
            assert_eq!(a["teammates"], json!([]));
        }
    }

    #[test]
    fn sources_rows_sum_to_the_size_and_name_the_reference() {
        let a = state();
        let s = sources(&a);
        let size = s["size"]["value"].as_u64().unwrap();
        let rows = s["rows"].as_array().unwrap();
        assert_eq!(
            rows.len(),
            12,
            "eight sources, thinking, inputs, prose, other"
        );
        let sum: u64 = rows
            .iter()
            .map(|r| r["tokens"]["value"].as_u64().unwrap())
            .sum();
        assert_eq!(s["prefix"]["value"].as_u64().unwrap() + sum, size);
        assert_eq!(s["since"]["kind"], "session-start");
        assert_eq!(s["mode"], "estimated");
        assert!(!s["files"].as_array().unwrap().is_empty());
        assert_eq!(s["files"][0]["read"]["metric_id"], "file_tokens");
        let exact: Vec<&str> = rows
            .iter()
            .filter(|r| r["tokens"]["approx"] == false)
            .map(|r| r["source"].as_str().unwrap())
            .collect();
        assert_eq!(exact, ["thinking", "prose"]);
        let b = state_b();
        let s = sources(&b);
        assert_eq!(s["since"]["kind"], "model switch");
        assert!(s["since"]["delta"].as_i64().unwrap() < 0);
    }

    /// `cctop query overview`: five charts, each verdict tagged with a
    /// registered id; a derived session without its transcript has no chain.
    #[test]
    fn overview_carries_five_charts_with_registered_verdicts() {
        let s = state_b();
        let v = overview(&s, 50);
        assert_eq!(v["schema"], 1);
        let charts = v["charts"].as_array().unwrap();
        assert_eq!(charts.len(), 5);
        for c in charts {
            let id = c["verdict"]["metric_id"].as_str().unwrap();
            assert!(registry::get(id).is_some(), "{id} not registered");
            assert!(
                ["good", "watch", "act"].contains(&c["verdict"]["level"].as_str().unwrap()),
                "{c}"
            );
            assert!(c["spec"]["kind"].is_string() && c["fallback_cells"]["cells"].is_string());
        }
        assert!(v["footer"].as_str().unwrap().contains("at API prices"));
    }

    #[test]
    fn fixture_b_dashboard_snapshot() {
        let s = state_b();
        let d = dashboard(&s);
        insta::assert_snapshot!(
            "query_dashboard_b",
            serde_json::to_string_pretty(&d).unwrap()
        );
    }

    #[test]
    fn fixture_b_summary_snapshot() {
        let s = state_b();
        let sum = summary(&s);
        assert_eq!(sum["turns"]["value"], 6);
        assert_eq!(sum["context"]["compactions"]["value"], 1);
        assert_eq!(sum["cache"]["source"], "transcript");
        insta::assert_snapshot!(
            "query_summary_b",
            serde_json::to_string_pretty(&sum).unwrap()
        );
        insta::assert_snapshot!(
            "query_events_b_tail",
            serde_json::to_string_pretty(&events(&s, Some(5 * 60_000))).unwrap()
        );
    }

    #[test]
    fn shapes_and_missing_sources() {
        let s = state();
        let sum = summary(&s);
        assert_eq!(sum["limits"]["source"], "missing");
        assert_eq!(sum["limits"]["hint"], "run cctop install");
        assert_eq!(sum["context"]["size"]["metric_id"], "context_size");
        assert_eq!(sum["context"]["size"]["approx"], true, "no shim → est");
        assert_eq!(sum["cost"]["approx"], false, "cost-state present");
        let t = tools(&s);
        assert_eq!(t["tools"][0]["tool"], "mcp:claude-in-chrome");
        assert_eq!(t["top_ctx"].as_array().unwrap().len(), 5);
        let f = files(&s);
        assert_eq!(f.as_array().unwrap().len(), 4);
        assert_eq!(f[0]["lines_added"]["source"], "missing");
        let a = agents(&s);
        assert_eq!(a["agents"][0]["type"], "fork");
        assert_eq!(a["mcp"]["source"], "missing");
        let adv = advice(&s);
        assert_eq!(adv["schema"], 2);
        assert_eq!(adv["session_mode"], "interactive");
        let items = adv["items"].as_array().unwrap();
        assert!(!items.is_empty());
        assert!(items
            .iter()
            .all(|x| x["explain"].is_string() && x["class"].is_string()));
        assert_eq!(
            adv["primary"]["rule"], items[0]["rule"],
            "the slot occupant leads"
        );
        assert!(adv["snoozed"].as_array().unwrap().is_empty());
        let p = prefix(&s);
        assert_eq!(p["total"]["value"], 60_582);
        // The fixture's last prompt came 9 min after its last event.
        let ev = events(&s, Some(15 * 60_000));
        assert!(!ev.as_array().unwrap().is_empty());
        // Only events on the clock's last millisecond (the interrupt note
        // and the cost-state written with it) are "since 1 ms".
        let last = s.clock_ms() - 1;
        assert!(events(&s, Some(1))
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["at_ms"].as_i64().unwrap() >= last));
        assert_eq!(events(&s, None).as_array().unwrap().len(), s.events.len());
        assert_eq!(explain("cache_hit_ratio")["panel"], "Tokens & Cost");
        assert!(explain("nope")["error"].is_string());
        assert_eq!(parse_since("10m"), Some(600_000));
        assert_eq!(parse_since("2h"), Some(7_200_000));
        assert_eq!(parse_since("4w"), Some(4 * 7 * 86_400_000));
        assert_eq!(parse_since("x"), None);
    }

    #[test]
    fn workflows_carry_the_verdict_and_old_keys_keep_their_meaning() {
        let state = crate::workflow_runs::test_support::state_with_run(); // Task 9 switches this to fixture W
        let v = agents(&state);
        let w = &v["workflows"][0];
        for k in [
            "run",
            "launched",
            "done",
            "failed",
            "empty_result",
            "agents",
            "cost",
            "waste",
        ] {
            assert!(w.get(k).is_some(), "{k}");
        }
        assert_eq!(w["phases"][0]["title"], "Verify");
        assert_eq!(w["phases"][0]["pointer"]["call"], "pipeline");
        assert!(w["detail"].as_array().unwrap().len() >= 4);
        assert!(w["detail_narrow"].as_array().unwrap().len() >= 4);
        assert!(w["row"].as_str().unwrap().contains("✗4"));
        assert_eq!(w["state"], "completed");
        assert_eq!(w["waste_pct"]["unit"], "%");
        assert_eq!(w["waste_pct"]["metric_id"], "workflow_waste_pct");
        assert_eq!(w["failed_usd"]["metric_id"], "workflow_failed_usd");
        assert_eq!(w["fixes"][0]["cause"], "rate_limit_first");
        assert_eq!(w["phases"][0]["causes"]["rate_limit_first"], 3);
        for rows in [&w["detail"], &w["detail_narrow"]] {
            for r in rows.as_array().unwrap() {
                assert!(!r.as_str().unwrap().ends_with(' '), "{r}");
            }
        }
    }

    #[test]
    fn fix_lines_wrap_at_56_and_keep_the_advice() {
        // Review Focus 8
        let s = crate::workflow_runs::test_support::state_with_run();
        let rows = crate::agent_ledger::rows(&s, crate::agent_ledger::Sort::Waste, false);
        let g = &crate::agent_ledger::workflow_groups(&s, &rows)[0];
        let lines = crate::workflow_runs::detail_lines(g, crate::workflow_runs::DETAIL_NARROW);
        assert!(
            lines
                .iter()
                .all(|l| l.chars().count() <= 52 && !l.ends_with(' ')),
            "{lines:#?}"
        );
        let flat = lines
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(flat.contains("batch this phase's items, or lower its effort/model"));
    }

    #[test]
    fn dashboard_reports_dropped_thinking_on_fixture_t() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-t.jsonl");
        let s = crate::load::state_from(&path, crate::ui::state::SessionInfo::from_fixture(&path));
        let v = dashboard(&s);
        assert_eq!(v["thinking_dropped"]["blocks"], 10);
        assert_eq!(v["thinking_dropped"]["turns"], 10);
        assert_eq!(
            v["thinking_dropped"]["by_kind"]["messagesHistoryChanged"],
            10
        );
        // Absent where nothing was dropped.
        assert!(dashboard(&state())["thinking_dropped"].is_null());
    }

    #[test]
    fn dashboard_carries_hook_overhead_only_when_traces_exist() {
        let mut state = State::new(crate::metrics::Pricing::bundled());
        assert!(dashboard(&state).get("hook_overhead").is_none());
        let ids = |ms: u64| crate::otel::SpanIds {
            trace_id: "t".into(),
            span_id: "s".into(),
            parent_span_id: None,
            start_ns: 0,
            end_ns: ms * 1_000_000,
        };
        state.apply_otel(&crate::otel::SessionData {
            spans: vec![
                crate::otel::Span::Hook {
                    ids: ids(700),
                    hook_event: Some("Stop".into()),
                    hook_name: None,
                    num_hooks: None,
                    duration_ms: Some(700),
                    num_blocking: None,
                },
                crate::otel::Span::Hook {
                    ids: ids(100),
                    hook_event: Some("PreToolUse".into()),
                    hook_name: None,
                    num_hooks: None,
                    duration_ms: None,
                    num_blocking: None,
                },
            ]
            .into(),
            ..Default::default()
        });
        let v = &dashboard(&state)["hook_overhead"];
        assert_eq!(v["total_ms"], 800);
        assert_eq!(v["by_event"]["Stop"], 700);
        assert_eq!(v["by_event"]["PreToolUse"], 100);
        assert_eq!(v["metric_id"], "hook_overhead");
    }

    #[test]
    fn dashboard_carries_elicitation_waits_only_once_a_server_asked() {
        let mut state = State::new(crate::metrics::Pricing::bundled());
        assert!(dashboard(&state).get("elicitation_waits").is_none());
        let hook = |event: &str, at: i64, action: &str| crate::hooks::HookEvent {
            at,
            event: event.into(),
            session_id: "s".into(),
            tool_use_id: None,
            tool_name: None,
            payload: json!({"mcp_server_name": "github", "action": action}),
        };
        state.apply_hook(&hook("Elicitation", 1_000, ""));
        assert_eq!(dashboard(&state)["elicitation_waits"]["open"], 1);
        state.apply_hook(&hook("ElicitationResult", 4_000, "accept"));
        let v = &dashboard(&state)["elicitation_waits"];
        assert_eq!(v["count"], 1);
        assert_eq!(v["total_wait_ms"], 3_000);
        assert_eq!(v["accept"], 1);
        assert_eq!(v["open"], 0);
        assert_eq!(v["metric_id"], "elicitation_wait");
    }

    #[test]
    fn dashboard_reports_the_budget_on_fixture_s() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-s.jsonl");
        let s = crate::load::state_from(&path, crate::ui::state::SessionInfo::from_fixture(&path));
        let v = dashboard(&s);
        assert_eq!(v["budget_usd"]["total"]["value"], 12.0);
        assert!(v["budget_usd"]["text"]
            .as_str()
            .unwrap()
            .starts_with("budget $"));
        assert_eq!(v["budget_usd"]["total"]["metric_id"], "budget_usd");
        // Absent where the session has no budget.
        assert!(dashboard(&state()).get("budget_usd").is_none());
    }
}

#[cfg(test)]
mod autocompact_surfaces {
    use super::*;
    use crate::ui::state::SessionInfo;

    fn fixture(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("fixtures/{name}.jsonl"))
    }
    fn text(segments: &Value) -> String {
        segments
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s["text"].as_str())
            .collect()
    }
    fn context_body(d: &Value) -> (usize, &Value) {
        d["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .find(|(_, b)| b["id"] == "context")
            .unwrap()
    }
    fn row1(d: &Value) -> String {
        text(&context_body(d).1["rows"][0])
    }
    fn context_light_line(d: &Value) -> String {
        let l = d["lights"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["id"] == "context")
            .unwrap();
        l["lines"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|l| l.as_str())
            .find(|l| l.starts_with("threshold "))
            .unwrap()
            .to_string()
    }
    fn chart<'a>(d: &'a Value, id: &str) -> &'a Value {
        d["charts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .unwrap()
    }

    #[test]
    fn the_surfaces_show_one_threshold_marked_as_an_estimate() {
        let (at, s) = crate::load::test_support::state_at("session-r", "2.1.353");
        let dash = answer(&s, "dashboard", 30).unwrap();
        assert!(
            row1(&dash).contains("autocompact ≈367k   ≈219k left"),
            "{}",
            row1(&dash)
        );
        let cell = text(&dash["cells"][0]["label"]);
        assert!(cell.ends_with("≈219k left"), "{cell}");
        let coach = answer(&s, "coach", 30).unwrap();
        let line = context_light_line(&coach);
        assert!(
            line.starts_with("threshold ≈367k · ≈219k left · "),
            "{line}"
        );
        let ov = answer(&s, "overview", 30).unwrap();
        let t = &chart(&ov, "context")["spec"]["thresholds"][0];
        assert_eq!(
            (t["name"].as_str(), t["y"].as_f64()),
            (Some("auto-compact ≈"), Some(367_000.0))
        );
        // The TUI draws the same cell and chart, and its panel names the
        // source.
        let mut app = crate::app::App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        crate::attach::attach_headless(&mut app, &at.path, SessionInfo::from_fixture(&at.path));
        app.state.console_body = Some(context_body(&dash).0);
        app.state.console_detail = true;
        let screen = crate::app::render_to_string(&app, 120, 40);
        assert!(screen.contains("1: ctx 15% · ≈219k left"), "{screen}");
        assert!(screen.contains("auto-compact ≈ 367k"), "{screen}");
        app.state.console_body = None;
        app.state.open = Some(1);
        let screen = crate::app::render_to_string(&app, 120, 51);
        assert!(
            screen.contains("autocompact ≈367k (auto, estimate)"),
            "{screen}"
        );
        // The same fixture as committed (2.1.310): the model's own window,
        // no mark.
        let s = crate::load::state_from(
            &fixture("session-r"),
            SessionInfo::from_fixture(&fixture("session-r")),
        );
        let dash = answer(&s, "dashboard", 30).unwrap();
        let r = row1(&dash);
        assert!(r.contains("autocompact 967k   ") && !r.contains('≈'), "{r}");
        assert!(!text(&dash["cells"][0]["label"]).contains('≈'));
        assert!(
            context_light_line(&answer(&s, "coach", 30).unwrap()).starts_with("threshold 967k · ")
        );
        let ov = answer(&s, "overview", 30).unwrap();
        assert_eq!(
            chart(&ov, "context")["spec"]["thresholds"][0]["name"].as_str(),
            Some("auto-compact")
        );
    }
}

#[cfg(test)]
mod savings {
    use super::*;

    /// #93: whatever names a tip names one saving.
    #[test]
    fn one_tip_one_saving() {
        use crate::advisor::rules::witness;
        let mut sessions = witness::every_state();
        for (name, s) in witness::every_state() {
            let mut s = s;
            witness::unpriced(&mut s);
            sessions.push((format!("{name} without a price"), s));
        }
        let mut told = std::collections::BTreeMap::new();
        for (name, s) in sessions {
            let engine = advisor::Engine::for_state(&s);
            let advice = advice_of(&engine);
            let coach = crate::coach::snapshot(&s, &engine);
            let dashboard =
                serde_json::to_string(&crate::dashboard::snapshot(&s, &engine)).unwrap();
            // A hard stop is avoided, not saved.
            assert!(!dashboard.contains("saves avoids"), "{name}");
            let Some(n) = &coach.nudge else { continue };
            let a = &engine.current[0];
            assert_eq!(n.saving, a.worth.short(), "{name}");
            assert_eq!(advice["primary"]["saving"], n.saving, "{name}");
            assert_eq!(advice["items"][0]["saving"], n.saving, "{name}");
            let said = a.worth.said();
            assert!(dashboard.contains(&said), "{name}: {said}");
            let is_said = dashboard.contains("\"    saves ") || said == "avoids a hard stop";
            assert_eq!(is_said, !said.is_empty(), "{name}: {said}");
            if let Some(after) = &coach.page.after {
                let usd = a.worth.figure().unwrap();
                assert!(usd.starts_with('$'), "{name}: {usd}");
                assert_eq!(after.words[1], format!("{usd} less"), "{name}");
                *told.entry("after /clear").or_insert(0) += 1;
            }
            let kind = match a.worth {
                crate::worth::Worth::Usd { .. } => "dollars",
                crate::worth::Worth::Tokens { .. } => "tokens",
                crate::worth::Worth::Time { .. } => "time",
                crate::worth::Worth::Avoids => "a hard stop",
                crate::worth::Worth::Nothing => "nothing",
            };
            *told.entry(kind).or_insert(0) += 1;
        }
        assert_eq!(told.len(), 6, "{told:?}");
        assert!(told["dollars"] >= 3 && told["tokens"] >= 1, "{told:?}");
    }
}
