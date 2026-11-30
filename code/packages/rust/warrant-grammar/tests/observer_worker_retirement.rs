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
#[test]
fn child_with_stalled_thread_destructor() {
    use coding_adventures_test_bootstrap::{run, Verdict};
    let Some(marker) = std::env::var_os("D184_CHILD_FINISH_PATH") else {
        return;
    };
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
    suite.add("warrant/fixture/example/stall", |_| {
        harness::on_worker(|| STALL.with(|_| ()));
        Verdict::fail("not-deep-equal", "ordinary observed failure")
    });
    let (_summary, _outcomes) = suite
        .run_recorded_with_preterminal(
            &run::Options::default(),
            &mut std::io::stdout().lock(),
            harness::retire,
        )
        .unwrap();
    std::fs::write(marker, b"unexpected finish").unwrap();
}

#[cfg(windows)]
#[test]
fn thread_tls_stall_exits_70_before_last_tap_and_finish() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let marker = std::env::temp_dir().join(format!("d184-finish-{}-{nonce}", std::process::id()));
    assert!(!marker.exists());
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "child_with_stalled_thread_destructor",
            "--nocapture",
        ])
        .env("D184_CHILD_FINISH_PATH", &marker)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the worker's blocked TLS destructor defeated bounded retirement");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let out = child.wait_with_output().unwrap();
    let tap = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(70), "{tap}");
    assert!(tap.lines().any(|line| line == "1..1"), "{tap}");
    assert!(
        !tap.contains("not ok 1 - warrant/fixture/example/stall"),
        "{tap}"
    );
    assert!(!marker.exists());
}
