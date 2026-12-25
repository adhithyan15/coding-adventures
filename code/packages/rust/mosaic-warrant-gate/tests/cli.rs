//! The command line front: the real directory and a real or faked `git`.
//! These are the integration tier; they use a scratch directory and processes.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A scratch directory removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        Scratch(dir)
    }
    fn write(&self, path: &str, text: &str) -> PathBuf {
        let full = self.0.join(path);
        fs::create_dir_all(full.parent().expect("parent")).expect("dirs");
        fs::write(&full, text).expect("write");
        full
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn gate(args: &[&str]) -> (i32, String) {
    gate_with_path(args, None)
}

/// Run the gate; `path` replaces the `PATH` it looks for `git` in.
fn gate_with_path(args: &[&str], path: Option<&Path>) -> (i32, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mosaic-warrant-gate"));
    if let Some(path) = path {
        command.env("PATH", path);
    }
    let out = command.args(args).output().expect("run the gate");
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.code().unwrap_or(-1), text)
}

fn manifest(contracts: &str) -> String {
    format!(
        "[package]\nname = \"mosaic-pkg-probe\"\nversion = \"0.1.0\"\n\
         description = \"d\"\nlicense = \"MIT\"\n[components]\nexports = [\"Probe\"]\n\
         [kernel]\nversion = \"1\"\n{contracts}"
    )
}

const ADOPTED: &str = "[contracts]\nwarrant = \"1\"\nmissing = [\"Probe\"]\n";

/// A directory holding a fake `git` that runs `body`.
fn fake_git(scratch: &Scratch, body: &str) -> PathBuf {
    let path = scratch.write("bin/git", &format!("#!/bin/sh\n{body}\n"));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
    scratch.0.join("bin")
}

#[test]
fn usage_errors_exit_2() {
    for args in [
        &[][..],
        &["--package"],
        &["--package", "/no/such/dir"],
        &["--other", "."],
        &["--pilots", ".", "--base", "x"],
        &["--package", ".", "--base"],
        &["--package", ".", "--git-timeout-ms", "soon"],
    ] {
        assert_eq!(gate(args).0, 2, "{args:?}");
    }
}

#[test]
fn a_skip_is_printed_as_not_run() {
    let s = Scratch::new("skip");
    s.write("mosaic-package.toml", &manifest(""));
    let (status, text) = gate(&["--package", s.0.to_str().expect("utf-8")]);
    assert_eq!(status, 0, "{text}");
    assert!(text.contains("not run"), "{text}");
}

#[test]
fn a_git_that_is_missing_failing_hanging_or_lying_is_not_a_pass() {
    let s = Scratch::new("git");
    s.write("mosaic-package.toml", &manifest(ADOPTED));
    let dir = s.0.to_str().expect("utf-8").to_string();
    let args = ["--package", &dir, "--git-timeout-ms", "500", "--base"];
    let run = |path: Option<&Path>, base: &str| {
        let mut args = args.to_vec();
        args.push(base);
        gate_with_path(&args, path)
    };
    for (body, why) in [
        ("exit 3", "failed"),
        ("echo not-a-commit", "no commit"),
        ("exec /bin/sleep 30", "timed out"),
        ("exec /usr/bin/yes", "too much output"),
        ("printf '\\377\\n'", "not UTF-8"),
    ] {
        let (status, text) = run(Some(&fake_git(&s, body)), "main");
        assert_eq!(status, 1, "{body}: {text}");
        assert!(
            text.contains("MOS-C100") && text.contains(why),
            "{body}: {text}"
        );
    }
    let (status, text) = run(Some(&s.0.join("nothing-here")), "main");
    assert_eq!(status, 1, "{text}");
    assert!(text.contains("MOS-C100"), "{text}");
    let (status, text) = run(None, "--upload-pack=x");
    assert_eq!(status, 1);
    assert!(text.contains("may not start with `-`"), "{text}");
}

/// A real repository: the list may not grow past what the base had.
#[test]
fn the_ratchet_reads_the_merge_base() {
    let s = Scratch::new("repo");
    let git = |args: &[&str]| {
        let ok = Command::new("git")
            .arg("-C")
            .arg(&s.0)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .expect("git")
            .status
            .success();
        assert!(ok, "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    s.write("pkg/mosaic-package.toml", &manifest(""));
    git(&["add", "."]);
    git(&["commit", "-qm", "base"]);
    let pkg = s.0.join("pkg");
    let pkg = pkg.to_str().expect("utf-8");
    // First adoption of an export that existed.
    s.write("pkg/mosaic-package.toml", &manifest(ADOPTED));
    let (status, text) = gate(&["--package", pkg, "--base", "main"]);
    assert_eq!(status, 0, "{text}");
    // A package that did not exist may list nothing.
    s.write("new/mosaic-package.toml", &manifest(ADOPTED));
    let new = s.0.join("new");
    let (status, text) = gate(&["--package", new.to_str().expect("utf-8"), "--base", "main"]);
    assert_eq!(status, 1, "{text}");
    assert!(text.contains("MOS-C111"), "{text}");
}

#[test]
fn links_out_of_the_package_are_not_followed() {
    let s = Scratch::new("link");
    s.write("outside/Probe.warrant", "warrant x@1.0.0\n");
    s.write("pkg/mosaic-package.toml", &manifest(ADOPTED));
    symlink(s.0.join("outside"), s.0.join("pkg/src")).expect("symlink");
    let pkg = s.0.join("pkg");
    let (status, text) = gate(&["--package", pkg.to_str().expect("utf-8")]);
    assert_eq!(status, 1, "{text}");
    assert!(text.contains("MOS-C100"), "{text}");
}
