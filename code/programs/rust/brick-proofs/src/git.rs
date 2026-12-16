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

/// What a git run printed: success, standard output (at most `cap` bytes) and whether it had more.
struct Ran {
    ok: bool,
    out: Vec<u8>,
    truncated: bool,
}

/// Run `git args` in `dir`, or `None` if git cannot be started.
///
/// The environment is narrowed so a caller's own variables cannot point git at another
/// repository or another set of objects: `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`,
/// `GIT_OBJECT_DIRECTORY` and `GIT_ALTERNATE_OBJECT_DIRECTORIES` are removed, the system
/// configuration is not read (`GIT_CONFIG_NOSYSTEM`) and the file-system monitor (a program
/// the repository's configuration could name) is off.  `GIT_CONFIG_GLOBAL` is left alone on
/// purpose: its only portable "empty" value would be the null device, which is `/dev/null` on
/// Unix and `NUL` on Windows, and the user's own configuration is theirs to have.
///
/// Standard output is read through a limit, never buffered whole: at most `cap` bytes are kept,
/// and a run that prints more is killed and reported as truncated.
fn git(dir: &Path, args: &[&str], cap: u64) -> Option<Ran> {
    let mut child = Command::new("git")
        .args(["-c", "core.fsmonitor=false"])
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .current_dir(dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut out = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let _ = stdout.take(cap + 1).read_to_end(&mut out);
    }
    let truncated = out.len() as u64 > cap;
    if truncated {
        let _ = child.kill();
        out.truncate(cap as usize);
    }
    let status = child.wait().ok()?;
    Some(Ran {
        ok: status.success() && !truncated,
        out,
        truncated,
    })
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
        None => return pending("git cannot be started".to_string()),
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
