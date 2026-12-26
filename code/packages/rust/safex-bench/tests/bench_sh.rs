//! `bench.sh` refuses to put corpus patterns into a git repository, whatever
//! state git is in, and creates nothing when it refuses.
//!
//! The script runs with a `PATH` that holds only what its checks use, a `git`
//! that fails, and a `python3` that exits 77. So 77 means "accepted" (the run
//! stops at its first real step) and 2 means "refused".

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

const ACCEPTED: i32 = 77;
const REFUSED: i32 = 2;

/// A fresh directory, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("safex-bench-sh-{}-{name}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(fs::canonicalize(&dir).unwrap())
    }

    fn dir(&self, path: &str) -> PathBuf {
        let dir = self.0.join(path);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The restricted `PATH`.
    fn tools(&self) -> PathBuf {
        let bin = self.dir("bin");
        for tool in ["basename", "dirname", "find", "mkdir"] {
            let real = ["/bin", "/usr/bin"]
                .iter()
                .map(|d| Path::new(d).join(tool))
                .find(|p| p.exists())
                .unwrap_or_else(|| panic!("no {tool}"));
            symlink(real, bin.join(tool)).unwrap();
        }
        for (name, status) in [("git", 128), ("python3", ACCEPTED)] {
            let stub = bin.join(name);
            fs::write(&stub, format!("#!/bin/sh\nexit {status}\n")).unwrap();
            fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
        }
        bin
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn bench(path: &Path, cwd: &Path, out: &str) -> i32 {
    Command::new("/bin/sh")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("bench.sh"))
        .args(["smoke", out])
        .current_dir(cwd)
        .env("PATH", path)
        .status()
        .unwrap()
        .code()
        .unwrap()
}

#[test]
fn an_output_directory_in_a_repository_is_refused_and_not_made() {
    let scratch = Scratch::new("repo");
    let bin = scratch.tools();
    // Each form a `.git` entry takes: a directory (even an empty or corrupt
    // one), a file as in a worktree, and a link, here a dangling one.
    let repo = scratch.dir("as-dir");
    scratch.dir("as-dir/.git");
    let worktree = scratch.dir("as-file");
    fs::write(worktree.join(".git"), "gitdir: /nonexistent\n").unwrap();
    let linked = scratch.dir("as-link");
    symlink("/nonexistent", linked.join(".git")).unwrap();

    for root in [&repo, &worktree, &linked] {
        let deep = root.join("new/deeper");
        assert_eq!(
            bench(&bin, &scratch.0, deep.to_str().unwrap()),
            REFUSED,
            "{deep:?}"
        );
        assert!(!root.join("new").exists(), "{root:?}");
        assert_eq!(bench(&bin, &scratch.0, root.to_str().unwrap()), REFUSED);
    }
    // Relative, from inside; and through a link from outside.
    assert_eq!(bench(&bin, &repo, "rel"), REFUSED);
    assert!(!repo.join("rel").exists());
    symlink(&repo, scratch.0.join("door")).unwrap();
    assert_eq!(bench(&bin, &scratch.0, "door/through"), REFUSED);
    assert!(!repo.join("through").exists());
}

#[test]
fn awkward_output_arguments_are_refused() {
    let scratch = Scratch::new("args");
    let bin = scratch.tools();
    let repo = scratch.dir("repo");
    scratch.dir("repo/.git");
    for out in [
        "",
        "-",
        "-p",
        "a\nb",
        // Out of a directory not yet made, and into the repository.
        "missing/../repo/out",
    ] {
        assert_eq!(bench(&bin, &scratch.0, out), REFUSED, "{out:?}");
    }
    assert!(!scratch.0.join("missing").exists());
    assert!(!repo.join("out").exists());

    // A link planted where a result goes.
    let planted = scratch.dir("planted");
    symlink(repo.join("stolen"), planted.join("candidates.jsonl")).unwrap();
    assert_eq!(bench(&bin, &scratch.0, planted.to_str().unwrap()), REFUSED);

    // And a second name for a file in the repository.
    let hard = scratch.dir("hard");
    fs::write(repo.join("victim"), "kept").unwrap();
    fs::hard_link(repo.join("victim"), hard.join("report.md")).unwrap();
    assert_eq!(bench(&bin, &scratch.0, hard.to_str().unwrap()), REFUSED);
    // An earlier run's plain result file is no reason to refuse.
    fs::remove_file(hard.join("report.md")).unwrap();
    fs::write(hard.join("report.md"), "old").unwrap();
    assert_eq!(bench(&bin, &scratch.0, hard.to_str().unwrap()), ACCEPTED);
}

/// The control: a script that refused everything would pass the tests above.
#[test]
fn an_output_directory_outside_every_repository_is_accepted() {
    let scratch = Scratch::new("plain");
    let bin = scratch.tools();
    let out = scratch.0.join("results/new");
    assert_eq!(
        bench(&bin, &scratch.0, out.to_str().unwrap()),
        ACCEPTED,
        "is TMPDIR inside a git repository?"
    );
    assert!(out.is_dir());
    assert_eq!(bench(&bin, &scratch.0, "relative/new"), ACCEPTED);
    assert!(scratch.0.join("relative/new").is_dir());
}

/// `CDPATH` can send a relative `cd` somewhere else, so the script must not
/// let it pick the directory that is checked or written to.
#[test]
fn cdpath_does_not_choose_the_directory() {
    let scratch = Scratch::new("cdpath");
    let bin = scratch.tools();
    let repo = scratch.dir("repo");
    scratch.dir("repo/.git");
    let plain = scratch.dir("plain");
    scratch.dir("plain/out");
    scratch.dir("repo/out");
    let run = |cwd: &Path, cdpath: &Path| {
        Command::new("/bin/sh")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("bench.sh"))
            .args(["smoke", "out"])
            .current_dir(cwd)
            .env("PATH", &bin)
            .env("CDPATH", cdpath)
            .status()
            .unwrap()
            .code()
            .unwrap()
    };
    // A decoy outside every repository must not make `repo/out` pass, and a
    // decoy inside one must not stop `plain/out`.
    assert_eq!(run(&repo, &plain), REFUSED);
    assert_eq!(run(&plain, &repo), ACCEPTED);
}
