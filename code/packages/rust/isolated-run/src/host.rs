//! # The parent side: start, watch, read, kill
//!
//! This is the only module that touches a process or a clock. Its rules:
//!
//! - it never blocks on the child: the pipe is read on its own thread, and the
//!   child is polled with `try_wait` against a deadline;
//! - it keeps at most `output_cap` bytes of what the child wrote;
//! - it never waits more than [`GRACE`] for something that may not happen (end
//!   of file while a grandchild holds the pipe; reaping a killed child).

use std::env::VarError;
use std::io::Read;
use std::process::{Child, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::child::{Request, MAX_ARGS, MAX_DEPTH, MAX_INPUT, MAX_NAME, REQUEST_VAR};
use crate::record::{classify, scan, Observed, Scan};
use crate::{Limits, Outcome, Report, Runner, Termination};

/// How long to wait for a pipe to close, or a killed child to be reaped.
const GRACE: Duration = Duration::from_millis(500);
/// Largest stack a request may ask for.
const MAX_STACK: usize = 1 << 30;
/// Largest output cap a caller may ask for.
const MAX_OUTPUT_CAP: usize = 64 << 20;
/// Longest wall-clock limit: a test that needs more is not a test.
const MAX_TIMEOUT: Duration = Duration::from_secs(3600);

/// What the reader thread has seen so far.
#[derive(Debug, Default)]
pub(crate) struct Pipe {
    pub(crate) bytes: Vec<u8>,
    pub(crate) flooded: bool,
    pub(crate) failed: bool,
    pub(crate) done: bool,
}

fn lock(pipe: &Mutex<Pipe>) -> MutexGuard<'_, Pipe> {
    pipe.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Read `source` to its end, keeping no more than `cap` bytes.
///
/// On a flood it stops reading and returns, which drops the pipe: a process
/// still writing then gets an error instead of filling our memory.
pub(crate) fn drain(mut source: impl Read, cap: usize, pipe: &Mutex<Pipe>) {
    let mut chunk = [0_u8; 8192];
    loop {
        let read = source.read(&mut chunk);
        let mut seen = lock(pipe);
        match read {
            Ok(0) => break,
            Ok(n) if seen.bytes.len() + n <= cap => seen.bytes.extend_from_slice(&chunk[..n]),
            Ok(_) => {
                seen.flooded = true;
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => {
                seen.failed = true;
                break;
            }
        }
    }
    lock(pipe).done = true;
}

fn check(limits: &Limits, case: &str, input: &str, args: &str) -> Result<(), &'static str> {
    if limits.stack_bytes == 0 || limits.stack_bytes > MAX_STACK {
        Err("stack size must be between 1 byte and 1 GiB")
    } else if limits.timeout.is_zero() || limits.timeout > MAX_TIMEOUT {
        Err("timeout must be above zero and at most one hour")
    } else if limits.output_cap == 0 || limits.output_cap > MAX_OUTPUT_CAP {
        Err("output cap must be between 1 byte and 64 MiB")
    } else if case.len() > MAX_NAME {
        Err("case name is too long")
    } else if input.len() > MAX_INPUT {
        Err("case input is too long")
    } else if args.len() > MAX_ARGS {
        Err("argument list is too long")
    } else {
        Ok(())
    }
}

/// The depth of a new run, given the request this process itself was started
/// with, if any. `None` refuses: too deep, or a request we cannot read.
fn next_depth(inherited: Option<&str>) -> Option<u32> {
    let depth = match inherited {
        None => 0,
        Some(value) => Request::parse(value)?.depth,
    };
    depth.checked_add(1).filter(|&next| next <= MAX_DEPTH)
}

/// Wait for end of file from a child that has already ended.
///
/// Normally it is immediate. If something else still holds the pipe, stop at
/// `grace` once a record is in hand; without one, keep listening until
/// `patient`, so a slow delivery is not mistaken for no record.
fn await_eof(pipe: &Mutex<Pipe>, run_marker: &str, grace: Instant, patient: Instant) {
    let (mut looked_at, mut recorded) = (0, false);
    loop {
        {
            let seen = lock(pipe);
            if seen.done {
                return;
            }
            if seen.bytes.len() != looked_at {
                looked_at = seen.bytes.len();
                recorded = matches!(scan(run_marker, &seen.bytes), Scan::Record(..));
            }
        }
        if Instant::now() >= if recorded { grace } else { patient } {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// A value that differs between runs, so that a case printing an old record
/// cannot be mistaken for this run's. It is not a secret.
fn nonce() -> String {
    static RUNS: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let run = RUNS.fetch_add(1, Ordering::Relaxed);
    format!("{}x{run}x{nanos}", std::process::id())
}

fn termination(status: ExitStatus) -> Termination {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return Termination::Signal(signal);
    }
    status
        .code()
        .map_or(Termination::Unknown, Termination::Code)
}

/// Poll until the child has exited or `deadline` passes, backing off from
/// 100 microseconds to 10 milliseconds.
fn wait_until(child: &mut Child, deadline: Instant, stop: impl Fn() -> bool) -> Option<ExitStatus> {
    let mut pause = Duration::from_micros(100);
    loop {
        // An error from `try_wait` is treated like "still running": the
        // deadline bounds it, and the kill that follows cleans up.
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status);
        }
        if stop() || Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(10));
    }
}

fn failed(reason: String, child_pid: Option<u32>) -> Report {
    Report {
        outcome: Outcome::LaunchFailed(reason),
        child_pid,
        reaped: true,
    }
}

pub(crate) fn run(runner: &Runner, case: &str, input: &str, limits: &Limits) -> Report {
    if let Some(reason) = runner.refused {
        return failed(reason.into(), None);
    }
    let depth = match std::env::var(REQUEST_VAR) {
        Ok(value) => next_depth(Some(&value)),
        Err(VarError::NotPresent) => next_depth(None),
        Err(VarError::NotUnicode(_)) => None,
    };
    let Some(depth) = depth else {
        return failed("a case may not start a run of its own".into(), None);
    };
    let args = runner.args.join("\0");
    if let Err(reason) = check(limits, case, input, &args) {
        return failed(reason.into(), None);
    }
    let request = Request {
        nonce: nonce(),
        stack_bytes: limits.stack_bytes,
        // Comfortably after the parent's own limit.
        watchdog_ms: (limits.timeout * 2 + Duration::from_secs(5)).as_millis() as u64,
        depth,
        runner: std::process::id(),
        case: case.into(),
        input: input.into(),
        args,
    };
    let spawned = std::process::Command::new(&runner.program)
        .args(&runner.args)
        .env(REQUEST_VAR, request.encode())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => return failed(format!("could not start the child: {error}"), None),
    };
    let deadline = Instant::now() + limits.timeout;
    let pid = Some(child.id());
    let pipe = Arc::new(Mutex::new(Pipe::default()));
    let reader = child.stdout.take().and_then(|stdout| {
        let pipe = Arc::clone(&pipe);
        let cap = limits.output_cap;
        std::thread::Builder::new()
            .name("isolated-run-reader".into())
            .spawn(move || drain(stdout, cap, &pipe))
            .ok()
    });
    if reader.is_none() {
        let _ = child.kill();
        let reaped = wait_until(&mut child, Instant::now() + GRACE, || false).is_some();
        return Report {
            reaped,
            ..failed("could not read the child's output".into(), pid)
        };
    }

    let mut status = wait_until(&mut child, deadline, || lock(&pipe).flooded);
    let timed_out = status.is_none() && !lock(&pipe).flooded;
    if status.is_none() {
        // Overran or flooded. Kill, then reap so no zombie is left behind.
        let _ = child.kill();
        status = wait_until(&mut child, Instant::now() + GRACE, || false);
    }

    // The child is gone, or would not go; collect what it wrote.
    let grace = Instant::now() + GRACE;
    let clean = !timed_out && status.is_some_and(|s| s.code() == Some(0));
    let patient = if clean { grace.max(deadline) } else { grace };
    await_eof(&pipe, &request.nonce, grace, patient);
    if status.is_none() {
        // One last look for a kill that took longer than the grace period.
        status = child.try_wait().ok().flatten();
    }
    let seen = lock(&pipe);
    Report {
        outcome: classify(Observed {
            end: status.map_or(Termination::Unknown, termination),
            timed_out,
            flooded: seen.flooded,
            read_failed: seen.failed,
            scan: scan(&request.nonce, &seen.bytes),
        }),
        child_pid: pid,
        reaped: status.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coding_adventures_test_bootstrap::counting_alloc::measure;

    fn drained(source: impl Read, cap: usize) -> Pipe {
        let pipe = Mutex::new(Pipe::default());
        drain(source, cap, &pipe);
        pipe.into_inner().unwrap()
    }

    /// Fault plan for the pipe: an interrupt, some bytes, then a hard error.
    struct Faulty(u8);
    impl Read for Faulty {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            self.0 += 1;
            match self.0 {
                1 => Err(std::io::ErrorKind::Interrupted.into()),
                2 => {
                    buffer[0] = b'x';
                    Ok(1)
                }
                _ => Err(std::io::ErrorKind::Other.into()),
            }
        }
    }

    #[test]
    fn an_io_error_mid_read_is_recorded_not_lost() {
        let pipe = drained(Faulty(0), 10);
        assert_eq!(pipe.bytes, b"x");
        assert!(pipe.failed && pipe.done && !pipe.flooded);
    }

    #[test]
    fn the_reader_keeps_no_more_than_the_cap() {
        let exact = drained(&b"abcd"[..], 4);
        assert!(!exact.flooded && exact.bytes == b"abcd");
        let endless = drained(std::io::repeat(b'x'), 100_000);
        assert!(endless.flooded && endless.done && endless.bytes.len() <= 100_000);
    }

    /// An endless writer costs a bounded amount of heap. All allocation is
    /// counted, so this total is at least the peak.
    #[test]
    fn an_endless_child_cannot_exhaust_the_parent() {
        const CAP: usize = 1 << 20;
        let (pipe, heap) = measure(|| drained(std::io::repeat(b'x'), CAP));
        let heap = heap.expect("the counting allocator is installed");
        assert!(pipe.flooded);
        assert!(heap.bytes_allocated <= 4 * CAP as u64, "{heap:?}");
    }

    #[test]
    fn limits_out_of_range_are_refused() {
        let good = Limits::default();
        assert_eq!(check(&good, "c", "i", "a"), Ok(()));
        let long = "x".repeat(MAX_INPUT + 1);
        for bad in [
            Limits {
                stack_bytes: 0,
                ..good
            },
            Limits {
                stack_bytes: MAX_STACK + 1,
                ..good
            },
            Limits {
                timeout: Duration::ZERO,
                ..good
            },
            Limits {
                timeout: Duration::MAX,
                ..good
            },
            Limits {
                output_cap: 0,
                ..good
            },
            Limits {
                output_cap: usize::MAX,
                ..good
            },
        ] {
            assert!(check(&bad, "c", "i", "a").is_err(), "{bad:?}");
        }
        assert!(check(&good, &long, "i", "a").is_err());
        assert!(check(&good, "c", &long, "a").is_err());
        assert!(check(&good, "c", "i", &long).is_err());
    }

    #[test]
    fn depth_is_one_at_the_top_and_nothing_may_nest_below_it() {
        let request = |depth| Request {
            nonce: "n".into(),
            stack_bytes: 1,
            watchdog_ms: 1,
            depth,
            runner: 1,
            case: String::new(),
            input: String::new(),
            args: String::new(),
        };
        assert_eq!(next_depth(None), Some(1));
        assert_eq!(next_depth(Some(&request(0).encode())), Some(1));
        for bad in [
            request(1).encode(),
            request(u32::MAX).encode(),
            "junk".into(),
        ] {
            assert_eq!(next_depth(Some(&bad)), None, "{bad}");
        }
    }

    /// With a record in hand, a pipe that stays open costs only the grace.
    #[test]
    fn waiting_for_end_of_file_is_patient_only_without_a_record() {
        let record = format!(
            "{}\n",
            crate::record::encode("n", crate::record::Kind::Ok, "")
        );
        for (bytes, at_least, under) in [(record.into_bytes(), 0, 2), (Vec::new(), 3, 30)] {
            let pipe = Mutex::new(Pipe {
                bytes,
                ..Pipe::default()
            });
            let started = Instant::now();
            await_eof(&pipe, "n", started, started + Duration::from_secs(3));
            let waited = started.elapsed();
            assert!(waited >= Duration::from_secs(at_least), "{waited:?}");
            assert!(waited < Duration::from_secs(under), "{waited:?}");
        }
    }

    #[test]
    fn nonces_differ() {
        assert_ne!(nonce(), nonce());
    }
}
