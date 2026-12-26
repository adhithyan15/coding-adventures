//! The command line.

use std::fs;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ingotg1-tt-package"))
}

#[test]
fn gen_writes_and_check_accepts_then_rejects_a_change() {
    let out = std::env::temp_dir().join(format!("ingotg1-tt-cli-{}", std::process::id()));
    let _ = fs::remove_dir_all(&out);
    let o = bin().args(["gen", "--out"]).arg(&out).output().unwrap();
    assert!(o.status.success());
    assert!(String::from_utf8_lossy(&o.stdout).contains("wrote 21 files"));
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
    let o = bin()
        .args(["gen", "--source-ref", "main", "--source-commit"])
        .arg("0123456789abcdef0123456789abcdef01234567")
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();
    assert!(o.status.success());
    fs::remove_dir_all(&out).unwrap();
}

#[test]
fn usage_errors() {
    for args in [
        &[][..],
        &["nope"],
        &["gen", "--out"],
        &["gen", "--bad", "x"],
        &["gen", "--source-ref", "main"],
        &["check", "--source-ref", "main"],
        &["check", "stray"],
    ] {
        let o = bin().args(args).output().unwrap();
        assert!(!o.status.success(), "{args:?}");
        assert!(
            String::from_utf8_lossy(&o.stderr).contains("usage"),
            "{args:?}"
        );
    }
    let o = bin()
        .args(["gen", "--source-ref", "main", "--source-commit", "zz"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&o.stderr).contains("40 lower-case hex"));
}
