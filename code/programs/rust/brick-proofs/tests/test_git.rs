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
