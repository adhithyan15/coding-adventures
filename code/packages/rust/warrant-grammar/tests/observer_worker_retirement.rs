//! Exercise the generated WX-H observer and its preterminal hook (VER04j §56).
//! A worker can send a successful reply and then block inside a TLS destructor.
//! Only the native Windows subprocess below exercises the kernel wait and fatal exit.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod wxh_subject {
        include!("support/wxh_subject_fixed.rs");
    }
    include!("generated/wxh_evidence.rs");

    pub fn has_worker() -> bool {
        OBS_WORKER.with(|cell| cell.borrow().is_some())
    }

    pub fn retire() -> std::io::Result<()> {
        obs_retire_healthy_worker()
    }

    pub fn on_worker(action: impl FnOnce() + Send + 'static) -> std::thread::ThreadId {
        let (tx, rx) = std::sync::mpsc::channel();
        let result = obs_exec(move || {
            action();
            tx.send(std::thread::current().id()).unwrap();
            V::Bool(true)
        });
        assert!(matches!(result, Exec::Finished(Ok(V::Bool(true)), 0)));
        rx.try_recv().unwrap()
    }

    pub fn caught_panic() {
        assert!(matches!(
            obs_exec(|| panic!("observed subject panic")),
            Exec::Finished(Err(_), _)
        ));
    }

    pub fn trip_cap() {
        assert!(matches!(
            obs_exec(|| obs_scope(|| {
                std::hint::black_box(vec![0u8; OBSERVER_CAP_BYTES as usize + 1]);
                V::Bool(false)
            })),
            Exec::Tripped(_)
        ));
    }
}

#[test]
fn unused_or_abandoned_worker_is_never_created_or_joined_by_retirement() {
    assert!(!harness::has_worker());
    harness::retire().unwrap();
    assert!(!harness::has_worker());
    harness::trip_cap();
    assert!(!harness::has_worker());
    harness::retire().unwrap();
    assert!(!harness::has_worker());
}

#[test]
fn catches_subject_panic_and_reuses_healthy_worker_until_preterminal_boundary() {
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    struct MarkExit(Arc<AtomicBool>);
    impl Drop for MarkExit {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    thread_local! {
        static EXIT: RefCell<Option<MarkExit>> = const { RefCell::new(None) };
    }
    let finished = Arc::new(AtomicBool::new(false));
    let marker = MarkExit(Arc::clone(&finished));
    let first =
        harness::on_worker(move || EXIT.with(|slot| assert!(slot.replace(Some(marker)).is_none())));
    harness::caught_panic();
    assert_eq!(first, harness::on_worker(|| {}));
    assert!(!finished.load(Ordering::Acquire));
    harness::retire().unwrap();
    assert_eq!(harness::has_worker(), !cfg!(windows));
    assert_eq!(finished.load(Ordering::Acquire), cfg!(windows));
    harness::retire().unwrap();
}

#[cfg(windows)]
mod windows {
    use super::harness;
    use coding_adventures_test_bootstrap::{run, Verdict};
    use std::fs;
    use std::io::Write;
    use std::os::windows::io::{AsRawHandle, RawHandle};
    use std::path::{Path, PathBuf};
    use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};
    use std::ptr::null_mut;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn TerminateProcess(handle: RawHandle, status: u32) -> i32;
        fn GetNamedPipeInfo(
            h: RawHandle,
            flags: *mut u32,
            outgoing: *mut u32,
            incoming: *mut u32,
            instances: *mut u32,
        ) -> i32;
        fn PeekNamedPipe(
            h: RawHandle,
            buf: *mut u8,
            size: u32,
            read: *mut u32,
            available: *mut u32,
            left: *mut u32,
        ) -> i32;
    }

    fn fill_stdout(dir: &Path) {
        // The parent never drains stdout. Hold its Rust lock and issue single
        // byte writes so even a fractional chunk left by libtest gets filled.
        std::thread::spawn(|| {
            let mut output = std::io::stdout().lock();
            loop {
                output.write_all(b"x").unwrap();
                output.flush().unwrap();
            }
        });
        while !dir.join("pipe-full").exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn probe_fallback_primitive(dir: &Path) -> ! {
        struct MarkDrop(PathBuf);
        impl Drop for MarkDrop {
            fn drop(&mut self) {
                fs::write(&self.0, b"unwound").unwrap();
            }
        }
        let _marker = MarkDrop(dir.join("dropped"));
        fill_stdout(dir);
        // Exercise the real failed native call and actual standard-library
        // fallback without adding a replaceable self-handle to the producer.
        // SAFETY: NULL cannot identify any process; expect ERROR_INVALID_HANDLE.
        assert_eq!(unsafe { TerminateProcess(null_mut(), 70) }, 0);
        assert_eq!(std::io::Error::last_os_error().raw_os_error(), Some(6));
        fs::write(dir.join("failed-native-call"), b"verified").unwrap();
        std::process::abort()
    }

    // Observe the actual kernel buffer occupancy without consuming anything.
    // From the server's read end data arrives in the inbound buffer; from a
    // client read end it arrives in the server's outbound buffer.
    fn pipe_is_full(pipe: &ChildStdout) -> bool {
        let (mut flags, mut outgoing, mut incoming, mut available) = (0, 0, 0, 0);
        // SAFETY: pipe owns the live read handle; all out pointers are valid or optional.
        unsafe {
            assert_ne!(
                GetNamedPipeInfo(
                    pipe.as_raw_handle(),
                    &mut flags,
                    &mut outgoing,
                    &mut incoming,
                    null_mut()
                ),
                0
            );
            assert_ne!(
                PeekNamedPipe(
                    pipe.as_raw_handle(),
                    null_mut(),
                    0,
                    null_mut(),
                    &mut available,
                    null_mut()
                ),
                0
            );
        }
        let quota = if flags & 1 != 0 { incoming } else { outgoing };
        assert_ne!(quota, 0, "the test requires a finite pipe buffer");
        available >= quota
    }

    #[test]
    fn child_case() {
        let Some(dir) = std::env::var_os("D184_TEST_DIRECTORY").map(PathBuf::from) else {
            return;
        };
        if dir.ends_with("fallback") {
            probe_fallback_primitive(&dir);
        }
        let stalled = dir.ends_with("stalled");
        struct StallAtThreadExit;
        impl Drop for StallAtThreadExit {
            fn drop(&mut self) {
                loop {
                    std::thread::park();
                }
            }
        }
        thread_local! { static STALL: StallAtThreadExit = const { StallAtThreadExit }; }
        let mut suite = run::Suite::new();
        for id in ["warrant/fixture/example/one", "warrant/fixture/example/two"] {
            suite.add(id, move |_| {
                harness::on_worker(move || {
                    if stalled {
                        STALL.with(|_| ());
                    }
                });
                Verdict::fail("not-deep-equal", "ordinary observed failure")
            });
        }
        let mut tap = fs::File::create_new(dir.join("tap")).unwrap();
        let (summary, _) = suite
            .run_recorded_with_preterminal(&run::Options::default(), &mut tap, || {
                if stalled {
                    // Keep stderr quiet and saturate the real process stdout.
                    // The TF01 stream goes to its own file so we can inspect
                    // its prefix even when Rust/CRT stdout cannot flush.
                    fill_stdout(&dir);
                }
                harness::retire()
            })
            .unwrap();
        fs::write(dir.join("finished"), b"finish ran").unwrap();
        std::process::exit(summary.exit_code());
    }

    struct ChildGuard(Child);
    impl Drop for ChildGuard {
        fn drop(&mut self) {
            if !matches!(self.0.try_wait(), Ok(Some(_))) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
    }

    fn run_case(dir: &Path, fill_pipe: bool) -> ExitStatus {
        fs::create_dir(dir).unwrap();
        let mut child = ChildGuard(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "windows::child_case", "--nocapture"])
                .env("D184_TEST_DIRECTORY", dir)
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let started = Instant::now();
        let mut full = false;
        let status = loop {
            if let Some(status) = child.0.try_wait().unwrap() {
                break status;
            }
            if started.elapsed() > Duration::from_secs(25) {
                panic!(
                    "Windows retirement child exceeded the external fixture limit (full={full})"
                );
            }
            if fill_pipe && !full && pipe_is_full(child.0.stdout.as_ref().unwrap()) {
                fs::write(dir.join("pipe-full"), b"verified").unwrap();
                full = true;
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        assert_eq!(full, fill_pipe);
        status
    }

    #[test]
    fn full_stdout_and_stalled_thread_tls_withhold_legacy_fault_credit() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("d184-{}-{nonce}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        assert_eq!(run_case(&dir.join("normal"), false).code(), Some(1));
        assert_eq!(run_case(&dir.join("stalled"), true).code(), Some(70));
        assert!(dir.join("normal/finished").exists());
        assert!(!dir.join("stalled/finished").exists());
        let normal = fs::read_to_string(dir.join("normal/tap")).unwrap();
        let stalled = fs::read_to_string(dir.join("stalled/tap")).unwrap();
        assert!(stalled.lines().any(|l| l == "1..2"), "{stalled}");
        let expected_id = stalled
            .lines()
            .find_map(|l| l.strip_prefix("not ok 1 - "))
            .unwrap();
        assert!(normal.lines().any(|l| l.starts_with("not ok 2 - ")));
        assert!(!stalled.lines().any(|l| l.starts_with("not ok 2 - ")));
        // Feed the actual two captures through the public legacy checker. Use
        // the same Cargo-normalized status (101) for both, independently of
        // their directly observed TF01/termination exit codes (1 and 70).
        let checker =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../scripts/warrant_negctl.py");
        for (case, credit) in [("normal", true), ("stalled", false)] {
            let result = Command::new("python").arg(&checker)
                .args(["--expect-failure-id", expected_id, "--", "python", "-c",
                       "import pathlib,sys;sys.stdout.buffer.write(pathlib.Path(sys.argv[1]).read_bytes());sys.exit(101)"])
                .arg(dir.join(case).join("tap")).output().unwrap();
            assert_eq!(
                result.status.code(),
                Some(if credit { 0 } else { 1 }),
                "legacy negctl: {}",
                String::from_utf8_lossy(&result.stdout)
            );
        }
        let fallback = dir.join("fallback");
        assert_eq!(
            run_case(&fallback, true).code(),
            Some(0xc000_0409u32 as i32)
        );
        assert!(fallback.join("failed-native-call").exists());
        assert!(!fallback.join("dropped").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
