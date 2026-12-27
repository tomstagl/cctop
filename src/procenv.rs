//! The `claude` process's environment, for the handful of variables that
//! change how Claude Code behaves (autocompact overrides, the cache TTL
//! source, reminders). Read from `sysctl(KERN_PROCARGS2)` on macOS and
//! `/proc/<pid>/environ` on Linux; only allowlisted keys are kept, and secrets are never read.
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
    // After `--` come only prompts.
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    for (i, arg) in args[..end].iter().enumerate() {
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
/// presence-only ones) and the value of `flag` on its command line. Only the
/// flag's value leaves this function of the command line: the rest is dropped
/// unread, because an argument can be a prompt (read-only, no prose). Linux
/// and macOS give the arguments one by one, so a prompt that names the flag
/// is one argument and not the flag. Elsewhere, or when that read fails, `ps
/// eww` gives one line in which the two look the same: the variables only.
pub fn env_and_flag(pid: u32, flag: &str) -> (BTreeMap<String, String>, Option<String>) {
    if let Some((args, env)) = args_and_env(pid) {
        return (filter(env.into_iter()), flag_value(&args, flag));
    }
    let Ok(out) = Command::new("ps")
        .args(["eww", "-o", "command=", "-p", &pid.to_string()])
        .output()
    else {
        return (BTreeMap::new(), None);
    };
    let line = String::from_utf8_lossy(&out.stdout);
    (filter(line.split_whitespace().map(String::from)), None)
}

/// NUL-ended strings.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn strings(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|b| *b == 0)
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect()
}

#[cfg(target_os = "linux")]
fn args_and_env(pid: u32) -> Option<(Vec<String>, Vec<String>)> {
    let env = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    let args = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    Some((strings(&args), strings(&env)))
}

#[cfg(target_os = "macos")]
fn args_and_env(pid: u32) -> Option<(Vec<String>, Vec<String>)> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as libc::c_int];
    // The kernel's limit for arguments and environment together.
    let mut buf = vec![0u8; 1 << 20];
    let mut len = buf.len();
    // SAFETY: the kernel writes at most `len` bytes into `buf` and sets
    // `len` to what it wrote.
    let failed = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    } != 0;
    if failed {
        return None;
    }
    parse_procargs(&buf[..len.min(buf.len())])
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn args_and_env(_pid: u32) -> Option<(Vec<String>, Vec<String>)> {
    None
}

/// `KERN_PROCARGS2`: the number of arguments, the executable's path, NULs to
/// align, the arguments and the environment, each ended by a NUL.
#[cfg(target_os = "macos")]
fn parse_procargs(b: &[u8]) -> Option<(Vec<String>, Vec<String>)> {
    let n = i32::from_ne_bytes(b.get(..4)?.try_into().ok()?);
    let n = usize::try_from(n).ok()?;
    let rest = &b[4..];
    let rest = &rest[rest.iter().position(|c| *c == 0)?..];
    let rest = &rest[rest.iter().position(|c| *c != 0)?..];
    let mut args = strings(rest);
    let env = args.split_off(n.min(args.len()));
    Some((args, env))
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

    /// A real process whose prompt names the flag and a variable.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_prompt_that_names_the_flag_or_a_variable_is_not_it() {
        let run = |args: &[&str]| {
            // `read` keeps the shell, and its arguments, until it is killed.
            let mut child = Command::new("/bin/sh")
                .args(["-c", "read x", "claude"])
                .args(args)
                .stdin(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let got = env_and_flag(child.id(), "--autocompact");
            let _ = child.kill();
            let _ = child.wait();
            got
        };
        let (env, flag) = run(&[
            "why does --autocompact 200k do nothing with CLAUDE_CODE_AUTO_COMPACT_WINDOW=300000 set?",
        ]);
        assert_eq!(flag, None);
        assert_ne!(
            env.get("CLAUDE_CODE_AUTO_COMPACT_WINDOW")
                .map(String::as_str),
            Some("300000")
        );
        let (_, flag) = run(&["--autocompact", "500k", "fix --autocompact 200k"]);
        assert_eq!(flag.as_deref(), Some("500k"));
        let (_, flag) = run(&["--", "--autocompact", "200k"]);
        assert_eq!(flag, None, "a prompt after --");
    }

    /// The environment of a real process, one by one: a value with spaces.
    #[cfg(target_os = "macos")]
    #[test]
    fn procargs_split_the_arguments_from_the_environment() {
        let mut b = 2i32.to_ne_bytes().to_vec();
        b.extend(b"/bin/x\0\0\0\0claude\0two words\0A=1\0B=x y\0");
        let (args, env) = parse_procargs(&b).unwrap();
        assert_eq!(args, ["claude", "two words"]);
        assert_eq!(env[..2], ["A=1", "B=x y"]);
        assert_eq!(parse_procargs(&b[..3]), None);
        let (args, env) = args_and_env(std::process::id()).unwrap();
        assert_eq!(args, std::env::args().collect::<Vec<_>>());
        assert!(env.iter().any(|e| e.starts_with("PATH=")));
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
