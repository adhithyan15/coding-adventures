//! The real adapters, in a scratch directory and with the toy-gallery binary
//! itself as the only child process.

// Test code may relax the BR10 no-panic and numeric sets (section 3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::panic_in_result_fn
)]

mod support;

use gallery_corpus::{ByteStore, StoreError};
use image_oracle_process::{ProcessRequest, ProcessRunner, RunError, Tool};
use support::scratch;
use toy_gallery::app::{Clock, GalleryStore};
use toy_gallery::cli::{Host, ToolPaths};
use toy_gallery::host::{DirStore, SystemHost, SystemRunner};

const BINARY: &str = env!("CARGO_BIN_EXE_toy-gallery");

#[test]
fn the_directory_store_writes_reads_and_lists() {
    let dir = scratch("store");
    let mut store = SystemHost.gallery(dir.to_str().unwrap()).unwrap();
    store.write("a.post", b"one").unwrap();
    store.write("a.post", b"two").unwrap();
    store.write("b", b"").unwrap();
    std::fs::write(dir.join("not ours"), b"x").unwrap();
    assert_eq!(
        store.list(9),
        Ok(vec!["a.post".to_string(), "b".to_string()])
    );
    assert_eq!(store.list(1), Err(StoreError::TooLarge { limit: 1 }));
    assert_eq!(store.read("a.post", 3), Ok(b"two".to_vec()));
    assert_eq!(
        store.read("a.post", 2),
        Err(StoreError::TooLarge { limit: 2 })
    );
    assert_eq!(store.read("zz", 2), Err(StoreError::NotFound));
    assert_eq!(store.write("../x", b""), Err(StoreError::BadName));
    assert_eq!(store.write("no/such", b""), Err(StoreError::NotFound));
    // A directory is not a file, and cannot be written over.
    std::fs::create_dir(dir.join("d")).unwrap();
    assert_eq!(store.read("d", 9), Err(StoreError::BadName));
    assert_eq!(store.write("d", b""), Err(StoreError::Io));
    std::fs::create_dir(dir.join("e.tmp")).unwrap();
    assert_eq!(store.write("e", b""), Err(StoreError::Io));
    let gone = DirStore::new(dir.join("gone"));
    assert_eq!(GalleryStore::list(&gone, 9), Err(StoreError::NotFound));
    assert_eq!(ByteStore::read(&gone, "a", 1), Err(StoreError::NotFound));
    let not_a_dir = dir.join("b");
    assert_eq!(
        SystemHost.gallery(not_a_dir.to_str().unwrap()).err(),
        Some(StoreError::Io)
    );
    assert_eq!(
        SystemHost.corpus(dir.to_str().unwrap()).read("a.post", 9),
        Ok(b"two".to_vec())
    );
    assert_eq!(
        SystemHost.file(dir.join("b").to_str().unwrap(), 0),
        Ok(Vec::new())
    );
    assert!(SystemHost.now_ms() > 1_700_000_000_000);
}

fn request(tool: Tool, deadline_ms: u64, max_stdout: usize) -> ProcessRequest<'static> {
    ProcessRequest {
        tool,
        args: tool.args(),
        stdin: b"input",
        max_stdout,
        deadline_ms,
    }
}

#[test]
fn the_runner_reports_status_and_refuses_what_it_cannot_run() {
    let tools = ToolPaths {
        djpeg: Some(BINARY.to_string()),
        giftext: Some("relative/giftext".to_string()),
        giftopnm: Some("relative/giftopnm".to_string()),
    };
    let runner = SystemRunner::new(tools.clone());
    // Our binary rejects these arguments: exit 2, the usage on stdout.
    let output = runner.run(&request(Tool::Djpeg, 30_000, 4096)).unwrap();
    assert_eq!(output.status, Some(2));
    assert!(output.stdout.starts_with(b"usage:"));
    assert_eq!(
        runner.run(&request(Tool::Djpeg, 30_000, 4)),
        Err(RunError::OutputTooLarge)
    );
    assert_eq!(
        runner.run(&request(Tool::GifText, 30_000, 4)),
        Err(RunError::Spawn)
    );
    let none = SystemHost.runner(&ToolPaths::default());
    assert_eq!(
        none.run(&request(Tool::Djpeg, 30_000, 4)),
        Err(RunError::Spawn)
    );
    let absent = SystemRunner::new(ToolPaths {
        djpeg: Some(
            scratch("absent")
                .join("djpeg")
                .to_string_lossy()
                .into_owned(),
        ),
        giftext: None,
        giftopnm: None,
    });
    assert_eq!(
        absent.run(&request(Tool::Djpeg, 30_000, 4)),
        Err(RunError::Spawn)
    );
    // A deadline of nothing: the program cannot have answered.
    assert_eq!(
        runner.run(&request(Tool::Djpeg, 0, 4096)),
        Err(RunError::Timeout)
    );
}

#[test]
fn the_binary_runs_a_check_end_to_end() {
    let corpus = support::corpus_dir();
    let known = concat!(env!("CARGO_MANIFEST_DIR"), "/known.tsv");
    let run = |args: &[&str]| {
        std::process::Command::new(BINARY)
            .args(args)
            .output()
            .unwrap()
    };
    let ok = run(&[
        "check",
        "--corpus",
        corpus.to_str().unwrap(),
        "--known",
        known,
        "--prefix-step",
        "1",
    ]);
    assert_eq!(
        ok.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&ok.stdout)
    );
    let dir = scratch("e2e");
    let upload = dir.join("x.gif");
    std::fs::write(&upload, support::gif(2, 2, 5)).unwrap();
    let posted = run(&[
        "ingest",
        "--gallery",
        dir.join("g").to_str().unwrap(),
        upload.to_str().unwrap(),
    ]);
    assert_eq!(posted.status.code(), Some(0));
    assert!(posted.stdout.starts_with(b"posted "));
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::ffi::OsStrExt;

    #[test]
    fn an_argument_that_is_not_utf8_is_a_usage_error() {
        let bad = std::ffi::OsStr::from_bytes(b"\xff");
        let status = std::process::Command::new(BINARY)
            .arg(bad)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(2));
    }

    #[test]
    fn a_program_that_hangs_is_killed_and_one_that_dies_is_reported() {
        let dir = scratch("tools");
        let script = |name: &str, body: &str| {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path.to_string_lossy().into_owned()
        };
        let runner = SystemRunner::new(ToolPaths {
            djpeg: Some(script("hang", "exec /bin/sleep 30")),
            giftext: Some(script("die", "kill -9 $$")),
            giftopnm: None,
        });
        assert_eq!(
            runner.run(&request(Tool::Djpeg, 200, 9)),
            Err(RunError::Timeout)
        );
        let died = runner.run(&request(Tool::GifText, 30_000, 9)).unwrap();
        assert_eq!(died.status, None);
        // Closes its output, then keeps running.
        let runner = SystemRunner::new(ToolPaths {
            djpeg: Some(script("close", "exec >&-; exec /bin/sleep 30")),
            giftext: None,
            giftopnm: None,
        });
        assert_eq!(
            runner.run(&request(Tool::Djpeg, 200, 9)),
            Err(RunError::Timeout)
        );
    }
}
