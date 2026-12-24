//! What runs in the background: the commands of the transcript that nothing
//! has ended yet, and what the last `Stop` hook listed besides them. A command
//! has the name every page gives it; its line, its description and its output
//! are never read.

use std::collections::HashSet;

use crate::tools::Call;
use crate::ui::state::BackgroundTask;
use crate::ui::State;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub name: String,
    /// Epoch ms; none for what only the hook knows.
    pub started_at_ms: Option<i64>,
}

/// What still runs in the background, the longest first.
///
/// In doubt it runs: a command ends with a notification, with a `TaskStop`
/// that worked, with the session's process, or when a `Stop` hook after its
/// start no longer lists it.
pub fn running(state: &State) -> Vec<Command> {
    if !state.session.alive {
        return Vec::new();
    }
    let calls = &state.tools.calls;
    let is_command = |c: &&Call| c.name == "Bash" && c.background && !c.is_error;
    let commands = || {
        let started = calls.iter().filter(is_command);
        started.filter_map(|c| Some((c, c.task_id.as_deref()?, c.started_at?)))
    };
    let stopped: HashSet<&str> = calls
        .iter()
        .filter(|c| matches!(c.name.as_str(), "TaskStop" | "KillShell"))
        .filter(|c| c.finished_at.is_some() && !c.is_error)
        .filter_map(|c| c.task_id.as_deref())
        .collect();
    let has_ended = |id: &str| state.ended_tasks.contains(id) || stopped.contains(id);

    let of_this_process = |at: i64| state.session.started_at_ms.is_none_or(|p| at >= p);

    // The hook's list is of all that runs, also of what a helper started.
    let known: HashSet<&str> = commands().map(|(_, id, _)| id).collect();
    let listed: Vec<&BackgroundTask> = state
        .session
        .background_tasks
        .iter()
        .filter(|t| !is_final(&t.status))
        .filter(|_| state.session.tasks_listed_at.is_none_or(of_this_process))
        .collect();
    let is_unlisted = |id: &str, at: i64| {
        state.session.tasks_listed_at.is_some_and(|t| t > at) && !listed.iter().any(|t| t.id == id)
    };

    let mut out: Vec<Command> = commands()
        .filter(|(c, id, at)| {
            !has_ended(id) && !has_ended(&c.id) && of_this_process(*at) && !is_unlisted(id, *at)
        })
        .map(|(c, _, at)| Command {
            name: name_of(c),
            started_at_ms: Some(at),
        })
        .collect();
    out.sort_by_key(|c| c.started_at_ms);
    let others = listed.iter().filter(|t| !has_ended(&t.id));
    let others = others.filter(|t| !known.contains(t.id.as_str()));
    out.extend(others.filter_map(|t| {
        Some(Command {
            name: kind_name(&t.kind)?,
            started_at_ms: None,
        })
    }));
    out
}

fn is_final(status: &str) -> bool {
    matches!(status, "completed" | "failed" | "killed" | "stopped")
}

fn name_of(c: &Call) -> String {
    match crate::failures::output_of(c) {
        name if name.is_empty() => "a command".into(),
        name => name,
    }
}

/// `a monitor`, `a command`; nothing for a kind that has a place of its own on
/// the page.
fn kind_name(kind: &str) -> Option<String> {
    if kind == "shell" {
        return Some("a command".into());
    }
    let elsewhere = ["agent", "workflow", "teammate"];
    if elsewhere.iter().any(|k| kind.contains(k)) {
        return None;
    }
    let is_word = !kind.is_empty()
        && kind.len() <= 20
        && kind.chars().all(|c| c.is_ascii_lowercase() || c == '_');
    let word = if is_word { kind } else { "task" };
    let article = if word.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    Some(format!("{article} {}", word.replace('_', " ")))
}

/// What the tests of the pages need to put into a session.
#[cfg(test)]
pub(crate) mod tests_support {
    use crate::advisor::rules::witness::call;
    use crate::hooks::HookEvent;
    use crate::transcript::Line;
    use crate::ui::State;

    /// `cmd` started in the background as task `id`, at `ts`.
    pub fn starts(s: &mut State, id: &str, ts: &str, cmd: &str) {
        let input = serde_json::json!({"command": cmd, "run_in_background": true}).to_string();
        let result = format!(
            r#","toolUseResult":{{"stdout":"","stderr":"","interrupted":false,"backgroundTaskId":"{id}"}}"#
        );
        call(
            s,
            &format!("call-{id}"),
            ts,
            "Bash",
            &input,
            "started",
            &result,
        );
    }

    /// The notification of task `id`, started by the call `tool`.
    pub fn notified(s: &mut State, id: &str, tool: &str, ts: &str, status: &str) {
        let text = format!("<task-notification><task-id>{id}</task-id><tool-use-id>{tool}</tool-use-id><status>{status}</status><summary>s</summary><result>four</result></task-notification>");
        let text = serde_json::to_string(&text).unwrap();
        s.apply(&Line::parse(&format!(r#"{{"type":"queue-operation","operation":"enqueue","timestamp":"{ts}","content":{text}}}"#)).unwrap());
    }

    /// A `Stop` hook at `ts` that lists `(id, kind)`.
    pub fn listed(s: &mut State, ts: &str, tasks: &[(&str, &str)]) {
        let tasks: Vec<_> = tasks
            .iter()
            .map(|(id, kind)| serde_json::json!({"id": id, "type": kind, "status": "running"}))
            .collect();
        s.apply_hook(&HookEvent {
            at: crate::metrics::cost::parse_ts_ms(ts).unwrap(),
            event: "Stop".into(),
            session_id: "s".into(),
            tool_use_id: None,
            tool_name: None,
            payload: serde_json::json!({ "background_tasks": tasks }),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::*;
    use super::*;
    use crate::advisor::rules::witness::call;
    use crate::files_page::tests_support::{at, session};
    use crate::metrics::cost::parse_ts_ms;

    /// `npm run dev` in the background since turn 1.
    fn dev() -> State {
        session(3, |s, t| {
            if t == 1 {
                starts(s, "b1", &at(t, 9), "npm run dev");
            }
        })
    }

    fn names(s: &State) -> Vec<String> {
        running(s).into_iter().map(|c| c.name).collect()
    }

    #[test]
    fn a_command_runs_until_told_otherwise() {
        let s = dev();
        let started = parse_ts_ms(&at(1, 9));
        let one = Command {
            name: "npm run dev".into(),
            started_at_ms: started,
        };
        assert_eq!(running(&s), [one]);
        for status in ["completed", "failed", "killed"] {
            // By the task's id, and by the call's alone.
            for (id, tool) in [("b1", "other"), ("other", "call-b1")] {
                let mut s = dev();
                notified(&mut s, id, tool, &at(3, 1), status);
                assert!(running(&s).is_empty(), "{status}");
            }
        }
        let mut s = dev();
        notified(&mut s, "b1", "call-b1", &at(3, 1), "running");
        assert_eq!(running(&s).len(), 1);
        for (tool, key) in [("TaskStop", "task_id"), ("KillShell", "shell_id")] {
            for (extra, left) in [("", 0), (r#","is_error":true"#, 1)] {
                let mut s = dev();
                let input = format!(r#"{{"{key}":"b1"}}"#);
                call(&mut s, "stop", &at(3, 1), tool, &input, "x", extra);
                assert_eq!(running(&s).len(), left, "{tool}{extra}");
            }
        }
        // One that never started.
        let s = session(1, |s, t| {
            let input = r#"{"command":"npm run dev","run_in_background":true}"#;
            call(
                s,
                "c",
                &at(t, 9),
                "Bash",
                input,
                "no",
                r#","is_error":true"#,
            );
        });
        assert!(running(&s).is_empty());
    }

    /// A recorded one: fixture C's command failed in the background, and its
    /// notification names the call.
    #[test]
    fn a_recorded_command_ends_with_its_notification() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-c.jsonl");
        let mut s =
            crate::load::state_from(&path, crate::ui::state::SessionInfo::from_fixture(&path));
        s.session.alive = true;
        assert!(s
            .tools
            .calls
            .iter()
            .any(|c| c.background && c.name == "Bash"));
        assert!(running(&s).is_empty());
        s.ended_tasks.clear();
        assert_eq!(running(&s).len(), 1);
    }

    #[test]
    fn the_hooks_list_ends_only_what_it_knows() {
        for (ts, tasks, left) in [
            (at(2, 0), vec![], 0),
            (at(2, 0), vec![("m1", "monitor")], 0),
            (at(2, 0), vec![("b1", "shell")], 1),
            // What a helper started is no doubt about our own.
            (at(2, 0), vec![("elsewhere", "shell")], 0),
            (at(2, 0), vec![("elsewhere", "shell"), ("b1", "shell")], 1),
            (at(1, 1), vec![], 1),
        ] {
            let mut s = dev();
            listed(&mut s, &ts, &tasks);
            let commands = running(&s);
            let known = commands.iter().filter(|c| c.name == "npm run dev");
            assert_eq!(known.count(), left, "{ts} {tasks:?}");
        }
    }

    /// A `Stop` that says nothing of tasks ends none.
    #[test]
    fn a_stop_without_a_list_ends_nothing() {
        let stop = |s: &mut State| {
            s.apply_hook(&crate::hooks::HookEvent {
                at: parse_ts_ms(&at(3, 0)).unwrap(),
                event: "Stop".into(),
                session_id: "s".into(),
                tool_use_id: None,
                tool_name: None,
                payload: serde_json::json!({}),
            });
        };
        let mut s = dev();
        stop(&mut s);
        assert_eq!(names(&s), ["npm run dev"]);
        // One that a list has ended does not come back.
        let mut s = dev();
        listed(&mut s, &at(2, 0), &[("m", "monitor")]);
        stop(&mut s);
        assert_eq!(names(&s), ["a monitor"]);
        // Also after one that listed it.
        let mut s = dev();
        listed(&mut s, &at(2, 0), &[("b1", "shell")]);
        stop(&mut s);
        assert_eq!(names(&s), ["npm run dev"]);
    }

    #[test]
    fn nothing_runs_after_the_session() {
        let mut s = dev();
        s.session.started_at_ms = parse_ts_ms(&at(2, 0));
        assert!(running(&s).is_empty());
        s.session.started_at_ms = parse_ts_ms(&at(0, 0));
        assert_eq!(running(&s).len(), 1);
        s.session.alive = false;
        assert!(running(&s).is_empty());
    }

    /// Only the hook knows it: it is named by its kind.
    #[test]
    fn a_helpers_command_is_counted() {
        let mut s = dev();
        listed(&mut s, &at(2, 0), &[("b1", "shell"), ("sub", "shell")]);
        assert_eq!(names(&s), ["npm run dev", "a command"]);
        // The list of an earlier process is not of this one.
        s.session.started_at_ms = parse_ts_ms(&at(2, 30));
        assert!(names(&s).is_empty());
        s.refresh_tasks(Vec::new());
        assert!(s.tasks.is_empty(), "nor on the list: {:?}", s.tasks);
    }

    #[test]
    fn a_command_line_is_never_shown() {
        for (cmd, name) in [
            ("TOKEN=hunter2 npm run dev -- --key hunter2", "npm run dev"),
            ("$(cat hunter2)", "a command"),
        ] {
            let s = session(1, |s, t| starts(s, "b", &at(t, 9), cmd));
            let all = running(&s);
            assert_eq!(all[0].name, name);
            assert!(!format!("{all:?}").contains("hunter2"));
        }
    }

    #[test]
    fn a_task_of_another_kind_has_its_kind() {
        let mut s = dev();
        let tasks = [
            ("m", "monitor"),
            ("a", "agent"),
            ("w", "workflow"),
            ("b1", "shell"),
        ];
        listed(&mut s, &at(2, 0), &tasks);
        assert_eq!(names(&s), ["npm run dev", "a monitor"]);
        assert_eq!(running(&s)[1].started_at_ms, None);
        notified(&mut s, "m", "x", &at(3, 0), "completed");
        assert_eq!(names(&s), ["npm run dev"]);
        assert_eq!(kind_name("Say hello").as_deref(), Some("a task"));
    }

    #[test]
    fn the_longest_first() {
        let s = session(3, |s, t| {
            let id = format!("b{t}");
            starts(s, &id, &at(t, 9), ["", "make a", "make b", "make c"][t]);
        });
        assert_eq!(names(&s), ["make a", "make b", "make c"]);
    }
}
