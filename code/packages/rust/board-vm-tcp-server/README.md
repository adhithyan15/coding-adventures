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
of one lap: a slice ends at the first backward jump the program takes, or at
its end, whatever budget was requested or configured (BVM03, "Instruction
Budget"). An eligible Idle or Served poll schedules at most one slice. Accepted and foreground terminal/refused transitions schedule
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
