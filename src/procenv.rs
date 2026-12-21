//! The `claude` process's environment, for the handful of variables that
//! change how Claude Code behaves (autocompact overrides, the cache TTL
//! source, reminders). Read from `ps eww` on macOS and `/proc/<pid>/environ`
//! on Linux; only allowlisted keys are kept, and secrets are never read.
//! Of the command line only the value after `--autocompact` is read
//! ([`env_and_flag`]).

use std::collections::BTreeMap;
use std::process::Command;

/// Variables cctop reads. Values are kept for these; presence only for
/// [`PRESENCE_ONLY`].
pub const KEYS: &[&str] = &[
    "CLAUDE_CODE_AUTO_COMPACT_WINDOW",
    "CLAUDE_AUTOCOMPACT_PCT_OVERRIDE",
    "DISABLE_AUTO_COMPACT",
    "DISABLE_COMPACT",
    "CLAUDE_CODE_TOTAL_TOKENS_REMINDER",
    "CLAUDE_CODE_ENABLE_FUNCTION_HOOKS",
    "CLAUDE_CODE_ENTRYPOINT",
    "MAX_THINKING_TOKENS",
    "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
    "OTEL_METRIC_EXPORT_INTERVAL",
];

/// Variables whose presence matters and whose value must never be read.
pub const PRESENCE_ONLY: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
];

/// The value of `flag` (`--x v` or `--x=v`; the last one wins) in a
/// process's arguments; `None` when it is absent or has no value.
pub fn flag_value(args: &[String], flag: &str) -> Option<String> {
    let prefix = format!("{flag}=");
    let mut found = None;
    for (i, arg) in args.iter().enumerate() {
        if let Some(v) = arg.strip_prefix(&prefix) {
            found = Some(v.to_string());
        } else if arg == flag {
            found = args
                .get(i + 1)
                .filter(|v| !v.starts_with('-'))
                .map(|v| v.to_string());
        }
    }
    found.filter(|v| !v.is_empty())
}

/// The allowlisted variables of process `pid` (value, or `"<set>"` for the
/// presence-only ones) and the value of `flag` on its command line. Linux
/// reads `/proc/<pid>/environ` and `cmdline`; elsewhere one `ps eww`, whose
/// line holds the arguments and then the environment. Only the flag's value
/// leaves this function of the command line: the rest is dropped unread,
/// because an argument can be a prompt (read-only, no prose).
pub fn env_and_flag(pid: u32, flag: &str) -> (BTreeMap<String, String>, Option<String>) {
    #[cfg(target_os = "linux")]
    {
        let split = |bytes: Vec<u8>| -> Vec<String> {
            bytes
                .split(|b| *b == 0)
                .map(|s| String::from_utf8_lossy(s).into_owned())
                .collect()
        };
        if let Ok(env) = std::fs::read(format!("/proc/{pid}/environ")) {
            let args = std::fs::read(format!("/proc/{pid}/cmdline"))
                .map(split)
                .unwrap_or_default();
            return (filter(split(env).into_iter()), flag_value(&args, flag));
        }
    }
    let Ok(out) = Command::new("ps")
        .args(["eww", "-o", "command=", "-p", &pid.to_string()])
        .output()
    else {
        return (BTreeMap::new(), None);
    };
    from_ps(&String::from_utf8_lossy(&out.stdout), flag)
}

/// [`env_and_flag`] from a `ps eww -o command=` line. Split on whitespace,
/// so a value with spaces is not read whole (a size has none); a "value"
/// with `=` is the first variable, not the flag's.
pub fn from_ps(line: &str, flag: &str) -> (BTreeMap<String, String>, Option<String>) {
    let words: Vec<String> = line.split_whitespace().map(str::to_string).collect();
    let value = flag_value(&words, flag).filter(|v| !v.contains('='));
    (filter(words.into_iter()), value)
}

/// Keep only the allowlisted `KEY=VALUE` pairs.
pub fn filter(pairs: impl Iterator<Item = String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for pair in pairs {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if KEYS.contains(&k) {
            out.insert(k.to_string(), v.to_string());
        } else if PRESENCE_ONLY.contains(&k) {
            out.insert(k.to_string(), "<set>".to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_keeps_allowlisted_keys_and_hides_secrets() {
        let env = filter(
            [
                "CLAUDE_CODE_AUTO_COMPACT_WINDOW=400000",
                "ANTHROPIC_API_KEY=sk-ant-secret",
                "CLAUDE_CODE_MESSAGING_TOKEN=nope",
                "HOME=/x",
                "garbage",
            ]
            .into_iter()
            .map(String::from),
        );
        assert_eq!(env["CLAUDE_CODE_AUTO_COMPACT_WINDOW"], "400000");
        assert_eq!(env["ANTHROPIC_API_KEY"], "<set>");
        assert!(!env.contains_key("CLAUDE_CODE_MESSAGING_TOKEN"));
        assert!(!env.contains_key("HOME"));
        assert_eq!(env.len(), 2);
        // Our own process: the call works and returns only allowlisted keys.
        let (own, _) = env_and_flag(std::process::id(), "--autocompact");
        assert!(own
            .keys()
            .all(|k| KEYS.contains(&k.as_str()) || PRESENCE_ONLY.contains(&k.as_str())));
    }

    #[test]
    fn one_ps_line_gives_the_variables_and_the_flag() {
        // `ps eww -o command=`: the arguments, then the environment.
        let line = "claude --autocompact 500k fix it HOME=/x CLAUDE_CODE_AUTO_COMPACT_WINDOW=400K ANTHROPIC_API_KEY=sk";
        let (env, flag) = from_ps(line, "--autocompact");
        assert_eq!(flag.as_deref(), Some("500k"));
        assert_eq!(env["CLAUDE_CODE_AUTO_COMPACT_WINDOW"], "400K");
        assert_eq!(env["ANTHROPIC_API_KEY"], "<set>");
        assert_eq!(env.len(), 2);
        // A flag with no value is not given the first variable.
        let (_, flag) = from_ps("claude --autocompact HOME=/x", "--autocompact");
        assert_eq!(flag, None);
        // Our own process: one call, allowlisted keys only, no flag.
        let (own, flag) = env_and_flag(std::process::id(), "--autocompact");
        assert_eq!(flag, None);
        assert!(own
            .keys()
            .all(|k| KEYS.contains(&k.as_str()) || PRESENCE_ONLY.contains(&k.as_str())));
    }

    #[test]
    fn only_the_value_after_the_flag_is_kept() {
        let a = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            flag_value(
                &a(&["claude", "--autocompact", "500k", "fix", "the", "bug"]),
                "--autocompact"
            ),
            Some("500k".into())
        );
        assert_eq!(
            flag_value(&a(&["claude", "--autocompact=1M"]), "--autocompact"),
            Some("1M".into())
        );
        assert_eq!(
            flag_value(&a(&["claude", "--resume"]), "--autocompact"),
            None
        );
        assert_eq!(
            flag_value(&a(&["claude", "--autocompact"]), "--autocompact"),
            None,
            "no value"
        );
    }
}
