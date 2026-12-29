# board-vm-tcp-server

Host-only loopback TCP adapter for `BoardVmDevice` and
`DeviceStreamEndpoint`. The owned API creates a fresh device from its
descriptor and `FnMut() -> H` HAL factory only after accepted-socket setup
succeeds. At most one peer is active; a queued second peer is not served until
the first session has completed cleanup.

```rust
let mut server = OwnedBoardVmTcpServer::<_, _, 1024, 512, 256>::bind_owned(
    address,
    TcpServerConfig::default(),
    DeviceDescriptor::blink_mvp("demo", 1),
    FakeHal::new,
)?;
let poll = server.poll()?;
```

Each peer owns its device and loaded program for that session only. Every
terminal peer path attempts `BoardVmDevice::stop_and_reset()` while retaining
the device in place if cleanup fails. `CleanupPending` blocks polling and
admission; only `retry_cleanup()` may retry. `shutdown()` closes listener
admission first and never retries an already-pending cleanup. `Drop` makes no
cleanup claim and does not retry pending custody.

The default endpoint has fixed 1024-byte wire, 512-byte raw-frame, and
256-byte payload buffers. Oversized input is consumed through its terminating
zero without dispatch, one frame is served per poll, payloads above 256 bytes
and foreground RUN budgets above 100,000 are refused before dispatch, and only
loopback addresses are bindable. Background work runs in the device's slices
of at most one lap and at most one waiting call: a slice ends at the first
backward jump the program takes, the first call that may wait and returns
(`time.sleep_ms`, a bus transfer, a socket), or the program's end, whatever
budget was requested or configured (BVM03, "Instruction Budget"). So a
background program cannot keep the server from its socket for longer than
one such call plus one program length of instructions, and `STOP` is served
between any two sleeps. One call sleeps at most 65.535 seconds (the retrying
DNS calls are refused if their total backoff is more); what else it waits
for is the HAL's, and a virtual board's HAL does not block.

The foreground limit of 100,000 (`MAX_FOREGROUND_INSTRUCTIONS`) is a fuel
limit, and the runtime rounds a fuel limit up to a check point: a foreground
`RUN` admitted with budget `b` executes at most `b - 1 + L` instructions,
`L` being the program's code length in bytes. The most a foreground run can
execute is therefore `99,999 + L`, not 100,000. The limit is stated as
rounded rather than lowered by `L`, because `L` is bounded by the endpoint's
program capacity and the limit exists to bound work, not to count it.

An eligible Idle or Served poll schedules at most one slice. Accepted and foreground terminal/refused transitions schedule
none; an Idle or Served slice may still produce HAL effects before a background
error closes the peer or enters CleanupPending.

The default frame, idle, and response-write timeouts are 1 second, 30 seconds,
and 1 second. Validated maxima are 60 seconds, 300 seconds, and 30 seconds;
zero is invalid and equality at a deadline is expiry.

Deadlines use monotonic wall time; equality is expiry, and a completed response
refreshes idle activity. Partial writes retry only the unwritten suffix.
Malformed wire, raw-capacity,
invalid-envelope, read, write, device, and cleanup failures retain distinct
causes.

This crate is host-side transport orchestration, not firmware, hardware
emulation, or a hardware-timing guarantee. It makes no claim that destroying a
server cleans external hardware. The current CLI has no serve binding yet;
CLI integration is a follow-up against the owned API.
