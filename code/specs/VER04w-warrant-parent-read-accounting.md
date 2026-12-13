# VER04w — Parent-side bounded read accounting

Status: implementation slice; no provider integration or qualification.

## Purpose and boundary

A Warrant byte-capture capability owns its child streams and performs the reads. The capability parent needs a small deterministic accounting value to track bytes observed from stdout and stderr, the prefix bytes retained under caps, and terminal read outcomes. This specification defines that value. It performs no I/O, process creation, signaling, reaping, persistence, or cgroup operation. It does not add fields to `CaptureRequest` or `CaptureAttempt`, change `capture_command_bytes`, or claim that any concrete capability is native, confined, complete, or qualified.

The accounting value is private to `code/scripts/warrant_negctl.py` and is placed beside `CaptureAttempt`. It is not a second reader and must not be placed in the guardian's separate capture reader. A future capability may use it while it owns stdout/stderr reads; the existing public result validator remains unchanged.

## Limits and request sizing

The value is initialized with positive, exact built-in integer stdout, stderr, and aggregate caps. `bool`, subclasses or other numeric values, zero, negative values, and values above the existing 64 MiB capture ceiling are invalid. The aggregate cap may not exceed the sum of the two stream caps. One read request is bounded by 64 KiB and by each observed-byte budget:

```
min(64 KiB,
    max(0, stream_cap - stream_observed) + 1,
    max(0, aggregate_cap - aggregate_observed) + 1)
```

The same formula applies during ordinary reads and bounded terminal draining. The final `+1` lets a caller observe the first byte over a cap. It does not authorize an arbitrarily large read after a limit is crossed. `requested_size` must itself be a positive exact `int` no greater than this bound. An event containing more data than its requested size is invalid. Argument rejection occurs before any accounting state changes.

## Read events

Each event names exactly `stdout` or `stderr`, carries a valid request size, and is exactly one of:

* a successful read with exact built-in `bytes`; or
* a read error with a positive exact built-in integer OS error number.

A successful read returning `b""` for a positive request is EOF. A non-empty byte string is data. `None`, integer results, bytearray, memoryview, bool values, malformed stream names, zero/negative/bool/oversized requests, invalid error numbers, missing outcomes, and simultaneous data plus error are rejected without mutation. Data longer than the request is likewise rejected without mutation.

`EINTR`, `EAGAIN`, and `EWOULDBLOCK` are retry outcomes before a stream reaches EOF or a terminal error. They change no counters, prefix, digest, terminal state, breach fact, or primary failure. Any other valid errno records a terminal read error for that stream; it is not EOF. A stream cannot receive another event after EOF or a terminal error. Duplicate terminal events and data or retry events after terminal state are invalid and leave the whole value unchanged. One stream's EOF or error does not erase the sibling's state or an earlier failure.

## Observation, retention, and failure arbitration

For a valid data event, first add the complete chunk length to that stream's observed count and the aggregate observed count. Breach decisions use these observed counts. Independently retain at most the available stream and aggregate capacity:

```
retain = min(len(data), stream_cap - stream_captured,
             aggregate_cap - aggregate_captured)
```

The retained bytes are a prefix of the observed stream. Captured counters and the aggregate captured count include only retained bytes. The SHA-256 is updated incrementally with only retained bytes. Bytes observed after either retained cap is full remain observed but are discarded. A stream-specific breach is true if its observed count exceeds its cap; the aggregate breach is true if the sum of observed counts exceeds the aggregate cap. Both facts are retained when both predicates become true, including when one read first crosses both. A concrete case is stdout cap 2 and aggregate cap 4: stdout `b"abc"` requested at size 3 retains `b"ab"` and crosses the stream cap; stderr `b"xy"` requested at size 2 then makes aggregate observed 5 while retained aggregate remains 4. The first failure stays stdout-limit and aggregate-limit is also recorded.

The primary failure is sticky and records the first failure in event order. Within one data event crossing both limits, the stream-specific limit is selected as primary and the aggregate limit is retained as a secondary fact. If that event crosses only one cap, that cap is primary. Later read errors or breaches cannot replace the primary. This ordering describes read events only; it does not claim an ordering of bytes within one returned chunk. Failure facts are fixed-size flags and one primary classification, not an unbounded per-read history.

## Snapshots

A snapshot is immutable and contains both stream observed counts, retained prefix bytes, prefix SHA-256 digests, EOF/error state, stream breach facts, aggregate observed and retained counts, aggregate breach, and the sticky primary plus bounded secondary facts. Prefix bytes are copied only when a snapshot is requested. Digest snapshots use a copy of the incremental hash state. Later events cannot change an earlier snapshot.

## Required finite controls

The existing `test_warrant_negctl.py` suite will exercise this pure value with independent literal inputs and expected values. It will cover binary stdout/stderr prefixes (including NUL and non-UTF-8), literal SHA-256 digests, exact-cap EOF, separate stdout and stderr overflows, aggregate-only overflow, a same-event tie when stream and aggregate remaining budgets are equal; unequal remaining budgets where one read crosses only the smaller budget; and sequential crossings whose first-failure order reverses with event order. Include valid requests smaller than the computed maximum and the discarded-stream aggregate case described above. It will assert sticky first-failure arbitration and retention of both stream and aggregate breach facts.

The controls will also reject malformed event arguments, non-exact integers including bool, over-request data, and invalid errno before mutation by comparing complete before/after snapshots. They will exercise retry errno values as no-op outcomes, distinguish EIO from EOF, reject duplicate or post-terminal events, preserve earlier snapshots, and confirm that sibling EOF/error cannot clear failure state. No test may seed internal state directly.

These controls validate only the accounting value. They do not validate a real read loop, process ownership, cleanup, deadline, durable evidence, a delegated provider, or session handoff. Provider integration and positive provider qualification remain separate work.
