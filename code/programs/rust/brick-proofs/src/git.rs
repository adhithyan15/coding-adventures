//! # The merge-base table, from git (ING05 2.5 and 2.14: the bump rule)
//!
//! The bump rule compares the committed `brick-versions.lock` with the one at the **merge base**:
//! a module digest that changed must come with a new version, and a version may not go backwards
//! or come back from retirement.  A build line cannot do that comparison in a portable shell (the
//! build tool runs `sh -c` on Unix and `cmd /C` on Windows), so the program asks git itself:
//!
//! ```text
//!   git rev-parse --verify --quiet <ref>^{commit}      is the ref here at all?  (no fetch: no)
//!   git merge-base <ref> HEAD                          the merge base, if the history reaches it
//!   git ls-tree --name-only <base> -- brick-versions.lock   is the file in the base?  (the first PR: no)
//!   git show <base>:./brick-versions.lock              its text
//! ```
//!
//! Each "no" is a [`Base::Pending`] with its reason, printed as `pending`, never as a pass.  A
//! reference the user typed is limited to `[A-Za-z0-9_./-]`, never starts with `-` and has no
//! `..`, so it cannot be read by git as an option or a range.  The program spawns `git` and
//! nothing else, with a fixed argument list, no shell, no standard input.

use crate::io::MAX_FILE;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The file this program asks git for.
pub const LOCK_FILE: &str = "brick-versions.lock";

/// What git could tell about the table at the merge base.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Base {
    /// The text of the table at the merge base: the rule is enforced against it.
    Text(String),
    /// The rule cannot be decided here, and why.
    Pending(String),
}

/// Whether `r` is a reference name this program passes to git.
pub fn valid_ref(r: &str) -> bool {
    !r.is_empty()
        && r.len() <= 200
        && !r.starts_with('-')
        && !r.contains("..")
        && r.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | '-'))
}

/// The most a small git answer (a commit id, a path) may hold.
const SMALL: u64 = 4096;

/// What a run printed: success, standard output (at most `cap` bytes) and whether it had more.
#[derive(Debug)]
pub struct Ran {
    /// The program exited with status 0 and its output fitted.
    pub ok: bool,
    /// Standard output, at most `cap` bytes.
    pub out: Vec<u8>,
    /// The program printed more than `cap` bytes and was killed.
    pub truncated: bool,
}

/// How long one git run may take before it is killed and the rule is reported `pending`.
pub const GIT_TIMEOUT: Duration = Duration::from_secs(30);

/// Run a prepared command with its standard output read through a limit and a deadline: at most
/// `cap` bytes are kept (a run that prints more is killed and `truncated`), and a run that has
/// not exited within `timeout` is killed and gives `None`.  A reader thread owns the pipe, so a
/// child that prints nothing and never exits cannot hold this process (no new crate: `std` only).
pub fn run_command(mut cmd: Command, cap: u64, timeout: Duration) -> Option<Ran> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.take(cap.saturating_add(1)).read_to_end(&mut out);
        out
    });
    let deadline = Instant::now() + timeout;
    let nap = || std::thread::sleep(Duration::from_millis(5));
    let give_up = |child: &mut std::process::Child| {
        let _ = child.kill();
        let _ = child.wait();
    };
    // 1. until the output has ended (end of file, or the limit was reached) or time is up
    while !reader.is_finished() {
        if Instant::now() >= deadline {
            give_up(&mut child);
            return None;
        }
        nap();
    }
    let Ok(mut out) = reader.join() else {
        give_up(&mut child);
        return None;
    };
    let truncated = out.len() as u64 > cap;
    out.truncate(cap as usize);
    if truncated {
        give_up(&mut child);
        return Some(Ran {
            ok: false,
            out,
            truncated,
        });
    }
    // 2. the output ended inside the limit: the exit status, until time is up
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if Instant::now() < deadline => nap(),
            _ => {
                give_up(&mut child);
                return None;
            }
        }
    };
    Some(Ran {
        ok: status.success(),
        out,
        truncated,
    })
}

/// Run `git args` in `dir`, or `None` if git cannot be run (not found, or no answer in time).
///
/// The environment is narrowed so a caller's own variables cannot point git at another
/// repository, another set of objects, another set of programs or other configuration:
/// `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`,
/// `GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GIT_EXEC_PATH`, `GIT_COMMON_DIR`, `GIT_NAMESPACE`,
/// `GIT_REPLACE_REF_BASE`, `GIT_GRAFT_FILE`, `GIT_CONFIG_COUNT` and `GIT_CONFIG_PARAMETERS` are
/// removed, replacement objects and lazy fetches are off, the system configuration is not read
/// (`GIT_CONFIG_NOSYSTEM`) and the file-system monitor (a program the repository's
/// configuration could name) is off.  `GIT_CONFIG_GLOBAL` is left alone on purpose: its only
/// portable "empty" value would be the null device, which is `/dev/null` on Unix and `NUL` on
/// Windows, and the user's own configuration is theirs to have.
///
/// Standard output is read through a limit and the run through a deadline ([`run_command`]).
fn git(dir: &Path, args: &[&str], cap: u64) -> Option<Ran> {
    let mut cmd = Command::new("git");
    cmd.args(["-c", "core.fsmonitor=false"]).args(args);
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_EXEC_PATH",
        "GIT_COMMON_DIR",
        "GIT_NAMESPACE",
        "GIT_REPLACE_REF_BASE",
        "GIT_GRAFT_FILE",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
    ] {
        cmd.env_remove(var);
    }
    cmd.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .current_dir(dir);
    run_command(cmd, cap, GIT_TIMEOUT)
}

/// The table at the merge base of `reference` and `HEAD`, as seen from `dir` (the program
/// directory).  An unusable `reference` is an `Err`; everything else git cannot supply is
/// [`Base::Pending`].
pub fn base_lock(dir: &Path, reference: &str) -> Result<Base, String> {
    if !valid_ref(reference) {
        return Err(
            "a git reference is 1 to 200 of [A-Za-z0-9_./-], not starting with -, no .."
                .to_string(),
        );
    }
    let pending = |why: String| Ok(Base::Pending(why));
    let commit = format!("{reference}^{{commit}}");
    match git(dir, &["rev-parse", "--verify", "--quiet", &commit], SMALL) {
        None => {
            return pending("git cannot be run (not found, or no answer within 30 s)".to_string())
        }
        Some(r) if !r.ok => {
            return pending(format!(
                "{reference} is not available here (no fetch of it, or not a git checkout)"
            ))
        }
        Some(_) => {}
    }
    let hex_id = |r: Ran| {
        let t = String::from_utf8_lossy(&r.out).trim().to_string();
        ((t.len() == 40 || t.len() == 64) && t.chars().all(|c| c.is_ascii_hexdigit())).then_some(t)
    };
    let base = match git(dir, &["merge-base", reference, "HEAD"], SMALL) {
        Some(r) if r.ok => hex_id(r),
        _ => None,
    };
    let Some(base) = base else {
        return pending(format!(
            "no merge base with {reference} (a shallow history does not reach it)"
        ));
    };
    // After a merge, `HEAD` is the base: there is nothing to compare, and saying so beats a check
    // of a table against itself.
    if let Some(head) = git(dir, &["rev-parse", "HEAD"], SMALL)
        .filter(|r| r.ok)
        .and_then(hex_id)
    {
        if head == base {
            return pending(format!("base equals head: HEAD is already in {reference}"));
        }
    }
    match git(
        dir,
        &["ls-tree", "--name-only", &base, "--", LOCK_FILE],
        SMALL,
    ) {
        Some(r) if r.ok && r.out.is_empty() => {
            return pending(format!(
                "{LOCK_FILE} does not exist at the merge base (the change that adds it)"
            ))
        }
        Some(r) if r.ok => {}
        _ => return pending("git could not list the merge base".to_string()),
    }
    match git(dir, &["show", &format!("{base}:./{LOCK_FILE}")], MAX_FILE) {
        Some(r) if r.truncated => Err(format!("{LOCK_FILE} at the merge base is too large")),
        Some(r) if r.ok => String::from_utf8(r.out)
            .map(Base::Text)
            .map_err(|_| format!("{LOCK_FILE} at the merge base is not UTF-8")),
        _ => pending("git could not read the table at the merge base".to_string()),
    }
}
