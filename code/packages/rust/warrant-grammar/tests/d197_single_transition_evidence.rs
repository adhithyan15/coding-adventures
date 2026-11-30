//! D197: actual generated run_main call-count observation and fault controls.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod d197_single_transition_subject {
        include!("support/d197_single_transition_subject.rs");
    }

    include!("generated/d197_single_transition_evidence.rs");

    pub(crate) fn completed_rows() -> usize {
        lock_or_recover(&STATS).len()
    }

    pub(crate) fn recorded_ids() -> Vec<String> {
        lock_or_recover(&STATS).keys().cloned().collect()
    }
}

use harness::d197_single_transition_subject::RowEntries;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{atomic::AtomicBool, mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CHILD_MARKER: &str = "D197_RUN_MAIN_CHILD";
const SRC_DIR: &str = "D197_RUN_MAIN_SRC";
const RESULT_PREFIX: &str = "D197_RESULT\t";
const MAX_CAPTURE: usize = 1024 * 1024;
const CHILD_LIMIT: Duration = Duration::from_secs(30);
const CLEANUP_LIMIT: Duration = Duration::from_secs(5);
const CHECKER_LIMIT: Duration = Duration::from_secs(10);
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
struct Registration {
    id: &'static str,
    kind: &'static str,
    op: &'static str,
    claim: &'static str,
    fault: Option<&'static str>,
    target: Option<&'static str>,
}

const CLAIM_ID: &str = "warrant/d197_single_transition/exhaustive/single_transition";
const REGISTRATIONS: &[Registration] = &[
    Registration {
        id: CLAIM_ID,
        kind: "exhaustive",
        op: "step",
        claim: "single_transition",
        fault: None,
        target: None,
    },
    Registration {
        id: "warrant/d197_single_transition/property/single_transition",
        kind: "property",
        op: "step",
        claim: "single_transition",
        fault: None,
        target: None,
    },
    Registration {
        id: "warrant/d197_single_transition/fuzz/single_transition",
        kind: "fuzz",
        op: "step",
        claim: "single_transition",
        fault: None,
        target: None,
    },
    Registration {
        id: "warrant/d197_single_transition/negctl/exhaustive/alpha_w/field-zero",
        kind: "negctl",
        op: "alpha_w",
        claim: "",
        fault: Some("field-zero"),
        target: Some("exhaustive"),
    },
    Registration {
        id: "warrant/d197_single_transition/negctl/property/alpha_w/field-zero",
        kind: "negctl",
        op: "alpha_w",
        claim: "",
        fault: Some("field-zero"),
        target: Some("property"),
    },
    Registration {
        id: "warrant/d197_single_transition/negctl/fuzz/alpha_w/field-zero",
        kind: "negctl",
        op: "alpha_w",
        claim: "",
        fault: Some("field-zero"),
        target: Some("fuzz"),
    },
    Registration {
        id: "warrant/d197_single_transition/negctl/exhaustive/step/tuple0-wrong-ctor",
        kind: "negctl",
        op: "step",
        claim: "",
        fault: Some("tuple0-wrong-ctor"),
        target: Some("exhaustive"),
    },
    Registration {
        id: "warrant/d197_single_transition/negctl/exhaustive/step/tuple1-field-flip-last",
        kind: "negctl",
        op: "step",
        claim: "",
        fault: Some("tuple1-field-flip-last"),
        target: Some("exhaustive"),
    },
    Registration {
        id: "warrant/d197_single_transition/negctl/exhaustive/step/tuple1-bool-field-flip",
        kind: "negctl",
        op: "step",
        claim: "",
        fault: Some("tuple1-bool-field-flip"),
        target: Some("exhaustive"),
    },
    Registration {
        id: "warrant/d197_single_transition/negctl/property/step/tuple0-wrong-ctor",
        kind: "negctl",
        op: "step",
        claim: "",
        fault: Some("tuple0-wrong-ctor"),
        target: Some("property"),
    },
    Registration {
        id: "warrant/d197_single_transition/negctl/property/step/tuple1-field-flip-last",
        kind: "negctl",
        op: "step",
        claim: "",
        fault: Some("tuple1-field-flip-last"),
        target: Some("property"),
    },
    Registration {
        id: "warrant/d197_single_transition/negctl/property/step/tuple1-bool-field-flip",
        kind: "negctl",
        op: "step",
        claim: "",
        fault: Some("tuple1-bool-field-flip"),
        target: Some("property"),
    },
    Registration {
        id: "warrant/d197_single_transition/negctl/fuzz/step/tuple0-wrong-ctor",
        kind: "negctl",
        op: "step",
        claim: "",
        fault: Some("tuple0-wrong-ctor"),
        target: Some("fuzz"),
    },
    Registration {
        id: "warrant/d197_single_transition/negctl/fuzz/step/tuple1-field-flip-last",
        kind: "negctl",
        op: "step",
        claim: "",
        fault: Some("tuple1-field-flip-last"),
        target: Some("fuzz"),
    },
    Registration {
        id: "warrant/d197_single_transition/negctl/fuzz/step/tuple1-bool-field-flip",
        kind: "negctl",
        op: "step",
        claim: "",
        fault: Some("tuple1-bool-field-flip"),
        target: Some("fuzz"),
    },
];

struct Scratch {
    root: PathBuf,
    src: PathBuf,
    manifest: PathBuf,
}

impl Scratch {
    fn new() -> Self {
        let base = fs::canonicalize(std::env::temp_dir())
            .expect("canonicalize the trusted system temporary directory");
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        for _ in 0..100 {
            let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let root = base.join(format!("vos-d197-{}-{nanos}-{serial}", std::process::id()));
            match fs::create_dir(&root) {
                Ok(()) => {
                    let src = root.join("src");
                    let evidence = root.join("evidence");
                    fs::create_dir(&src).expect("create scratch src");
                    fs::create_dir(&evidence).expect("create scratch evidence");
                    fs::write(
                        src.join("lib.rs"),
                        include_bytes!("support/d197_single_transition_subject.rs"),
                    )
                    .expect("copy exact compiled subject bytes");
                    let manifest = evidence.join("test-manifest.json");
                    assert!(!manifest.exists(), "manifest path starts absent");
                    return Self {
                        root,
                        src,
                        manifest,
                    };
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create private scratch directory: {error}"),
            }
        }
        panic!("could not allocate a fresh D197 scratch directory")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct ChildResult {
    status: ExitStatus,
    stderr: Vec<u8>,
    tap: Vec<u8>,
    buckets: BTreeMap<usize, RowEntries>,
    stats_ids: Vec<String>,
    elapsed: Duration,
    scratch: Scratch,
    started: Instant,
}

enum Mode {
    Honest,
    Duplicate,
    Fault {
        fault: &'static str,
        op: &'static str,
    },
}

#[test]
fn d197_run_main_call_count_and_exact_fault_controls() {
    if std::env::var_os(CHILD_MARKER).is_some() {
        run_child_entrypoint();
    }

    reader_error_control();
    tap_parser_rejects_bare_point();

    let root = repo_root();
    let honest = run_fixture(&Mode::Honest);
    verify_full_tap(&honest.tap, true);
    verify_full_stats(&honest.stats_ids);
    assert_selected_bucket(&honest, 1, 1);
    bucket_boundary_controls(&honest);
    assert!(
        one_transition_accepts(&honest),
        "healthy selected claim must satisfy the shared one-transition gate"
    );
    verify_written_manifest(&honest);
    assert_child_deadline(&honest);

    let duplicate = run_fixture(&Mode::Duplicate);
    verify_full_tap(&duplicate.tap, true);
    verify_full_stats(&duplicate.stats_ids);
    assert_selected_bucket(&duplicate, 2, 1);
    assert!(
        !one_transition_accepts(&duplicate),
        "duplicate call must fail the shared gate despite passing TAP"
    );
    verify_written_manifest(&duplicate);
    assert_child_deadline(&duplicate);

    for (fault, op, expected_alpha) in [
        ("tuple0-wrong-ctor", "step", 0),
        ("tuple1-field-flip-last", "step", 0),
        ("tuple1-bool-field-flip", "step", 0),
        ("field-zero", "alpha_w", 1),
    ] {
        let result = run_fixture(&Mode::Fault { fault, op });
        verify_fault_tap(&result.tap, CLAIM_ID);
        assert_eq!(
            result.status.code(),
            Some(1),
            "fault {fault} must fail the generated run"
        );
        assert_eq!(result.stats_ids, vec![CLAIM_ID]);
        assert_selected_bucket(&result, 1, expected_alpha);
        let diagnostics = std::str::from_utf8(&result.stderr).expect("fault diagnostics are UTF-8");
        assert!(diagnostics
            .contains("refusing to write an evidence manifest from a sabotaged or filtered run"));
        assert!(!diagnostics.contains("cannot write evidence manifest"));
        assert_child_deadline(&result);
        assert!(
            !result.scratch.manifest.exists(),
            "fault run manifest must remain absent"
        );
        check_exact_id(&root, &result, CLAIM_ID, true);
        check_exact_id(
            &root,
            &result,
            "warrant/d197_single_transition/exhaustive/wrong",
            false,
        );
    }
    check_judge_import_failure_is_not_credit();
}

fn run_fixture(mode: &Mode) -> ChildResult {
    let scratch = Scratch::new();
    let executable = std::env::current_exe().expect("current test executable");
    let started = Instant::now();
    let mut command = Command::new(executable);
    command
        .current_dir(&scratch.root)
        .env(CHILD_MARKER, "1")
        .env(SRC_DIR, &scratch.src)
        .env("RUST_TEST_NOCAPTURE", "1")
        .env("RUST_TEST_THREADS", "1")
        .env("WARRANT_EVIDENCE_OUT", &scratch.manifest)
        .env_remove("WARRANT_EVIDENCE_FAULT")
        .env_remove("WARRANT_EVIDENCE_FILTER")
        .env_remove("WARRANT_EVIDENCE_ATTACK")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    match mode {
        Mode::Honest => {
            command.env_remove("D197_DUPLICATE_TRANSITION");
        }
        Mode::Duplicate => {
            command.env("D197_DUPLICATE_TRANSITION", "1");
        }
        Mode::Fault { fault, op } => {
            command
                .env("WARRANT_EVIDENCE_FAULT", fault)
                .env("WARRANT_EVIDENCE_ATTACK", op)
                .env("WARRANT_EVIDENCE_FILTER", CLAIM_ID)
                .env_remove("D197_DUPLICATE_TRANSITION");
        }
    }
    let child = command.spawn().expect("spawn isolated run_main child");
    let captured = collect_bounded(child, started, CHILD_LIMIT, MAX_CAPTURE, CLEANUP_LIMIT);
    assert!(
        captured.failure.is_none(),
        "child lifecycle/capture failure: {:?}",
        captured.failure
    );
    assert!(
        captured.elapsed <= CHILD_LIMIT,
        "child result decision was late"
    );
    let tap = extract_tap(&captured.stdout);
    let (buckets, stats_ids) = parse_result_record(&captured.stderr);
    match mode {
        Mode::Honest | Mode::Duplicate => {
            assert_eq!(
                captured.status.code(),
                Some(0),
                "healthy full suite failed; stdout={} stderr={}",
                String::from_utf8_lossy(&captured.stdout),
                String::from_utf8_lossy(&captured.stderr)
            );
            assert!(
                scratch.manifest.is_file(),
                "run_main failed to create real manifest: {}",
                String::from_utf8_lossy(&captured.stderr)
            );
            assert!(!fs::symlink_metadata(&scratch.manifest)
                .unwrap()
                .file_type()
                .is_symlink());
        }
        Mode::Fault { .. } => {
            assert!(
                !scratch.manifest.exists(),
                "filtered fault run must not write a manifest"
            );
        }
    }
    ChildResult {
        status: captured.status,
        stderr: captured.stderr,
        tap,
        buckets,
        stats_ids,
        elapsed: captured.elapsed,
        scratch,
        started,
    }
}

fn run_child_entrypoint() -> ! {
    let source = std::env::var_os(SRC_DIR)
        .map(PathBuf::from)
        .expect("private source path");
    assert_eq!(
        harness::completed_rows(),
        0,
        "child starts with a fresh STATS roster"
    );
    assert!(
        harness::recorded_ids().is_empty(),
        "child has no prior registered outcomes"
    );
    harness::d197_single_transition_subject::reset_counters();
    let code = harness::run_main(&source);
    let buckets = harness::d197_single_transition_subject::counters();
    let ids = harness::recorded_ids();
    assert_eq!(
        harness::completed_rows(),
        ids.len(),
        "completed row count agrees with STATS keys"
    );
    let bucket_text = buckets
        .iter()
        .map(|(ordinal, row)| format!("{ordinal}:{}:{}", row.transition, row.abstraction))
        .collect::<Vec<_>>()
        .join(",");
    let ids_text = ids.join("|");
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "{RESULT_PREFIX}{bucket_text}\t{ids_text}");
    let _ = stderr.flush();
    std::process::exit(code)
}

struct Captured {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    elapsed: Duration,
    failure: Option<String>,
}

struct StreamResult {
    bytes: Vec<u8>,
    over_limit: bool,
    read_error: Option<String>,
}

struct Drain {
    result: mpsc::Receiver<StreamResult>,
    thread: thread::JoinHandle<()>,
}

type JoinedStream = Result<StreamResult, String>;
type JoinedStreams = (JoinedStream, JoinedStream);

fn join_readers(stdout: Drain, stderr: Drain) -> mpsc::Receiver<JoinedStreams> {
    let (ack_tx, ack_rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let stdout_join = stdout
            .thread
            .join()
            .map_err(|_| "stdout reader panicked".to_string());
        let stderr_join = stderr
            .thread
            .join()
            .map_err(|_| "stderr reader panicked".to_string());
        let stdout_result = stdout_join.and_then(|()| {
            stdout
                .result
                .recv()
                .map_err(|_| "stdout result channel closed".to_string())
        });
        let stderr_result = stderr_join.and_then(|()| {
            stderr
                .result
                .recv()
                .map_err(|_| "stderr result channel closed".to_string())
        });
        let _ = ack_tx.send((stdout_result, stderr_result));
    });
    ack_rx
}

fn drain<R: Read + Send + 'static>(
    mut reader: R,
    cap: usize,
    exceeded: Arc<AtomicBool>,
    read_failed: Arc<AtomicBool>,
) -> Drain {
    let (tx, rx) = mpsc::channel();
    let thread = thread::spawn(move || {
        let mut bytes = Vec::with_capacity(cap.min(64 * 1024));
        let mut over_limit = false;
        let mut read_error = None;
        let mut chunk = [0u8; 8192];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => {
                    let keep = cap.saturating_sub(bytes.len()).min(read);
                    bytes.extend_from_slice(&chunk[..keep]);
                    if keep < read {
                        over_limit = true;
                        exceeded.store(true, Ordering::Release);
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    read_failed.store(true, Ordering::Release);
                    read_error = Some(error.to_string());
                    break;
                }
            }
        }
        let _ = tx.send(StreamResult {
            bytes,
            over_limit,
            read_error,
        });
    });
    Drain { result: rx, thread }
}

fn collect_bounded(
    mut child: Child,
    started: Instant,
    limit: Duration,
    cap: usize,
    cleanup: Duration,
) -> Captured {
    let over_limit = Arc::new(AtomicBool::new(false));
    let read_failed = Arc::new(AtomicBool::new(false));
    let stdout_rx = drain(
        child.stdout.take().expect("piped stdout"),
        cap,
        Arc::clone(&over_limit),
        Arc::clone(&read_failed),
    );
    let stderr_rx = drain(
        child.stderr.take().expect("piped stderr"),
        cap,
        Arc::clone(&over_limit),
        Arc::clone(&read_failed),
    );
    let readers_ack = join_readers(stdout_rx, stderr_rx);
    let deadline = started + limit;
    let (status, cleanup_deadline, mut failure) = loop {
        if over_limit.load(Ordering::Acquire) {
            let until = Instant::now() + cleanup;
            break (
                terminate_bounded(&mut child, until, "captured output exceeded cap"),
                until,
                Some("captured output exceeded cap".to_string()),
            );
        }
        if read_failed.load(Ordering::Acquire) {
            let until = Instant::now() + cleanup;
            break (
                terminate_bounded(&mut child, until, "captured stream read failed"),
                until,
                Some("captured stream read failed".to_string()),
            );
        }
        if Instant::now() >= deadline {
            let until = Instant::now() + cleanup;
            break (
                terminate_bounded(&mut child, until, "child deadline expired"),
                until,
                Some("child deadline expired".to_string()),
            );
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                break (status, (Instant::now() + cleanup).min(deadline), None);
            }
            Ok(None) => thread::sleep(Duration::from_millis(2)),
            Err(error) => {
                let until = Instant::now() + cleanup;
                let status = terminate_bounded(&mut child, until, "child poll failed");
                break (status, until, Some(format!("poll child status: {error}")));
            }
        }
    };
    let joined = readers_ack
        .recv_timeout(cleanup_deadline.saturating_duration_since(Instant::now()))
        .expect("reader reaper did not acknowledge both joins within cleanup budget");
    assert!(
        Instant::now() <= cleanup_deadline,
        "reader join decision was late"
    );
    let (stdout, stderr) = (
        joined.0.expect("stdout reader joined successfully"),
        joined.1.expect("stderr reader joined successfully"),
    );
    if let Some(error) = stdout.read_error.as_ref() {
        failure.get_or_insert_with(|| format!("stdout read failed: {error}"));
    }
    if let Some(error) = stderr.read_error.as_ref() {
        failure.get_or_insert_with(|| format!("stderr read failed: {error}"));
    }
    if stdout.over_limit || stderr.over_limit {
        failure.get_or_insert_with(|| format!("child stream exceeded {cap} bytes"));
    }
    let elapsed = started.elapsed();
    assert!(
        elapsed <= limit,
        "child and capture completed after deadline: {elapsed:?}"
    );
    Captured {
        status,
        stdout: stdout.bytes,
        stderr: stderr.bytes,
        elapsed,
        failure,
    }
}

fn terminate_bounded(child: &mut Child, deadline: Instant, reason: &str) -> ExitStatus {
    let kill_error = child.kill().err().map(|error| error.to_string());
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(2)),
            Ok(None) => panic!(
                "could not reap child within cleanup deadline after {reason}; kill={kill_error:?}"
            ),
            Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(2)),
            Err(error) => panic!("reap fixture child after {reason}: {error}; kill={kill_error:?}"),
        }
    }
}

fn extract_tap(stdout: &[u8]) -> Vec<u8> {
    let marker = b"TAP version 14\n";
    let start = stdout
        .windows(marker.len())
        .position(|window| window == marker)
        .expect("child emitted TAP v14");
    let prefix = &stdout[..start];
    let prefix_text = std::str::from_utf8(prefix).expect("libtest prefix is UTF-8");
    assert!(
        prefix_text == "\nrunning 1 test\ntest d197_run_main_call_count_and_exact_fault_controls ... "
            || prefix_text == "\nrunning 1 test\r\ntest d197_run_main_call_count_and_exact_fault_controls ... ",
        "unexpected libtest prefix: {prefix_text:?}"
    );
    stdout[start..].to_vec()
}

fn parse_tap(tap: &[u8]) -> (usize, Vec<(usize, bool, String)>) {
    let text = std::str::from_utf8(tap).expect("TAP output is UTF-8");
    assert_eq!(
        text.matches("TAP version 14").count(),
        1,
        "one TAP version header required"
    );
    assert!(
        text.starts_with("TAP version 14\n"),
        "TAP header must be first in captured TAP bytes"
    );
    assert!(!text.contains("Bail out!"), "TAP bailed out: {text}");
    let mut plans = Vec::new();
    let mut points = Vec::new();
    for line in text
        .lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
    {
        assert!(!is_bare_tap_point(line), "bare TAP point is incomplete");
        if let Some(number) = line.strip_prefix("1..") {
            plans.push(number.parse::<usize>().expect("numeric TAP plan"));
        }
        let (passed, rest) = if let Some(rest) = line.strip_prefix("ok ") {
            (true, rest)
        } else if let Some(rest) = line.strip_prefix("not ok ") {
            (false, rest)
        } else {
            continue;
        };
        let mut parts = rest.splitn(2, " - ");
        let number = parts
            .next()
            .unwrap()
            .parse::<usize>()
            .expect("numbered TAP point");
        let id = parts.next().unwrap_or("").to_string();
        assert!(
            !line.to_ascii_lowercase().contains("# todo")
                && !line.to_ascii_lowercase().contains("# skip"),
            "TODO/SKIP point forbidden: {line}"
        );
        points.push((number, passed, id));
    }
    assert_eq!(plans.len(), 1, "exactly one TAP plan required");
    (plans[0], points)
}

fn verify_full_tap(tap: &[u8], claim_passes: bool) {
    let (plan, points) = parse_tap(tap);
    let expected: BTreeSet<&str> = REGISTRATIONS.iter().map(|row| row.id).collect();
    assert_eq!(plan, expected.len());
    assert_eq!(points.len(), expected.len());
    let mut actual = BTreeSet::new();
    for (idx, (number, passed, id)) in points.iter().enumerate() {
        assert_eq!(*number, idx + 1, "TAP points must be in order");
        assert!(actual.insert(id.as_str()), "duplicate TAP id {id}");
        assert!(expected.contains(id.as_str()), "unexpected TAP id {id}");
        if id == CLAIM_ID {
            assert_eq!(*passed, claim_passes, "selected exhaustive claim verdict");
        } else {
            assert!(*passed, "nonselected full-suite row failed: {id}");
        }
    }
    assert_eq!(actual, expected);
}

fn verify_fault_tap(tap: &[u8], expected_id: &str) {
    let (plan, points) = parse_tap(tap);
    assert_eq!(plan, 1);
    assert_eq!(points, vec![(1, false, expected_id.to_string())]);
}

fn parse_result_record(stderr: &[u8]) -> (BTreeMap<usize, RowEntries>, Vec<String>) {
    let text = std::str::from_utf8(stderr).expect("diagnostics are UTF-8");
    assert!(
        !text.contains("cannot write evidence manifest"),
        "writer reported an error: {text}"
    );
    let records: Vec<_> = text
        .lines()
        .filter(|line| line.starts_with(RESULT_PREFIX))
        .collect();
    assert_eq!(
        records.len(),
        1,
        "one result record required in stderr: {text}"
    );
    let mut fields = records[0][RESULT_PREFIX.len()..].split('\t');
    let bucket_field = fields.next().unwrap_or("");
    let id_field = fields.next().unwrap_or("");
    assert!(fields.next().is_none(), "unexpected result fields");
    let mut buckets = BTreeMap::new();
    if !bucket_field.is_empty() {
        for item in bucket_field.split(',') {
            let mut parts = item.split(':');
            let ordinal = parts.next().unwrap().parse::<usize>().unwrap();
            let transition = parts.next().unwrap().parse::<usize>().unwrap();
            let abstraction = parts.next().unwrap().parse::<usize>().unwrap();
            assert!(parts.next().is_none());
            assert!(
                buckets
                    .insert(
                        ordinal,
                        RowEntries {
                            transition,
                            abstraction
                        }
                    )
                    .is_none(),
                "duplicate ordinal"
            );
        }
    }
    let ids = if id_field.is_empty() {
        Vec::new()
    } else {
        id_field.split('|').map(str::to_string).collect()
    };
    (buckets, ids)
}

fn verify_full_stats(ids: &[String]) {
    let expected: BTreeSet<&str> = REGISTRATIONS.iter().map(|row| row.id).collect();
    let actual: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    assert_eq!(ids.len(), expected.len(), "duplicate/missing STATS keys");
    assert_eq!(actual, expected, "STATS must be complete for full run");
}

fn assert_child_deadline(result: &ChildResult) {
    assert!(
        result.elapsed <= CHILD_LIMIT,
        "child/capture exceeded 30 second limit"
    );
    assert!(
        result.started.elapsed() <= CHILD_LIMIT,
        "final fixture decision arrived after 30 second deadline"
    );
}

fn assert_selected_bucket(result: &ChildResult, transitions: usize, alpha: usize) {
    assert!(validate_selected_bucket(&result.buckets, &result.tap, transitions, alpha).is_ok());
}

fn validate_selected_bucket(
    buckets: &BTreeMap<usize, RowEntries>,
    tap: &[u8],
    transitions: usize,
    alpha: usize,
) -> Result<(), String> {
    let (_, points) = parse_tap(tap);
    if buckets.keys().any(|ordinal| *ordinal >= points.len()) {
        return Err("counter bucket outside this run's observed TAP roster".to_string());
    }
    let selected = points
        .iter()
        .position(|(_, _, id)| id == CLAIM_ID)
        .ok_or_else(|| "exact claim point absent".to_string())?;
    if buckets.get(&selected)
        != Some(&RowEntries {
            transition: transitions,
            abstraction: alpha,
        })
    {
        return Err("selected ordinal bucket mismatch".to_string());
    }
    Ok(())
}

fn bucket_boundary_controls(result: &ChildResult) {
    let (_, points) = parse_tap(&result.tap);
    let mut extra = result.buckets.clone();
    extra.insert(points.len(), RowEntries::default());
    assert!(validate_selected_bucket(&extra, &result.tap, 1, 1).is_err());

    let selected = points
        .iter()
        .position(|(_, _, id)| id == CLAIM_ID)
        .expect("exact claim point present");
    let mut missing = result.buckets.clone();
    missing.remove(&selected);
    assert!(validate_selected_bucket(&missing, &result.tap, 1, 1).is_err());
}

fn one_transition_accepts(result: &ChildResult) -> bool {
    if result.elapsed > CHILD_LIMIT || result.started.elapsed() > CHILD_LIMIT {
        return false;
    }
    if result.status.code() != Some(0) {
        return false;
    }
    if result.stats_ids.len() != REGISTRATIONS.len() {
        return false;
    }
    let expected: BTreeSet<&str> = REGISTRATIONS.iter().map(|row| row.id).collect();
    let actual: BTreeSet<&str> = result.stats_ids.iter().map(String::as_str).collect();
    if actual != expected {
        return false;
    }
    let Ok((plan, points)) = std::panic::catch_unwind(|| parse_tap(&result.tap)) else {
        return false;
    };
    if plan != expected.len() || points.len() != expected.len() {
        return false;
    }
    if result
        .buckets
        .keys()
        .any(|ordinal| *ordinal >= points.len())
    {
        return false;
    }
    if points
        .iter()
        .enumerate()
        .any(|(index, (number, passed, id))| {
            *number != index + 1 || !*passed || !expected.contains(id.as_str())
        })
    {
        return false;
    }
    if points
        .iter()
        .map(|(_, _, id)| id.as_str())
        .collect::<BTreeSet<_>>()
        .len()
        != expected.len()
    {
        return false;
    }
    let selected = points.iter().position(|(_, _, id)| id == CLAIM_ID);
    let Some(index) = selected else {
        return false;
    };
    points[index].1
        && result.buckets.get(&index)
            == Some(&RowEntries {
                transition: 1,
                abstraction: 1,
            })
}

fn verify_written_manifest(result: &ChildResult) {
    let manifest_path = &result.scratch.manifest;
    let metadata = fs::symlink_metadata(manifest_path).expect("writer created manifest");
    assert!(
        metadata.file_type().is_file() && !metadata.file_type().is_symlink(),
        "manifest must be a new regular file"
    );
    assert!(
        metadata.len() <= MAX_CAPTURE as u64,
        "writer manifest exceeded fixture cap"
    );
    let bytes = fs::read(manifest_path).expect("read real writer manifest");
    let document: Value = serde_json::from_slice(&bytes).expect("real writer JSON");
    assert_eq!(document["schema"], "warrant-test-evidence-v1");
    assert_eq!(document["warrant_version"], "v1");
    assert_eq!(document["module"], harness::MODULE);
    assert_eq!(document["spec"], harness::SPEC_PATH);
    assert_eq!(document["spec_sha256"], harness::SPEC_SHA256);
    assert_eq!(
        document["evidence_seed"],
        harness::EVIDENCE_SEED.to_string()
    );
    let scratch_src = manifest_path
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("src");
    let framed = coding_adventures_test_bootstrap::manifest::source_tree_framing(&scratch_src)
        .expect("source framing");
    assert_eq!(
        document["source_sha256"],
        coding_adventures_sha256::sha256_hex(&framed)
    );
    assert_eq!(
        fs::read(scratch_src.join("lib.rs")).unwrap(),
        include_bytes!("support/d197_single_transition_subject.rs")
    );
    let rows = document["tests"].as_array().expect("manifest tests array");
    assert_eq!(rows.len(), REGISTRATIONS.len());
    let expected: BTreeMap<&str, Registration> =
        REGISTRATIONS.iter().map(|row| (row.id, *row)).collect();
    let mut seen = BTreeSet::new();
    for row in rows {
        let id = row["id"].as_str().expect("test id string");
        assert!(seen.insert(id), "duplicate writer test row {id}");
        let spec = expected.get(id).expect("no unexpected manifest test row");
        assert_eq!(row["kind"], spec.kind);
        assert_eq!(row["op"], spec.op);
        assert_eq!(row["claim"], spec.claim);
        assert_eq!(row["verdict"], "pass");
        if spec.kind != "negctl" {
            assert!(
                row.get("fault").is_none(),
                "positive row must omit fault: {id}"
            );
            assert!(
                row.get("target").is_none(),
                "positive row must omit target: {id}"
            );
        }
        match spec.kind {
            "exhaustive" => {
                assert_eq!(row["cases"], 1);
                assert_eq!(row["discarded"], 1);
            }
            "property" => assert_eq!(row["cases"], 1),
            "fuzz" => assert_eq!(row["iterations"], 8),
            "negctl" => {
                assert_eq!(row["fault"], spec.fault.unwrap());
                assert_eq!(row["target"], spec.target.unwrap());
            }
            other => panic!("unexpected kind {other}"),
        }
    }
    assert_eq!(seen, expected.keys().copied().collect());
}

fn check_exact_id(repo: &Path, result: &ChildResult, expected: &str, should_accept: bool) {
    let scratch = Scratch::new();
    let tap_path = scratch.root.join("fault.tap");
    let stderr_path = scratch.root.join("fault.stderr");
    fs::write(&tap_path, &result.tap).expect("save exact raw TAP bytes");
    fs::write(&stderr_path, &result.stderr).expect("save exact raw child stderr");
    let script = repo.join("code/scripts/warrant_negctl.py");
    let judge = r#"import importlib.util,json,pathlib,sys
path,rc,wanted,tap_path,stderr_path=sys.argv[1:]
spec=importlib.util.spec_from_file_location("d197_warrant_negctl",path)
if spec is None or spec.loader is None: raise ImportError("cannot load repository judge")
module=importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
stdout=pathlib.Path(tap_path).read_bytes().decode("utf-8",errors="replace")
stderr=pathlib.Path(stderr_path).read_bytes().decode("utf-8",errors="replace")
problems=module.judge(int(rc),stdout,stderr,expected_failure_id=wanted)
sys.stdout.write(json.dumps(problems,separators=(",",":")))"#;
    #[cfg(windows)]
    let interpreter = "python";
    #[cfg(not(windows))]
    let interpreter = "python3";
    let started = Instant::now();
    let mut command = Command::new(interpreter);
    command
        .arg("-E")
        .arg("-s")
        .arg("-S")
        .arg("-c")
        .arg(judge)
        .arg(&script)
        .arg(
            result
                .status
                .code()
                .expect("fault child exited normally")
                .to_string(),
        )
        .arg(expected)
        .arg(&tap_path)
        .arg(&stderr_path)
        .current_dir(&scratch.root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command.env_remove("WARRANT_EVIDENCE_FAULT");
    command.env_remove("WARRANT_EVIDENCE_FILTER");
    command.env_remove("WARRANT_EVIDENCE_ATTACK");
    command.env_remove("WARRANT_EVIDENCE_OUT");
    let child = command.spawn().expect("spawn exact-ID checker");
    let captured = collect_bounded(child, started, CHECKER_LIMIT, MAX_CAPTURE, CLEANUP_LIMIT);
    assert!(
        captured.failure.is_none(),
        "judge capture failed: {:?}",
        captured.failure
    );
    assert_eq!(
        captured.status.code(),
        Some(0),
        "pure judge helper failed: {}",
        String::from_utf8_lossy(&captured.stderr)
    );
    assert!(captured.stderr.is_empty(), "pure judge helper wrote stderr");
    let problems: Vec<String> = serde_json::from_slice(&captured.stdout)
        .expect("judge helper emitted one JSON problem list");
    if should_accept {
        assert!(
            problems.is_empty(),
            "right ID was not accepted: {problems:?}"
        );
    } else {
        assert_eq!(
            problems,
            vec![format!(
                "expected exactly one TAP point with description '{expected}', found 0"
            )],
            "wrong-ID case must fail for exactly the requested-ID mismatch"
        );
    }
    assert!(
        started.elapsed() <= CHECKER_LIMIT,
        "judge decision exceeded deadline"
    );
}

fn check_judge_import_failure_is_not_credit() {
    let scratch = Scratch::new();
    let missing_script = scratch.root.join("absent-warrant-negctl.py");
    let tap = scratch.root.join("fault.tap");
    let stderr = scratch.root.join("fault.stderr");
    fs::write(&tap, b"TAP version 14\n1..1\nnot ok 1 - warrant/d197_single_transition/exhaustive/single_transition\n").unwrap();
    fs::write(&stderr, b"").unwrap();
    let judge = "import importlib.util,sys; spec=importlib.util.spec_from_file_location('missing',sys.argv[1]); module=importlib.util.module_from_spec(spec); spec.loader.exec_module(module)";
    #[cfg(windows)]
    let interpreter = "python";
    #[cfg(not(windows))]
    let interpreter = "python3";
    let started = Instant::now();
    let child = Command::new(interpreter)
        .args(["-E", "-s", "-S", "-c", judge])
        .arg(missing_script)
        .current_dir(&scratch.root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn deliberate judge-import failure");
    let captured = collect_bounded(child, started, CHECKER_LIMIT, MAX_CAPTURE, CLEANUP_LIMIT);
    assert!(captured.failure.is_none());
    assert_ne!(captured.status.code(), Some(0));
    assert!(
        captured.stdout.is_empty(),
        "failed import emitted no judge protocol"
    );
    assert!(!started.elapsed().gt(&CHECKER_LIMIT));
}

struct ErrorReader;

impl Read for ErrorReader {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("injected D197 reader error"))
    }
}

fn reader_error_control() {
    let exceeded = Arc::new(AtomicBool::new(false));
    let read_failed = Arc::new(AtomicBool::new(false));
    let reader = drain(
        ErrorReader,
        8,
        Arc::clone(&exceeded),
        Arc::clone(&read_failed),
    );
    let result = reader
        .result
        .recv_timeout(Duration::from_secs(1))
        .expect("injected reader returns promptly");
    reader.thread.join().expect("injected reader thread joins");
    assert!(read_failed.load(Ordering::Acquire));
    assert_eq!(
        result.read_error.as_deref(),
        Some("injected D197 reader error")
    );
    assert!(!result.over_limit);
}

fn tap_parser_rejects_bare_point() {
    assert!(is_bare_tap_point("ok"));
    assert!(is_bare_tap_point("not ok"));
    assert!(!is_bare_tap_point("not ok 1 - expected"));
}

fn is_bare_tap_point(line: &str) -> bool {
    line == "ok" || line == "not ok"
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("repository root")
        .to_path_buf()
}
