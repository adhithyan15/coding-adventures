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

/// Run `git args` in `dir`: `(success, standard output)`, or `None` if git cannot be started.
fn git(dir: &Path, args: &[&str]) -> Option<(bool, Vec<u8>)> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    Some((out.status.success(), out.stdout))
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
    match git(dir, &["rev-parse", "--verify", "--quiet", &commit]) {
        None => return pending("git cannot be started".to_string()),
        Some((false, _)) => {
            return pending(format!(
                "{reference} is not available here (no fetch of it, or not a git checkout)"
            ))
        }
        Some((true, _)) => {}
    }
    let base = match git(dir, &["merge-base", reference, "HEAD"]) {
        Some((true, out)) => String::from_utf8_lossy(&out).trim().to_string(),
        _ => {
            return pending(format!(
                "no merge base with {reference} (a shallow history does not reach it)"
            ))
        }
    };
    if !(base.len() == 40 || base.len() == 64) || !base.chars().all(|c| c.is_ascii_hexdigit()) {
        return pending("git printed no merge base".to_string());
    }
    match git(dir, &["ls-tree", "--name-only", &base, "--", LOCK_FILE]) {
        Some((true, out)) if out.is_empty() => {
            return pending(format!(
                "{LOCK_FILE} does not exist at the merge base (the change that adds it)"
            ))
        }
        Some((true, _)) => {}
        _ => return pending("git could not list the merge base".to_string()),
    }
    match git(dir, &["show", &format!("{base}:./{LOCK_FILE}")]) {
        Some((true, out)) if out.len() as u64 <= MAX_FILE => String::from_utf8(out)
            .map(Base::Text)
            .map_err(|_| format!("{LOCK_FILE} at the merge base is not UTF-8")),
        Some((true, _)) => Err(format!("{LOCK_FILE} at the merge base is too large")),
        _ => pending("git could not read the table at the merge base".to_string()),
    }
}
