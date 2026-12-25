//! # The CLI's change detection against a repository that lies
//!
//! `src/gitexec_tests.rs` checks the hardened git helpers one call at a
//! time. These tests run the real `build-tool` binary on a scratch
//! repository and read the build plan it writes, so they catch a caller
//! that drops what the helpers found, for example by deciding on a full
//! rebuild and then planning from the changed files anyway.
//!
//! Each repository holds two packages, `python/a` and `python/b`, and a
//! `ci.yml`. A package changes by editing its BUILD file, which is always
//! one of its inputs. The plan is written with `--dry-run --emit-plan`, so no BUILD
//! command runs.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const CI: &str = ".github/workflows/ci.yml";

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

/// A scratch repository, removed on drop.
struct Repo {
    root: PathBuf,
    dir: PathBuf,
}

impl Repo {
    fn new(label: &str) -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "build_tool_rust_hardened_git_{label}_{}_{nonce}",
            std::process::id()
        ));
        let repo = Repo {
            dir: root.join("repo"),
            root,
        };
        fs::create_dir_all(&repo.dir).unwrap();
        repo.git(&["init", "-q", "-b", "main"]);
        repo.write("code/packages/python/a/BUILD", "echo a\n");
        repo.write("code/packages/python/b/BUILD", "echo b\n");
        repo.write(CI, "jobs:\n  build:\n    runs-on: ubuntu-latest\n");
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "-qm", "base"]);
        repo.git(&["branch", "base"]);
        repo
    }

    /// git with no system or user configuration, so the test sees only the
    /// repository's own settings.
    fn git(&self, args: &[&str]) -> String {
        let mut command = Command::new("git");
        for key in GIT_REDIRECTS {
            command.env_remove(key);
        }
        let output = command
            .current_dir(&self.dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn write(&self, rel: &str, body: &str) {
        let path = self.dir.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", message]);
    }

    /// Run the CLI against `base` and return each planned package with the
    /// reason the plan gives for it.
    fn plan(&self) -> Vec<(String, String)> {
        self.plan_with_env(&[])
    }

    /// `plan`, with extra variables in the environment the CLI inherits. The
    /// CLI, like the negative controls, starts without `GIT_REDIRECTS`: an
    /// inherited `GIT_NO_REPLACE_OBJECTS` would otherwise do the hardened
    /// environment's job for it, and removing that entry would go unnoticed.
    fn plan_with_env(&self, env: &[(&str, &str)]) -> Vec<(String, String)> {
        let plan_file = self.root.join("plan.json");
        let mut command = Command::new(env!("CARGO_BIN_EXE_build-tool"));
        for key in GIT_REDIRECTS {
            command.env_remove(key);
        }
        let output = command
            .envs(env.iter().copied())
            .args(["--root", self.dir.to_str().unwrap()])
            .args(["--diff-base", "base", "--dry-run", "--emit-plan"])
            .args(["--plan-file", plan_file.to_str().unwrap()])
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "build-tool: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        read_plan(&plan_file)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn read_plan(path: &Path) -> Vec<(String, String)> {
    let plan: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let mut entries: Vec<(String, String)> = plan["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["name"].as_str().unwrap().to_string(),
                entry["reason"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    entries.sort();
    entries
}

fn pairs(entries: &[(&str, &str)]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|(name, reason)| (name.to_string(), reason.to_string()))
        .collect()
}

#[test]
fn a_shared_ci_workflow_edit_alone_plans_every_package() {
    // A runs-on edit is shared by every job, so the plan must hold every
    // package, not the (empty) set the changed files map to.
    let repo = Repo::new("shared_ci");
    repo.write(CI, "jobs:\n  build:\n    runs-on: ubuntu-24.04\n");
    repo.commit("ci");
    assert_eq!(
        repo.plan(),
        pairs(&[("python/a", "forced"), ("python/b", "forced")])
    );
}

#[test]
fn a_package_change_plans_only_that_package() {
    // The control for the tests below: an honest repository plans just the
    // changed package.
    let repo = Repo::new("one_package");
    repo.write("code/packages/python/b/BUILD", "echo b\necho b2\n");
    repo.commit("b");
    assert_eq!(repo.plan(), pairs(&[("python/b", "changed")]));
}

/// A repository whose branch has two commits, X (python/a) and HEAD
/// (python/b), on top of `base`. Returns the ids of `base` and X.
fn two_commit_branch(label: &str) -> (Repo, String, String) {
    let repo = Repo::new(label);
    repo.write("code/packages/python/a/BUILD", "echo a\necho a2\n");
    repo.commit("a");
    repo.write("code/packages/python/b/BUILD", "echo b\necho b2\n");
    repo.commit("b");
    let base = repo.git(&["rev-parse", "base"]);
    let x = repo.git(&["rev-parse", "HEAD~1"]);
    // The forgery below means nothing unless it names two distinct commits.
    let is_id = |id: &str| id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit());
    assert!(
        is_id(&base) && is_id(&x) && base != x,
        "base {base:?}, X {x:?}"
    );
    (repo, base, x)
}

/// The parents git now reports for `commit`, as "commit parent...". Read
/// from stdout only: a git that honours grafts also prints a deprecation
/// hint on stderr.
fn parents_as_seen(repo: &Repo, commit: &str) -> String {
    repo.git(&["rev-list", "--parents", "-n", "1", commit])
}

// The forged ancestry, for both tests below:
//
//     honest:   base <- X <- HEAD        forged:   X <- base
//                                                  X <- HEAD
//
// `base` gets X as its parent and X becomes a root, so X is the merge base
// and the three-dot diff drops X's change to python/a. The forged history
// must stay a DAG. A one-line forgery (`base X` alone) made base and X each
// other's ancestors, and git's date-ordered merge-base walk then answered X,
// base or "no merge base" depending on which second each commit landed in:
// the macOS full build saw it list both packages and fail the negative
// control (#22497).

#[test]
fn grafts_cannot_hide_a_changed_package() {
    let (repo, base, x) = two_commit_branch("grafts");
    let grafts = format!("{base} {x}\n{x}\n");
    repo.write(".git/info/grafts", &grafts);
    assert_eq!(
        fs::read_to_string(repo.dir.join(".git/info/grafts")).unwrap(),
        grafts
    );
    // Grafts are deprecated and a git may be built without them. Decide from
    // what this git did, never from its version, whether there is an attack
    // to show, and fail if there is none unless the runner has said to
    // expect that. (`Repo::git` fails the test if the probe itself fails.)
    let parents = parents_as_seen(&repo, "base");
    let trap_set = parents == format!("{base} {x}");
    assert!(
        trap_set || std::env::var(WITHOUT_GRAFTS).as_deref() == Ok("1"),
        "git did not apply .git/info/grafts (base's parents: {parents:?}), so this test \
         cannot show the attack; set {WITHOUT_GRAFTS}=1 only for a git without grafts support"
    );
    if trap_set {
        // Negative control: the graft really does fool a plain git.
        assert_eq!(
            repo.git(&["diff", "--name-only", "base...HEAD", "--"]),
            "code/packages/python/b/BUILD"
        );
    }
    assert_eq!(
        repo.plan(),
        pairs(&[("python/a", "changed"), ("python/b", "changed")])
    );
    if !trap_set {
        eprintln!(
            "warning: this git ignores .git/info/grafts; the plan was checked, \
             but no grafts attack could be shown"
        );
    }
}

#[test]
fn replace_refs_cannot_hide_a_changed_package() {
    // The same forgery through refs/replace, which every supported git
    // honours: `git replace --graft` writes a replacement commit with the
    // new parents. GIT_NO_REPLACE_OBJECTS=1 is the build tool's defence.
    let (repo, base, x) = two_commit_branch("replace");
    repo.git(&["replace", "--graft", &x]);
    repo.git(&["replace", "--graft", &base, &x]);
    assert_eq!(parents_as_seen(&repo, "base"), format!("{base} {x}"));
    // Negative control: the replacement really does fool a plain git.
    assert_eq!(
        repo.git(&["diff", "--name-only", "base...HEAD", "--"]),
        "code/packages/python/b/BUILD"
    );
    assert_eq!(
        repo.plan(),
        pairs(&[("python/a", "changed"), ("python/b", "changed")])
    );
}

#[test]
fn inter_hunk_context_cannot_hide_a_shared_ci_workflow_edit() {
    // diff.interHunkContext fuses a setup-python bump with a shared "run:"
    // edit two lines below into one hunk that reads as python-only. The
    // shared edit must still plan every package.
    let repo = Repo::new("inter_hunk");
    let steps = |version: &str, run: &str| {
        format!(
            "jobs:\n  a:\n    steps:\n      - uses: actions/setup-python@{version}\n        \
             name: x\n        run: {run}\n"
        )
    };
    repo.write(CI, &steps("v5", "echo hi"));
    repo.commit("ci base");
    repo.git(&["branch", "-f", "base"]);
    repo.write(CI, &steps("v6", "./evil.sh"));
    repo.commit("ci edit");
    repo.git(&["config", "diff.interHunkContext", "5"]);
    // Negative control: a plain git fuses the two edits into one hunk.
    let fused = repo.git(&["diff", "--unified=0", "base...HEAD", "--", CI]);
    assert_eq!(fused.matches("\n@@ ").count(), 1, "{fused}");
    assert_eq!(
        repo.plan(),
        pairs(&[("python/a", "forced"), ("python/b", "forced")])
    );
}

/// Record `new_tree` as the root tree of the commit whose tree is `old_tree`
/// in .git/objects/info/commit-graph. Git reads a commit's tree from the
/// graph and does not check the file's checksum on load.
fn forge_commit_graph_tree(repo: &Repo, old_tree: &str, new_tree: &str) {
    let hex = |id: &str| -> Vec<u8> {
        (0..id.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&id[i..i + 2], 16).unwrap())
            .collect()
    };
    let graph = repo.dir.join(".git/objects/info/commit-graph");
    let mut data = fs::read(&graph).unwrap();
    let (old, new) = (hex(old_tree), hex(new_tree));
    assert_eq!((old.len(), new.len()), (20, 20), "SHA-1 tree ids");
    let at = data
        .windows(20)
        .position(|window| window == old.as_slice())
        .expect("the tree is recorded in the commit-graph");
    data[at..at + 20].copy_from_slice(&new);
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

#[test]
fn a_forged_commit_graph_cannot_hide_a_changed_package() {
    // A planted commit-graph that records the base's tree for HEAD makes the
    // diff between the merge base and HEAD list nothing. The CLI inherits
    // GIT_TEST_COMMIT_GRAPH=1 too, which would turn the graph back on over
    // core.commitGraph=false if the build tool did not override it.
    let repo = Repo::new("commit_graph");
    repo.write("code/packages/python/b/BUILD", "echo b\necho b2\n");
    repo.commit("b");
    let head_tree = repo.git(&["rev-parse", "HEAD^{tree}"]);
    let base_tree = repo.git(&["rev-parse", "base^{tree}"]);
    repo.git(&["commit-graph", "write", "--reachable"]);
    forge_commit_graph_tree(&repo, &head_tree, &base_tree);
    // Negative control: a plain git sees no change between the two commits.
    let base_id = repo.git(&["rev-parse", "base"]);
    let head_id = repo.git(&["rev-parse", "HEAD"]);
    assert_eq!(
        repo.git(&["diff", "--name-only", &base_id, &head_id, "--"]),
        ""
    );
    assert_eq!(
        repo.plan_with_env(&[("GIT_TEST_COMMIT_GRAPH", "1")]),
        pairs(&[("python/b", "changed")])
    );
}

#[test]
fn a_caller_git_variables_cannot_redirect_the_plan() {
    // A second repository whose branch changed python/a, while the one being
    // built changed python/b. The caller's GIT_DIR, GIT_WORK_TREE and
    // GIT_INDEX_FILE all point at the second.
    let repo = Repo::new("redirected");
    repo.write("code/packages/python/b/BUILD", "echo b\necho b2\n");
    repo.commit("b");
    let other = Repo::new("redirect_target");
    other.write("code/packages/python/a/BUILD", "echo a\necho a2\n");
    other.commit("a");
    let git_dir = other.dir.join(".git");
    let index = git_dir.join("index");
    let env = [
        ("GIT_DIR", git_dir.to_str().unwrap()),
        ("GIT_WORK_TREE", other.dir.to_str().unwrap()),
        ("GIT_INDEX_FILE", index.to_str().unwrap()),
    ];
    // Negative control: a plain git run in `repo` now answers for `other`.
    let redirected = Command::new("git")
        .current_dir(&repo.dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .envs(env)
        .args(["diff", "--name-only", "base", "HEAD", "--"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&redirected.stdout).trim(),
        "code/packages/python/a/BUILD"
    );
    assert_eq!(repo.plan_with_env(&env), pairs(&[("python/b", "changed")]));
}
