//! # The child side
//!
//! The parent passes one string, the *request*, in an environment variable set
//! on the child's `Command` only. The child parses it, checks it was really
//! started by the runner, finds the named case, runs it on a thread of the
//! stated size and writes one record.
//!
//! ```text
//!   1 <nonce> <stack> <watchdog ms> <depth> <runner pid> <hex case> <hex input> <hex args>
//! ```
//!
//! The arguments are part of the request so that a stale, exported variable
//! cannot quietly turn an ordinary `cargo test` run into "run one case and
//! exit 0": the arguments would not match, and the child panics instead.
//!
//! A process the case starts **inherits** the variable. Two checks stop that
//! turning into a chain of children: on Unix the child's parent must be the
//! runner named in the request, and `depth` stops a case from using the runner
//! inside the runner. Elsewhere there is no portable way to ask who the parent
//! is, so case authors remove the variable from their own `Command`s.

use std::io::Write;
use std::sync::mpsc;
use std::time::Duration;

use crate::record::{encode, hex, unhex, Kind};
use crate::Case;

/// The one variable the runner sets on a child's `Command`.
pub(crate) const REQUEST_VAR: &str = "ISOLATED_RUN_REQUEST";
/// Largest case input, in bytes. An environment string has an OS limit, and
/// hex doubles the size.
pub const MAX_INPUT: usize = 32 * 1024;
/// Largest case name, in bytes.
pub(crate) const MAX_NAME: usize = 256;
/// Largest argument list, in bytes, after joining.
pub(crate) const MAX_ARGS: usize = 16 * 1024;
/// How many runners may be stacked: a case may not start a run of its own.
pub(crate) const MAX_DEPTH: u32 = 1;
/// Exit status of a child whose own watchdog fired.
const WATCHDOG_EXIT: i32 = 124;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Request {
    pub(crate) nonce: String,
    pub(crate) stack_bytes: usize,
    pub(crate) watchdog_ms: u64,
    /// 1 for a run started by an ordinary test.
    pub(crate) depth: u32,
    /// Process id of the runner that started the child.
    pub(crate) runner: u32,
    pub(crate) case: String,
    pub(crate) input: String,
    /// The child's arguments, joined with NUL (which no argument can hold).
    pub(crate) args: String,
}

impl Request {
    pub(crate) fn encode(&self) -> String {
        format!(
            "1 {} {} {} {} {} {} {} {}",
            self.nonce,
            self.stack_bytes,
            self.watchdog_ms,
            self.depth,
            self.runner,
            hex(self.case.as_bytes()),
            hex(self.input.as_bytes()),
            hex(self.args.as_bytes()),
        )
    }

    pub(crate) fn parse(text: &str) -> Option<Request> {
        let text_field = |field: &str, max| String::from_utf8(unhex(field.as_bytes(), max)?).ok();
        let fields: Vec<&str> = text.split(' ').collect();
        let [version, nonce, stack, watchdog, depth, runner, case, input, args] = fields[..] else {
            return None;
        };
        if version != "1" || nonce.is_empty() || !nonce.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        Some(Request {
            nonce: nonce.to_string(),
            stack_bytes: stack.parse().ok()?,
            watchdog_ms: watchdog.parse().ok()?,
            depth: depth.parse().ok()?,
            runner: runner.parse().ok()?,
            case: text_field(case, MAX_NAME)?,
            input: text_field(input, MAX_INPUT)?,
            args: text_field(args, MAX_ARGS)?,
        })
    }
}

/// Run the requested case and write its record to `out`.
///
/// Returns an error only if the record could not be written; the caller then
/// exits non-zero, which the parent reads as an abort.
pub(crate) fn serve(request: &Request, cases: &[Case], out: &mut dyn Write) -> std::io::Result<()> {
    let (kind, payload) = run_case(request, cases);
    // A leading newline puts the record at the start of a line even if the
    // harness or the case left one half written. One `write_all` keeps other
    // threads' output from splitting it.
    let line = format!("\n{}\n", encode(&request.nonce, kind, &payload));
    out.write_all(line.as_bytes())?;
    out.flush()
}

fn run_case(request: &Request, cases: &[Case]) -> (Kind, String) {
    if request.depth > MAX_DEPTH {
        return (Kind::Launch, "a case may not start a run of its own".into());
    }
    // A misspelt or doubled name must never look like a case that ran.
    let mut named = cases.iter().filter(|c| c.name == request.case);
    let case = match (named.next(), named.next()) {
        (Some(case), None) => *case,
        (None, _) => return (Kind::Launch, format!("no case named {:?}", request.case)),
        (Some(_), Some(_)) => {
            return (
                Kind::Launch,
                format!("more than one case named {:?}", request.case),
            )
        }
    };
    let input = request.input.clone();
    let spawned = std::thread::Builder::new()
        .name("isolated-run-case".into())
        .stack_size(request.stack_bytes)
        .spawn(move || (case.run)(&input));
    let thread = match spawned {
        Ok(thread) => thread,
        Err(error) => return (Kind::Launch, format!("could not start the thread: {error}")),
    };
    match thread.join() {
        Ok(Ok(output)) => (Kind::Ok, output),
        Ok(Err(output)) => (Kind::Err, output),
        Err(panic) => {
            let message = panic
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic payload was not a string".into());
            (Kind::Panic, message)
        }
    }
}

/// The entry point a test binary calls from its one child test.
///
/// In an ordinary test run the request variable is unset and this returns at
/// once. In a child started by the runner it runs the case and **never
/// returns**.
///
/// ```text
/// #[test]
/// fn child_entry() {
///     isolated_run::child_entry(CASES);
/// }
/// ```
///
/// # Panics
///
/// If the request variable is set but was not made for this process: the
/// arguments differ or, on Unix, the parent is not the runner that made it.
pub fn child_entry(cases: &[Case]) {
    let Some(value) = std::env::var_os(REQUEST_VAR) else {
        return;
    };
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let request = value
        .to_str()
        .and_then(Request::parse)
        .filter(|r| r.args == args.join("\0") && started_by(r.runner))
        .unwrap_or_else(|| {
            panic!("{REQUEST_VAR} is set, but the isolated-run runner did not start this process")
        });
    // The parent kills a child that overruns. This second limit is for a
    // child whose parent has itself been killed, so it cannot spin for ever.
    let watchdog = Duration::from_millis(request.watchdog_ms);
    let (done, finished) = mpsc::channel::<()>();
    let guard = std::thread::Builder::new()
        .name("isolated-run-watchdog".into())
        .spawn(move || {
            if finished.recv_timeout(watchdog) == Err(mpsc::RecvTimeoutError::Timeout) {
                std::process::exit(WATCHDOG_EXIT);
            }
        });
    // Without a watchdog the parent's limit still applies, so carry on.
    drop(guard);
    // Not `.lock()`: the case runs inside `serve` and may print, which would
    // then wait on this thread for ever. `write_all` locks for one record.
    let written = serve(&request, cases, &mut std::io::stdout());
    drop(done);
    std::process::exit(if written.is_ok() { 0 } else { 1 });
}

/// Is this process's parent the runner that made the request? A grandchild
/// that only inherited the variable has a different parent.
#[cfg(unix)]
fn started_by(runner: u32) -> bool {
    std::os::unix::process::parent_id() == runner
}

/// The standard library cannot name the parent here (see the module docs).
#[cfg(not(unix))]
fn started_by(_: u32) -> bool {
    true
}

#[cfg(test)]
#[path = "child_tests.rs"]
mod tests;
