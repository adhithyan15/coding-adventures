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
//! The environment is built from nothing (issue #22382), not inherited: a
//! caller's `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`,
//! `GIT_CONFIG_PARAMETERS` or `GIT_EXEC_PATH` cannot redirect a pass or
//! start a program. It holds exactly:
//!
//! ```text
//! GIT_CONFIG_NOSYSTEM=1      skip /etc/gitconfig
//! GIT_CONFIG_GLOBAL=/dev/null
//!                            skip ~/.gitconfig
//! GIT_PAGER=cat              never start a pager
//! LC_ALL=C                   untranslated messages, byte-order sorting
//! GIT_CEILING_DIRECTORIES=<parent of the resolved repository root>
//!                            git never walks above the root looking for a
//!                            repository: a root that is not one fails, and
//!                            the caller builds more
//! GIT_NO_LAZY_FETCH=1        never fetch a missing object (git 2.44+)
//! GIT_ALLOW_PROTOCOL=        (empty) no transport at all, which also stops
//!                            older gits; repository config cannot widen it
//! GIT_TERMINAL_PROMPT=0      never wait for a password
//! GIT_OPTIONAL_LOCKS=0       do not write the index while reading
//! GIT_NO_REPLACE_OBJECTS=1   refs/replace cannot swap what a diff sees
//! GIT_GRAFT_FILE=/dev/null   .git/info/grafts cannot rewrite ancestry,
//!                            which would move the merge base forward and
//!                            hide committed changes from the change list
//! GIT_TEST_COMMIT_GRAPH=0    the commit-graph stays off over
//!                            core.commitGraph
//! SYSTEMROOT                 on Windows only, copied from the build tool's
//!                            own environment: Windows sockets and crypto
//!                            need it, and Go's os/exec adds it the same way
//!                            for the Go build tool's git
//! ```
//!
//! No `PATH` and no `HOME`: git is started by its full path, finds its own
//! helpers where it was installed, and reads no per-user file.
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
//! Neither the system nor the user's global configuration is read, so the
//! operator's `safe.directory` is not either: a checkout owned by another
//! user makes git refuse, and the caller builds more. This matches the Go
//! build tool (#22197, #22381).
//!
//! ## Which git
//!
//! [`resolve_git`] finds git on `PATH` itself, only in absolute `PATH`
//! entries (a relative one, or the current directory Windows searches, is
//! usually inside the checkout), and only `git.exe` on Windows (a `.bat` or
//! `.cmd` would run through `cmd.exe`). The first entry holding a git
//! decides. It runs the file with every symlink resolved, and refuses a git
//! inside the repository being built: a checked-in or planted `git` would
//! otherwise answer questions about its own repository. A refused git is not
//! skipped for a later one. "The repository" is every enclosing work tree of
//! the root, not the root alone ([`repositories_above`]): a submodule, a
//! nested worktree or a `--root` subdirectory leaves no part of the outer
//! checkout trusted. The inside check has four layers, and any one saying
//! "inside" refuses:
//!
//! 1. Spellings, case ignored ([`inside_dir`]): the program as found and as
//!    resolved, and the found file's directory resolved, against the root as
//!    given and as resolved, on whole path components (`/work/repo2` is not
//!    inside `/work/repo`).
//! 2. Resolved paths: `fs::canonicalize` follows every symlink (and, on
//!    Windows, junctions and 8.3 short names).
//! 3. Identity ([`shares_dir_with`]): the program, its directory and each
//!    directory above them are compared with the root by device and inode,
//!    which sees through case-insensitive file systems, Unicode
//!    normalisation and bind mounts. Stable Rust exposes no file identity on
//!    Windows (`MetadataExt::file_index` is unstable), so there this layer
//!    compares canonical paths. It therefore does not recognise an alias
//!    that canonicalising keeps, such as a `PATH` entry written as a UNC
//!    admin share (`\\localhost\C$\...`) into a `C:\` checkout. Only the
//!    operator's own `PATH` can name one; nothing in the checkout can.
//! 4. The walk ([`walks_outside`]): the found path is resolved one name and
//!    one symlink hop at a time, and every directory a name is read from
//!    must be outside, so a chain through the repository that ends outside
//!    it is still refused.
//!
//! Every step that cannot answer refuses. With no trustworthy git every call
//! returns a failed result, exactly as when git is not installed, and every
//! caller already falls back to building more.
//!
//! Out of scope, as for Go: a hard link to a file in the repository placed
//! outside it, and a directory on the resolved path swapped for a symlink
//! between the check and the start. Both need write access outside the
//! checkout.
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

use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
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

/// The fixed part of git's environment; [`git_env`] adds the ceiling (and,
/// on Windows, `SYSTEMROOT`). Nothing else reaches git.
pub const HARDENED_ENV: &[(&str, &str)] = &[
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_PAGER", "cat"),
    // Untranslated messages and byte-order sorting, so what a caller reads
    // back does not depend on the operator's language (as the Go adapter).
    ("LC_ALL", "C"),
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

/// The git to run for one repository: its resolved program, the resolved
/// root it starts in, and the whole environment it gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostGit {
    pub program: PathBuf,
    pub root: PathBuf,
    pub env: Vec<(OsString, OsString)>,
}

/// Resolve git and its environment for `repo_root`, searching `path_value`
/// (a `PATH` string). `None` when there is no trustworthy git or no usable
/// ceiling; see the module documentation.
///
/// Git starts in the same resolved root the ceiling was computed from, so
/// the two cannot disagree about where the repository is.
pub fn host_git(repo_root: &Path, path_value: Option<&OsStr>) -> Option<HostGit> {
    let root = real_path(repo_root)?;
    let env = git_env(&root)?;
    let program = resolve_git(repo_root, path_value?)?;
    Some(HostGit { program, root, env })
}

/// The whole environment git runs with in `repo_root`, or `None` when the
/// root cannot be resolved, is a file-system root (there is nothing above it
/// to stop at), or has a parent holding ":" or ";".
///
/// ```text
/// git_env("/work/repo")
/// -> [GIT_CONFIG_NOSYSTEM=1, ..., GIT_CEILING_DIRECTORIES=/work]
/// git_env("/work/a:b/repo") -> None
/// ```
pub fn git_env(repo_root: &Path) -> Option<Vec<(OsString, OsString)>> {
    let root = real_path(repo_root)?;
    let parent = root.parent()?;
    // Git splits GIT_CEILING_DIRECTORIES at ":" (";" on Windows) and drops
    // relative pieces, so a parent holding either would silently stop being
    // a ceiling: /work/a:b reads as "/work/a" and "b". Refuse both on every
    // platform, after the drive ("C:"), as the Go adapter's parentDir does.
    let tail: PathBuf = parent
        .components()
        .filter(|part| !matches!(part, Component::Prefix(_)))
        .collect();
    if tail.to_string_lossy().contains([':', ';']) {
        return None;
    }
    let mut env: Vec<(OsString, OsString)> = HARDENED_ENV
        .iter()
        .map(|(key, value)| (OsString::from(key), OsString::from(value)))
        .collect();
    env.push(("GIT_CEILING_DIRECTORIES".into(), parent.into()));
    #[cfg(windows)]
    if let Some(kept) = std::env::var_os("SYSTEMROOT") {
        env.push(("SYSTEMROOT".into(), kept));
    }
    Some(env)
}

/// Git's name in a `PATH` directory on this platform.
const GIT_FILE: &str = if cfg!(windows) { "git.exe" } else { "git" };

/// The git to run for `repo_root`, with every symlink resolved, or `None`.
///
/// `None` when no git is on an absolute entry of `path_value`, when any path
/// cannot be resolved, or when git lies inside the repository (see "Which
/// git" above).
///
/// ```text
/// PATH has /usr/bin/git, root is /work/repo          -> /usr/bin/git
/// PATH has /work/repo/tools (holds git)              -> None
/// /opt/bin/git is a symlink to /work/repo/git        -> None
/// /opt/bin/git -> /work/repo/tools/git -> /tmp/x     -> None
/// ```
pub fn resolve_git(repo_root: &Path, path_value: &OsStr) -> Option<PathBuf> {
    // Only absolute entries: "", "." and "bin" would find a git in whatever
    // directory the build tool happens to run in.
    let (entry, found) = std::env::split_paths(path_value)
        .filter(|entry| entry.is_absolute())
        .map(|entry| {
            let found = entry.join(GIT_FILE);
            (entry, found)
        })
        .find(|(_, found)| is_executable_file(found))?;
    let program = real_path(&found)?;
    if !is_executable_file(&program) {
        return None;
    }
    // The name checked on PATH was git.exe, but a symlink can resolve to a
    // file with another name, which Windows would run differently.
    if cfg!(windows)
        && !program
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return None;
    }
    // Where the found file lives, its directory's symlinks resolved: a PATH
    // entry that reaches the checkout through an alias outside it, its git a
    // symlink out again, is still a file in the checkout.
    let home = real_path(&entry)?;
    // Both spellings of the root: as given (made absolute, so "." still
    // compares) and resolved. Each names every enclosing work tree; the
    // resolved ones are compared by identity too.
    let given = normalized(&std::path::absolute(repo_root).ok()?);
    let trees = repositories_above(&real_path(repo_root)?);
    let mut spellings = repositories_above(&given);
    spellings.extend(trees.iter().cloned());
    let spelled_inside = |path: &Path| spellings.iter().any(|tree| inside_dir(path, tree));
    let same_as_inside = |path: &Path| -> io::Result<bool> {
        for tree in &trees {
            if shares_dir_with(path, tree)? {
                return Ok(true);
            }
        }
        Ok(false)
    };
    if !ends_outside(&found, &program, &home, &spelled_inside, &same_as_inside) {
        return None;
    }
    // Every directory the lookup reads a name from, one hop at a time: a
    // chain through the repository that ends outside was still chosen by
    // the repository.
    let inside_root = |dir: &Path| Ok(spelled_inside(dir) || same_as_inside(dir)?);
    if !walks_outside(&found, &inside_root) {
        return None;
    }
    // The resolved path, so the file checked is the file started.
    Some(program)
}

/// Every work tree holding `start` (absolute), innermost first: each
/// directory with a `.git` entry (a directory, or the file a submodule or
/// linked worktree has), or `start` alone when none has one. The repository
/// being built can be nested (a submodule, a worktree inside another
/// checkout, a `--root` subdirectory), and a build step there can write the
/// outer checkout too. The same walk as the TypeScript tool's
/// `repositoriesAbove`.
///
/// ```text
/// /work/outer/.git, /work/outer/sub/.git    (start /work/outer/sub)
/// -> ["/work/outer/sub", "/work/outer"]
/// /work/plain                               (no .git above it)
/// -> ["/work/plain"]
/// ```
pub(crate) fn repositories_above(start: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = start
        .ancestors()
        // metadata follows symlinks, so a dangling .git link marks nothing.
        .filter(|dir| fs::metadata(dir.join(".git")).is_ok())
        .map(Path::to_path_buf)
        .collect();
    if found.is_empty() {
        found.push(start.to_path_buf());
    }
    found
}

/// Layers 1 to 3, on the three paths the lookup ends at: the file as
/// `found` on `PATH`, the `program` it resolves to, and `home`, the found
/// file's directory resolved.
///
/// ```text
/// spelled_inside(found | program | home)     -> false  (layer 1 and 2)
/// same_as_inside(program | home), or Err     -> false  (layer 3)
/// otherwise                                  -> true
/// ```
///
/// The two questions are passed in so a test can make exactly one of them
/// say "inside" for exactly one path. Against a real file system the walk
/// (layer 4) asks them again at the file it reaches, so a test through
/// [`resolve_git`] alone could not tell whether this check still ran.
pub(crate) fn ends_outside(
    found: &Path,
    program: &Path,
    home: &Path,
    spelled_inside: &dyn Fn(&Path) -> bool,
    same_as_inside: &dyn Fn(&Path) -> io::Result<bool>,
) -> bool {
    if [found, program, home].into_iter().any(spelled_inside) {
        return false;
    }
    [program, home]
        .into_iter()
        .all(|path| matches!(same_as_inside(path), Ok(false)))
}

/// Whether `path` is a regular file (following symlinks) with an execute
/// bit. Windows has no such bit; the `.exe` name stands for it.
fn is_executable_file(path: &Path) -> bool {
    let Ok(info) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        info.is_file() && info.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        info.is_file()
    }
}

/// `path` with every symlink resolved, spelled plainly, or `None`. On
/// Windows `canonicalize` answers `\\?\C:\...`, which git cannot start in
/// and which would not compare with a `PATH` entry; see [`plain_target`].
fn real_path(path: &Path) -> Option<PathBuf> {
    let resolved = fs::canonicalize(path).ok()?;
    if cfg!(windows) {
        plain_target(resolved.to_str()?, true).map(PathBuf::from)
    } else {
        Some(resolved)
    }
}

/// `path` with "." dropped and ".." cancelled by spelling. Used only for a
/// comparison that can add a refusal, never to choose what is opened.
fn normalized(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Whether `path` is `directory` or under it, by spelling.
///
/// Whole path components, case ignored everywhere (refusing a git that only
/// looks inside is the safe mistake):
///
/// ```text
/// /work/repo/tools/git   /work/repo   true
/// /work/Repo/git         /work/repo   true   (case ignored)
/// /work/repo2/git        /work/repo   false  (a sibling)
/// /usr/bin/git           /work/repo   false
/// ```
pub(crate) fn inside_dir(path: &Path, directory: &Path) -> bool {
    let fold = |part: Component| part.as_os_str().to_string_lossy().to_lowercase();
    let mut parts = path.components().map(fold);
    directory
        .components()
        .map(fold)
        .all(|wanted| parts.next() == Some(wanted))
}

/// Whether `path`, or a directory above it, IS `root`, whatever either is
/// called. A path that cannot be stat'ed is an error, and the caller
/// refuses.
pub(crate) fn shares_dir_with(path: &Path, root: &Path) -> io::Result<bool> {
    #[cfg(unix)]
    fn identity(path: &Path) -> io::Result<(u64, u64)> {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(path).map(|info| (info.dev(), info.ino()))
    }
    // No stable file identity here: the canonical spelling stands in.
    #[cfg(not(unix))]
    fn identity(path: &Path) -> io::Result<String> {
        fs::canonicalize(path).map(|real| real.to_string_lossy().to_lowercase())
    }
    let wanted = identity(root)?;
    for current in path.ancestors() {
        if identity(current)? == wanted {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Bounds [`walks_outside`], as the kernel bounds a lookup (Linux allows 40).
const MAX_SYMLINK_HOPS: usize = 40;

/// Whether resolving `path` (absolute) reads every name from outside the
/// root.
///
/// The path is resolved as the kernel resolves it, one name and one symlink
/// hop at a time, and `inside(directory)` must be false for every directory
/// a name is read from and for the file reached. A symlink is a name read
/// from its directory, so a hop through the repository is seen even when the
/// chain ends outside it:
///
/// ```text
/// /x/link -> /work/repo, PATH /x/link/out, /work/repo/out -> /tmp
///   reads "out" from /work/repo                         -> false
/// /opt/bin/git -> /work/repo/tools/git -> /tmp/x
///   reads "git" from /work/repo/tools                   -> false
/// /usr/bin/git (no links)                               -> true
/// ```
///
/// Anything it cannot follow refuses: a failed lstat or readlink, too many
/// hops, an `inside` that cannot answer, or a drive-relative target such as
/// `C:foo`. Windows junctions report as symlinks and are followed like them.
pub(crate) fn walks_outside(path: &Path, inside: &dyn Fn(&Path) -> io::Result<bool>) -> bool {
    walk(path, inside).unwrap_or(false)
}

fn walk(path: &Path, inside: &dyn Fn(&Path) -> io::Result<bool>) -> io::Result<bool> {
    let refuse = Ok(false);
    let mut resolved = PathBuf::new();
    let mut pending: VecDeque<OsString> = path
        .components()
        .map(|part| part.as_os_str().to_os_string())
        .collect();
    let mut hops = 0;
    while let Some(name) = pending.pop_front() {
        // A queued name is one component: a drive, the root, "..", or a
        // file name.
        match Path::new(&name).components().next() {
            None | Some(Component::CurDir) => {}
            Some(Component::Prefix(_) | Component::RootDir) => resolved.push(&name),
            Some(Component::ParentDir) => {
                // resolved holds no symlinks, so its parent is the real one.
                resolved.pop();
            }
            Some(Component::Normal(_)) => {
                if inside(&resolved)? {
                    return refuse;
                }
                let next = resolved.join(&name);
                if !fs::symlink_metadata(&next)?.file_type().is_symlink() {
                    resolved = next;
                    continue;
                }
                hops += 1;
                if hops > MAX_SYMLINK_HOPS {
                    return refuse;
                }
                let mut target = fs::read_link(&next)?;
                if cfg!(windows) {
                    let plain = target.to_str().and_then(|text| plain_target(text, true));
                    let Some(plain) = plain else { return refuse };
                    target = PathBuf::from(plain);
                }
                let drive = matches!(target.components().next(), Some(Component::Prefix(_)));
                if drive && !target.has_root() {
                    return refuse; // C:foo: relative to a drive's current directory
                }
                // A push of a rooted "\foo" keeps the link's drive, and a
                // push of a drive replaces it, as the kernel does.
                for part in target.components().rev() {
                    pending.push_front(part.as_os_str().to_os_string());
                }
            }
        }
    }
    Ok(!inside(&resolved)?)
}

/// Names Win32 rewrites but a verbatim path takes literally.
fn is_dos_device(stem: &str) -> bool {
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|rest| {
            let mut chars = rest.chars();
            matches!(
                chars.next(),
                Some('1'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}')
            ) && chars.next().is_none()
        })
    };
    matches!(stem, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || numbered("COM")
        || numbered("LPT")
}

/// A Windows path without its verbatim prefix, or `None` to refuse.
///
/// `canonicalize` and `read_link` can answer `\\?\C:\...`. The inside check
/// compares spellings, so the prefix is dropped when the plain spelling names
/// the same file:
///
/// ```text
/// \\?\C:\work\repo           -> C:\work\repo
/// \\?\UNC\server\share\x     -> \\server\share\x
/// \??\C:\work\repo           -> C:\work\repo   (the NT form)
/// ```
///
/// The kernel takes a verbatim path literally, while a plain one is
/// normalised, so `None` answers whatever the two would read differently:
/// any other verbatim or device form (`\\?\Volume{...}`, `\\.\...`), and a
/// component (the UNC server and share included) that is empty, "." or "..",
/// ends in a dot or space, holds "/", ":", "?" or "*", or is a DOS device
/// name (`NUL`, `COM1.txt`).
///
/// With `windows` false a backslash is part of a name and nothing changes.
pub(crate) fn plain_target(target: &str, windows: bool) -> Option<String> {
    if !windows {
        return Some(target.to_string());
    }
    if target.starts_with(r"\\.\") {
        return None;
    }
    let Some(rest) = target
        .strip_prefix(r"\\?\")
        .or_else(|| target.strip_prefix(r"\??\"))
    else {
        return Some(target.to_string());
    };
    let bytes = rest.as_bytes();
    let (plain, names) =
        if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && &bytes[1..3] == b":\\" {
            (rest.to_string(), &rest[3..])
        } else {
            let head = rest.get(..4)?;
            if !head.eq_ignore_ascii_case("UNC\\") {
                return None;
            }
            let share = &rest[4..];
            if share.split('\\').count() < 2 {
                return None;
            }
            (format!(r"\\{share}"), share)
        };
    let bad = |name: &str| {
        let stem = name.split('.').next().unwrap_or_default();
        matches!(name, "" | "." | "..")
            || name.ends_with(['.', ' '])
            || name.contains([':', '?', '*', '/'])
            || is_dos_device(&stem.trim_end_matches(' ').to_uppercase())
    };
    if !names.is_empty() && names.split('\\').any(bad) {
        return None;
    }
    // Backstop: the plain spelling must not itself be a device or verbatim
    // form.
    if [r"\\.\", r"\\?\", r"\??\"]
        .iter()
        .any(|prefix| plain.starts_with(prefix))
    {
        return None;
    }
    Some(plain)
}

/// Start git with the hardening, standard input the null device, both pipes
/// read on their own threads (so neither can fill and stall git), and git
/// killed once `timeout` passes. Git is started directly, by its resolved
/// path ([`host_git`]), with an argument list and only the environment built
/// for it; no shell sees any argument.
fn capture(cwd: &Path, subcommand: &str, args: &[&str], timeout: Duration) -> GitResult {
    let Some(git) = host_git(cwd, std::env::var_os("PATH").as_deref()) else {
        return GitResult::failure("no trustworthy git for this repository");
    };
    let mut child = match Command::new(&git.program)
        .args(git_args(subcommand, args))
        .env_clear()
        .envs(git.env)
        .current_dir(&git.root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        // The resolved program could not be started.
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
