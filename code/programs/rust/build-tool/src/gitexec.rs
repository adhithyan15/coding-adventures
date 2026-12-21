//! gitexec.rs -- the build tool's one way to start git
//! =====================================================
//!
//! ## Why one door
//!
//! A repository's own configuration file, `.git/config`, can name programs
//! for git to run while it only *reads*:
//!
//! ```text
//! diff.external, diff.<driver>.command   an external diff program
//! diff.<driver>.textconv                 a filter run on each file's
//!                                        content (also by "diff -G")
//! core.fsmonitor                         a file-system monitor program
//! remote.<name>.uploadpack, core.sshCommand, credential helpers,
//! core.alternateRefsCommand              run by a fetch; a partial clone
//!                                        fetches a missing object on
//!                                        demand during a diff
//! ```
//!
//! An earlier build step with write access to the checkout could plant any
//! of these, and the build tool's next `git diff` would run it with the build
//! tool's authority (issues #21793 and #21847). This module closes those
//! doors for every git command the build tool runs, so no call site can
//! forget. The Go, Python, Ruby and TypeScript build tools use the same
//! argument lists, byte for byte.
//!
//! ## How
//!
//! Every command gets, before the subcommand:
//!
//! ```text
//! --no-pager
//! --work-tree=.                     the command's directory is the work
//!                                   tree: core.worktree in the repository's
//!                                   config cannot move it to a parent, which
//!                                   would make every path a subdirectory
//!                                   path and empty every answer (callers
//!                                   always pass the repository root)
//! -c core.fsmonitor=false           no file-system monitor program
//! -c core.hooksPath=/dev/null       no hooks
//! -c diff.submodule=short           a submodule diff never starts a child
//!                                   "git diff" inside the submodule, which
//!                                   would not inherit --no-ext-diff and
//!                                   would read the submodule's own config
//! -c core.alternateRefsCommand=     blanked fetch-time programs: a second
//! -c credential.helper=             layer, should a fetch ever get through
//! -c core.askPass=
//! -c core.commitGraph=false         a planted .git/objects/info/commit-graph
//!                                   cannot swap the root tree (or the
//!                                   parents) git uses for a commit, which
//!                                   would make the diff between two commit
//!                                   ids list fewer files
//! -c advice.graftFileDeprecated=false
//!                                   GIT_GRAFT_FILE (below) makes git print
//!                                   a deprecation hint on every call
//! ```
//!
//! Command-line `-c` settings take precedence over every configuration file,
//! so the repository cannot turn them back on; they also reach the child
//! processes git starts (through `GIT_CONFIG_PARAMETERS`). A diff also gets,
//! right after `diff`:
//!
//! ```text
//! --no-ext-diff --no-textconv     no external diff, no content filter
//! --submodule=short               no child diff inside a submodule
//! --ignore-submodules=none        .gitmodules "ignore = all" or
//!                                 diff.ignoreSubmodules cannot hide a
//!                                 changed submodule from the change list
//! --no-color --text               color.diff=always or a "-diff" / binary
//!                                 attribute cannot turn a patch into text
//!                                 the caller reads as "no changed lines"
//! --no-relative                   diff.relative cannot cut the change
//!                                 list down to the current subdirectory
//! --inter-hunk-context=0          diff.interHunkContext cannot fuse nearby
//!                                 hunks, which would turn the unchanged
//!                                 lines between them into context a hunk
//!                                 classifier reads as the hunk's toolchain
//! ```
//!
//! The environment is the inherited one, overridden by:
//!
//! ```text
//! GIT_NO_LAZY_FETCH=1        never fetch a missing object (git 2.44+)
//! GIT_ALLOW_PROTOCOL=        (empty) no transport at all, which also stops
//!                            older gits; repository config cannot widen it
//! GIT_TERMINAL_PROMPT=0      never wait for a password
//! GIT_OPTIONAL_LOCKS=0       do not write the index while reading
//! GIT_NO_REPLACE_OBJECTS=1   refs/replace cannot swap what a diff sees
//! GIT_GRAFT_FILE=/dev/null   .git/info/grafts cannot rewrite ancestry,
//!                            which would move the merge base forward and
//!                            hide committed changes from the change list
//! GIT_TEST_COMMIT_GRAPH=0    an inherited truthy value would turn the
//!                            commit-graph back on over core.commitGraph
//! ```
//!
//! These cover what repository configuration and info files can do. They are
//! not a defence against someone who can rewrite `.git` outright: refs,
//! packed-refs and loose objects (git does not re-hash an object it reads)
//! can make any diff say less. What stays true even then is that git starts
//! no program and fetches nothing.
//!
//! No fetch at all, not even over https. A fetch's destination is chosen by
//! the repository (`remote.<name>.url`, `url.<base>.insteadOf`), and its
//! `http.*` keys steer the https session: `http.cookieFile` with
//! `http.saveCookies` overwrites any file the build tool can write, and
//! `http.curloptResolve` with `http.sslVerify=false` sends the operator's own
//! credentials to another host. A partial clone must therefore already hold
//! the blobs a patch diff needs (CI's detect job fetches them first). When a
//! blob is missing the diff fails, and every caller falls back to building
//! more, never less.
//!
//! The user's own system and global configuration are still read: they
//! belong to whoever runs the build tool (for example `safe.directory`), not
//! to the repository being built.
//!
//! Diffs go only through [`diff_commits`], never [`run_git`]: a diff against
//! the working tree or the index runs `filter.<driver>.clean` for files whose
//! cached stat looks stale, and no `-c` setting can blank every driver name.
//! `diff_commits` resolves each side to a commit id first
//! (`git rev-parse --verify --end-of-options <rev>^{commit}`), takes the
//! merge base itself when asked, and passes git exactly two object ids, so
//! no spelling of a revision or option can turn it into a working-tree diff.
//! Its options come from a fixed list. Standard input is the null device, so
//! a configuration include of `/dev/stdin` cannot read the build tool's
//! input.
//!
//! ```text
//! git_args("diff", ["--name-only", "a", "b"])
//! -> ["--no-pager", "--work-tree=.", "-c", "core.fsmonitor=false", ...,
//!     "diff", "--no-ext-diff", "--no-textconv", "--submodule=short",
//!     "--ignore-submodules=none", "--no-color", "--text", "--no-relative",
//!     "--inter-hunk-context=0", "--name-only", "a", "b"]
//! ```

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub const GLOBAL_ARGS: &[&str] = &[
    "--no-pager",
    "--work-tree=.",
    "-c",
    "core.fsmonitor=false",
    "-c",
    // The empty hooks directory. Git for Windows maps this spelling to NUL,
    // so one spelling serves every platform.
    "core.hooksPath=/dev/null",
    "-c",
    "diff.submodule=short",
    "-c",
    "core.alternateRefsCommand=",
    "-c",
    "credential.helper=",
    "-c",
    "core.askPass=",
    "-c",
    "core.commitGraph=false",
    "-c",
    "advice.graftFileDeprecated=false",
];

pub const DIFF_ARGS: &[&str] = &[
    "--no-ext-diff",
    "--no-textconv",
    "--submodule=short",
    "--ignore-submodules=none",
    "--no-color",
    "--text",
    "--no-relative",
    "--inter-hunk-context=0",
];

pub const HARDENED_ENV: &[(&str, &str)] = &[
    ("GIT_NO_LAZY_FETCH", "1"),
    ("GIT_ALLOW_PROTOCOL", ""),
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_OPTIONAL_LOCKS", "0"),
    ("GIT_NO_REPLACE_OBJECTS", "1"),
    ("GIT_GRAFT_FILE", "/dev/null"),
    ("GIT_TEST_COMMIT_GRAPH", "0"),
];

/// The only subcommands [`run_git`] runs: they read refs and objects, never
/// the working tree or the index.
const OBJECT_ONLY_SUBCOMMANDS: &[&str] = &["rev-parse", "merge-base"];

/// The only options [`diff_commits`] passes on, besides `--unified=<n>`.
/// Anything else could take a separate value (`-G x`, `-O file`,
/// `--output file`) and change how git reads the arguments after it.
const DIFF_OPTIONS: &[&str] = &["--no-renames", "--name-only", "--name-status", "-z"];

/// How long the reader threads may take to hand over what git wrote, once
/// git itself has exited. A grandchild that kept the pipes open would
/// otherwise hold the build tool forever.
const READER_GRACE: Duration = Duration::from_secs(5);

/// One git run. `stdout` is raw bytes: no newline translation, no locale.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitResult {
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub ok: bool,
    pub timed_out: bool,
}

impl GitResult {
    fn failure(reason: &str) -> Self {
        GitResult {
            stderr: reason.to_string(),
            ..GitResult::default()
        }
    }
}

/// A subcommand or diff option outside the fixed lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotAllowed(pub String);

impl std::fmt::Display for NotAllowed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is not allowed", self.0)
    }
}

/// The argument list for one hardened git command (everything after "git").
pub fn git_args(subcommand: &str, args: &[&str]) -> Vec<String> {
    let mut all: Vec<String> = GLOBAL_ARGS.iter().map(|arg| arg.to_string()).collect();
    all.push(subcommand.to_string());
    if subcommand == "diff" {
        all.extend(DIFF_ARGS.iter().map(|arg| arg.to_string()));
    }
    all.extend(args.iter().map(|arg| arg.to_string()));
    all
}

/// Run rev-parse or merge-base, hardened. Any other subcommand is refused
/// (diffs use [`diff_commits`]).
pub fn run_git(
    cwd: &Path,
    subcommand: &str,
    args: &[&str],
    timeout: Duration,
) -> Result<GitResult, NotAllowed> {
    if !OBJECT_ONLY_SUBCOMMANDS.contains(&subcommand) {
        return Err(NotAllowed(format!("git {subcommand}")));
    }
    Ok(capture(cwd, subcommand, args, timeout))
}

/// Diff two commits, from `base` (or its merge base with `head`).
///
/// `merge_base: true` is `git diff base...head`; false is `git diff base
/// head`. Each side is resolved to a commit id first, so git sees
/// `diff <options> <id> <id> -- <paths>` and nothing else. When a side does
/// not resolve, the result is a failure and no diff runs. Options outside
/// the fixed list are refused.
///
/// A step that times out ends the call at once with `timed_out` set, so a
/// git that blocks (a FIFO include, say) costs one timeout, not one per
/// step; callers should not retry a timed-out result either.
///
/// ```text
/// diff_commits(root, "origin/main", "HEAD", &["--name-only", "-z"], &[], true, t)
/// -> git ... diff ... --name-only -z <merge-base id> <HEAD id> --
/// ```
pub fn diff_commits(
    cwd: &Path,
    base: &str,
    head: &str,
    options: &[&str],
    paths: &[&str],
    merge_base: bool,
    timeout: Duration,
) -> Result<GitResult, NotAllowed> {
    for option in options {
        if !DIFF_OPTIONS.contains(option) && !is_unified(option) {
            return Err(NotAllowed(format!("diff option {option:?}")));
        }
    }
    let mut base_id = match resolve_commit(cwd, base, timeout) {
        Ok(id) => id,
        Err(failed) => return Ok(failed),
    };
    let head_id = match resolve_commit(cwd, head, timeout) {
        Ok(id) => id,
        Err(failed) => return Ok(failed),
    };
    if merge_base {
        let found = run_git(cwd, "merge-base", &[&base_id, &head_id], timeout)?;
        if found.timed_out {
            return Ok(found);
        }
        let id = String::from_utf8_lossy(&found.stdout).trim().to_string();
        if !found.ok || !is_object_id(&id) {
            return Ok(GitResult::failure("no merge base"));
        }
        base_id = id;
    }
    let mut args: Vec<&str> = options.to_vec();
    args.extend([base_id.as_str(), head_id.as_str(), "--"]);
    args.extend(paths);
    Ok(capture(cwd, "diff", &args, timeout))
}

/// The commit id a revision names, or the failed result (`timed_out` set
/// when git did not answer in time).
///
/// The `^{commit}` suffix refuses anything but a commit and, appended to
/// every revision, already keeps one spelled like an option ("-G",
/// "--default=HEAD") from matching an option on git 2.43.
/// `--end-of-options` is a second layer for gits that parse differently.
fn resolve_commit(cwd: &Path, revision: &str, timeout: Duration) -> Result<String, GitResult> {
    let spec = format!("{revision}^{{commit}}");
    let args = ["--verify", "--quiet", "--end-of-options", spec.as_str()];
    let result = run_git(cwd, "rev-parse", &args, timeout).unwrap_or_default();
    if result.timed_out {
        return Err(result);
    }
    let id = String::from_utf8_lossy(&result.stdout).trim().to_string();
    if result.ok && is_object_id(&id) {
        Ok(id)
    } else {
        Err(GitResult::failure("unresolved revision"))
    }
}

/// `--unified=<n>` with one to four digits and nothing else.
fn is_unified(option: &str) -> bool {
    option
        .strip_prefix("--unified=")
        .is_some_and(|n| (1..=4).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
}

/// A full SHA-1 (40) or SHA-256 (64) object id in lowercase hex.
fn is_object_id(id: &str) -> bool {
    (id.len() == 40 || id.len() == 64) && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Start git with the hardening, standard input the null device, both pipes
/// read on their own threads (so neither can fill and stall git), and git
/// killed once `timeout` passes. Git is started directly with an argument
/// list; no shell sees any argument.
fn capture(cwd: &Path, subcommand: &str, args: &[&str], timeout: Duration) -> GitResult {
    let mut child = match Command::new("git")
        .args(git_args(subcommand, args))
        .envs(HARDENED_ENV.iter().copied())
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        // git is not installed, or cwd does not exist.
        Err(error) => return GitResult::failure(&error.to_string()),
    };
    let stdout = read_in_background(child.stdout.take());
    let stderr = read_in_background(child.stderr.take());

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            Ok(None) | Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };

    let out = stdout.recv_timeout(READER_GRACE).ok();
    let err = stderr.recv_timeout(READER_GRACE).ok();
    let timed_out = status.is_none();
    GitResult {
        ok: !timed_out && status.is_some_and(|s| s.success()) && out.is_some(),
        stdout: out.unwrap_or_default(),
        stderr: String::from_utf8_lossy(&err.unwrap_or_default()).into_owned(),
        timed_out,
    }
}

/// Read a pipe to its end on a new thread; the bytes arrive on the channel.
/// A failed read sends nothing, so the caller sees no output rather than a
/// partial one (and the result is not ok).
fn read_in_background<R: Read + Send + 'static>(pipe: Option<R>) -> mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            if pipe.read_to_end(&mut bytes).is_err() {
                return;
            }
        }
        let _ = sender.send(bytes);
    });
    receiver
}
