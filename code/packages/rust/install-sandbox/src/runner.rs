//! Run the untrusted command under Seatbelt and collect the evidence.
//!
//! This is the platform seam (SC01 "Structure and slice 2"): everything
//! macOS-specific is here and in `profile.rs`; `policy` and `report` are
//! shared. A Linux slice adds a sibling implementation of [`run`] with the
//! same [`RunConfig`] and [`Report`].
//!
//! # Life of a run
//!
//! ```text
//!  1 preflight   prove sandbox-exec exists AND enforces (else Unavailable)
//!  2 scratch     private 0700 dir: HOME + TMPDIR for the child
//!  3 profile     deny-default + allowlist + {dir, scratch, program}
//!  4 spawn       sandbox-exec -p PROFILE program args   (own process group,
//!                empty env + allowed names, stdin null, output captured)
//!  5 wait        poll to a deadline; on timeout kill the whole group
//!  6 reap        kill any group stragglers (a postinstall's background job)
//!  7 canary      a second sandboxed process emits one tagged denial
//!  8 log         read the kernel's Sandbox log until the canary shows up
//!  9 report      denials (by tag) + EPERM lines + env accounting
//! ```
//!
//! # Why a canary
//!
//! The kernel writes denials to the unified log asynchronously. After the
//! child exits there is no API that says "all of its denials are now
//! readable". Denials are logged in order, so a denial we cause *after* the
//! child, carrying the same tag, tells us that everything before it is
//! visible. If it never shows (log unreadable, no admin rights, log daemon
//! stalled) the report says so and the verdict fails closed.

use crate::policy::{Allowlist, ExecGrant, NetGrant, PathGrant, PolicyError};
#[cfg(target_os = "macos")]
use crate::profile;
use crate::profile::ProfileError;
#[cfg(target_os = "macos")]
use crate::report::LogState;
use crate::report::{OpClass, Report, Violation};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The macOS sandbox launcher.
pub const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";
/// The unified-log reader.
pub const LOG_BIN: &str = "/usr/bin/log";
/// Primitive name, matching `capability-os-sandbox`.
pub const PRIMITIVE: &str = "macos.sandbox-exec.seatbelt";

/// Env var that turns "sandbox unavailable" from a printed skip into a test
/// failure (the `KILN_REQUIRE_SANDBOX` pattern).
pub const REQUIRE_ENV: &str = "INSTALL_SANDBOX_REQUIRE";

/// Substrings that mark an environment variable name as sensitive.
const SENSITIVE_MARKERS: &[&str] = &[
    "KEY",
    "SECRET",
    "TOKEN",
    "PASSWORD",
    "PASSWD",
    "CREDENTIAL",
    "AWS_",
    "NPM_",
    "GITHUB",
    "SSH_",
];

/// Cap on captured stdout/stderr kept for the report tails.
// Only the macOS runner captures output today; other hosts refuse to run.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const OUTPUT_CAP: usize = 4096;

/// What to run.
#[derive(Debug, Clone)]
pub struct RunConfig {
    /// Label for the report (usually the package name).
    pub package: String,
    /// Package directory: working directory, read+write.
    pub dir: PathBuf,
    /// Allowlist (manifest + `--tool-dir` + `--pass-env`).
    pub allow: Allowlist,
    /// Program (absolute path) followed by its arguments.
    pub command: Vec<String>,
    /// Hard deadline for the child.
    pub timeout: Duration,
}

/// Why a run could not even start. Never "ran unsandboxed".
#[derive(Debug)]
pub enum RunError {
    /// No working kernel sandbox: refuse to run.
    Unavailable(String),
    /// Bad configuration.
    Policy(PolicyError),
    /// Profile could not be rendered.
    Profile(ProfileError),
    /// Bad command line (relative program, empty command, ...).
    Usage(String),
    /// OS error while setting up or spawning.
    Io(String),
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunError::Unavailable(m) => write!(f, "sandbox unavailable, refusing to run: {m}"),
            RunError::Policy(e) => write!(f, "{e}"),
            RunError::Profile(e) => write!(f, "{e}"),
            RunError::Usage(m) => write!(f, "usage: {m}"),
            RunError::Io(m) => write!(f, "i/o error: {m}"),
        }
    }
}

impl std::error::Error for RunError {}

impl From<PolicyError> for RunError {
    fn from(e: PolicyError) -> Self {
        RunError::Policy(e)
    }
}
impl From<ProfileError> for RunError {
    fn from(e: ProfileError) -> Self {
        RunError::Profile(e)
    }
}

// ---------------------------------------------------------------------------
// Pure helpers (portable, unit-tested everywhere)
// ---------------------------------------------------------------------------

/// Result of the environment scrub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scrubbed {
    /// Variables the child receives (name, value).
    pub child: Vec<(String, String)>,
    /// Names that passed through.
    pub passed: Vec<String>,
    /// Sensitive-looking names that were withheld.
    pub withheld: Vec<String>,
    /// How many parent variables were dropped in total.
    pub dropped: usize,
}

/// Split the caller's environment into what passes, what is withheld, and
/// how many were dropped. Names only; values are never recorded.
///
/// `passed` always contains the fixed base (`PATH`, `HOME`, `TMPDIR`,
/// `LANG`) set by the runner plus allowed names that exist in `parent`.
pub fn scrub_env(parent: &[(String, String)], allowed: &[String]) -> Scrubbed {
    let mut child = Vec::new();
    let mut passed = Vec::new();
    for name in allowed {
        if let Some((_, v)) = parent.iter().find(|(k, _)| k == name) {
            child.push((name.clone(), v.clone()));
            passed.push(name.clone());
        }
    }
    let mut withheld = Vec::new();
    let mut dropped = 0;
    for (k, _) in parent {
        if allowed.contains(k) {
            continue;
        }
        dropped += 1;
        let upper = k.to_ascii_uppercase();
        if SENSITIVE_MARKERS.iter().any(|m| upper.contains(m)) {
            withheld.push(k.clone());
        }
    }
    withheld.sort();
    withheld.dedup();
    Scrubbed {
        child,
        passed,
        withheld,
        dropped,
    }
}

/// One parsed Seatbelt denial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Denial {
    pub process: String,
    pub operation: String,
    pub target: String,
    pub count: u64,
    /// The `with message` tag found after the operation.
    pub tag: String,
}

/// Parse one log `eventMessage`:
/// `Sandbox: cat(49283) deny(1) file-read-data /some/path\nTAG`
/// (optionally prefixed `N duplicate report(s) for `).
pub fn parse_denial(message: &str) -> Option<Denial> {
    let (head, tag) = message.split_once('\n')?;
    let mut count = 1;
    let head = match head.split_once(" for Sandbox: ") {
        Some((pre, rest)) if pre.contains("duplicate report") => {
            count += pre.split_whitespace().next()?.parse::<u64>().ok()?;
            rest
        }
        _ => head.strip_prefix("Sandbox: ")?,
    };
    let (who, rest) = head.split_once(" deny(")?;
    let process = who.rsplit_once('(').map_or(who, |(name, _pid)| name);
    let (_, rest) = rest.split_once(") ")?;
    let (operation, target) = rest.split_once(' ').unwrap_or((rest, ""));
    Some(Denial {
        process: process.to_string(),
        operation: operation.to_string(),
        target: target.trim().to_string(),
        count,
        tag: tag.trim().to_string(),
    })
}

/// A denial that every shell start-up produces and that carries no signal:
/// bash probing `/dev/tty` for job control. Granting it would let a script
/// read the user's terminal, so it stays *denied*; it is only kept out of the
/// violation list (and listed separately as `startup_noise`) so a benign
/// script is not failed for the shell's own habit. Only the shell process
/// itself qualifies; `cat /dev/tty` is a process other than the shell.
pub fn is_startup_noise(d: &Denial) -> bool {
    matches!(d.process.as_str(), "sh" | "bash")
        && d.operation == "file-read-data"
        && d.target == "/dev/tty"
}

/// Fold denials into distinct violations (same class/operation/target/process).
pub fn fold_violations(denials: &[Denial]) -> Vec<Violation> {
    let mut map: BTreeMap<(OpClass, String, String, String), u64> = BTreeMap::new();
    for d in denials {
        *map.entry((
            OpClass::of(&d.operation),
            d.operation.clone(),
            d.target.clone(),
            d.process.clone(),
        ))
        .or_default() += d.count;
    }
    map.into_iter()
        .map(|((class, operation, target, process), count)| Violation {
            class,
            operation,
            target,
            process,
            count,
        })
        .collect()
}

/// Keep at most `limit` lines mentioning `Operation not permitted`.
pub fn eperm_lines(output: &str, limit: usize) -> Vec<String> {
    output
        .lines()
        .filter(|l| l.contains("Operation not permitted"))
        .take(limit)
        .map(|l| l.chars().take(300).collect())
        .collect()
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn tail(text: &[u8]) -> String {
    let start = text.len().saturating_sub(OUTPUT_CAP);
    String::from_utf8_lossy(&text[start..]).into_owned()
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn describe_exec(grant: &ExecGrant) -> Vec<String> {
    match grant {
        ExecGrant::Any => vec!["*".to_string()],
        ExecGrant::Only(list) => list.iter().map(describe_path).collect(),
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn describe_path(g: &PathGrant) -> String {
    match g {
        PathGrant::Literal(p) => p.clone(),
        PathGrant::Subpath(p) => format!("{p}/**"),
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn describe_net(g: &NetGrant) -> String {
    match g {
        NetGrant::AnyHostPort(p) => format!("*:{p}"),
        NetGrant::LocalhostPort(p) => format!("localhost:{p}"),
    }
}

/// Whether the host has a usable sandbox, as `Ok` or the reason it does not.
///
/// "Usable" is proved, not assumed: a tiny allow-default profile that denies
/// one read must actually make `cat` fail with EPERM. A launcher that exists
/// but does not enforce (already inside another sandbox, SIP oddities) is
/// reported as unavailable.
pub fn availability() -> Result<(), String> {
    imp::availability()
}

/// Run the command. See the module docs for the life of a run.
pub fn run(config: &RunConfig) -> Result<Report, RunError> {
    if config.command.is_empty() {
        return Err(RunError::Usage("no command given".into()));
    }
    if !Path::new(&config.command[0]).is_absolute() {
        return Err(RunError::Usage(format!(
            "program must be an absolute path (got {:?}); the sandbox grants exec by exact path",
            config.command[0]
        )));
    }
    imp::run(config)
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::*;

    pub fn availability() -> Result<(), String> {
        Err("this slice implements macOS Seatbelt only (Linux Landlock/seccomp is slice 2)".into())
    }

    pub fn run(_config: &RunConfig) -> Result<Report, RunError> {
        Err(RunError::Unavailable(availability().unwrap_err()))
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use std::fs;
    use std::io::Read;
    use std::os::unix::fs::DirBuilderExt;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::Instant;

    pub fn availability() -> Result<(), String> {
        if !Path::new(SANDBOX_EXEC).exists() {
            return Err(format!("{SANDBOX_EXEC} not found"));
        }
        let probe = Command::new(SANDBOX_EXEC)
            .args([
                "-p",
                "(version 1)(allow default)(deny file-read* (literal \"/private/etc/hosts\"))",
                "/bin/cat",
                "/etc/hosts",
            ])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cannot run {SANDBOX_EXEC}: {e}"))?;
        if probe.status.success() {
            return Err("sandbox-exec ran but did not enforce a deny rule".into());
        }
        let err = String::from_utf8_lossy(&probe.stderr);
        if !err.contains("Operation not permitted") || err.contains("sandbox_apply") {
            return Err(format!(
                "sandbox-exec could not apply a profile: {}",
                err.trim()
            ));
        }
        Ok(())
    }

    /// A private scratch directory, removed on drop. Created with a
    /// non-recursive `mkdir` at mode 0700 and an unpredictable name, so a
    /// pre-planted symlink at a guessable path is refused, never followed
    /// (the same hardening `capability-runtime-conformance` applies).
    struct Scratch {
        path: PathBuf,
    }

    impl Scratch {
        fn create() -> Result<Scratch, RunError> {
            let io = |e: std::io::Error| RunError::Io(e.to_string());
            let mut bytes = [0u8; 8];
            fs::File::open("/dev/urandom")
                .and_then(|mut f| f.read_exact(&mut bytes))
                .map_err(io)?;
            let name = format!("install-sandbox-{}", hex(&bytes));
            let base = fs::canonicalize(std::env::temp_dir()).map_err(io)?;
            let path = base.join(name);
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&path)
                .map_err(io)?;
            let scratch = Scratch { path };
            fs::DirBuilder::new()
                .mode(0o700)
                .create(scratch.path.join("home"))
                .map_err(io)?;
            fs::DirBuilder::new()
                .mode(0o700)
                .create(scratch.path.join("tmp"))
                .map_err(io)?;
            Ok(scratch)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            // Only ever the directory this run created itself.
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Drain a pipe to the end on its own thread so a chatty child can never
    /// block on a full pipe while we wait on its exit.
    fn drain<R: Read + Send + 'static>(mut pipe: R) -> thread::JoinHandle<Vec<u8>> {
        thread::spawn(move || {
            let mut kept = Vec::new();
            let mut buf = [0u8; 8192];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                kept.extend_from_slice(&buf[..n]);
                // Keep only a bounded tail, but keep reading.
                if kept.len() > 4 * OUTPUT_CAP {
                    kept.drain(..kept.len() - OUTPUT_CAP);
                }
            }
            kept
        })
    }

    /// Kill every process in the child's group. The kill is issued by this
    /// (unsandboxed, trusted) process; the group id is the child's pid
    /// because it was spawned with `process_group(0)`.
    fn kill_group(pgid: u32) {
        let _ = Command::new("/bin/kill")
            .args(["-KILL", "--", &format!("-{pgid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    pub fn run(config: &RunConfig) -> Result<Report, RunError> {
        availability().map_err(RunError::Unavailable)?;
        let io = |e: std::io::Error| RunError::Io(e.to_string());

        let scratch = Scratch::create()?;
        let scratch_text = scratch
            .path
            .to_str()
            .ok_or_else(|| RunError::Io("scratch path".into()))?;
        let dir = fs::canonicalize(&config.dir).map_err(io)?;
        let dir_text = dir
            .to_str()
            .ok_or_else(|| RunError::Usage("package dir is not UTF-8".into()))?;

        // Final allowlist: the caller's, plus the implicit grants.
        let mut allow = config.allow.clone();
        allow.allow_write(&format!("{dir_text}/**"))?;
        allow.allow_write(&format!("{scratch_text}/**"))?;
        allow.allow_exec(&config.command[0])?;

        let tag = {
            let mut bytes = [0u8; 8];
            fs::File::open("/dev/urandom")
                .and_then(|mut f| f.read_exact(&mut bytes))
                .map_err(io)?;
            format!("isb-{}", hex(&bytes))
        };
        let sb_profile = profile::render(&allow, &tag)?;

        let parent_env: Vec<(String, String)> = std::env::vars().collect();
        let Scrubbed {
            child: mut env,
            mut passed,
            withheld,
            dropped,
        } = scrub_env(&parent_env, &allow.env_pass);
        let fixed = [
            ("PATH", "/usr/bin:/bin".to_string()),
            ("HOME", format!("{scratch_text}/home")),
            ("TMPDIR", format!("{scratch_text}/tmp")),
            ("LANG", "C".to_string()),
        ];
        // Fixed names win over a passed-through name of the same spelling.
        env.retain(|(k, _)| !fixed.iter().any(|(f, _)| f == k));
        passed.retain(|k| !fixed.iter().any(|(f, _)| f == k));
        for (k, v) in &fixed {
            env.push(((*k).to_string(), v.clone()));
            passed.push((*k).to_string());
        }
        passed.sort();

        let started = Instant::now();
        let mut child = Command::new(SANDBOX_EXEC)
            .arg("-p")
            .arg(&sb_profile)
            .args(&config.command)
            .current_dir(&dir)
            .env_clear()
            .envs(env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .map_err(io)?;
        let pgid = child.id();
        let out_thread = drain(child.stdout.take().expect("piped"));
        let err_thread = drain(child.stderr.take().expect("piped"));

        let deadline = started + config.timeout;
        let mut timed_out = false;
        let status = loop {
            match child.try_wait().map_err(io)? {
                Some(status) => break status,
                None if Instant::now() >= deadline => {
                    timed_out = true;
                    kill_group(pgid);
                    let _ = child.kill();
                    break child.wait().map_err(io)?;
                }
                None => thread::sleep(Duration::from_millis(15)),
            }
        };
        // Stragglers (a backgrounded job from the script) die with the run.
        kill_group(pgid);
        let duration = started.elapsed();
        let stdout = out_thread.join().unwrap_or_default();
        let stderr = err_thread.join().unwrap_or_default();

        let (denials, log_state) = collect_denials(&tag, duration);
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr)
        );

        Ok(Report {
            package: config.package.clone(),
            command: config.command.clone(),
            primitive: PRIMITIVE,
            base_policy: profile::installed_base_primitives(),
            exit_code: status.code(),
            timed_out,
            timeout_secs: config.timeout.as_secs(),
            duration_ms: duration.as_millis() as u64,
            env_passed: passed,
            env_withheld_sensitive: withheld,
            env_dropped_count: dropped,
            allowed_read: allow.read.iter().map(describe_path).collect(),
            allowed_write: allow.write.iter().map(describe_path).collect(),
            allowed_exec: describe_exec(&allow.exec),
            allowed_net: allow.net.iter().map(describe_net).collect(),
            violations: fold_violations(
                &denials
                    .iter()
                    .filter(|d| !is_startup_noise(d))
                    .cloned()
                    .collect::<Vec<_>>(),
            ),
            startup_noise: fold_violations(
                &denials
                    .iter()
                    .filter(|d| is_startup_noise(d))
                    .cloned()
                    .collect::<Vec<_>>(),
            ),
            log_state,
            eperm_lines: eperm_lines(&combined, 20),
            stdout_tail: tail(&stdout),
            stderr_tail: tail(&stderr),
        })
    }

    /// Emit the canary, then read the tagged denials from the unified log.
    fn collect_denials(tag: &str, run_time: Duration) -> (Vec<Denial>, LogState) {
        let canary_tag = format!("{tag}-canary");
        let _ = Command::new(SANDBOX_EXEC)
            .arg("-p")
            .arg(format!(
                "(version 1)(deny default (with message \"{canary_tag}\"))"
            ))
            .arg("/usr/bin/true")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        let window = run_time.as_secs() + 20;
        let predicate = format!("sender == \"Sandbox\" AND eventMessage CONTAINS \"{tag}\"");
        let give_up = Instant::now() + Duration::from_secs(20);
        loop {
            let output = Command::new(LOG_BIN)
                .args([
                    "show",
                    "--style",
                    "ndjson",
                    "--last",
                    &format!("{window}s"),
                    "--predicate",
                    &predicate,
                ])
                .stdin(Stdio::null())
                .output();
            if let Ok(output) = output {
                let (denials, saw_canary) =
                    parse_log(&String::from_utf8_lossy(&output.stdout), tag);
                if saw_canary {
                    return (denials, LogState::Complete);
                }
                if Instant::now() >= give_up {
                    return (denials, LogState::Incomplete);
                }
            } else if Instant::now() >= give_up {
                return (Vec::new(), LogState::Incomplete);
            }
            thread::sleep(Duration::from_millis(400));
        }
    }

    /// Parse ndjson from `log show`: (this run's denials, canary seen).
    fn parse_log(ndjson: &str, tag: &str) -> (Vec<Denial>, bool) {
        let canary_tag = format!("{tag}-canary");
        let mut denials = Vec::new();
        let mut saw_canary = false;
        for line in ndjson.lines() {
            let Ok(coding_adventures_json_value::JsonValue::Object(obj)) =
                coding_adventures_json_value::parse(line)
            else {
                continue;
            };
            let message = obj.iter().find_map(|(k, v)| match v {
                coding_adventures_json_value::JsonValue::String(s) if k == "eventMessage" => {
                    Some(s.as_str())
                }
                _ => None,
            });
            let Some(denial) = message.and_then(parse_denial) else {
                continue;
            };
            if denial.tag == canary_tag {
                saw_canary = true;
            } else if denial.tag == tag {
                denials.push(denial);
            }
        }
        (denials, saw_canary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_passes_only_allowed_names_and_reports_withheld_sensitive_ones() {
        let parent = vec![
            ("PATH".to_string(), "/x".to_string()),
            ("AWS_SECRET_ACCESS_KEY".to_string(), "s3cr3t".to_string()),
            ("GITHUB_TOKEN".to_string(), "t".to_string()),
            ("NPM_CONFIG_CACHE".to_string(), "/c".to_string()),
            ("EDITOR".to_string(), "vi".to_string()),
        ];
        let allowed = vec!["NPM_CONFIG_CACHE".to_string(), "ABSENT".to_string()];
        let Scrubbed {
            child,
            passed,
            withheld,
            dropped,
        } = scrub_env(&parent, &allowed);
        assert_eq!(
            child,
            vec![("NPM_CONFIG_CACHE".to_string(), "/c".to_string())]
        );
        assert_eq!(passed, vec!["NPM_CONFIG_CACHE".to_string()]);
        assert_eq!(
            withheld,
            vec![
                "AWS_SECRET_ACCESS_KEY".to_string(),
                "GITHUB_TOKEN".to_string()
            ]
        );
        assert_eq!(dropped, 4);
        // No value ever appears in the accounting.
        assert!(!format!("{passed:?}{withheld:?}").contains("s3cr3t"));
    }

    #[test]
    fn parses_denial_messages() {
        let d = parse_denial(
            "Sandbox: cat(49283) deny(1) file-read-data /Users/x/.ssh/id_rsa\nisb-abc",
        )
        .unwrap();
        assert_eq!(d.process, "cat");
        assert_eq!(d.operation, "file-read-data");
        assert_eq!(d.target, "/Users/x/.ssh/id_rsa");
        assert_eq!(d.tag, "isb-abc");
        assert_eq!(d.count, 1);

        let dup = parse_denial(
            "2 duplicate reports for Sandbox: bash(7) deny(1) file-read-metadata /var\nisb-abc",
        )
        .unwrap();
        assert_eq!((dup.count, dup.target.as_str()), (3, "/var"));

        // Targets with spaces survive.
        let sp =
            parse_denial("Sandbox: curl(9) deny(1) network-outbound 127.0.0.1:8080\nt").unwrap();
        assert_eq!(sp.target, "127.0.0.1:8080");
        assert!(parse_denial("not a sandbox message").is_none());
        assert!(parse_denial("Sandbox: x(1) deny(1) y").is_none()); // no tag line
    }

    #[test]
    fn violations_fold_by_identity() {
        let d = |t: &str, c| Denial {
            process: "cat".into(),
            operation: "file-read-data".into(),
            target: t.into(),
            count: c,
            tag: "x".into(),
        };
        let v = fold_violations(&[d("/a", 1), d("/a", 2), d("/b", 1)]);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].count, 3);
        assert_eq!(v[0].class, OpClass::FsRead);
    }

    #[test]
    fn eperm_lines_are_bounded() {
        let text = "ok\ncat: x: Operation not permitted\nfine\ncurl: y: Operation not permitted\n";
        assert_eq!(eperm_lines(text, 1).len(), 1);
        assert_eq!(eperm_lines(text, 9).len(), 2);
    }

    #[test]
    fn relative_program_and_empty_command_are_refused_before_anything_runs() {
        let mut cfg = RunConfig {
            package: "p".into(),
            dir: PathBuf::from("."),
            allow: Allowlist::empty(),
            command: vec![],
            timeout: Duration::from_secs(1),
        };
        assert!(matches!(run(&cfg), Err(RunError::Usage(_))));
        cfg.command = vec!["sh".into()];
        assert!(matches!(run(&cfg), Err(RunError::Usage(_))));
    }
}
