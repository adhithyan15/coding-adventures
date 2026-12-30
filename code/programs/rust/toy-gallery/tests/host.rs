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
#[cfg(unix)]
use image_oracle_process::MAX_STDERR_BYTES;
use image_oracle_process::{ProcessRequest, ProcessRunner, RunError, Tool};
use support::scratch;
use toy_gallery::app::{Clock, GalleryStore};
use toy_gallery::cli::{Host, ToolPaths};
use toy_gallery::host::{
    collect, read_capped, settle, wait_for, DirStore, SystemHost, SystemRunner,
};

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
        pngtopam: None,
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
        pngtopam: None,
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
            pngtopam: None,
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
            pngtopam: None,
        });
        assert_eq!(
            runner.run(&request(Tool::Djpeg, 200, 9)),
            Err(RunError::Timeout)
        );
    }
}

/// Yields `left` bytes and counts how many were taken.
struct Counted<'a> {
    left: usize,
    taken: &'a std::cell::Cell<usize>,
}

impl std::io::Read for Counted<'_> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let n = into.len().min(self.left);
        into[..n].fill(b'x');
        self.left -= n;
        self.taken.set(self.taken.get() + n);
        Ok(n)
    }
}

#[test]
fn collecting_output_stops_at_the_limit_instead_of_buffering_everything() {
    let taken = std::cell::Cell::new(0);
    let flood = Counted {
        left: 1 << 22,
        taken: &taken,
    };
    let bytes = read_capped(flood, 1000).unwrap();
    assert_eq!((bytes.len(), taken.get()), (1001, 1001));
}

#[cfg(unix)]
mod pipes {
    use super::*;
    use toy_gallery::host::{open_for_read, read_regular_with};

    fn fifo(label: &str) -> std::path::PathBuf {
        let path = scratch(label).join("fifo");
        let made = std::process::Command::new("/usr/bin/mkfifo")
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success());
        path
    }

    /// Fails, instead of hanging the suite, if `work` blocks.
    fn promptly<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || send.send(work()).is_ok());
        receive
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("blocked on a pipe")
    }

    #[test]
    fn a_pipe_swapped_in_after_the_check_does_not_block_the_open() {
        let pipe = fifo("fifo-open");
        let opened = promptly(move || open_for_read(&pipe).is_ok());
        assert!(opened);
        let pipe = fifo("fifo-swap");
        let checked = scratch("fifo-checked").join("file");
        std::fs::write(&checked, b"ok").unwrap();
        let read = promptly(move || {
            read_regular_with(&checked, 9, &|_: &std::path::Path| open_for_read(&pipe))
        });
        assert_eq!(read, Err(StoreError::BadName));
    }

    #[test]
    fn a_timeout_kills_what_the_tool_started_as_well() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("group");
        let pid_file = dir.join("pid");
        let path = dir.join("fork");
        // The script exits at once; its child keeps standard output open.
        let body = format!(
            "#!/bin/sh\n/bin/sleep 30 &\necho $! > {}\nexit 0\n",
            pid_file.display()
        );
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let runner = SystemRunner::new(ToolPaths {
            djpeg: Some(path.to_string_lossy().into_owned()),
            giftext: None,
            giftopnm: None,
            pngtopam: None,
        });
        let mut result = runner.run(&request(Tool::Djpeg, 1000, 9));
        // "Text file busy" from a neighbouring test's fork: start it again.
        for _ in 0..100 {
            if result != Err(RunError::Spawn) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            result = runner.run(&request(Tool::Djpeg, 1000, 9));
        }
        assert_eq!(result, Err(RunError::Timeout));
        let pid = std::fs::read_to_string(&pid_file).unwrap();
        let stat = format!("/proc/{}/stat", pid.trim());
        // Gone, or dead and waiting to be reaped.
        let alive = || std::fs::read_to_string(&stat).is_ok_and(|s| !s.contains(") Z"));
        let mut tries = 0;
        while alive() && tries < 500 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            tries += 1;
        }
        assert!(!alive(), "the grandchild survived");
    }
}

/// Fails on the first read, or on the first read after `good` bytes.
struct Broken {
    good: usize,
}

impl std::io::Read for Broken {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if self.good == 0 {
            return Err(std::io::Error::other("injected"));
        }
        let n = into.len().min(self.good);
        into[..n].fill(b'x');
        self.good -= n;
        Ok(n)
    }
}

#[test]
fn a_pipe_that_fails_is_reported_while_reading_or_draining() {
    // Fails inside the capped read, then only once the cap has been passed.
    for good in [0, 100] {
        assert!(collect(Broken { good }, 10).is_err(), "{good}");
    }
    assert_eq!(collect(&b"abcdef"[..], 3).unwrap(), b"abcd");
}

#[test]
fn every_way_a_wait_can_end() {
    assert_eq!(wait_for(|| Ok(Some(7)), || true), Ok(7));
    let mut polls = 0;
    let finished = wait_for(
        || {
            polls += 1;
            Ok((polls == 3).then_some(polls))
        },
        || false,
    );
    assert_eq!(finished, Ok(3));
    assert_eq!(wait_for(|| Ok(None::<()>), || true), Err(RunError::Timeout));
    let failing = || Err::<Option<()>, _>(std::io::Error::other("injected"));
    assert_eq!(wait_for(failing, || false), Err(RunError::Io));
}

#[test]
fn a_run_is_only_good_if_the_program_and_its_output_both_are() {
    use std::sync::mpsc::RecvTimeoutError;
    let done = || Ok(1);
    assert_eq!(settle(done(), Ok(Ok(vec![2]))), Ok((1, vec![2])));
    assert_eq!(
        settle::<u8>(Err(RunError::Io), Ok(Ok(Vec::new()))),
        Err(RunError::Io)
    );
    for lost in [RecvTimeoutError::Timeout, RecvTimeoutError::Disconnected] {
        assert_eq!(settle(done(), Err(lost)), Err(RunError::Timeout));
    }
    let failed = Ok(Err(std::io::Error::other("injected")));
    assert_eq!(settle(done(), failed), Err(RunError::Io));
}

#[cfg(target_os = "linux")]
#[test]
fn a_file_name_that_is_not_utf8_is_not_one_of_ours() {
    use std::os::unix::ffi::OsStrExt;
    let dir = scratch("nonutf8");
    let odd = std::ffi::OsStr::from_bytes(b"\xff.post");
    std::fs::write(dir.join(odd), b"").unwrap();
    std::fs::write(dir.join("ours.post"), b"").unwrap();
    assert_eq!(DirStore::new(&dir).list(9).unwrap(), ["ours.post"]);
}

#[cfg(unix)]
#[test]
fn standard_error_is_collected_bounded_and_never_stalls_the_program() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("stderr");
    let path = dir.join("warns");
    // Far more than a pipe holds, then a good exit.
    let body = "#!/bin/sh\n/usr/bin/head -c 300000 /dev/zero >&2\necho out\n";
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    let runner = SystemRunner::new(ToolPaths {
        djpeg: Some(path.to_string_lossy().into_owned()),
        giftext: None,
        giftopnm: None,
        pngtopam: None,
    });
    let mut result = runner.run(&request(Tool::Djpeg, 30_000, 9));
    // "Text file busy" from a neighbouring test's fork: start it again.
    for _ in 0..100 {
        if result != Err(RunError::Spawn) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        result = runner.run(&request(Tool::Djpeg, 30_000, 9));
    }
    let output = result.unwrap();
    assert_eq!(output.stdout, b"out\n");
    assert_eq!(output.stderr.len(), MAX_STDERR_BYTES + 1);
}

/// Only the constant arguments of a tool are passed on: an option taken from a
/// file or a user cannot ride along.
///
/// The program named must be one that *would* start, on every platform, or the
/// refusals below prove nothing: a path such as `/bin/true` is not absolute on
/// Windows, so it is refused there whatever the arguments are. Our own binary
/// runs everywhere, and the first call shows that it does.
#[test]
fn cwe_88_the_runner_refuses_any_argument_list_but_the_tools_own() {
    let runner = SystemRunner::new(ToolPaths {
        djpeg: Some(BINARY.to_string()),
        giftext: None,
        giftopnm: None,
        pngtopam: None,
    });
    let mut bad = request(Tool::Djpeg, 30_000, 4096);
    assert!(runner.run(&bad).is_ok());
    bad.args = &["-outfile", "/tmp/x"];
    assert_eq!(runner.run(&bad), Err(RunError::Spawn));
    bad.args = &[];
    assert_eq!(runner.run(&bad), Err(RunError::Spawn));
}
