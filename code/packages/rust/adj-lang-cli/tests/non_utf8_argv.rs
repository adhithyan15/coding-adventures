//! An argument that is not UTF-8 is a parse error, never a panic.
#![cfg(unix)]

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::process::Command;

#[test]
fn a_non_utf8_argument_is_refused_without_a_panic() {
    for binary in [
        env!("CARGO_BIN_EXE_adj-lang-cli"),
        env!("CARGO_BIN_EXE_adj-verify"),
    ] {
        let output = Command::new(binary)
            .arg(OsStr::from_bytes(b"\xff"))
            .output()
            .expect("spawn");
        let stderr = String::from_utf8_lossy(&output.stderr);
        // A panic would exit with 101.
        assert!(
            matches!(output.status.code(), Some(1 | 2)),
            "{binary}: {:?} {stderr}",
            output.status
        );
        assert!(stderr.contains("invalid_utf8"), "{binary}: {stderr}");
    }
}
