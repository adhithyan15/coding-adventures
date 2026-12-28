//! gitexec_tests.rs -- the hardened door to git
//! =============================================
//!
//! Issue #21847: the build tool's git commands must not run programs, fetch,
//! read the working tree, or answer "nothing changed" because of the
//! repository's own .git/config. Each trap below is planted in a real
//! repository and points at a script that leaves a marker file. A plain git
//! command is the *negative control*: it must trip the trap (or show the
//! hiding effect), proving the trap is live. Then the build tool's own entry
//! points run, and must not.
//!
//! Sections:
//!
//!   1. Arguments and environment -- the exact hardening.
//!   2. Ratchet -- no source file but gitexec.rs and executor.rs starts a
//!      program outside test code.
//!   3. Planted programs -- diff.external, textconv, fsmonitor, clean filters.
//!   4. No fetch -- a planted upload-pack, and an https remote pointed at a
//!      local listener with a cookie file aimed at a victim.
//!   5. Submodules -- diff.submodule=diff would start an unhardened child.
//!   6. Fail closed -- an unreadable or hidden ci.yml patch means a full
//!      rebuild.
//!
//! The planted traps are POSIX shell scripts, so those tests are Unix-only.
//! So are the FIFO tests: Windows has no `mkfifo`. Helpers that exist only to
//! serve those tests carry the same `#[cfg(unix)]`, with the reason beside
//! them, so a Windows build does not reject them as dead code. Helpers that
//! a portable test can use stay portable and get a test that runs everywhere
//! (see `bounded_entry_points_answer_in_full_when_nothing_blocks`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::ci_workflow::{
    analyze_ci_workflow_changes, analyze_ci_workflow_changes_within, analyze_ci_workflow_patch,
    get_file_diff, is_readable_patch, unreadable_ci_workflow_change, CI_WORKFLOW_PATH as CI,
    DIFF_TIMEOUT,
};
use crate::gitdiff::{get_changed_files, get_changed_files_within};
use crate::gitexec::{
    diff_commits, ends_outside, git_args, git_env, inside_dir, plain_target, run_git, DIFF_ARGS,
    GLOBAL_ARGS, HARDENED_ENV,
};
// The symlink layouts these check are built on Unix only.
#[cfg(windows)]
use crate::gitexec::resolve_git;
#[cfg(unix)]
use crate::gitexec::{repositories_above, resolve_git, shares_dir_with, walks_outside};

const T: Duration = Duration::from_secs(30);
// FETCH_REFUSED are git's reasons for refusing a lazy fetch: the first from
// GIT_NO_LAZY_FETCH (gits 2.44 to 2.55 print it), the second from the empty
// GIT_ALLOW_PROTOCOL. Newer gits refuse under GIT_NO_LAZY_FETCH without a
// word and report only the missing object, so a test that wants to prove
// *why* git failed also accepts stderr naming the object it dropped
// (`failed_on_missing`).
//
// Unix-only, like the one test that reads them: the lazy-fetch trap is a
// POSIX shell script installed as remote.origin.uploadpack.
#[cfg(unix)]
const FETCH_REFUSED: &[&str] = &["lazy fetching disabled", "not allowed"];

/// Whether git's stderr shows it failed on the dropped object: a stated
/// fetch refusal, or the dropped object's id. Unix-only with `FETCH_REFUSED`.
#[cfg(unix)]
fn failed_on_missing(stderr: &str, dropped: &str) -> bool {
    FETCH_REFUSED.iter().any(|reason| stderr.contains(reason)) || stderr.contains(dropped)
}
const PROXY_VARIABLES: &[&str] = &[
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
    "ALL_PROXY",
    "all_proxy",
];
const GLOBAL: &[&str] = &[
    "--no-pager",
    "--work-tree=.",
    "-c",
    "core.fsmonitor=false",
    "-c",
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

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

// -- 1. Arguments and environment ---------------------------------------------

#[test]
fn git_args_diff_gets_diff_hardening() {
    let mut expected = strings(GLOBAL);
    expected.extend(strings(&[
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--submodule=short",
        "--ignore-submodules=none",
        "--no-color",
        "--text",
        "--no-relative",
        "--inter-hunk-context=0",
        "--name-only",
        "a",
        "b",
        "--",
    ]));
    assert_eq!(git_args("diff", &["--name-only", "a", "b", "--"]), expected);
    assert_eq!(DIFF_ARGS.len(), 8);
}

#[test]
fn git_args_other_subcommands_get_global_hardening_only() {
    let mut expected = strings(GLOBAL);
    expected.extend(strings(&["rev-parse", "HEAD"]));
    assert_eq!(git_args("rev-parse", &["HEAD"]), expected);
    assert_eq!(GLOBAL_ARGS, GLOBAL);
}

#[test]
fn git_env_fixed_part() {
    // The same keys and values as the Python port's HARDENED_ENV.
    assert_eq!(
        HARDENED_ENV,
        &[
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_PAGER", "cat"),
            ("LC_ALL", "C"),
            ("GIT_NO_LAZY_FETCH", "1"),
            ("GIT_ALLOW_PROTOCOL", ""),
            ("GIT_TERMINAL_PROMPT", "0"),
            ("GIT_OPTIONAL_LOCKS", "0"),
            ("GIT_NO_REPLACE_OBJECTS", "1"),
            ("GIT_GRAFT_FILE", "/dev/null"),
            ("GIT_TEST_COMMIT_GRAPH", "0"),
        ]
    );
}

// -- 1b. The whole environment, and which git (issue #22382) ----------------------

/// A temporary directory under its resolved path, so each case below is
/// refused by the check it names and not by a spelling (macOS /var).
/// Removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        let dir = temp_dir(label);
        #[cfg(unix)]
        let dir = fs::canonicalize(dir).unwrap();
        Scratch(dir)
    }

    fn mkdir(&self, rel: &str) -> PathBuf {
        let dir = self.0.join(rel);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn git_env_is_built_from_nothing() {
    let scratch = Scratch::new("env");
    let repo = scratch.mkdir("repo");
    let env = git_env(&repo).unwrap();
    // The ceiling is checked on Unix, where the resolved spelling is known.
    let ceiling = cfg!(unix).then(|| {
        (
            "GIT_CEILING_DIRECTORIES".to_string(),
            scratch.0.to_string_lossy().into_owned(),
        )
    });
    let expected: Vec<(String, String)> = HARDENED_ENV
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .chain(ceiling)
        .collect();
    let text: Vec<(String, String)> = env
        .iter()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.to_string_lossy().into_owned(),
            )
        })
        // Windows spells the ceiling plainly and adds SYSTEMROOT.
        .filter(|(k, _)| cfg!(unix) || (k != "GIT_CEILING_DIRECTORIES" && k != "SYSTEMROOT"))
        .collect();
    assert_eq!(text, expected);
}

#[test]
fn git_env_refuses_what_has_no_ceiling() {
    let scratch = Scratch::new("ceiling");
    assert_eq!(git_env(&scratch.0.join("missing")), None, "a missing root");
    let top = scratch.0.ancestors().last().unwrap();
    assert_eq!(git_env(top), None, "a file-system root");
    // Git splits GIT_CEILING_DIRECTORIES at ":" and ";". Windows has no
    // directory names holding ":".
    let names: &[&str] = if cfg!(windows) {
        &["a;b"]
    } else {
        &["a:b", "a;b"]
    };
    for name in names {
        let root = scratch.mkdir(&format!("{name}/repo"));
        assert_eq!(git_env(&root), None, "a parent named {name}");
    }
    assert!(git_env(&scratch.mkdir("plain/repo")).is_some(), "control");
}

/// The child half of the tests below: a process whose environment the parent
/// chose. It does nothing unless started with a repository to probe.
#[test]
#[ignore = "the child half of the environment tests, which run it with --ignored"]
fn env_probe_child() {
    let Ok(dir) = std::env::var("BUILD_TOOL_ENV_PROBE_REPO") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let query = std::env::var("BUILD_TOOL_ENV_PROBE_QUERY").unwrap();
    let args: Vec<&str> = query.split(' ').collect();
    // The negative control: a git found on PATH that inherits this process.
    let plain = Command::new("git")
        .args(["rev-parse"])
        .args(&args)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let hardened = run_git(&dir, "rev-parse", &args, T).unwrap();
    for (label, bytes) in [("PLAIN", plain.stdout), ("HARD", hardened.stdout)] {
        for line in String::from_utf8_lossy(&bytes).lines() {
            println!("\nPROBE_{label} {line}");
        }
    }
    println!("\nPROBE_OK {}", hardened.ok);
}

/// Run `env_probe_child` on `repo` with `env` added: what plain git printed
/// for `rev-parse <query>`, what the build tool's printed, and whether the
/// latter succeeded.
#[cfg(unix)]
fn probe(repo: &Path, query: &str, env: &[(&str, &str)]) -> (Vec<String>, Vec<String>, bool) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args([
        "--ignored",
        "--exact",
        "gitexec_tests::env_probe_child",
        "--nocapture",
    ]);
    for key in GIT_REDIRECTS {
        command.env_remove(key);
    }
    let output = command
        .env("BUILD_TOOL_ENV_PROBE_REPO", repo)
        .env("BUILD_TOOL_ENV_PROBE_QUERY", query)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "{out}");
    let lines = |prefix: &str| -> Vec<String> {
        out.lines()
            .filter_map(|line| line.strip_prefix(prefix))
            .map(str::to_string)
            .collect()
    };
    assert_eq!(lines("PROBE_OK ").len(), 1, "the child ran: {out}");
    (
        lines("PROBE_PLAIN "),
        lines("PROBE_HARD "),
        lines("PROBE_OK ") == ["true"],
    )
}

#[cfg(unix)]
#[test]
fn a_caller_git_dir_cannot_redirect_a_pass() {
    let (a, b) = (Hostile::new(), Hostile::new());
    b.write("code/packages/rust/demo/ci.txt", "three\n");
    b.git(&["commit", "-qam", "b only"]);
    let head = |h: &Hostile| h.git(&["rev-parse", "HEAD"]);
    assert_ne!(head(&a), head(&b));
    let git_dir = b.dir.join(".git");
    let (plain, hard, ok) = probe(&a.dir, "HEAD", &[("GIT_DIR", git_dir.to_str().unwrap())]);
    assert_eq!(plain, [head(&b)], "negative control");
    assert!(ok);
    assert_eq!(hard, [head(&a)]);
}

#[cfg(unix)]
#[test]
fn a_caller_git_index_file_cannot_redirect_a_pass() {
    let h = Hostile::new();
    let elsewhere = h.root.join("elsewhere-index");
    let elsewhere = elsewhere.to_str().unwrap();
    let env = [("GIT_INDEX_FILE", elsewhere)];
    let (plain, hard, ok) = probe(&h.dir, "--git-path index", &env);
    assert_eq!(plain, [elsewhere], "negative control");
    assert!(ok);
    assert_eq!(hard, [".git/index"]);
}

#[cfg(unix)]
#[test]
fn a_caller_git_work_tree_cannot_redirect_a_pass() {
    let (a, b) = (Hostile::new(), Hostile::new());
    let env = [("GIT_WORK_TREE", b.dir.to_str().unwrap())];
    let (plain, hard, ok) = probe(&a.dir, "--show-toplevel", &env);
    let real = |path: &str| fs::canonicalize(path).unwrap();
    assert_eq!(
        real(&plain[0]),
        real(b.dir.to_str().unwrap()),
        "negative control"
    );
    assert!(ok);
    assert_eq!(real(&hard[0]), real(a.dir.to_str().unwrap()));
}

#[cfg(unix)]
fn write_script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn git_sees_exactly_the_built_environment() {
    // A stand-in git that prints its environment. It is run by its path; the
    // shell that runs it adds PWD, SHLVL and _ itself.
    let h = Hostile::new();
    let bin = h.root.join("envbin");
    write_script(&bin.join("git"), "/usr/bin/env");
    let env = [("PATH", bin.to_str().unwrap()), ("LEAKED_INTO_GIT", "yes")];
    let (_, hard, ok) = probe(&h.dir, "HEAD", &env);
    assert!(ok, "the stand-in ran");
    let mut seen: Vec<&str> = hard
        .iter()
        .map(String::as_str)
        .filter(|line| !["PWD=", "SHLVL=", "_="].iter().any(|p| line.starts_with(p)))
        .collect();
    seen.sort_unstable();
    let mut expected: Vec<String> = git_env(&h.dir)
        .unwrap()
        .iter()
        .map(|(k, v)| format!("{}={}", k.to_string_lossy(), v.to_string_lossy()))
        .collect();
    expected.sort();
    assert_eq!(seen, expected);
}

#[cfg(unix)]
#[test]
fn a_planted_git_in_the_repository_is_never_run() {
    let h = Hostile::new();
    let marker = h.root.join("planted-ran");
    let tools = h.dir.join("tools");
    write_script(
        &tools.join("git"),
        &format!("echo ran >>'{}'", marker.display()),
    );
    let path = format!("{}:/usr/bin:/bin", tools.display());
    let (_, hard, ok) = probe(&h.dir, "HEAD", &[("PATH", &path)]);
    assert_eq!(
        fs::read_to_string(&marker).unwrap(),
        "ran\n",
        "negative control: PATH reaches the planted git, and only plain git ran it"
    );
    assert!(!ok);
    assert!(hard.is_empty());
}

#[cfg(unix)]
fn symlink(target: &Path, link: &Path) {
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(target, link).unwrap();
}

/// A repository and, outside it, an executable called git in `opt`.
#[cfg(unix)]
fn layout() -> (Scratch, PathBuf, PathBuf) {
    let scratch = Scratch::new("which");
    let repo = scratch.mkdir("repo/.git");
    let repo = repo.parent().unwrap().to_path_buf();
    let git = scratch.0.join("opt/git");
    write_script(&git, "exit 0");
    (scratch, repo, git)
}

#[cfg(unix)]
fn find(repo: &Path, dirs: &[&Path]) -> Option<PathBuf> {
    resolve_git(repo, &std::env::join_paths(dirs).unwrap())
}

#[cfg(unix)]
#[test]
fn resolve_git_runs_the_resolved_file_outside_the_repository() {
    let (s, repo, git) = layout();
    let opt = git.parent().unwrap();
    assert_eq!(find(&repo, &[opt]), Some(git.clone()));
    symlink(&git, &s.0.join("linked/git"));
    assert_eq!(find(&repo, &[&s.0.join("linked")]), Some(git.clone()));
    // A sibling sharing a name prefix is not inside.
    let sibling = s.0.join("repo-other/git");
    write_script(&sibling, "exit 0");
    assert_eq!(find(&repo, &[sibling.parent().unwrap()]), Some(sibling));
}

/// `target` (absolute) spelled relative to the test process's working
/// directory: enough ".." to reach "/", then down. A test must not change
/// the working directory (other tests run in this process), and this needs
/// no file written beside the sources.
///
/// ```text
/// cwd /src/build-tool, target /tmp/x/opt -> ../../tmp/x/opt
/// ```
#[cfg(unix)]
fn relative_to_cwd(target: &Path) -> PathBuf {
    let cwd = std::env::current_dir().unwrap();
    let mut relative: PathBuf = cwd.components().skip(1).map(|_| "..").collect();
    relative.push(target.strip_prefix("/").unwrap());
    relative
}

#[cfg(unix)]
#[test]
fn a_relative_entry_that_reaches_a_git_is_never_searched() {
    let (_scratch, repo, git) = layout();
    let opt = git.parent().unwrap();
    // A second git, outside the repository, that only a relative entry
    // names.
    let other = Scratch::new("relative");
    write_script(&other.0.join("git"), "exit 0");
    let relative = relative_to_cwd(&other.0);
    assert!(relative.is_relative());
    assert!(
        relative.join("git").is_file(),
        "control: the relative entry really reaches a git"
    );
    assert_eq!(find(&repo, &[&relative]), None);
    // The first entry holding a git decides. Were the relative one searched,
    // it would decide (and be refused), hiding the good one after it.
    assert_eq!(find(&repo, &[&relative, opt]), Some(git.clone()));
    // Control: the same directory, spelled absolutely, is searched.
    assert_eq!(find(&repo, &[&other.0, opt]), Some(other.0.join("git")));
}

/// Layer 1 alone. A search directory whose name only differs from the
/// repository's in case, and is a symlink elsewhere: the walk reads no name
/// from a directory that looks like the repository, and the resolved file
/// is outside, so only the check on the path as found refuses. Not on macOS,
/// whose usual disk would not hold "repo" and "Repo" side by side.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn the_spelling_check_on_the_found_path_refuses_on_its_own() {
    let (s, repo, git) = layout();
    let opt = git.parent().unwrap();
    symlink(opt, &s.0.join("Repo"));
    assert_eq!(find(&repo, &[&s.0.join("Repo")]), None);
    symlink(opt, &s.0.join("Other"));
    assert_eq!(find(&repo, &[&s.0.join("Other")]), Some(git), "control");
}

/// Each question, for each path it is asked about, is enough to refuse.
#[test]
fn every_spelling_and_identity_check_refuses_on_its_own() {
    let [found, program, home] = ["/a/found", "/b/program", "/c/home"].map(Path::new);
    let never_spelled = |_: &Path| false;
    let never_same = |_: &Path| Ok(false);
    let ends = |spelled: &dyn Fn(&Path) -> bool, same: &dyn Fn(&Path) -> std::io::Result<bool>| {
        ends_outside(found, program, home, spelled, same)
    };
    assert!(ends(&never_spelled, &never_same), "control");
    for inside in [found, program, home] {
        assert!(!ends(&|at: &Path| at == inside, &never_same), "{inside:?}");
    }
    for inside in [program, home] {
        assert!(
            !ends(&never_spelled, &|at: &Path| Ok(at == inside)),
            "{inside:?}"
        );
        assert!(
            !ends(&never_spelled, &|at: &Path| if at == inside {
                Err(std::io::ErrorKind::PermissionDenied.into())
            } else {
                Ok(false)
            }),
            "an unanswerable {inside:?}"
        );
    }
}

/// A submodule: the root has a `.git` file and the checkout around it a
/// `.git` directory. A git elsewhere in the outer checkout is as planted as
/// one in the root (#22382).
#[cfg(unix)]
#[test]
fn resolve_git_refuses_a_git_elsewhere_in_the_outer_checkout() {
    let (s, _, git) = layout();
    let sub = s.mkdir("outer/sub");
    s.mkdir("outer/.git");
    fs::write(sub.join(".git"), "gitdir: ../.git/modules/sub\n").unwrap();
    let tools = s.0.join("outer/tools");
    write_script(&tools.join("git"), "exit 0");
    assert_eq!(find(&sub, &[&tools]), None);
    assert_eq!(find(&sub, &[git.parent().unwrap()]), Some(git), "control");
}

/// `--root` names a directory with no `.git` of its own.
#[cfg(unix)]
#[test]
fn resolve_git_refuses_the_whole_checkout_for_a_subdirectory_root() {
    let (_scratch, repo, git) = layout();
    let root = repo.join("code");
    fs::create_dir_all(&root).unwrap();
    let tools = repo.join("tools");
    write_script(&tools.join("git"), "exit 0");
    assert_eq!(find(&root, &[&tools]), None);
    assert_eq!(find(&root, &[git.parent().unwrap()]), Some(git), "control");
}

/// The root is a symlink inside another checkout: a git in that checkout is
/// refused although the resolved root is elsewhere.
#[cfg(unix)]
#[test]
fn resolve_git_refuses_the_checkout_around_the_root_as_given() {
    let (s, repo, git) = layout();
    s.mkdir("holder/.git");
    symlink(&repo, &s.0.join("holder/link"));
    let tools = s.0.join("holder/tools");
    write_script(&tools.join("git"), "exit 0");
    let root = s.0.join("holder/link");
    assert_eq!(find(&root, &[&tools]), None);
    assert_eq!(find(&root, &[git.parent().unwrap()]), Some(git), "control");
}

#[cfg(unix)]
#[test]
fn repositories_above_lists_every_work_tree() {
    let scratch = Scratch::new("above");
    let inner = scratch.mkdir("outer/inner");
    let outer = scratch.0.join("outer");
    assert_eq!(repositories_above(&inner), std::slice::from_ref(&inner));
    scratch.mkdir("outer/.git");
    assert_eq!(repositories_above(&inner), std::slice::from_ref(&outer));
    fs::write(inner.join(".git"), "gitdir: elsewhere\n").unwrap();
    assert_eq!(repositories_above(&inner), [inner, outer]);
}

#[cfg(unix)]
#[test]
fn resolve_git_refuses_a_git_in_or_linked_into_the_repository() {
    let (s, repo, git) = layout();
    let opt = git.parent().unwrap();
    let tools = repo.join("tools");
    write_script(&tools.join("git"), "exit 0");
    symlink(&tools.join("git"), &s.0.join("linked/git"));
    assert_eq!(find(&repo, &[&tools]), None);
    assert_eq!(find(&repo, &[&s.0.join("linked")]), None);
    // A refused git is not skipped for a later one.
    assert_eq!(find(&repo, &[&tools, opt]), None);
    // The root given through a symlink is still that directory.
    symlink(&repo, &s.0.join("alias"));
    assert_eq!(find(&s.0.join("alias"), &[&tools]), None);
    assert_eq!(
        find(&s.0.join("alias"), &[opt]),
        Some(git.clone()),
        "control"
    );
}

#[cfg(unix)]
#[test]
fn resolve_git_refuses_a_chain_through_the_repository() {
    // bin/git -> repo/tools/git -> opt/git: where it ends is fine, but the
    // repository chose it.
    let (s, repo, git) = layout();
    symlink(&git, &repo.join("tools/git"));
    symlink(&repo.join("tools/git"), &s.0.join("bin/git"));
    assert_eq!(
        fs::canonicalize(s.0.join("bin/git")).unwrap(),
        git,
        "the chain ends outside"
    );
    assert_eq!(find(&repo, &[&s.0.join("bin")]), None);
}

#[cfg(unix)]
#[test]
fn resolve_git_refuses_what_the_repository_redirects_under_an_alias() {
    // /x/link -> repo, PATH /x/link/out, repo/out -> opt.
    let (s, repo, git) = layout();
    let opt = git.parent().unwrap();
    symlink(opt, &repo.join("out"));
    symlink(&repo, &s.0.join("link"));
    symlink(&s.0.join("link"), &s.0.join("link2"));
    for alias in ["link", "link2"] {
        assert_eq!(
            find(&repo, &[&s.0.join(alias).join("out")]),
            None,
            "{alias}"
        );
    }
    // A relative symlink and a ".." are followed as the kernel follows them.
    symlink(Path::new("repo/out"), &s.0.join("relative"));
    assert_eq!(find(&repo, &[&s.0.join("relative")]), None);
    assert_eq!(find(&repo, &[&s.0.join("repo/out/../opt")]), None);
    assert_eq!(find(&repo, &[&s.0.join("bin/../opt")]), None, "no bin");
    s.mkdir("bin");
    assert_eq!(find(&repo, &[&s.0.join("bin/../opt")]), Some(git.clone()));
    // An outside alias into the repository, its git a symlink out again.
    symlink(&git, &repo.join("in/git"));
    assert_eq!(find(&repo, &[&s.0.join("link/in")]), None);
}

#[cfg(unix)]
#[test]
fn resolve_git_refuses_what_it_cannot_resolve() {
    let (s, repo, git) = layout();
    let opt = git.parent().unwrap();
    assert_eq!(find(&s.0.join("missing"), &[opt]), None, "a missing root");
    s.mkdir("missing");
    assert_eq!(
        find(&s.0.join("missing"), &[opt]),
        Some(git.clone()),
        "control"
    );
    symlink(&s.0.join("nowhere"), &s.0.join("dangling/git"));
    symlink(&s.0.join("loop/git"), &s.0.join("loop/git"));
    for dir in ["dangling", "loop", "empty"] {
        assert_eq!(find(&repo, &[&s.0.join(dir)]), None, "{dir}");
    }
}

#[cfg(unix)]
#[test]
fn identity_knows_the_root_and_an_unreadable_path_is_an_error() {
    let scratch = Scratch::new("identity");
    let repo = scratch.mkdir("repo");
    let tools = scratch.mkdir("repo/tools");
    let other = scratch.mkdir("repo-other");
    symlink(&repo, &scratch.0.join("alias"));
    assert!(shares_dir_with(&tools, &repo).unwrap());
    assert!(shares_dir_with(&repo, &repo).unwrap());
    // By identity, not spelling: the alias is the repository.
    assert!(shares_dir_with(&scratch.0.join("alias/tools"), &repo).unwrap());
    assert!(!shares_dir_with(&other, &repo).unwrap());
    assert!(shares_dir_with(&scratch.0.join("missing"), &repo).is_err());
    assert!(shares_dir_with(&repo, &scratch.0.join("missing")).is_err());
}

#[cfg(unix)]
#[test]
fn walks_outside_follows_hop_by_hop_and_refuses_what_it_cannot() {
    let scratch = Scratch::new("walk");
    let never = |_: &Path| Ok(false);
    let git = scratch.0.join("a/git");
    write_script(&git, "exit 0");
    assert!(walks_outside(&git, &never));
    assert!(!walks_outside(&scratch.0.join("missing/git"), &never));
    symlink(Path::new("loop"), &scratch.0.join("loop"));
    assert!(!walks_outside(&scratch.0.join("loop"), &never));
    symlink(Path::new("./a/../a/git"), &scratch.0.join("hop"));
    assert!(walks_outside(&scratch.0.join("hop"), &never));
    // The file reached is checked too, not only the directories.
    assert!(!walks_outside(&git, &|at: &Path| Ok(at == git)));
    // An inside check that cannot answer refuses.
    assert!(!walks_outside(&git, &|_: &Path| Err(
        std::io::ErrorKind::PermissionDenied.into()
    )));
}

#[test]
fn inside_dir_compares_whole_components_ignoring_case() {
    let root = Path::new("/work/repo");
    for inside in ["/work/repo", "/work/repo/tools/git", "/work/Repo/git"] {
        assert!(inside_dir(Path::new(inside), root), "{inside}");
    }
    for outside in ["/work/repo2/git", "/work", "/usr/bin/git"] {
        assert!(!inside_dir(Path::new(outside), root), "{outside}");
    }
}

#[test]
fn plain_target_drops_only_a_verbatim_prefix_it_can_spell() {
    let same = |target: &str| plain_target(target, true);
    for (target, plain) in [
        (r"\\?\C:\work\repo", r"C:\work\repo"),
        (r"\??\C:\work\repo", r"C:\work\repo"),
        (r"\\?\UNC\server\share\x", r"\\server\share\x"),
        (r"\\?\C:\", r"C:\"),
        (r"C:\work", r"C:\work"),
        (r"..\x", r"..\x"),
    ] {
        assert_eq!(same(target).as_deref(), Some(plain), "{target}");
    }
    for refused in [
        r"\\.\PhysicalDrive0",
        r"\\?\Volume{0}\x",
        r"\\?\GLOBALROOT\Device",
        r"\\?\UNC",
        r"\\?\UNC\server",
        r"\\?\C:\a\..\b",
        r"\\?\C:\a.\b",
        r"\\?\C:\a \b",
        r"\\?\C:\a/b",
        r"\\?\C:\a:stream",
        r"\\?\C:\NUL",
        r"\\?\C:\com1.txt",
        r"\\?\C:\nul .txt",
        "\\\\?\\C:\\COM\u{b9}",
    ] {
        assert_eq!(same(refused), None, "{refused}");
    }
    // Off Windows a backslash is part of a name.
    assert_eq!(plain_target(r"\\?\x", false).as_deref(), Some(r"\\?\x"));
}

#[cfg(windows)]
#[test]
fn resolve_git_looks_only_for_git_exe() {
    let scratch = Scratch::new("exe");
    let repo = scratch.mkdir("repo");
    let tools = scratch.mkdir("tools");
    fs::write(tools.join("git"), "").unwrap();
    fs::write(tools.join("git.cmd"), "").unwrap();
    assert_eq!(resolve_git(&repo, tools.as_os_str()), None);
    fs::write(tools.join("git.exe"), "").unwrap();
    assert!(resolve_git(&repo, tools.as_os_str()).is_some());
    assert_eq!(resolve_git(&scratch.0, tools.as_os_str()), None, "inside");
}

#[test]
fn refuses_every_subcommand_but_rev_parse_and_merge_base() {
    for subcommand in [
        "diff", "status", "ls-files", "add", "checkout", "fetch", "log",
    ] {
        assert!(
            run_git(Path::new("."), subcommand, &[], T).is_err(),
            "{subcommand}"
        );
    }
}

#[test]
fn refuses_diff_options_outside_the_fixed_list() {
    for option in [
        "-G",
        "-O",
        "-S",
        "-l",
        "--output",
        "--output=x",
        "--cached",
        "--no-index",
        "x",
        "--unified=3\n",
        "--unified=12345",
        "--unified=",
        "--unified=-1",
        "--ext-diff",
    ] {
        let refused = diff_commits(Path::new("."), "base", "HEAD", &[option], &[], true, T);
        assert!(refused.is_err(), "{option:?}");
    }
    assert!(diff_commits(
        Path::new("."),
        "x",
        "y",
        &["--unified=0", "-z"],
        &[],
        true,
        T
    )
    .is_ok());
}

// -- 2. Ratchet ------------------------------------------------------------------

/// Files that may start programs: the git door and the build executor.
const LAUNCHERS: &[&str] = &["gitexec.rs", "executor.rs"];
/// Names that start a program, load foreign code, or reach the C library.
const LAUNCH_NAMES: &[&str] = &[
    "Command",
    "CommandExt",
    "pre_exec",
    "libc",
    "nix",
    "posix_spawn",
    "execvp",
    "asm",
    "global_asm",
    "libloading",
];

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Ident(String),
    Str(String),
    Punct(char),
    /// A `#[cfg(test)]` item whose end the skipper never found: the scan
    /// cannot tell what follows it, so it is reported (fail closed).
    Unclosed,
}

/// The index just past a char or byte literal whose opening quote is at
/// `i`: `'x'`, `'\n'`, `'\''`, `'\u{1F600}'`. An escape is the backslash
/// and the character after it, so an escaped quote never closes the
/// literal.
fn skip_char_literal(chars: &[char], i: usize) -> usize {
    let at = |k: usize| chars.get(k).copied().unwrap_or('\0');
    if at(i + 1) == '\\' {
        let mut j = i + 3;
        while j < chars.len() && chars[j] != '\'' {
            j += 1;
        }
        j + 1
    } else {
        i + 3
    }
}

/// A small Rust lexer: identifiers, string literal contents (normal, byte,
/// C and raw strings) and punctuation, each with its line. Comments (nested
/// block comments too), char literals and lifetimes leave no token, so a
/// word in a comment or a message is never mistaken for code.
fn lex(source: &str) -> Vec<(usize, Token)> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut line = 1;
    let mut i = 0;
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            line += 1;
            i += 1;
        } else if c.is_whitespace() {
            i += 1;
        } else if c == '/' && at(i + 1) == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && at(i + 1) == '*' {
            let mut depth = 0;
            loop {
                if i >= chars.len() {
                    break;
                }
                if chars[i] == '/' && at(i + 1) == '*' {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && at(i + 1) == '/' {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    if chars[i] == '\n' {
                        line += 1;
                    }
                    i += 1;
                }
            }
        } else if c == '"' {
            let start_line = line;
            let (text, next) = lex_string(&chars, i + 1, &mut line);
            tokens.push((start_line, Token::Str(text)));
            i = next;
        } else if c == '\'' {
            // A char literal ('x', '\n', '\'', '\u{1F600}') or a lifetime ('a).
            if at(i + 1) == '\\' || at(i + 2) == '\'' {
                i = skip_char_literal(&chars, i);
            } else {
                i += 1;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
            }
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let prefix = matches!(word.as_str(), "b" | "c" | "r" | "br" | "cr");
            if prefix && word.ends_with('r') && (at(i) == '"' || at(i) == '#') {
                // A raw string: r"...", r#"..."#, br##"..."## and so on.
                let mut hashes = 0;
                while at(i) == '#' {
                    hashes += 1;
                    i += 1;
                }
                if at(i) != '"' {
                    tokens.push((line, Token::Ident(word)));
                    continue;
                }
                i += 1;
                let start_line = line;
                let body_start = i;
                loop {
                    if i >= chars.len() {
                        break;
                    }
                    if chars[i] == '"' && (1..=hashes).all(|k| at(i + k) == '#') {
                        break;
                    }
                    if chars[i] == '\n' {
                        line += 1;
                    }
                    i += 1;
                }
                let text: String = chars[body_start..i.min(chars.len())].iter().collect();
                tokens.push((start_line, Token::Str(text)));
                i += 1 + hashes;
            } else if prefix && at(i) == '"' {
                let start_line = line;
                let (text, next) = lex_string(&chars, i + 1, &mut line);
                tokens.push((start_line, Token::Str(text)));
                i = next;
            } else if word == "b" && at(i) == '\'' {
                // A byte literal b'x', b'\n' or b'\'': skip it like a char.
                i = skip_char_literal(&chars, i);
            } else {
                tokens.push((line, Token::Ident(word)));
            }
        } else if c.is_ascii_digit() {
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
        } else {
            tokens.push((line, Token::Punct(c)));
            i += 1;
        }
    }
    tokens
}

/// The contents of a quoted string starting at `start` (just past the
/// opening quote), and the index just past its closing quote. Escapes are
/// kept as written.
fn lex_string(chars: &[char], start: usize, line: &mut usize) -> (String, usize) {
    let mut i = start;
    while i < chars.len() && chars[i] != '"' {
        if chars[i] == '\\' {
            i += 1;
        }
        if chars.get(i) == Some(&'\n') {
            *line += 1;
        }
        i += 1;
    }
    (chars[start..i.min(chars.len())].iter().collect(), i + 1)
}

/// Drop every item under `#[cfg(test)]`: test code may run git directly.
fn without_test_items(tokens: Vec<(usize, Token)>) -> Vec<(usize, Token)> {
    let cfg_test = [
        Token::Punct('#'),
        Token::Punct('['),
        Token::Ident("cfg".into()),
        Token::Punct('('),
        Token::Ident("test".into()),
        Token::Punct(')'),
        Token::Punct(']'),
    ];
    let mut kept = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let starts_here = tokens.len() - i >= cfg_test.len()
            && tokens[i..i + cfg_test.len()]
                .iter()
                .map(|(_, t)| t)
                .eq(cfg_test.iter());
        if !starts_here {
            kept.push(tokens[i].clone());
            i += 1;
            continue;
        }
        // Skip the item: to its first ';' or ',' at depth 0, or its whole
        // block. An attribute on a field or a match arm ends at a ',' or at
        // the closing bracket of what holds it; that bracket is not part of
        // the item and is kept, so the skip never runs past it.
        // A skip that runs off the end of the file never found its item's
        // end, so everything after the attribute is reported instead.
        let attribute_line = tokens[i].0;
        i += cfg_test.len();
        let mut depth = 0;
        let mut ended = false;
        while i < tokens.len() {
            match tokens[i].1 {
                Token::Punct('{' | '(' | '[') => depth += 1,
                Token::Punct('}' | ')' | ']') if depth == 0 => {
                    ended = true;
                    break;
                }
                Token::Punct('}') => {
                    depth -= 1;
                    if depth == 0 {
                        i += 1;
                        ended = true;
                        break;
                    }
                }
                Token::Punct(')' | ']') => depth -= 1,
                Token::Punct(';' | ',') if depth == 0 => {
                    i += 1;
                    ended = true;
                    break;
                }
                _ => {}
            }
            i += 1;
        }
        if !ended {
            kept.push((attribute_line, Token::Unclosed));
        }
    }
    kept
}

/// Line numbers where Rust source outside test code could start a program:
/// a launching name (Command, CommandExt, pre_exec, libc, nix, posix_spawn,
/// execvp, asm, libloading), an `extern "..."` block or function (foreign
/// code), "git" as a whole string, or code this scan would not read:
/// `include!(...)` and a `#[path = ...]` module.
fn launch_sites(source: &str) -> Vec<usize> {
    let tokens = without_test_items(lex(source));
    let mut found = Vec::new();
    for (index, (line, token)) in tokens.iter().enumerate() {
        let hit = match token {
            Token::Ident(name) if LAUNCH_NAMES.contains(&name.as_str()) => true,
            Token::Ident(name) if name == "extern" => {
                matches!(tokens.get(index + 1), Some((_, Token::Str(_))))
            }
            Token::Ident(name) if name == "include" => {
                matches!(tokens.get(index + 1), Some((_, Token::Punct('!'))))
            }
            Token::Ident(name) if name == "path" => {
                index >= 2
                    && tokens[index - 1].1 == Token::Punct('[')
                    && tokens[index - 2].1 == Token::Punct('#')
            }
            Token::Str(text) => text == "git",
            Token::Unclosed => true,
            _ => false,
        };
        if hit && !found.contains(line) {
            found.push(*line);
        }
    }
    found
}

#[test]
fn ratchet_detects_planted_launches() {
    let cases: &[(&str, &[usize])] = &[
        ("use std::process::Command;", &[1]),
        ("let c = std::process::Command::new(x);", &[1]),
        ("use std::os::unix::process::CommandExt;", &[1]),
        ("unsafe { cmd.pre_exec(f) };", &[1]),
        ("extern \"C\" { fn system(c: *const u8) -> i32; }", &[1]),
        ("let r = libc::execvp(p, a);", &[1]),
        ("let argv = [\"git\", \"diff\"];", &[1]),
        ("let argv = [r\"git\", r#\"diff\"#];", &[1]),
        ("core::arch::asm!(\"nop\");", &[1]),
        ("fn f() {}\n#[cfg(test)]\nmod t { use std::process::Command; }\nuse std::process::Command;", &[4]),
        ("#[cfg(test)]\nuse std::process::Command;\nfn g() {}", &[]),
        ("// Command and \"git\" in a comment\nlet x = 1;", &[]),
        ("/* outer /* nested Command */ still comment */ let y = 2;", &[]),
        ("println!(\"run git diff with Command\");", &[]),
        ("let s = r#\"a \" Command \"#;", &[]),
        ("let c = 'x'; let q = '\"'; fn l<'a>(s: &'a str) {}", &[]),
        ("let b = b'\"'; let n = b'\\n';", &[]),
        ("let id = std::process::id();", &[]),
        // An attribute on a field ends at the field, not past the struct.
        ("struct S { #[cfg(test)] a: u8 }\nfn run() { std::process::Command::new(x); }", &[2]),
        ("struct S { #[cfg(test)] a: u8, b: u8 }\nuse std::process::Command;", &[2]),
        ("fn f(#[cfg(test)] a: u8) {}\nuse std::process::Command;", &[2]),
        ("#[cfg(test)]\nfn t(a: u8, b: u8) { Command::new(x); }\nfn g() {}", &[]),
        // An escaped quote does not close a char or byte literal, so the
        // literal after it cannot open a string that swallows a launch.
        (
            "const Q: [char; 2] = ['\\'','\"'];\nfn prod() { let _c = std::process::Command::new(\"sh\"); }",
            &[2],
        ),
        (
            "#[cfg(test)]\nconst T: [char; 2] = ['\\'','('];\nfn prod() { std::process::Command::new(\"sh\").status().ok(); }",
            &[3],
        ),
        ("const B: [u8; 2] = [b'\\'', b'\"'];\nuse std::process::Command;", &[2]),
        ("let x = b'x';Command::new(y);", &[1]),
        // A test item whose end is never found is reported, not skipped.
        ("fn g() {}\n#[cfg(test)]\nfn t() {", &[2]),
        // Code from elsewhere is not scanned, so pulling it in is flagged.
        ("include!(\"other.rs\");", &[1]),
        ("#[path = \"x.rs\"]\nmod x;", &[1]),
        ("let path = 1; let include = 2; let p = std::path::Path::new(\"a\");", &[]),
    ];
    for (source, lines) in cases {
        assert_eq!(launch_sites(source), *lines, "{source}");
    }
}

#[test]
fn only_gitexec_and_executor_start_programs() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    // Every .rs file under src/, in subdirectories too.
    let mut files = Vec::new();
    let mut dirs = vec![src.clone()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    assert!(files.len() > 10);
    let mut offenders = Vec::new();
    for path in files {
        let name = path
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        // This file is test code (main.rs declares it under #[cfg(test)]).
        if LAUNCHERS.contains(&name.as_str()) || name == "gitexec_tests.rs" {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        for line in launch_sites(&source) {
            offenders.push(format!("{name}:{line}"));
        }
    }
    assert!(
        offenders.is_empty(),
        "start git through gitexec.rs: {offenders:?}"
    );
}

// -- Hostile repository fixture ----------------------------------------------------

/// Variables that redirect what git reads: its grafts file, its replace
/// refs, its repository, object store, index or work tree. The fixtures and
/// negative controls run git without them. One inherited from the test
/// process (`GIT_GRAFT_FILE=/dev/null`, say) would disarm a forgery, so the
/// unprotected command looks as safe as the hardened one and the test
/// proves nothing (#22526). A test that wants one passes it explicitly.
const GIT_REDIRECTS: &[&str] = &[
    "GIT_GRAFT_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_DIR",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_INDEX_FILE",
    "GIT_WORK_TREE",
    "GIT_SHALLOW_FILE",
];

/// Set to `1` to run the grafts tests on a git that cannot apply
/// `.git/info/grafts`. Without it, a graft that does not take is a failure:
/// a skipped negative control is invisible in a passing run.
const WITHOUT_GRAFTS: &str = "BUILD_TOOL_TEST_GIT_WITHOUT_GRAFTS";

static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "build-tool-gitexec-{label}-{}-{}",
        std::process::id(),
        NEXT_FIXTURE.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A two-commit repository, a trap script that leaves a marker, and an
/// environment that ignores the runner's own git configuration. Removed
/// again when dropped.
struct Hostile {
    root: PathBuf,
    dir: PathBuf,
    marker: PathBuf,
    trap: PathBuf,
}

impl Hostile {
    fn new() -> Self {
        let root = temp_dir("hostile");
        let h = Hostile {
            dir: root.join("repo"),
            marker: root.join("trap-fired"),
            trap: root.join("trap.sh"),
            root,
        };
        fs::write(
            &h.trap,
            format!(
                "#!/bin/sh\ntouch '{}'\ncat \"$1\" 2>/dev/null\nexit 0\n",
                h.marker.display()
            ),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&h.trap, fs::Permissions::from_mode(0o755)).unwrap();
        }
        fs::create_dir_all(&h.dir).unwrap();
        h.git(&["init", "-q", "-b", "main"]);
        h.write("code/packages/rust/demo/BUILD", "cargo test\n");
        h.write("code/packages/rust/demo/ci.txt", "one\n");
        h.git(&["add", "-A"]);
        h.git(&["commit", "-qm", "base"]);
        h.git(&["branch", "base"]);
        h.write(
            "code/packages/rust/demo/BUILD",
            "cargo test\ncargo clippy\n",
        );
        h.write("code/packages/rust/demo/ci.txt", "two\n");
        h.git(&["add", "-A"]);
        h.git(&["commit", "-qm", "change"]);
        h
    }

    fn plain_command(&self, cwd: &Path) -> Command {
        let mut command = Command::new("git");
        command
            .current_dir(cwd)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .stdin(Stdio::null());
        for key in PROXY_VARIABLES.iter().chain(GIT_REDIRECTS) {
            command.env_remove(key);
        }
        command
    }

    fn git(&self, args: &[&str]) -> String {
        self.git_in(&self.dir, args)
    }

    fn git_in(&self, cwd: &Path, args: &[&str]) -> String {
        let output = self
            .plain_command(cwd)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    /// The negative control: an unhardened git.
    fn plain(&self, args: &[&str], extra_env: &[(&str, &str)]) -> (String, bool) {
        let output = self
            .plain_command(&self.dir)
            .args(args)
            .envs(extra_env.iter().copied())
            .output()
            .unwrap();
        (
            String::from_utf8_lossy(&output.stdout).into_owned(),
            output.status.success(),
        )
    }

    fn write(&self, rel: &str, body: &str) {
        let path = self.dir.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    /// Whether the trap script ran since the last call. Unix-only: every
    /// trap is a POSIX shell script (`#!/bin/sh`, mode 0755) that git starts
    /// as a program, which native Windows cannot execute, so no test that
    /// asks this runs there.
    #[cfg(unix)]
    fn tripped(&self) -> bool {
        fs::remove_file(&self.marker).is_ok()
    }

    fn drop_object(&self, oid: &str) {
        fs::remove_file(
            self.dir
                .join(".git/objects")
                .join(&oid[..2])
                .join(&oid[2..]),
        )
        .unwrap();
    }

    fn claim_partial_clone(&self, url: &str) {
        self.git(&["config", "core.repositoryformatversion", "1"]);
        self.git(&["config", "extensions.partialClone", "origin"]);
        self.git(&["config", "remote.origin.promisor", "true"]);
        self.git(&["config", "remote.origin.url", url]);
    }

    /// Make ci.yml's last commit a shared (non-toolchain) edit.
    fn ci_edit(self) -> Self {
        self.write(CI, "jobs:\n  build:\n    runs-on: ubuntu-latest\n");
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "ci"]);
        self.git(&["branch", "-f", "base"]);
        self.write(CI, "jobs:\n  build:\n    runs-on: ubuntu-24.04\n");
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "ci change"]);
        self
    }

    /// A FIFO beside the repository, for the tests that make git block.
    /// Unix-only: Windows has no `mkfifo`, so both tests that call this
    /// (a config include that blocks git) are Unix-only too.
    #[cfg(unix)]
    fn mkfifo(&self, name: &str) -> PathBuf {
        let fifo = self.root.join(name);
        let status = Command::new("mkfifo").arg(&fifo).status().unwrap();
        assert!(status.success());
        fifo
    }
}

impl Drop for Hostile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Run git with the hardened environment and an argument list a test chose,
/// to check one layer of the hardening by itself. Proxy variables are
/// removed: a proxy would hide a connection attempt from the listener.
fn hardened_layer(cwd: &Path, args: &[String], env: &[(&str, &str)]) -> std::process::Output {
    let mut command = Command::new("git");
    command
        .args(args)
        .envs(HARDENED_ENV.iter().copied())
        .envs(env.iter().copied())
        .current_dir(cwd)
        .stdin(Stdio::null());
    for key in PROXY_VARIABLES {
        command.env_remove(key);
    }
    command.output().unwrap()
}

/// The fail-closed fallback also answers "full rebuild", so a test that
/// checks only that answer cannot tell a read patch from an unreadable one.
/// This checks that the hardened git really read the edit's hunk.
fn assert_read_ci_edit(h: &Hostile, label: &str) {
    let patch = get_file_diff(&h.dir, "base", CI, T);
    let patch = patch.unwrap_or_else(|| panic!("{label}: the patch was unreadable"));
    assert!(
        patch.contains("+    runs-on: ubuntu-24.04\n"),
        "{label}: {patch}"
    );
    assert!(
        analyze_ci_workflow_changes(&h.dir, "base").requires_full_rebuild,
        "{label}"
    );
}

fn all_toolchains() -> std::collections::HashSet<String> {
    unreadable_ci_workflow_change().toolchains
}

// -- Standard input ---------------------------------------------------------------

/// The child half of `git_never_reads_standard_input`: does nothing unless
/// that test starts this binary with a repository to probe.
#[test]
#[ignore = "the child half of git_never_reads_standard_input, which runs it with --ignored"]
fn stdin_probe_child() {
    let Ok(dir) = std::env::var("BUILD_TOOL_STDIN_PROBE_REPO") else {
        return;
    };
    let dir = PathBuf::from(dir);
    // The negative control: a git that inherits this process's stdin.
    let mut control = Command::new("git")
        .args(["rev-parse", "--git-dir"])
        .current_dir(&dir)
        .stdin(Stdio::inherit())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let started = Instant::now();
    let control_answered = loop {
        if let Some(status) = control.try_wait().unwrap() {
            break status.success();
        }
        if started.elapsed() > Duration::from_millis(1500) {
            let _ = control.kill();
            let _ = control.wait();
            break false;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let hardened = run_git(&dir, "rev-parse", &["--git-dir"], Duration::from_secs(5)).unwrap();
    println!(
        "PROBE control_answered={control_answered} timed_out={} ok={}",
        hardened.timed_out, hardened.ok
    );
}

#[cfg(unix)]
#[test]
fn git_never_reads_standard_input() {
    // A config include of /dev/stdin would read the build tool's input; git
    // must get the null device. This test binary runs itself as a child with
    // a stdin pipe held open until the child exits. In the child, a git that
    // inherits that stdin blocks on the include (the negative control); the
    // build tool's run_git must answer normally.
    let h = Hostile::new();
    h.git(&["config", "include.path", "/dev/stdin"]);
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "gitexec_tests::stdin_probe_child",
            "--nocapture",
        ])
        .env("BUILD_TOOL_STDIN_PROBE_REPO", &h.dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Hold the child's stdin open while it runs (wait_with_output would
    // close a stdin it still owned).
    let held_stdin = child.stdin.take();
    let output = child.wait_with_output().unwrap();
    drop(held_stdin);
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{out}");
    assert!(
        out.contains("PROBE control_answered=false timed_out=false ok=true"),
        "negative control first, then the hardened git: {out}"
    );
}

// -- 3. Planted programs ------------------------------------------------------------

#[cfg(unix)]
#[test]
fn patch_diff_runs_no_external_diff_or_textconv() {
    let h = Hostile::new();
    let file = "code/packages/rust/demo/ci.txt";
    for key in ["diff.external", "diff.trap.textconv"] {
        h.git(&["config", key, &h.trap.to_string_lossy()]);
        h.write(".git/info/attributes", "* diff=trap\n");
        h.plain(&["diff", "--unified=0", "base...HEAD", "--", file], &[]);
        assert!(h.tripped(), "negative control: {key} did not fire");
        let patch = get_file_diff(&h.dir, "base", file, T).unwrap();
        assert!(patch.contains("+two"), "{patch}");
        assert!(!h.tripped(), "the build tool's patch diff ran {key}");
        h.git(&["config", "--unset", key]);
    }
}

#[cfg(unix)]
#[test]
fn change_list_runs_no_fsmonitor() {
    let h = Hostile::new();
    h.git(&["config", "core.fsmonitor", &h.trap.to_string_lossy()]);
    h.plain(&["diff", "--name-only"], &[]);
    assert!(h.tripped(), "negative control: core.fsmonitor did not fire");
    // run_git refuses a working-tree diff outright, so check the -c layer by
    // itself with the same arguments and environment.
    let layer = hardened_layer(&h.dir, &git_args("diff", &["--name-only"]), &[]);
    assert!(layer.status.success());
    assert!(!h.tripped(), "the hardened arguments ran core.fsmonitor");
    assert_eq!(
        get_changed_files(&h.dir, "base"),
        vec![
            "code/packages/rust/demo/BUILD",
            "code/packages/rust/demo/ci.txt"
        ]
    );
    assert!(!h.tripped());
}

#[cfg(unix)]
#[test]
fn no_diff_reads_the_working_tree() {
    let h = Hostile::new();
    h.git(&["commit", "--allow-empty", "-qm", "fix..thing"]);
    h.git(&["config", "filter.t.clean", &h.trap.to_string_lossy()]);
    h.write(".git/info/attributes", "* filter=t\n");
    let stale = h.dir.join("code/packages/rust/demo/ci.txt");
    let make_stale = || {
        let file = fs::OpenOptions::new().write(true).open(&stale).unwrap();
        file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1))
            .unwrap();
    };
    make_stale();
    h.plain(&["diff", "--name-only"], &[]);
    assert!(h.tripped(), "negative control: filter.t.clean did not run");
    for shape in [&["-G", "x", "HEAD", "--"][..], &[":/fix..thing", "--"]] {
        make_stale();
        let mut args = vec!["diff", "--name-only"];
        args.extend(shape);
        h.plain(&args, &[]);
        assert!(
            h.tripped(),
            "negative control: {shape:?} did not reach the work tree"
        );
    }
    for base in [
        "base",
        ":/fix..thing",
        "HEAD^{/fix..thing}",
        "-G",
        "--cached",
        "x..y",
        "--default=HEAD",
        "--all",
        "",
        "-",
        "--output=x",
    ] {
        for merge_base in [true, false] {
            make_stale();
            let _ = diff_commits(&h.dir, base, "HEAD", &["--name-only"], &[], merge_base, T);
            assert!(!h.tripped(), "diff_commits({base:?}) ran the clean filter");
        }
    }
    for option_like in ["-G", "--default=HEAD", "--all", "--output=x"] {
        let result = diff_commits(&h.dir, option_like, "HEAD", &["--name-only"], &[], true, T);
        assert!(!result.unwrap().ok, "{option_like}");
    }
    assert!(!h.dir.join("x").exists());
    let result = diff_commits(&h.dir, "base", "HEAD", &["--name-only"], &[], true, T).unwrap();
    assert!(result.ok);
    assert!(String::from_utf8_lossy(&result.stdout).contains("ci.txt"));
}

// -- 4. No fetch ----------------------------------------------------------------------

/// Makes h a partial clone whose upload-pack is the trap, drops one tree,
/// and returns that tree's id. Unix-only: the upload-pack is the POSIX shell
/// trap, and both callers are Unix-only for that reason.
#[cfg(unix)]
fn partial_clone_with_trapped_upload_pack(h: &Hostile) -> String {
    let tree = h.git(&["rev-parse", "HEAD:code/packages/rust/demo"]);
    h.claim_partial_clone(&h.dir.to_string_lossy());
    h.git(&[
        "config",
        "remote.origin.uploadpack",
        &h.trap.to_string_lossy(),
    ]);
    h.git(&["config", "protocol.file.allow", "always"]);
    h.drop_object(&tree);
    h.plain(&["diff", "--name-only", "base...HEAD", "--"], &[]);
    assert!(
        h.tripped(),
        "negative control: a plain diff did not lazy-fetch"
    );
    tree
}

#[cfg(unix)]
#[test]
fn no_lazy_fetch_runs_upload_pack() {
    let h = Hostile::new();
    let tree = partial_clone_with_trapped_upload_pack(&h);
    assert!(get_changed_files(&h.dir, "base").is_empty());
    assert!(
        !h.tripped(),
        "the build tool's git lazy-fetched, running upload-pack"
    );
    let result = diff_commits(&h.dir, "base", "HEAD", &["--name-only"], &[], true, T).unwrap();
    assert!(!result.ok);
    assert!(
        failed_on_missing(&result.stderr, &tree),
        "{}",
        result.stderr
    );
    assert!(!h.tripped());
}

#[cfg(unix)]
#[test]
fn each_fetch_layer_holds_on_its_own() {
    let h = Hostile::new();
    let tree = partial_clone_with_trapped_upload_pack(&h);
    let args = git_args("diff", &["--name-only", "base", "HEAD", "--"]);
    // Control: with both layers off, the rest of the hardening does not stop
    // the fetch. So a refusal below is that one layer's own.
    hardened_layer(
        &h.dir,
        &args,
        &[("GIT_NO_LAZY_FETCH", "0"), ("GIT_ALLOW_PROTOCOL", "file")],
    );
    assert!(
        h.tripped(),
        "control: the hardened git with both layers off did not fetch"
    );
    for (kept, dropped, value, reason) in [
        (
            "GIT_NO_LAZY_FETCH",
            "GIT_ALLOW_PROTOCOL",
            "file",
            "lazy fetching disabled",
        ),
        (
            "GIT_ALLOW_PROTOCOL",
            "GIT_NO_LAZY_FETCH",
            "0",
            "not allowed",
        ),
    ] {
        let output = hardened_layer(&h.dir, &args, &[(dropped, value)]);
        let err = String::from_utf8_lossy(&output.stderr);
        let tripped = h.tripped();
        if kept == "GIT_NO_LAZY_FETCH" && tripped && !err.contains(reason) {
            // A git without GIT_NO_LAZY_FETCH (before 2.44, unless
            // backported) fetches: only the protocol layer protects it,
            // which the next pass checks. Say so rather than pass quietly.
            eprintln!("warning: this git ignores GIT_NO_LAZY_FETCH");
            continue;
        }
        assert!(!output.status.success(), "{kept} alone: git succeeded");
        assert!(!tripped, "{kept} alone did not stop upload-pack");
        // Gits from 2.56 refuse under GIT_NO_LAZY_FETCH without a word and
        // name only the missing object.
        assert!(
            err.contains(reason) || (kept == "GIT_NO_LAZY_FETCH" && err.contains(tree.as_str())),
            "{kept} alone failed for another reason: {err}"
        );
    }
}

#[cfg(unix)]
#[test]
fn no_https_request() {
    use std::net::TcpListener;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    let h = Hostile::new();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let connected = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&connected);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            seen.store(true, Ordering::SeqCst);
            drop(stream);
        }
    });
    let victim = h.root.join("victim");
    fs::write(&victim, "victim-original").unwrap();
    let blob = h.git(&["rev-parse", "base:code/packages/rust/demo/ci.txt"]);
    h.claim_partial_clone(&format!("https://127.0.0.1:{port}/repo"));
    h.git(&["config", "http.cookieFile", &victim.to_string_lossy()]);
    h.git(&["config", "http.saveCookies", "true"]);
    h.git(&["config", "http.sslVerify", "false"]);
    h.drop_object(&blob);
    let file = "code/packages/rust/demo/ci.txt";
    h.plain(
        &["diff", "--unified=0", "base...HEAD", "--", file],
        &[
            ("GIT_ALLOW_PROTOCOL", "https"),
            ("GIT_TERMINAL_PROMPT", "0"),
        ],
    );
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        connected.swap(false, Ordering::SeqCst),
        "negative control: a plain diff did not try to fetch over https"
    );
    // The hardened arguments and environment, with no proxy that could hide
    // a connection attempt.
    let args = git_args("diff", &["--unified=0", "base", "HEAD", "--", file]);
    assert!(!hardened_layer(&h.dir, &args, &[]).status.success());
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !connected.load(Ordering::SeqCst),
        "the hardened git made an https connection"
    );
    // The build tool's own entry point inherits this process's environment;
    // its connection check means something only when no proxy is set.
    assert!(get_file_diff(&h.dir, "base", file, T).is_none());
    std::thread::sleep(Duration::from_millis(300));
    let proxied = PROXY_VARIABLES
        .iter()
        .any(|key| std::env::var_os(key).is_some());
    if !proxied {
        assert!(
            !connected.load(Ordering::SeqCst),
            "the build tool's git made an https connection"
        );
    }
    assert_eq!(fs::read_to_string(&victim).unwrap(), "victim-original");
}

// -- 5. Submodules ----------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn submodule_diff_starts_no_unhardened_child() {
    let h = Hostile::new();
    let sub = h.root.join("sub");
    fs::create_dir_all(&sub).unwrap();
    h.git_in(&sub, &["init", "-q", "-b", "main"]);
    fs::write(sub.join("f.txt"), "a\n").unwrap();
    h.git_in(&sub, &["add", "-A"]);
    h.git_in(&sub, &["commit", "-qm", "a"]);
    h.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        &sub.to_string_lossy(),
        "vendored",
    ]);
    h.git(&["commit", "-qm", "add submodule"]);
    h.git(&["branch", "-f", "base"]);
    let vendored = h.dir.join("vendored");
    fs::write(vendored.join("f.txt"), "b\n").unwrap();
    h.git_in(&vendored, &["commit", "-qam", "change inside"]);
    h.git(&["commit", "-qam", "bump submodule"]);
    h.git(&["config", "diff.submodule", "diff"]);
    h.git_in(
        &vendored,
        &["config", "diff.external", &h.trap.to_string_lossy()],
    );
    h.plain(
        &["diff", "--no-ext-diff", "base...HEAD", "--", "vendored"],
        &[],
    );
    assert!(
        h.tripped(),
        "negative control: the submodule child diff did not run diff.external"
    );
    assert!(get_file_diff(&h.dir, "base", "vendored", T).is_some());
    assert!(
        !h.tripped(),
        "the build tool's diff started an unhardened submodule child diff"
    );
    // Each of the two layers keeps the child diff from starting by itself.
    let full = git_args("diff", &["base", "HEAD", "--", "vendored"]);
    let without_config: Vec<String> = full
        .iter()
        .enumerate()
        .filter(|(i, arg)| {
            let pair = |j: usize| full.get(j).map(String::as_str);
            !(arg.as_str() == "-c" && pair(i + 1) == Some("diff.submodule=short")
                || arg.as_str() == "diff.submodule=short")
        })
        .map(|(_, arg)| arg.clone())
        .collect();
    let without_option: Vec<String> = full
        .iter()
        .filter(|arg| *arg != "--submodule=short")
        .cloned()
        .collect();
    for (label, args) in [
        ("-c diff.submodule=short", without_config),
        ("--submodule=short", without_option),
    ] {
        assert!(args.len() < full.len(), "{label}");
        hardened_layer(&h.dir, &args, &[]);
        assert!(!h.tripped(), "without {label}");
    }
}

// -- 6. Fail closed -----------------------------------------------------------------------

#[test]
fn unreadable_ci_workflow_patch_forces_a_full_rebuild() {
    let not_a_repo = temp_dir("not-a-repo");
    assert!(get_file_diff(&not_a_repo, "base", CI, T).is_none());
    let change = analyze_ci_workflow_changes(&not_a_repo, "base");
    assert!(change.requires_full_rebuild);
    assert_eq!(change.toolchains, all_toolchains());
    assert!(all_toolchains().len() > 10);
    let _ = fs::remove_dir_all(not_a_repo);
}

#[test]
fn shared_ci_edit_needs_a_full_rebuild_in_a_clean_repo() {
    let h = Hostile::new().ci_edit();
    assert_read_ci_edit(&h, "clean repo");
}

#[cfg(unix)]
#[test]
fn color_config_cannot_hide_ci_workflow_lines() {
    let h = Hostile::new().ci_edit();
    for key in ["color.diff", "color.ui"] {
        h.git(&["config", key, "always"]);
        let (out, _) = h.plain(&["diff", "--unified=0", "base...HEAD", "--", CI], &[]);
        assert!(
            out.contains("\x1b["),
            "negative control: {key} did not color"
        );
        assert_read_ci_edit(&h, key);
        h.git(&["config", "--unset", key]);
    }
}

#[test]
fn inter_hunk_context_cannot_fuse_ci_workflow_hunks() {
    // diff.interHunkContext fuses nearby hunks even under --unified=0, and
    // the unchanged lines between them become context. A setup-python bump
    // and a shared "run:" edit two lines below then read as one python-only
    // hunk, and ci.yml no longer forces a full rebuild.
    let h = Hostile::new().ci_edit();
    let steps = |version: &str, run: &str| {
        format!(
            "jobs:\n  a:\n    steps:\n      - uses: actions/setup-python@{version}\n        \
             name: x\n        run: {run}\n"
        )
    };
    h.write(CI, &steps("v5", "echo hi"));
    h.git(&["commit", "-qam", "ci base"]);
    h.git(&["branch", "-f", "base"]);
    h.write(CI, &steps("v6", "./evil.sh"));
    h.git(&["commit", "-qam", "ci edit"]);
    assert!(analyze_ci_workflow_changes(&h.dir, "base").requires_full_rebuild);
    h.git(&["config", "diff.interHunkContext", "5"]);
    let (fused, _) = h.plain(&["diff", "--unified=0", "base...HEAD", "--", CI], &[]);
    assert_eq!(
        fused.matches("\n@@ ").count(),
        1,
        "negative control: no fusion\n{fused}"
    );
    assert!(
        !analyze_ci_workflow_patch(&fused).requires_full_rebuild,
        "negative control"
    );
    let patch = get_file_diff(&h.dir, "base", CI, T).expect("the patch was unreadable");
    assert_eq!(patch.matches("\n@@ ").count(), 2, "{patch}");
    assert!(analyze_ci_workflow_changes(&h.dir, "base").requires_full_rebuild);
}

/// Record `new_tree` as the root tree of the commit whose tree is `old_tree`.
/// Git takes a commit's tree from .git/objects/info/commit-graph instead of
/// reading the commit object, and does not check the file's trailing
/// checksum when it loads it, so swapping the 20 bytes is enough.
fn forge_commit_graph_tree(h: &Hostile, old_tree: &str, new_tree: &str) {
    let graph = h.dir.join(".git/objects/info/commit-graph");
    let mut data = fs::read(&graph).unwrap();
    let (old, new) = (sha1_bytes(old_tree), sha1_bytes(new_tree));
    let hits: Vec<usize> = data
        .windows(20)
        .enumerate()
        .filter(|(_, window)| *window == old.as_slice())
        .map(|(at, _)| at)
        .collect();
    assert_eq!(hits.len(), 1, "the tree is recorded exactly once");
    data[hits[0]..hits[0] + 20].copy_from_slice(&new);
    make_writable(&graph);
    fs::write(&graph, data).unwrap();
}

/// Git writes the commit-graph read-only. Root writes over that anyway; a
/// CI runner's user cannot, so the forger makes it writable first.
fn make_writable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    #[cfg(not(unix))]
    {
        let mut permissions = fs::metadata(path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(path, permissions).unwrap();
    }
}

fn sha1_bytes(hex: &str) -> Vec<u8> {
    assert_eq!(hex.len(), 40, "a SHA-1 id: {hex}");
    (0..40)
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn commit_graph_cannot_swap_a_commits_tree() {
    // A planted commit-graph that records the base's tree for HEAD makes the
    // diff between the two commit ids (the only diff shape diff_commits
    // runs) list nothing, while git exits 0.
    let h = Hostile::new().ci_edit();
    let (base_id, head_id) = (h.git(&["rev-parse", "base"]), h.git(&["rev-parse", "HEAD"]));
    let head_tree = h.git(&["rev-parse", "HEAD^{tree}"]);
    let base_tree = h.git(&["rev-parse", "base^{tree}"]);
    h.git(&["commit-graph", "write", "--reachable"]);
    forge_commit_graph_tree(&h, &head_tree, &base_tree);
    let (out, ok) = h.plain(&["diff", "--name-only", &base_id, &head_id, "--"], &[]);
    assert!(ok && out.is_empty(), "negative control: {out}");
    assert_eq!(get_changed_files(&h.dir, "base"), vec![CI.to_string()]);
    assert_read_ci_edit(&h, "forged commit-graph");
    // Each layer is needed. Without the -c setting the graph is on by
    // default; an inherited GIT_TEST_COMMIT_GRAPH=1 that won over the
    // environment override would make git ignore core.commitGraph=false.
    // (tests/hardened_git_cli.rs checks the override against an inherited
    // value through the binary.)
    let full = git_args("diff", &["--name-only", &base_id, &head_id, "--"]);
    let at = full
        .iter()
        .position(|arg| arg == "core.commitGraph=false")
        .expect("core.commitGraph=false is a hardened argument");
    let without_config: Vec<String> = full[..at - 1]
        .iter()
        .chain(&full[at + 1..])
        .cloned()
        .collect();
    let layer = hardened_layer(&h.dir, &without_config, &[]);
    assert!(
        layer.status.success() && layer.stdout.is_empty(),
        "without core.commitGraph=false"
    );
    let layer = hardened_layer(&h.dir, &full, &[("GIT_TEST_COMMIT_GRAPH", "1")]);
    assert!(
        layer.status.success() && layer.stdout.is_empty(),
        "GIT_TEST_COMMIT_GRAPH=1"
    );
    let layer = hardened_layer(&h.dir, &full, &[]);
    assert_eq!(String::from_utf8_lossy(&layer.stdout), format!("{CI}\n"));
}

/// The history both forgery tests below start from, and its forged shape.
/// `.git/info/grafts` and `refs/replace` each rewrite a commit's parents for
/// rev-parse, merge-base and diff alike. Moving the branch's first commit X
/// under the base moves the merge base forward, and the three-dot diff drops
/// X's changes (ci.yml included) while exiting 0.
///
/// ```text
/// honest:   P <- base <- X <- HEAD      forged:   P <- X <- base
///                                                 P <- X <- HEAD
/// ```
///
/// X also gets base's own parent P, so the forged history stays a DAG. With
/// `base X` alone, base and X were each other's ancestors and git's
/// date-ordered merge-base walk answered by which second each commit landed
/// in (see the lesson on grafts that make a cycle).
struct Forgery {
    h: Hostile,
    /// The path only HEAD's commit changes: all a fooled diff still lists.
    other: &'static str,
    base: String,
    p: String,
    x: String,
}

impl Forgery {
    fn new() -> Self {
        // The build tool's helpers run in this process, so their git
        // inherits these. Inherited, any one would stand in for the hardened
        // environment's own entry (GIT_REPLACE_REF_BASE by pointing the
        // replace refs elsewhere), and removing that entry would go
        // unnoticed. A test cannot unset them safely while other tests run.
        for name in [
            "GIT_GRAFT_FILE",
            "GIT_NO_REPLACE_OBJECTS",
            "GIT_REPLACE_REF_BASE",
        ] {
            assert!(
                std::env::var_os(name).is_none(),
                "unset {name} before running this test: inherited, it hides a missing defence"
            );
        }
        let h = Hostile::new().ci_edit();
        let other = "code/packages/rust/other/x.txt";
        h.write(other, "x\n");
        h.git(&["add", "-A"]);
        h.git(&["commit", "-qm", "second package"]);
        let base = h.git(&["rev-parse", "base"]);
        let p = h.git(&["rev-parse", "base~1"]);
        let x = h.git(&["rev-parse", "HEAD~1"]);
        // The forgery means nothing unless it names three distinct commits.
        let is_id = |id: &str| id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit());
        assert!(
            [&base, &p, &x].iter().all(|id| is_id(id)) && base != x && p != x && p != base,
            "malformed forgery: base {base:?}, P {p:?}, X {x:?}"
        );
        Forgery {
            h,
            other,
            base,
            p,
            x,
        }
    }

    /// Whether a plain git now sees X as base's parent. The probe must
    /// succeed: a git that could not answer has shown nothing either way.
    fn took(&self) -> bool {
        let (parents, ok) = self
            .h
            .plain(&["rev-list", "--parents", "-n", "1", "base"], &[]);
        assert!(ok, "could not ask git for base's parents");
        parents.trim() == format!("{} {}", self.base, self.x)
    }

    /// The negative control: a plain git's diff drops everything X changed.
    fn assert_plain_git_is_fooled(&self) {
        let (out, ok) = self
            .h
            .plain(&["diff", "--name-only", "base...HEAD", "--"], &[]);
        assert!(ok, "negative control");
        assert_eq!(out, format!("{}\n", self.other), "negative control");
    }

    /// The build tool's own entry points still see both commits.
    fn assert_build_tool_sees_both_commits(&self) {
        assert_eq!(
            get_changed_files(&self.h.dir, "base"),
            vec![CI.to_string(), self.other.to_string()]
        );
        assert!(analyze_ci_workflow_changes(&self.h.dir, "base").requires_full_rebuild);
    }
}

#[test]
fn grafts_cannot_hide_committed_changes() {
    let f = Forgery::new();
    let graft = format!("{} {}\n{} {}\n", f.base, f.x, f.x, f.p);
    f.h.write(".git/info/grafts", &graft);
    assert_eq!(
        fs::read_to_string(f.h.dir.join(".git/info/grafts")).unwrap(),
        graft
    );
    // Grafts are deprecated and a git may be built without them. Decide from
    // what this git did whether there is an attack to show, and fail if
    // there is none unless the runner has said to expect that.
    let took = f.took();
    assert!(
        took || std::env::var(WITHOUT_GRAFTS).as_deref() == Ok("1"),
        "git did not apply .git/info/grafts, so this test cannot show the attack; \
         set {WITHOUT_GRAFTS}=1 only for a git without grafts support"
    );
    if took {
        f.assert_plain_git_is_fooled();
    }
    f.assert_build_tool_sees_both_commits();
    if !took {
        eprintln!(
            "warning: this git ignores .git/info/grafts; the answers were checked, \
             but no grafts attack could be shown"
        );
    }
}

#[test]
fn replace_refs_cannot_hide_committed_changes() {
    // The same forgery through refs/replace, which every supported git
    // honours, so this negative control is never optional.
    // GIT_NO_REPLACE_OBJECTS=1 is the build tool's defence.
    let f = Forgery::new();
    f.h.git(&["replace", "--graft", &f.x, &f.p]);
    f.h.git(&["replace", "--graft", &f.base, &f.x]);
    assert!(f.took(), "git replace --graft did not take");
    f.assert_plain_git_is_fooled();
    f.assert_build_tool_sees_both_commits();
}

#[cfg(unix)]
#[test]
fn binary_attribute_cannot_hide_ci_workflow_lines() {
    let h = Hostile::new().ci_edit();
    for (attributes, config) in [
        (format!("{CI} -diff\n"), None),
        (
            format!("{CI} diff=bin\n"),
            Some(["diff.bin.binary", "true"]),
        ),
    ] {
        h.write(".git/info/attributes", &attributes);
        if let Some([key, value]) = config {
            h.git(&["config", key, value]);
        }
        let (out, _) = h.plain(&["diff", "--unified=0", "base...HEAD", "--", CI], &[]);
        assert!(
            out.contains("Binary files"),
            "negative control: {attributes}"
        );
        assert_read_ci_edit(&h, &attributes);
    }
}

#[cfg(unix)]
#[test]
fn relocated_work_tree_cannot_empty_answers() {
    let h = Hostile::new().ci_edit();
    h.git(&["config", "core.worktree", &h.root.to_string_lossy()]);
    h.git(&["config", "diff.relative", "true"]);
    let (out, ok) = h.plain(&["diff", "--name-only", "base...HEAD", "--"], &[]);
    assert!(ok && out.is_empty(), "negative control");
    assert_eq!(get_changed_files(&h.dir, "base"), vec![CI.to_string()]);
    assert_read_ci_edit(&h, "relocated work tree");
    // Each of the two layers keeps the answer whole by itself.
    for dropped in ["--work-tree=.", "--no-relative"] {
        let args: Vec<String> = git_args("diff", &["--name-only", "base", "HEAD", "--"])
            .into_iter()
            .filter(|arg| arg != dropped)
            .collect();
        let output = hardened_layer(&h.dir, &args, &[]);
        assert!(output.status.success(), "without {dropped}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            format!("{CI}\n"),
            "without {dropped}"
        );
    }
}

#[test]
fn readable_patch() {
    assert!(is_readable_patch(""));
    assert!(is_readable_patch(
        "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n"
    ));
    assert!(!is_readable_patch(
        "diff --git a/x b/x\nBinary files a/x and b/x differ\n"
    ));
    assert!(!is_readable_patch(
        "diff --git a/x b/x\nold mode 100644\nnew mode 100755\n"
    ));
}

#[test]
fn empty_patch_for_a_listed_ci_workflow_forces_a_full_rebuild() {
    // main.rs asks only after git listed ci.yml as changed, so an empty patch
    // here means the read went wrong, not that nothing changed. A repo whose
    // ci.yml did not change gives git's empty answer for real.
    let h = Hostile::new();
    assert_eq!(get_file_diff(&h.dir, "base", CI, T).as_deref(), Some(""));
    let change = analyze_ci_workflow_changes(&h.dir, "base");
    assert!(change.requires_full_rebuild);
    assert_eq!(change.toolchains, all_toolchains());
}

#[cfg(unix)]
#[test]
fn mode_only_ci_workflow_change_forces_a_full_rebuild() {
    let h = Hostile::new().ci_edit();
    h.git(&["branch", "-f", "base"]);
    h.git(&["update-index", "--chmod=+x", CI]);
    h.git(&["commit", "-qm", "mode only"]);
    assert!(get_file_diff(&h.dir, "base", CI, T).is_none());
    let change = analyze_ci_workflow_changes(&h.dir, "base");
    assert!(change.requires_full_rebuild);
    assert_eq!(change.toolchains, all_toolchains());
}

#[test]
fn missing_ci_workflow_blob_forces_a_full_rebuild() {
    let h = Hostile::new().ci_edit();
    let blob = h.git(&["rev-parse", &format!("HEAD:{CI}")]);
    h.claim_partial_clone(&h.dir.to_string_lossy());
    h.drop_object(&blob);
    assert!(get_changed_files(&h.dir, "base").contains(&CI.to_string()));
    assert!(get_file_diff(&h.dir, "base", CI, T).is_none());
    assert!(analyze_ci_workflow_changes(&h.dir, "base").requires_full_rebuild);
}

#[test]
fn bounded_entry_points_answer_in_full_when_nothing_blocks() {
    // The plain entry points are the bounded ones at DIFF_TIMEOUT. With
    // nothing blocking, a bounded call must give the whole answer, not its
    // timeout answer. The timeout answer is an empty change list and "full
    // rebuild, every toolchain"; this repository changes two files and only
    // ci.yml's setup-python pin, which is a python-only change, so the two
    // answers are told apart. This runs on every platform; the FIFO tests
    // below cover the timeout itself on Unix.
    assert_eq!(DIFF_TIMEOUT, Duration::from_secs(30));
    let h = Hostile::new();
    let steps = |version: &str| {
        format!("jobs:\n  a:\n    steps:\n      - uses: actions/setup-python@{version}\n")
    };
    h.write(CI, &steps("v5"));
    h.git(&["add", "-A"]);
    h.git(&["commit", "-qm", "ci base"]);
    h.git(&["branch", "-f", "base"]);
    h.write("code/packages/rust/demo/ci.txt", "three\n");
    h.write(CI, &steps("v6"));
    h.git(&["commit", "-qam", "python bump"]);

    let files = get_changed_files_within(&h.dir, "base", DIFF_TIMEOUT);
    assert_eq!(files, strings(&[CI, "code/packages/rust/demo/ci.txt"]));
    assert_eq!(files, get_changed_files(&h.dir, "base"));
    let change = analyze_ci_workflow_changes_within(&h.dir, "base", DIFF_TIMEOUT);
    assert!(!change.requires_full_rebuild, "a python-only ci.yml change");
    assert_eq!(
        change.toolchains,
        strings(&["python"]).into_iter().collect()
    );
    let plain = analyze_ci_workflow_changes(&h.dir, "base");
    assert_eq!(
        (plain.requires_full_rebuild, plain.toolchains),
        (change.requires_full_rebuild, change.toolchains)
    );
}

#[cfg(unix)]
#[test]
fn a_blocked_step_ends_diff_commits_at_once() {
    let h = Hostile::new();
    let fifo = h.mkfifo("include.fifo");
    h.git(&["config", "include.path", &fifo.to_string_lossy()]);
    let started = Instant::now();
    let result = diff_commits(
        &h.dir,
        "base",
        "HEAD",
        &["--name-only"],
        &[],
        true,
        Duration::from_millis(500),
    )
    .unwrap();
    assert!(!result.ok);
    assert!(result.timed_out);
    assert!(
        started.elapsed() < Duration::from_millis(1400),
        "{:?}",
        started.elapsed()
    );
}

#[cfg(unix)]
#[test]
fn blocking_config_include_times_out_to_a_full_rebuild() {
    let h = Hostile::new().ci_edit();
    let fifo = h.mkfifo("include.fifo");
    h.git(&["config", "include.path", &fifo.to_string_lossy()]);
    let one_second = Duration::from_secs(1);
    let started = Instant::now();
    let change = analyze_ci_workflow_changes_within(&h.dir, "base", one_second);
    assert!(change.requires_full_rebuild);
    assert_eq!(change.toolchains, all_toolchains());
    // One timeout in all: no later step or two-dot retry waits again.
    assert!(
        started.elapsed() < Duration::from_millis(1900),
        "{:?}",
        started.elapsed()
    );
    let started = Instant::now();
    assert!(get_changed_files_within(&h.dir, "base", one_second).is_empty());
    assert!(
        started.elapsed() < Duration::from_millis(1900),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(DIFF_TIMEOUT, Duration::from_secs(30));
}
