//! The dummy-bricks merge test (ING05 7: "K3 is not done until a test adds two dummy bricks in two
//! branches and merges them without conflict").
//!
//! A scratch git repository gets the real layout (the generated index, one brick file, and the
//! `.gitattributes` line the repository carries); two branches each add one dummy brick **at the same
//! place in the index**; the second is merged into the first with real `git merge`.  Control: the same
//! two branches *without* the attribute do conflict, so the test is sensitive to what it claims.

mod common;
use brick_proofs::index::{check, modules_of, render, Kind};
use common::*;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

/// Run git in `dir`; panic with its output if it fails and `ok` is true, else return success.
fn git(dir: &Path, args: &[&str]) -> bool {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .output()
        .expect("git runs");
    out.status.success()
}

fn must(dir: &Path, args: &[&str]) {
    assert!(git(dir, args), "git {args:?} failed");
}

fn names(v: &[&str]) -> BTreeSet<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// The repository's own merge rule for the index, as it is committed.
fn attributes() -> String {
    let all = std::fs::read_to_string(program_dir().join("../../../../.gitattributes")).unwrap();
    let rules: Vec<&str> = all.lines().filter(|l| l.contains("merge=union")).collect();
    assert_eq!(rules.len(), 2, "one rule per generated index");
    // the scratch repository has the files at the root of `src/`, so strip the leading path
    rules
        .iter()
        .map(|l| {
            l.replace("code/programs/rust/brick-proofs/", "")
                .replace("code/packages/rust/brick-models/", "")
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// A scratch repository on `main` with the index of `ripple_adder` only.
fn repo(with_attributes: bool) -> Scratch {
    let dir = Scratch::new("merge");
    must(dir.path(), &["init", "-q"]);
    must(dir.path(), &["checkout", "-q", "-b", "main"]);
    if with_attributes {
        write(dir.path(), ".gitattributes", &attributes());
    }
    write(
        dir.path(),
        "src/bricks/mod.rs",
        &render(Kind::Bricks, &names(&["ripple_adder"])),
    );
    write(
        dir.path(),
        "src/bricks/ripple_adder.rs",
        "// the worked brick\n",
    );
    write(
        dir.path(),
        "src/models/mod.rs",
        &render(Kind::Models, &names(&["ripple_adder"])),
    );
    write(dir.path(), "src/models/ripple_adder.rs", "// its model\n");
    must(dir.path(), &["add", "-A"]);
    must(dir.path(), &["commit", "-q", "-m", "base"]);
    dir
}

/// On a new branch from `main`: add the dummy brick and its model, and regenerate both indexes.
fn add_brick(dir: &Path, branch: &str, brick: &str) {
    must(dir, &["checkout", "-q", "-b", branch, "main"]);
    write(dir, &format!("src/bricks/{brick}.rs"), "// a dummy brick\n");
    write(dir, &format!("src/models/{brick}.rs"), "// a dummy model\n");
    let all = names(&["ripple_adder", brick]);
    write(dir, "src/bricks/mod.rs", &render(Kind::Bricks, &all));
    write(dir, "src/models/mod.rs", &render(Kind::Models, &all));
    must(dir, &["add", "-A"]);
    must(dir, &["commit", "-q", "-m", brick]);
}

fn listing(dir: &Path, sub: &str) -> BTreeSet<String> {
    let files: Vec<String> = std::fs::read_dir(dir.join(sub))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    modules_of(&files).unwrap()
}

#[test]
fn two_dummy_bricks_in_two_branches_merge_without_conflict() {
    let repo = repo(true);
    let d = repo.path();
    // both names sort before `ripple_adder`: the same gap in the index, the worst case
    add_brick(d, "branch-a", "dummy_a");
    add_brick(d, "branch-b", "dummy_b");
    must(d, &["checkout", "-q", "branch-a"]);
    assert!(
        git(d, &["merge", "-q", "--no-edit", "branch-b"]),
        "the merge conflicted"
    );
    // both bricks and both models are there, and both indexes list all three
    let all = names(&["dummy_a", "dummy_b", "ripple_adder"]);
    assert_eq!(listing(d, "src/bricks"), all);
    assert_eq!(listing(d, "src/models"), all);
    let bricks = std::fs::read_to_string(d.join("src/bricks/mod.rs")).unwrap();
    let models = std::fs::read_to_string(d.join("src/models/mod.rs")).unwrap();
    check(Kind::Bricks, &bricks, &all).unwrap();
    check(Kind::Models, &models, &all).unwrap();
    assert!(!bricks.contains("<<<<<<<"));
    // and `index` would sort it again
    let sorted = render(Kind::Bricks, &all);
    assert_eq!(names_of(&bricks), names_of(&sorted));
}

fn names_of(text: &str) -> BTreeSet<String> {
    text.lines().map(str::to_string).collect()
}

#[test]
fn without_the_attribute_the_same_merge_conflicts() {
    let repo = repo(false);
    let d = repo.path();
    add_brick(d, "branch-a", "dummy_a");
    add_brick(d, "branch-b", "dummy_b");
    must(d, &["checkout", "-q", "branch-a"]);
    assert!(
        !git(d, &["merge", "-q", "--no-edit", "branch-b"]),
        "the control should conflict"
    );
}

#[test]
fn bricks_at_different_places_merge_with_or_without_the_attribute() {
    for attr in [false, true] {
        let repo = repo(attr);
        let d = repo.path();
        add_brick(d, "branch-a", "aaa_first");
        add_brick(d, "branch-b", "zzz_last");
        must(d, &["checkout", "-q", "branch-a"]);
        assert!(git(d, &["merge", "-q", "--no-edit", "branch-b"]));
    }
}

#[test]
fn the_committed_attributes_name_both_generated_indexes() {
    let all = std::fs::read_to_string(program_dir().join("../../../../.gitattributes")).unwrap();
    assert!(all.contains("code/programs/rust/brick-proofs/src/bricks/mod.rs merge=union"));
    assert!(all.contains("code/packages/rust/brick-models/src/models/mod.rs merge=union"));
    // and the paths exist
    assert!(program_dir().join("src/bricks/mod.rs").is_file());
    assert!(packages_root()
        .join("brick-models/src/models/mod.rs")
        .is_file());
}
