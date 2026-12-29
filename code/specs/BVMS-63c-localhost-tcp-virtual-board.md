# BVMS-63c: localhost TCP virtual board service

Status: PROPOSED. Spec-only postimage for independent review; no runtime,
build, listener, hardware, or qualification claim. The V11 packet is source
only and unqualified. Rebind every preimage to current main before tests or
implementation.

## Scope and provenance

Add one host-only `board-vm-tcp-server` crate around the existing
`BoardVmDevice`/`DeviceStreamEndpoint` contracts and add `board-vm serve` to
the existing CLI. Preserve loopback-only binding, the existing client and wire
protocol, fixed endpoint buffers of 1024/512/256 bytes, and one-frame polling.
Do not duplicate a codec, VM, server, worker, peer queue, or persistent storage
feature. Preserve the accepted bounded CLI simulator consumer
(`board-vm-cli/src/sim.rs`, SHA256
`803a160f3c1956516631fd9fb0769008e4d360be36a67683bdc7ed1699eb58ff`).
The hosted-device cleanup helper is specified as an additive amendment in the
canonical `code/specs/BVM03-board-vm-rust-runtime.md`; do not create a second
device API specification.

The restored V11 archive is
`b97821eb8debaccbb8ccff82ab231f10c65106c1e07b8274d1925f644431e370`; its
source is provenance only. Current-main source, workspace membership,
dependencies, docs, and lockfile must be refreshed before implementation.

## Owned session model

The server owns a loopback listener, one descriptor, a synchronous `FnMut() ->
H` HAL factory, and at most one owned `BoardVmDevice` session. Construct a fresh
device from the configured descriptor and fresh HAL only after socket setup
succeeds. Keep the device and HAL private. `poll(&mut self)` takes no device.
Use concrete generic capacities with a CLI-default type alias; no dispatch
trait or worker is added.

States are `Listening`, `Active { peer, endpoint, device }`,
`CleanupPending { peer, device, reason, error: Option<RuntimeError> }`, and
`Stopped`. A queued OS
connection is not application acceptance. Listening accepts at most one peer;
successful setup returns `Accepted` without serving or scheduling. Setup failure
closes only that stream before factory invocation.

On accept, `WouldBlock` or `Interrupted` returns `Idle`. Other accept errors close
the listener, enter `Stopped` and return a typed listener error. On read,
`WouldBlock` or `Interrupted` yields no byte and ends this endpoint poll without
retry or sleep. The bounded retry wait applies only to writes.

Active invokes `serve_available_with_admission` at most once. Only an Active
`Idle` or `Served` result permits one scheduled background call. Any clean or
truncated EOF, malformed/oversized frame, read/write error, expired deadline,
admission refusal, endpoint/device failure, scheduled-background error, or
shutdown ends the session. The prior poll result, including a sent response,
is preserved when a later scheduled slice fails.

## Cleanup and ownership

End service by dropping the endpoint and entering `CleanupPending` with the
same owned device and original typed reason, then invoke
`device.stop_and_reset()` once in the same poll. During cleanup there is no
accept, read, replay, background slice, or new factory invocation. Successful
reset releases the device and reports the original close reason; the earliest
next accept is a later poll.

Failure retains device, peer, reason, and typed runtime error. The initial
cleanup transition returns a typed result carrying the original close reason
and an optional cleanup error; once a reset failure exists, further polls
report pending without retries or work. Only explicit `retry_cleanup(&mut self)`
attempts one reset on that same device. Failure retains quarantine; success
releases the device and returns to `Listening` if the listener remains bound,
otherwise `Stopped`.

`shutdown(&mut self)` closes the listener first, records terminal intent, and
ends Active through the same checked cleanup path. Pending returns its retained
error without implicit retry. Successful retry after shutdown reaches Stopped;
repeated stopped shutdown succeeds and stopped polls never accept.

`Drop` closes sockets and may make one best-effort reset attempt for Active, but
never retries, reports success, reopens, or claims that external hardware was
cleaned. External HAL obligations survive server destruction independently;
Pending custody is guaranteed only while the server lives, and destruction can
lose retry capability. The CLI reports fatal cleanup failure, stops admission,
and exits unsuccessfully. Process kill/Ctrl-C is OS teardown only.

Valid in-session STOP and RESET_VM retain their existing device semantics and
permit protocol recovery. Admission occurs before RESET flags or any request
effect. A protocol ERROR is a served reply, including an explicit cleanup
failure. Every exit still requires a checked local reset;
reply delivery, an empty observer, or a missing cursor never proves cleanup.

## Bounds, framing, and scheduling

The listener and accepted sockets are nonblocking. Reuse
`DeviceStreamEndpoint` and `DeviceByteStream`: one frame dispatch per poll,
fixed arrays, read budget `WIRE_BYTES + 1`, decoded payload admission at 256
bytes, foreground RUN admission at 100,000, and background execution in
slices of at most one lap. The runtime checks an instruction budget only at
slice entry, immediately after a taken backward jump, and when a capability
call that may have waited returns (BVM03, "Instruction Budget"), and the
device gives every background slice a budget of 1, so a slice runs from the
program's cursor to the first backward jump it takes, the first waiting call
that returns (`time.sleep_ms` in the fixture), or the program's end. A slice
therefore sleeps at most once, and `STOP` is served between any two sleeps.
One call sleeps at most 65.535 seconds, the retrying DNS calls included, and
otherwise waits only as long as the board's HAL does (BVM03, "The wall-time
bound"); the virtual board's HAL never blocks. A background `RUN` runs one such slice immediately,
whatever budget it requests (a requested zero included), and each eligible
poll schedules at most one more, whatever budget is configured. The
configured scheduled budget must still be positive and at most 100,000, and
defaults to 1; the device clamps it to 1. A slice executes at most `L`
instructions, `L` being the program's code length in bytes, so the most
background work one poll can cause is `2L`: the `RUN` slice and the slice
scheduled after serving it. Reports are cumulative, and tests compare
per-slice deltas before saturation. No wall-time claim follows from
instruction counts beyond the one-waiting-call rule.

The foreground admission limit of 100,000 is a fuel limit, and a fuel limit
is rounded up to a check point: a foreground run granted `b` instructions
executes at most `b - 1 + L`. The server caps `L` at its program capacity, so
the most a foreground `RUN` can execute is `99,999 + L`.

The tests do not carry these numbers as literals. `tests/owned_lifecycle.rs`
holds a reference model (`lap_model`) that interprets the fixture module's
bytes with its own opcode table and the rules above, sharing no code
with the runtime, the IR crate or the device. Every per-slice expectation
(instructions executed, stack depth, virtual time, open handles, the ordered
board calls, the offset of a scripted write fault, the bytes of the
`RUN_REPORT` on the wire) is computed from that model. A scripted write
fault that must land in a scheduled slice is placed by asking the model how
many writes the earlier slices make.

Retain a synchronous suffix writer. One absolute response deadline spans all
partial writes; retry only the unwritten suffix. `WouldBlock`/`Interrupted`
wait at most 1 ms and stop at the original deadline. Check time before each
attempt and after progress, including final completion. Zero, invalid counts,
fatal errors, timeout, or flush failure ends the session without redispatch.
Delivery may be ambiguous; there is no rollback or duplicate dispatch.

Use monotonic time with finite validated limits: each timeout is nonzero and at
most 60 s for frames, 300 s for idle, and 30 s for writes. Defaults are idle
30 s from acceptance/completed response, frame 1 s from first byte through
delimiter, and write 1 s from response start. Expiry is inclusive. Recheck
deadlines before and after reads, before tracking bytes or clearing frame state;
wait at most `min(remaining, 1 ms)` on `WouldBlock`/`Interrupted`, without
refreshing a frame deadline. Distinguish clean/truncated EOF, malformed COBS,
wire overflow, raw-capacity failure, invalid envelope, refusal, read/write
stage, and deadline reasons. Malformed wire closes the peer; a valid raw frame
that the device rejects as a protocol error is an ordinary served reply.

## CLI and tests before promotion

`board-vm serve --bind <loopback-address>` requires `--bind`, permits port 0,
prints and flushes `listening tcp://<actual-address>`, and sleeps 1 ms after
each server poll. This sleep is a CLI scheduling delay, not a bounded-cadence
guarantee. The CLI owns `FakeHal::new` with capacities 4096/8/8. The existing
TCP client remains the end-to-end client.

Freeze independent tests for: fresh peer and reconnect with fresh device;
partial upload isolation; every terminal cause releasing resources before a
later accept; cleanup failure preserving owner and retry counts; explicit STOP
and RESET recovery; literal protocol bounds and refusal-before-effects;
partial writes, EOF, malformed/oversized frames, trickle and idle deadlines;
one dispatch per poll; background slice deltas; listening/active/pending/stopped
shutdown; and CLI readiness with absolute child deadlines. Use independent
literal request bytes and external ordered HAL records. Preserve existing
endpoint unit tests. No V10 historical result transfers to this proposal.
