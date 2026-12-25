//! The runner against real child processes: the four basic outcomes, each
//! injected fault, and the depth property (TF02 section 6).
//!
//! This binary is both sides. As the parent it runs the tests below; when the
//! runner starts it again, `child_entry` runs one of the `CASES`.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use coding_adventures_test_bootstrap::pbt::{check_property, gen_bounded_int, PbtOptions};
use coding_adventures_test_bootstrap::verdict::Verdict;
use isolated_run::{Abort, AbortReason, Case, Limits, Outcome, Report, Runner, Termination};

const ENTRY: &str = "child_entry";

// ---------------------------------------------------------------- the cases

/// Recursion with a frame the optimiser cannot remove: each level keeps 512
/// bytes alive across the call.
#[inline(never)]
fn recurse(depth: u64) -> u64 {
    let frame = std::hint::black_box([1_u8; 512]);
    if depth == 0 {
        0
    } else {
        recurse(depth - 1) + u64::from(std::hint::black_box(&frame)[7])
    }
}

fn depth(input: &str) -> Result<String, String> {
    let depth: u64 = input.parse().map_err(|_| "not a number".to_string())?;
    Ok(recurse(depth).to_string())
}

fn echo(input: &str) -> Result<String, String> {
    Ok(input.to_string())
}

fn refuse(input: &str) -> Result<String, String> {
    Err(format!("too deep: {input}"))
}

fn boom(_: &str) -> Result<String, String> {
    panic!("boom at depth 3")
}

fn forever(_: &str) -> Result<String, String> {
    loop {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn exit_with(input: &str) -> Result<String, String> {
    std::process::exit(input.parse().unwrap_or(2))
}

fn abort(_: &str) -> Result<String, String> {
    std::process::abort()
}

fn kill_self(signal: &str) -> Result<String, String> {
    let pid = std::process::id().to_string();
    let sent = Command::new("kill").args([signal, &pid]).status();
    std::thread::sleep(Duration::from_secs(30));
    Err(format!("survived: {sent:?}"))
}

fn flood(_: &str) -> Result<String, String> {
    let block = [b'x'; 4096];
    let mut out = std::io::stdout();
    while out.write_all(&block).is_ok() {}
    Ok("the pipe closed".into())
}

fn big_result(_: &str) -> Result<String, String> {
    Ok("x".repeat(70_000))
}

/// The nonce of the run in progress, as a hostile case could read it.
fn my_nonce() -> String {
    let request = std::env::var("ISOLATED_RUN_REQUEST").unwrap_or_default();
    request.split(' ').nth(1).unwrap_or_default().to_string()
}

/// Print whatever `shape` says, pretending to be the runner's child code.
fn forge(shape: &str) -> Result<String, String> {
    let nonce = my_nonce();
    let mut out = std::io::stdout();
    let written = match shape {
        "noise" => writeln!(out, "\0\u{fffd}\nISOLATED-RUN/1 wrong ok 00\ngarbage"),
        "then-return" => writeln!(out, "\nISOLATED-RUN/1 {nonce} ok 6c6965"),
        "then-exit" => writeln!(out, "\nISOLATED-RUN/1 {nonce} ok 6c6965")
            .and_then(|()| out.flush())
            .map(|()| std::process::exit(3)),
        "then-pass" => writeln!(out, "\nISOLATED-RUN/1 {nonce} ok 6c6965")
            .and_then(|()| out.flush())
            .map(|()| std::process::exit(0)),
        "half-line" => write!(out, "\nISOLATED-RUN/1 {nonce} ok 6c")
            .and_then(|()| out.flush())
            .map(|()| std::process::exit(0)),
        _ => writeln!(out, "\nISOLATED-RUN/1 {nonce} ok zz")
            .and_then(|()| out.flush())
            .map(|()| std::process::exit(0)),
    };
    written.map_err(|e| e.to_string())?;
    Ok("truth".into())
}

/// Leave a process behind that keeps the output pipe open.
fn grandchild(_: &str) -> Result<String, String> {
    Command::new("sleep")
        .arg("5")
        .stdin(Stdio::null())
        .spawn()
        .map(|_| "left one behind".into())
        .map_err(|e| e.to_string())
}

/// Exit cleanly at once, leaving a process that writes the record later.
fn late_record(_: &str) -> Result<String, String> {
    let script = format!(
        "sleep 1; printf '\\nISOLATED-RUN/1 {} ok 6c617465\\n'",
        my_nonce()
    );
    Command::new("sh")
        .args(["-c", &script])
        .env_remove("ISOLATED_RUN_REQUEST")
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    std::process::exit(0)
}

/// Start this test binary again with the same arguments and the inherited
/// request, as a careless case might. The guard variable stops a chain should
/// the runner's own protection ever break.
fn reexec(_: &str) -> Result<String, String> {
    if std::env::var_os("REEXEC_GUARD").is_some() {
        return Ok("ran a second time".into());
    }
    let status = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .args(std::env::args_os().skip(1))
        .env("REEXEC_GUARD", "1")
        .stderr(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    Ok(format!("second process exited {:?}", status.code()))
}

/// Use the runner from inside a case.
fn nested(_: &str) -> Result<String, String> {
    Ok(format!("{:?}", outcome("echo", "inner")))
}

const CASES: &[Case] = &[
    Case::new("late-record", late_record),
    Case::new("reexec", reexec),
    Case::new("nested", nested),
    Case::new("depth", depth),
    Case::new("echo", echo),
    Case::new("refuse", refuse),
    Case::new("boom", boom),
    Case::new("forever", forever),
    Case::new("exit", exit_with),
    Case::new("abort", abort),
    Case::new("kill-self", kill_self),
    Case::new("flood", flood),
    Case::new("big-result", big_result),
    Case::new("forge", forge),
    Case::new("grandchild", grandchild),
];

#[test]
fn child_entry() {
    isolated_run::child_entry(CASES);
}

// --------------------------------------------------------------- the parent

fn runner() -> Runner {
    Runner::for_test(ENTRY).expect("current_exe")
}

fn run(case: &str, input: &str) -> Report {
    runner().run(case, input, &Limits::default())
}

fn outcome(case: &str, input: &str) -> Outcome {
    run(case, input).outcome
}

#[track_caller]
fn assert_aborted(case: &str, input: &str, reason: AbortReason) -> Abort {
    match outcome(case, input) {
        Outcome::Aborted(abort) if abort.reason == reason => abort,
        other => panic!("{case} {input:?}: expected Aborted({reason:?}), got {other:?}"),
    }
}

#[test]
fn a_normal_case_is_ok_and_a_reported_error_is_typed() {
    let odd = "line one\nline two \u{1F600} \" ' \\";
    assert_eq!(outcome("echo", odd), Outcome::Ok(odd.into()));
    let full = "y".repeat(isolated_run::MAX_INPUT);
    assert_eq!(outcome("echo", &full), Outcome::Ok(full.clone()));
    assert_eq!(
        outcome("refuse", "9"),
        Outcome::TypedErr("too deep: 9".into())
    );
    runner().assert_contained("echo", "x", &Limits::default());
    runner().assert_contained("refuse", "x", &Limits::default());
}

#[test]
fn unbounded_recursion_is_aborted_and_this_binary_survives() {
    let abort = assert_aborted("depth", &u64::MAX.to_string(), AbortReason::Died);
    #[cfg(unix)]
    assert!(matches!(abort.end, Termination::Signal(_)), "{abort:?}");
    #[cfg(not(unix))]
    assert!(
        matches!(abort.end, Termination::Code(c) if c != 0),
        "{abort:?}"
    );
}

#[test]
#[should_panic(expected = "expected Ok or TypedErr, got Aborted")]
fn the_helper_fails_a_test_on_stack_overflow() {
    runner().assert_contained("depth", &u64::MAX.to_string(), &Limits::default());
}

#[test]
fn an_endless_case_times_out_and_leaves_no_process() {
    let limits = Limits {
        timeout: Duration::from_millis(500),
        ..Limits::default()
    };
    let started = Instant::now();
    let report = runner().run("forever", "", &limits);
    assert_eq!(report.outcome, Outcome::TimedOut);
    assert!(started.elapsed() < Duration::from_secs(5));
    let pid = report.child_pid.expect("a child was started");
    assert!(report.reaped);
    // Reaped, so not even a zombie remains.
    if cfg!(target_os = "linux") {
        assert!(
            !Path::new(&format!("/proc/{pid}")).exists(),
            "child {pid} is still there"
        );
    }
}

#[test]
fn a_panic_is_reported_with_its_message() {
    assert_eq!(
        outcome("boom", ""),
        Outcome::Panicked("boom at depth 3".into())
    );
}

#[test]
fn a_child_that_cannot_start_is_a_launch_failure() {
    let not_executable = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    for program in ["/no/such/program", not_executable] {
        let report = Runner::new(program, vec![]).run("echo", "", &Limits::default());
        assert!(
            matches!(report.outcome, Outcome::LaunchFailed(_)),
            "{report:?}"
        );
        assert_eq!(report.child_pid, None);
    }
}

/// The typo cases: a wrong case name, entry name or limit never passes.
#[test]
fn a_typo_is_never_a_pass() {
    assert!(matches!(outcome("ecoh", ""), Outcome::LaunchFailed(_)));
    let wrong_entry = Runner::for_test("child_entyr").unwrap();
    let report = wrong_entry.run("echo", "", &Limits::default());
    assert!(
        matches!(
            report.outcome,
            Outcome::Aborted(Abort {
                reason: AbortReason::NoRecord,
                ..
            })
        ),
        "{report:?}"
    );
    let no_stack = Limits {
        stack_bytes: 0,
        ..Limits::default()
    };
    assert!(matches!(
        runner().run("echo", "", &no_stack).outcome,
        Outcome::LaunchFailed(_)
    ));
    let too_long = "x".repeat(isolated_run::MAX_INPUT + 1);
    assert!(matches!(
        outcome("echo", &too_long),
        Outcome::LaunchFailed(_)
    ));
}

#[test]
fn leaving_without_a_record_is_never_a_pass() {
    let silent = assert_aborted("exit", "0", AbortReason::NoRecord);
    assert_eq!(silent.end, Termination::Code(0));
    let failed = assert_aborted("exit", "3", AbortReason::Died);
    assert_eq!(failed.end, Termination::Code(3));
    assert_aborted("abort", "", AbortReason::Died);
}

#[cfg(unix)]
#[test]
fn death_by_another_signal_is_reported_as_that_signal() {
    for (name, number) in [("-KILL", 9), ("-TERM", 15)] {
        let abort = assert_aborted("kill-self", name, AbortReason::Died);
        assert_eq!(abort.end, Termination::Signal(number));
    }
}

#[test]
fn garbage_forged_and_truncated_output_is_never_taken_as_a_verdict() {
    // Noise without this run's nonce is ignored; the true record wins.
    assert_eq!(outcome("forge", "noise"), Outcome::Ok("truth".into()));
    // A second record, a half record and a malformed one are all refused.
    assert_aborted("forge", "then-return", AbortReason::BadRecord);
    assert_aborted("forge", "half-line", AbortReason::BadRecord);
    assert_aborted("forge", "bad-hex", AbortReason::BadRecord);
    // A perfect "ok" record followed by a failing exit is still a failure.
    assert_aborted("forge", "then-exit", AbortReason::Died);
}

#[test]
fn oversized_output_is_bounded_and_typed() {
    assert_aborted("big-result", "", AbortReason::ResultTooBig);
    let started = Instant::now();
    assert_aborted("flood", "", AbortReason::OutputFlood);
    assert!(started.elapsed() < Duration::from_secs(8));
}

#[cfg(unix)]
#[test]
fn a_grandchild_holding_the_pipe_does_not_hang_the_parent() {
    let started = Instant::now();
    assert_eq!(
        outcome("grandchild", ""),
        Outcome::Ok("left one behind".into())
    );
    assert!(started.elapsed() < Duration::from_secs(4));
}

// ------------------------------------------------- limits and re-entry

/// KNOWN LIMIT, not a feature: the case shares a process with the request, so
/// a complete record it writes itself, followed by exit 0, is believed.
#[test]
fn known_limit_a_case_can_forge_its_own_pass() {
    assert_eq!(outcome("forge", "then-pass"), Outcome::Ok("lie".into()));
}

#[cfg(unix)]
#[test]
fn a_record_that_arrives_after_the_grace_period_is_still_read() {
    assert_eq!(outcome("late-record", ""), Outcome::Ok("late".into()));
}

/// Unix only: elsewhere the child cannot tell who started it (TF02 section 5).
#[cfg(unix)]
#[test]
fn a_case_that_reexecutes_the_binary_does_not_start_a_chain() {
    assert_eq!(
        outcome("reexec", ""),
        Outcome::Ok("second process exited Some(101)".into())
    );
}

#[test]
fn a_case_may_not_start_a_run_of_its_own() {
    let Outcome::Ok(inner) = outcome("nested", "") else {
        panic!("the outer run failed");
    };
    assert!(inner.starts_with("LaunchFailed"), "{inner}");
}

#[test]
fn an_entry_name_that_looks_like_an_option_is_refused() {
    for entry in ["--list", "-q"] {
        let report = Runner::for_test(entry)
            .unwrap()
            .run("echo", "", &Limits::default());
        assert!(
            matches!(report.outcome, Outcome::LaunchFailed(_)),
            "{report:?}"
        );
        assert_eq!(report.child_pid, None);
    }
}

// ------------------------------------------- the child, started by hand

fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

/// Start the child without the runner, with the TF02 request written here.
fn by_hand(case: &str, watchdog_ms: u64, args_in_request: &[&str]) -> std::process::ExitStatus {
    let request = format!(
        "1 n {} {watchdog_ms} 1 {} {}  {}",
        1 << 20,
        std::process::id(),
        hex(case),
        hex(&args_in_request.join("\0"))
    );
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", ENTRY])
        .env("ISOLATED_RUN_REQUEST", request)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap()
}

/// If the parent dies, nobody kills the child: its own watchdog must.
#[test]
fn an_orphaned_child_stops_itself() {
    let started = Instant::now();
    let status = by_hand("forever", 300, &["--exact", ENTRY]);
    assert_eq!(status.code(), Some(124));
    assert!(started.elapsed() < Duration::from_secs(10));
}

/// A stale exported variable must fail the run loudly, not turn it into a
/// quiet exit 0.
#[test]
fn a_request_for_another_process_is_refused_loudly() {
    let status = by_hand("echo", 1000, &["--exact", "something_else"]);
    assert_eq!(status.code(), Some(101));
}

// ---------------------------------------------------------------- property

fn on_stack(stack_bytes: usize, depth: u64) -> Outcome {
    let limits = Limits {
        stack_bytes,
        timeout: Duration::from_secs(30),
        ..Limits::default()
    };
    runner().run("depth", &depth.to_string(), &limits).outcome
}

/// Deepest recursion that still returns `Ok` on this build, by bisection.
/// Frame sizes differ between debug, release and coverage builds, so the
/// threshold is measured, not assumed.
fn measured_depth(stack_bytes: usize) -> u64 {
    let (mut good, mut bad) = (0_u64, stack_bytes as u64 / 256);
    while bad - good > 8 {
        let mid = (good + bad) / 2;
        match on_stack(stack_bytes, mid) {
            Outcome::Ok(_) => good = mid,
            Outcome::Aborted(_) => bad = mid,
            other => panic!("depth {mid}: {other:?}"),
        }
    }
    good
}

/// For any stack size and depth: `Ok` comfortably below the measured
/// threshold, `Aborted` comfortably above it, and never anything else.
#[test]
fn stack_size_and_depth_decide_ok_or_aborted() {
    const SMALL: usize = 512 << 10;
    const LARGE: usize = 2 << 20;
    let (small, large) = (measured_depth(SMALL), measured_depth(LARGE));
    assert!(
        large > 2 * small,
        "the stack size changes nothing: {small} {large}"
    );
    let per_byte = (large - small) as f64 / (LARGE - SMALL) as f64;
    let at_zero = small as f64 - per_byte * SMALL as f64;

    let options = PbtOptions {
        num_tests: 48,
        max_retries: 1,
        max_shrink_steps: 0,
        is_ci: false,
    };
    let verdict = check_property(
        0x7F02,
        &options,
        |rng| {
            let stack = gen_bounded_int(rng, 256 << 10, 4 << 20) as usize;
            // Percent of the threshold, keeping clear of the threshold itself.
            let below = gen_bounded_int(rng, 0, 1) == 0;
            let percent = if below {
                gen_bounded_int(rng, 0, 85)
            } else {
                gen_bounded_int(rng, 115, 400)
            };
            Ok((stack, percent as u64))
        },
        |&(stack, percent)| {
            let threshold = at_zero + per_byte * stack as f64;
            let depth = (threshold * percent as f64 / 100.0) as u64;
            match on_stack(stack, depth) {
                Outcome::Ok(out) => percent < 100 && out == depth.to_string(),
                Outcome::Aborted(abort) => percent > 100 && abort.reason == AbortReason::Died,
                _ => false,
            }
        },
        |value, _| (value, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}
