//! cctop library: collectors, metrics and UI. The `cctop` binary is a thin
//! CLI over this crate so that every number is reachable from tests and from
//! `cctop query`.

pub mod advisor;
pub mod advisor_page;
pub mod agent_ledger;
pub mod agents;
pub mod agents_page;
pub mod alerts;
pub mod app;
pub mod ask;
pub mod attach;
pub mod background;
pub mod baseline;
pub mod big;
pub mod cells;
pub mod claude_home;
pub mod clock;
pub mod coach;
pub mod coach_page;
pub mod coach_stats;
pub mod config;
pub mod context_spool;
pub mod copy_docs;
pub mod dashboard;
pub mod discover;
pub mod events;
pub mod events_page;
pub mod failures;
pub mod files;
pub mod files_page;
pub mod git;
pub mod harness_facts;
pub mod history;
pub mod hooks;
pub mod insights;
pub mod install;
pub mod ledger;
pub mod lineage;
pub mod load;
pub mod mcp;
pub mod metrics;
pub mod open_failure;
pub mod otel;
pub mod overview;
pub mod overview_page;
pub mod pacer;
pub mod pane;
pub mod pane_draw;
pub mod phase;
pub mod prefix;
pub mod procenv;
pub mod procs;
pub mod query;
pub mod registry;
pub mod replay;
pub mod report;
pub mod requests;
pub mod series;
pub mod serve;
pub mod servers;
pub mod split;
pub mod spool_sweep;
pub mod status;
pub mod tail;
pub mod tasks;
pub mod team;
pub mod theme;
pub mod tools;
pub mod tools_page;
pub mod transcript;
pub mod ui;
pub mod verdict;
pub mod workflow_runs;
pub mod workflow_script;
pub mod worth;

/// `~/.claude/projects/<cwd-slug>/<sessionId>.jsonl` for a registry session.
/// Claude Code derives the slug by replacing every non-alphanumeric byte of
/// the absolute cwd with `-`.
pub fn transcript_path(s: &registry::Session) -> std::path::PathBuf {
    let slug = slug(&s.cwd);
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    home.join(".claude")
        .join("projects")
        .join(slug)
        .join(format!("{}.jsonl", s.session_id))
}

/// Claude Code's project slug for a working directory: every non-alphanumeric
/// character of the absolute path becomes `-`.
pub fn slug(cwd: &std::path::Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}
