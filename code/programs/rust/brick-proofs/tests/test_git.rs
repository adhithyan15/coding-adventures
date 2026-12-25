//! The merge-base table from git: each way git cannot supply it is a *pending* with its reason,
//! and a table that exists is returned as text.  Real `git` in a scratch repository.

mod common;
use brick_proofs::git::{base_lock, valid_ref, Base};
use common::*;
use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .output()
        .expect("git runs")
        .status
        .success()
}

fn must(dir: &Path, args: &[&str]) {
    assert!(git(dir, args), "git {args:?} failed");
}

/// A repository whose program directory is `<root>/prog`, on `main`, with one commit holding
/// `lock` (if any) as `prog/brick-versions.lock`; then `feature` is checked out.
fn repo(lock: Option<&str>) -> Scratch {
    let s = Scratch::new("git");
    must(s.path(), &["init", "-q", "-b", "main"]);
    std::fs::create_dir_all(s.path().join("prog")).unwrap();
    std::fs::write(s.path().join("prog/other.txt"), "x").unwrap();
    if let Some(l) = lock {
        std::fs::write(s.path().join("prog/brick-versions.lock"), l).unwrap();
    }
    must(s.path(), &["add", "-A"]);
    must(s.path(), &["commit", "-q", "-m", "base"]);
    must(s.path(), &["checkout", "-q", "-b", "feature"]);
    // HEAD is one commit past the base, as in a branch under review
    std::fs::write(s.path().join("prog/feature.txt"), "y").unwrap();
    must(s.path(), &["add", "-A"]);
    must(s.path(), &["commit", "-q", "-m", "feature"]);
    s
}

#[test]
fn which_references_reach_git() {
    for ok in ["origin/main", "main", "refs/remotes/origin/x-1.2_3", "v1.0"] {
        assert!(valid_ref(ok), "{ok}");
    }
    for bad in [
        "",
        "-x",
        "--upload-pack=x",
        "a..b",
        "a b",
        "a;b",
        "a$(b)",
        "a\nb",
        "é",
        &"a".repeat(201),
    ] {
        assert!(!valid_ref(bad), "{bad:?}");
    }
    let s = repo(None);
    assert!(base_lock(&s.path().join("prog"), "-x").is_err());
    assert!(base_lock(&s.path().join("prog"), "a b").is_err());
}

#[test]
fn a_missing_ref_is_pending_not_a_failure() {
    let s = repo(Some("table\n"));
    let r = base_lock(&s.path().join("prog"), "origin/main").unwrap();
    match r {
        Base::Pending(why) => assert!(why.contains("origin/main is not available"), "{why}"),
        other => panic!("{other:?}"),
    }
    // not a git checkout at all
    let plain = Scratch::new("nogit");
    match base_lock(plain.path(), "main").unwrap() {
        Base::Pending(why) => assert!(why.contains("not available"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_ref_without_the_file_is_pending_with_that_reason() {
    // the first change that adds brick-versions.lock: main has no such file
    let s = repo(None);
    match base_lock(&s.path().join("prog"), "main").unwrap() {
        Base::Pending(why) => assert!(why.contains("does not exist at the merge base"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_ref_with_the_file_gives_its_text_at_the_merge_base() {
    let s = repo(Some("brick-versions 1\n"));
    // the working copy and the feature branch move on; the merge base does not
    std::fs::write(s.path().join("prog/brick-versions.lock"), "changed\n").unwrap();
    must(s.path(), &["commit", "-q", "-a", "-m", "feature work"]);
    assert_eq!(
        base_lock(&s.path().join("prog"), "main").unwrap(),
        Base::Text("brick-versions 1\n".to_string())
    );
    // main moves on after the branch point: still the merge base's table
    must(s.path(), &["checkout", "-q", "main"]);
    std::fs::write(s.path().join("prog/brick-versions.lock"), "main moved\n").unwrap();
    must(s.path(), &["commit", "-q", "-a", "-m", "main moves"]);
    must(s.path(), &["checkout", "-q", "feature"]);
    assert_eq!(
        base_lock(&s.path().join("prog"), "main").unwrap(),
        Base::Text("brick-versions 1\n".to_string())
    );
}

#[test]
fn unrelated_histories_have_no_merge_base() {
    let s = repo(Some("t\n"));
    must(s.path(), &["checkout", "-q", "--orphan", "island"]);
    must(s.path(), &["commit", "-q", "--allow-empty", "-m", "island"]);
    match base_lock(&s.path().join("prog"), "main").unwrap() {
        Base::Pending(why) => assert!(why.contains("no merge base"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn when_head_is_the_base_there_is_nothing_to_compare() {
    let s = repo(Some("t\n"));
    must(s.path(), &["checkout", "-q", "main"]);
    match base_lock(&s.path().join("prog"), "main").unwrap() {
        Base::Pending(why) => assert!(why.contains("base equals head"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_huge_table_is_refused_not_buffered() {
    // 5 MiB is past the 4 MiB cap: git is killed after the cap and the table is refused
    let s = repo(None);
    must(s.path(), &["checkout", "-q", "main"]);
    std::fs::write(
        s.path().join("prog/brick-versions.lock"),
        vec![b'x'; 5 << 20],
    )
    .unwrap();
    must(s.path(), &["add", "-A"]);
    must(s.path(), &["commit", "-q", "-m", "huge"]);
    must(s.path(), &["checkout", "-q", "-b", "later"]);
    std::fs::write(s.path().join("prog/more"), "z").unwrap();
    must(s.path(), &["add", "-A"]);
    must(s.path(), &["commit", "-q", "-m", "more"]);
    let e = base_lock(&s.path().join("prog"), "main").unwrap_err();
    assert!(e.contains("too large"), "{e}");
}

#[test]
fn the_callers_git_environment_does_not_redirect_git() {
    // A GIT_DIR in the environment of the process must not change which repository is read.
    // The variable is set on a *child* run of this very test, never on this process, so it
    // cannot race the sibling tests that spawn git.
    if let Ok(prog) = std::env::var("K3_PROG_DIR") {
        let r = base_lock(Path::new(&prog), "main");
        assert_eq!(r.unwrap(), Base::Text("brick-versions 1\n".to_string()));
        return;
    }
    let s = repo(Some("brick-versions 1\n"));
    let other = Scratch::new("elsewhere");
    must(other.path(), &["init", "-q", "-b", "main"]);
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "the_callers_git_environment_does_not_redirect_git",
            "--nocapture",
        ])
        .env("K3_PROG_DIR", s.path().join("prog"))
        .env("GIT_DIR", other.path().join(".git"))
        .env("GIT_COMMON_DIR", other.path().join(".git"))
        .env("GIT_EXEC_PATH", "/nonexistent-exec-path")
        .env("GIT_NAMESPACE", "elsewhere")
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "core.repositoryformatversion")
        .env("GIT_CONFIG_VALUE_0", "2")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(unix)]
mod bounded_runs {
    use brick_proofs::git::run_command;
    use std::process::Command;
    use std::time::{Duration, Instant};

    #[test]
    fn a_run_that_does_not_exit_in_time_is_killed_and_gives_nothing() {
        let mut c = Command::new("sleep");
        c.arg("30");
        let start = Instant::now();
        assert!(run_command(c, 100, Duration::from_millis(300)).is_none());
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_run_that_prints_nothing_and_never_ends_is_bounded_too() {
        // output never ends *and* nothing is printed: only the deadline can stop it
        let mut c = Command::new("sh");
        c.args(["-c", "sleep 30; echo late"]);
        assert!(run_command(c, 100, Duration::from_millis(300)).is_none());
    }

    #[test]
    fn output_over_the_cap_is_cut_and_reported() {
        let mut c = Command::new("yes");
        c.arg("x");
        let r = run_command(c, 100, Duration::from_secs(20)).unwrap();
        assert!(r.truncated && !r.ok && r.out.len() == 100);
    }

    #[test]
    fn a_run_inside_its_limits_returns_its_output() {
        let mut c = Command::new("echo");
        c.arg("hi");
        let r = run_command(c, 100, Duration::from_secs(20)).unwrap();
        assert!(r.ok && !r.truncated && r.out == b"hi\n");
    }
}
