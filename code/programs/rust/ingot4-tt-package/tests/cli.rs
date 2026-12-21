//! The binary: `gen`, `check`, and every refusal.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ingot4-tt-package"))
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn check_passes_on_the_committed_package() {
    let o = bin().arg("check").output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stdout).starts_with("ok: 26 files"));
}

#[test]
fn gen_writes_and_check_accepts_then_rejects_a_change() {
    let out = scratch("cli");
    let o = bin().args(["gen", "--out"]).arg(&out).output().unwrap();
    assert!(o.status.success());
    assert!(String::from_utf8_lossy(&o.stdout).contains("wrote 26 files"));
    assert!(bin()
        .args(["check", "--out"])
        .arg(&out)
        .status()
        .unwrap()
        .success());
    fs::write(out.join("info.yaml"), "x").unwrap();
    let o = bin().args(["check", "--out"]).arg(&out).output().unwrap();
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("info.yaml: differs"));
}

#[test]
fn usage_errors() {
    for args in [
        &[][..],
        &["nope"],
        &["gen", "--out"],
        &["gen", "--bad", "x"],
        &["check", "stray"],
    ] {
        let o = bin().args(args).output().unwrap();
        assert!(!o.status.success(), "{args:?}");
        assert!(
            String::from_utf8_lossy(&o.stderr).contains("usage"),
            "{args:?}"
        );
    }
}

#[test]
fn an_explicit_golden_directory_is_used() {
    let o = bin()
        .args(["check", "--golden", "/nonexistent-golden-dir"])
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("cannot read"));
}
