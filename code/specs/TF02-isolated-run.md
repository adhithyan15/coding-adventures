# TF02 — Isolated runs: stack overflows, aborts and hangs as test results

## 1. Why

A stack overflow is an **abort**, not a panic. `catch_unwind` cannot see it, and
it kills the whole test binary, so every other test in that binary is lost with
it. A computation that never ends is no better: an in-process test cannot stop
a thread. TF01 (the L0 harness) and the VER05/VER06 engines run their targets in
process, so none of them can state "deep input gives a typed error, not a
crash".

`code/packages/rust/isolated-run` closes that gap for the Rust lane. It runs one
**named case** in a **child process**, on a thread with a stated stack size,
under a wall-clock limit, and returns a value. It is test infrastructure: it
must only ever be a `dev-dependency`.

## 2. The protocol

The parent starts an injected program (normally `std::env::current_exe()`) with
injected arguments, and sets one environment variable on that child's `Command`
only. The parent's own environment is never modified.

```text
  parent                                            child (same binary)
  ------                                            -------------------
  spawn(program, args,
        ISOLATED_RUN_REQUEST=request) ----------->  child_entry(CASES)
                                                      parse request, check args
                                                      find the case by name
                                                      thread(stack_bytes) -> case
  read stdout (bounded)          <-----------------   one record line, exit 0
  wait (bounded), else kill
  classify(end, flags, record) -> Outcome
```

The request carries the protocol version, a per-run nonce, the stack size, a
child-side watchdog, the case name, the case input and the arguments the child
was started with. A child whose arguments differ from those in the request
refuses to run (a stale exported variable must fail loudly, never select a case
and exit 0 in the middle of an ordinary test run).

The record is one complete line:

```text
ISOLATED-RUN/1 <nonce> <kind> <lowercase hex of a UTF-8 payload>
kind = ok | err | panic | launch | toobig
```

## 3. Outcomes

| Outcome        | Meaning |
|----------------|---------|
| `Ok(output)`     | the case returned `Ok`; the child exited 0 |
| `TypedErr(out)`  | the case returned `Err`; the child exited 0 |
| `Panicked(msg)`  | the case panicked; the child exited 0 |
| `Aborted(..)`    | the child ended without a usable verdict: signal or exit code, with no record, a bad record, or an output flood |
| `TimedOut`       | the wall-clock limit passed; the child was killed and reaped |
| `LaunchFailed(r)`| the case never ran: spawn failed, the limits are invalid, the case name is unknown or duplicated, or the thread could not be created |

Classification is a pure function, decided in this order:

1. timed out: `TimedOut`, whatever else was seen;
2. output cap exceeded (the child is killed): `Aborted` (flood);
3. the child did not exit with code 0: `Aborted`, **even if it wrote a valid
   `ok` record** (a crash after the verdict is still a crash);
4. exit 0: the record decides; absent or invalid is `Aborted`, never a pass.

## 4. Bounds

The child's output is untrusted. The parent keeps at most `output_cap` bytes of
stdout, discards stderr, accepts at most one record line carrying its nonce, and
never waits for end-of-file longer than a short grace period after the child
exits (a grandchild may hold the pipe open). Payloads are limited to 64 KiB; a
longer case result is reported as `Aborted` (too big), not truncated. Panic
messages are truncated to 4 KiB and marked. Case inputs are limited to 32 KiB.

A child also arms its own watchdog (longer than the parent's limit), so a child
whose parent was killed does not spin for ever.

## 5. Platforms

Signals are reported on Unix. Elsewhere only the exit code exists (a Windows
stack overflow is exit code `0xC00000FD`). Processes a case itself starts are not
killed by the runner.

## 6. Required evidence

A case recursing without bound gives `Aborted`; an endless loop gives
`TimedOut` and leaves no child; a panic gives `Panicked`; a normal case gives
`Ok`. Launch failure, garbage, oversized and forged output, exit 0 without a
record and death by another signal are each typed results. A property over stack
sizes and depths separates `Ok` from `Aborted` around a measured threshold; the
classification table is checked exhaustively; the record and request parsers are
fuzzed.
