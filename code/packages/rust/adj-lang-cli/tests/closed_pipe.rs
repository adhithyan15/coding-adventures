//! `adj --help | head -n 1` must not crash.
//!
//! `head` exits after one line, so the pipe can have no reader by the time we
//! write. Rather than race against another process, the test creates a pipe and
//! closes the reading end *before* the program starts, so the very first write
//! fails every time.

use std::process::{Command, Stdio};

#[test]
fn help_and_version_into_a_closed_pipe_exit_quietly() {
    for (binary, flag) in [
        (env!("CARGO_BIN_EXE_adj-lang-cli"), "--help"),
        (env!("CARGO_BIN_EXE_adj-lang-cli"), "--version"),
        (env!("CARGO_BIN_EXE_adj-verify"), "--help"),
    ] {
        let (reader, writer) = std::io::pipe().expect("pipe");
        drop(reader);
        let output = Command::new(binary)
            .arg(flag)
            .stdout(Stdio::from(writer))
            .stderr(Stdio::piped())
            .output()
            .expect("spawn");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{binary} {flag}: {stderr}");
        assert_eq!(stderr, "", "{binary} {flag}");
    }
}
