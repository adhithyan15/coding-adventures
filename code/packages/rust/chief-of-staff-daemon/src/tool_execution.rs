//! # Running a tool call against its deadline
//!
//! D18S P2.6d-4, "Tool deadlines" (#22545).
//!
//! A tool handler is an ordinary synchronous function. Nothing in Rust can
//! stop one from outside: a thread cannot be killed safely. So a handler that
//! hangs would hang whoever called it, and here that is a host's dispatch
//! worker.
//!
//! The answer is to never call a handler on the caller's own thread:
//!
//! ```text
//!   dispatch worker                         tool worker (one of N)
//!   ───────────────                         ──────────────────────
//!   deadline = requested_at + timeout
//!   start(job) ─────────────────────────▶   run the handler (it sees
//!   wait, at most `timeout`                 deadline_at in its context)
//!        ◀──────────────────────────────    free the slot, send the result
//!
//!   ...or the wait runs out:
//!   answer ToolTimeout                      still running; its result goes
//!                                           to a closed channel and is
//!                                           dropped
//! ```
//!
//! Two bounds hold together. The caller waits no longer than the tool's
//! timeout, and there are never more than `N` handlers running. When all `N`
//! are busy a new call is refused at once: it is not queued, and no thread is
//! added. An analogy: a counter with `N` clerks and no waiting room.
//!
//! What a timeout does **not** mean is that nothing happened. The handler was
//! not stopped, so a call with side effects may still complete after its
//! `ToolTimeout`. The message says so.

use std::io;
use std::num::NonZeroUsize;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use chief_of_staff_host_control_protocol::DataPlaneFailure;
use chief_of_staff_tool_api::{
    ToolCallError, ToolDefinition, ToolErrorKind, ToolInvocationRequest, ToolResult,
};
use coding_adventures_json_value::JsonValue;

/// The timeout of a tool that declares none.
///
/// Every tool the daemon offers today declares one: the smart-home tools 5 to
/// 30 s, `vault.request_lease` 30 s, `net.fetch` 45 s. This is the backstop
/// for one that is added without it. It is above the longest of those, so no
/// call that is legitimate today comes near it, and short enough that a hung
/// handler still gives its host back within a minute.
pub(crate) const DEFAULT_TOOL_TIMEOUT_SECONDS: u32 = 60;

/// How long one call of `definition` may take.
pub(crate) fn effective_timeout(definition: &ToolDefinition) -> Duration {
    Duration::from_secs(u64::from(
        definition
            .timeout_seconds
            .unwrap_or(DEFAULT_TOOL_TIMEOUT_SECONDS),
    ))
}

/// The `deadline_at` of a call of `definition` made at `requested_at`, both in
/// Unix milliseconds.
pub(crate) fn deadline_at(requested_at: u64, definition: &ToolDefinition) -> u64 {
    let timeout_ms = u64::try_from(effective_timeout(definition).as_millis()).unwrap_or(u64::MAX);
    requested_at.saturating_add(timeout_ms)
}

/// What a finished job leaves to be done once its worker is free again: hand
/// the answer over. Running it after the slot is released means a caller who
/// has its answer can immediately make the next call.
pub(crate) type Delivery = Box<dyn FnOnce() + Send>;

/// One piece of work for a worker.
pub(crate) type Job = Box<dyn FnOnce() -> Delivery + Send>;

/// Every worker is busy, so the job was not accepted and will never run.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NoFreeWorker;

/// Somewhere to run a job other than the caller's thread.
pub(crate) trait ToolWorkers: Send + Sync {
    /// Start `job` on a free worker, or refuse it. Never blocks, never queues
    /// behind a running job.
    fn start(&self, job: Job) -> Result<(), NoFreeWorker>;
}

/// A fixed set of threads.
///
/// `idle` counts the workers not spoken for. [`ToolWorkers::start`] takes one
/// before it sends, so the channel never holds a job that has no worker coming
/// for it.
///
/// Dropping the pool closes the channel, which ends every idle worker. It does
/// not join them: a worker stuck in a hung handler must not stop the daemon
/// shutting down.
pub(crate) struct BoundedToolWorkers {
    jobs: mpsc::Sender<Job>,
    idle: Arc<AtomicUsize>,
}

impl BoundedToolWorkers {
    /// Start `size` workers. This is the one place the daemon creates threads
    /// for tools.
    pub(crate) fn spawn(size: NonZeroUsize) -> io::Result<Self> {
        let (jobs, queue) = mpsc::channel::<Job>();
        let queue = Arc::new(Mutex::new(queue));
        let idle = Arc::new(AtomicUsize::new(size.get()));
        for index in 0..size.get() {
            let queue = Arc::clone(&queue);
            let idle = Arc::clone(&idle);
            thread::Builder::new()
                .name(format!("chief-tool-{index}"))
                .spawn(move || loop {
                    // The lock covers the wait for a job, not the job.
                    let job = match queue.lock() {
                        Ok(queue) => queue.recv(),
                        Err(_) => return,
                    };
                    let Ok(job) = job else { return };
                    // A panic must not cost the pool a worker.
                    let delivery = catch_unwind(AssertUnwindSafe(job));
                    idle.fetch_add(1, Ordering::SeqCst);
                    // The delivery only hands the outcome to a channel, but
                    // it runs after `idle` was given back, so a panic here
                    // must not end the thread the pool still counts.
                    if let Ok(delivery) = delivery {
                        let _ = catch_unwind(AssertUnwindSafe(delivery));
                    }
                })?;
        }
        Ok(Self { jobs, idle })
    }
}

impl ToolWorkers for BoundedToolWorkers {
    fn start(&self, job: Job) -> Result<(), NoFreeWorker> {
        // Hand-written CAS loop, not `fetch_update`: Rust 1.100 CI rejects
        // the deprecated name under `-D warnings`, and `try_update` does not
        // exist on 1.97 (see lesson atomicu64-fetch-update-is-deprecated-on-
        // the-ci-toolchain-and-try-update).
        let mut idle = self.idle.load(Ordering::SeqCst);
        loop {
            let Some(taken) = idle.checked_sub(1) else {
                return Err(NoFreeWorker);
            };
            match self
                .idle
                .compare_exchange_weak(idle, taken, Ordering::SeqCst, Ordering::SeqCst)
            {
                Ok(_) => break,
                Err(seen) => idle = seen,
            }
        }
        self.jobs.send(job).map_err(|_| {
            self.idle.fetch_add(1, Ordering::SeqCst);
            NoFreeWorker
        })
    }
}

/// Run `call`, which carries out `request`, and wait for it no later than the
/// request's deadline.
///
/// The wait is `deadline_at - requested_at`, the same two numbers the handler
/// is shown, measured on the standard library's monotonic timer.
///
/// - Finished in time: the result, unchanged.
/// - Not finished: a `ToolTimeout` result. `call` runs on; what it returns is
///   dropped.
/// - No free worker: a `ToolConflict` result, the kind `vault-dispatch`
///   already uses for "a bounded resource is full". `call` never runs. It is
///   deliberately not `ToolTimeout`, which would leave the model unsure
///   whether the call had happened.
/// - A panic in `call`: [`DataPlaneFailure::Internal`].
pub(crate) fn run_until_deadline(
    workers: &dyn ToolWorkers,
    request: &ToolInvocationRequest,
    call: impl FnOnce(&ToolInvocationRequest) -> Result<ToolResult, DataPlaneFailure> + Send + 'static,
) -> Result<ToolResult, DataPlaneFailure> {
    // A request without a deadline is a bug at the caller; fail closed.
    let timeout = request
        .deadline_at
        .map(|deadline| Duration::from_millis(deadline.saturating_sub(request.requested_at)))
        .ok_or(DataPlaneFailure::Internal)?;
    let call_id = request.call_id.clone();
    let owned = request.clone();
    let (answer, answered) = mpsc::sync_channel(1);
    let job: Job = Box::new(move || {
        let outcome = catch_unwind(AssertUnwindSafe(|| call(&owned)))
            .unwrap_or(Err(DataPlaneFailure::Internal));
        Box::new(move || {
            // Fails when the caller has stopped waiting. The result is
            // dropped here: that is the abandonment.
            let _ = answer.send(outcome);
        })
    });
    if workers.start(job).is_err() {
        return Ok(refusal(
            call_id,
            ToolErrorKind::ToolConflict,
            "no tool worker is free; the call was not run",
            "tool_workers_busy",
        ));
    }
    match answered.recv_timeout(timeout) {
        Ok(outcome) => outcome,
        Err(mpsc::RecvTimeoutError::Timeout) => Ok(refusal(
            call_id,
            ToolErrorKind::ToolTimeout,
            "the tool did not finish before its deadline; its result is discarded \
             and it may still complete",
            "deadline_exceeded",
        )),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(DataPlaneFailure::Internal),
    }
}

/// A failed result in the shape every other tool error has: fixed text, and a
/// bounded `details.reason`.
fn refusal(call_id: String, kind: ToolErrorKind, message: &str, reason: &str) -> ToolResult {
    let mut error = ToolCallError::new(kind, message);
    error.details = JsonValue::Object(vec![(
        "reason".to_string(),
        JsonValue::String(reason.to_string()),
    )]);
    ToolResult::failed(call_id, error)
}

#[cfg(test)]
pub(crate) mod tests {
    //! The pool and the wait, with handlers that block on a channel until the
    //! test lets them go. No test sleeps.

    use super::*;
    use chief_of_staff_tool_api::{RequestedBy, ToolResultAuditSummary};

    const PATIENCE: Duration = Duration::from_secs(10);

    /// A pool with no free worker, ever.
    pub(crate) struct NoWorkers;

    impl ToolWorkers for NoWorkers {
        fn start(&self, _job: Job) -> Result<(), NoFreeWorker> {
            Err(NoFreeWorker)
        }
    }

    /// The pool an ordinary test composes with.
    pub(crate) fn workers() -> Arc<dyn ToolWorkers> {
        Arc::new(pool(2))
    }

    fn pool(size: usize) -> BoundedToolWorkers {
        BoundedToolWorkers::spawn(NonZeroUsize::new(size).unwrap()).unwrap()
    }

    fn request(timeout_ms: u64) -> ToolInvocationRequest {
        ToolInvocationRequest {
            call_id: "call-1".to_string(),
            tool_id: "net.fetch".to_string(),
            arguments: JsonValue::Null,
            requested_by: RequestedBy::Agent,
            session_id: None,
            job_id: None,
            agent_id: None,
            user_id: None,
            requested_at: 1_000,
            deadline_at: Some(1_000 + timeout_ms),
            idempotency_key: None,
        }
    }

    fn done(call_id: &str) -> ToolResult {
        ToolResult::completed(call_id, JsonValue::String("done".to_string()))
    }

    fn kind(result: &ToolResult) -> Option<ToolErrorKind> {
        ToolResultAuditSummary::from_result(result).error_kind
    }

    /// Run a call that blocks until the returned sender is used or dropped.
    /// The second value fires when the handler has finished.
    fn hang(workers: &dyn ToolWorkers) -> (ToolResult, mpsc::Sender<()>, mpsc::Receiver<()>) {
        let (release, gate) = mpsc::channel::<()>();
        let (finished, has_finished) = mpsc::channel();
        let result = run_until_deadline(workers, &request(20), move |request| {
            let _ = gate.recv();
            let _ = finished.send(());
            Ok(done(&request.call_id))
        })
        .unwrap();
        (result, release, has_finished)
    }

    /// Call until a worker takes it. Only the release of a hung handler can
    /// make that happen, and it is not observable from outside, so ask again.
    fn call_until_accepted(workers: &dyn ToolWorkers) -> ToolResult {
        let started = std::time::Instant::now();
        loop {
            let result = run_until_deadline(workers, &request(10_000), |request| {
                Ok(done(&request.call_id))
            })
            .unwrap();
            if result.ok {
                return result;
            }
            assert!(started.elapsed() < PATIENCE, "the worker never came back");
            thread::yield_now();
        }
    }

    #[test]
    fn a_call_that_finishes_in_time_is_returned_unchanged() {
        let mut expected = done("call-1");
        expected.artifact_refs.push("artifact-1".to_string());
        expected.metrics.run_ms = 7;
        let answer = expected.clone();
        let result = run_until_deadline(&pool(1), &request(10_000), move |_| Ok(answer)).unwrap();
        assert_eq!(result, expected);
    }

    #[test]
    fn a_hung_call_is_answered_with_a_timeout_and_its_late_result_is_dropped() {
        let workers = pool(1);
        let (result, release, has_finished) = hang(&workers);
        assert_eq!(kind(&result), Some(ToolErrorKind::ToolTimeout));
        assert!(result.output.is_none());
        assert_eq!(result.call_id, "call-1");
        // The handler was not stopped. It finishes now, and the only answer
        // this call ever got is the one above.
        release.send(()).unwrap();
        has_finished.recv_timeout(PATIENCE).unwrap();
    }

    #[test]
    fn a_full_pool_refuses_at_once_and_recovers_when_a_call_finishes() {
        let workers = pool(2);
        let (_, first, _) = hang(&workers);
        let (_, second, _) = hang(&workers);

        let (ran, has_run) = mpsc::channel();
        // An hour's deadline: a refusal that waited for it would never end.
        let refused = run_until_deadline(&workers, &request(3_600_000), move |request| {
            let _ = ran.send(());
            Ok(done(&request.call_id))
        })
        .unwrap();
        assert_eq!(kind(&refused), Some(ToolErrorKind::ToolConflict));
        // The job was dropped, not queued: its sender is already gone.
        assert_eq!(has_run.try_recv(), Err(mpsc::TryRecvError::Disconnected));

        first.send(()).unwrap();
        assert!(call_until_accepted(&workers).ok);
        drop(second);
    }

    #[test]
    fn a_panicking_call_is_an_internal_failure_and_keeps_its_worker() {
        let workers = pool(1);
        assert_eq!(
            run_until_deadline(&workers, &request(10_000), |_| panic!("handler bug")),
            Err(DataPlaneFailure::Internal)
        );
        // The slot was freed before the failure was delivered, so no retry.
        let next = run_until_deadline(&workers, &request(10_000), |request| {
            Ok(done(&request.call_id))
        })
        .unwrap();
        assert!(next.ok);
    }

    #[test]
    fn a_request_without_a_deadline_is_refused() {
        let mut undated = request(1);
        undated.deadline_at = None;
        assert_eq!(
            run_until_deadline(&pool(1), &undated, |request| Ok(done(&request.call_id))),
            Err(DataPlaneFailure::Internal)
        );
    }
}
