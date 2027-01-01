# board-vm-device

Generic board-side protocol device core for Board VM firmware.

The crate turns validated raw protocol frames into runtime operations over a
caller-provided `BoardHal`. It owns the in-RAM uploaded program, upload CRC
checks, capability reporting, run/stop responses, and structured board error
frames. Before dispatching a decoded frame, the board requires a nonzero
request ID, host-request direction flags, and a host-to-board or bidirectional
message type. Rejected envelopes return a local error without generating an
error response or mutating device state.

Callers that need an additional pre-dispatch policy can use
`handle_raw_frame_with_admission()` and
`DeviceStreamEndpoint::serve_available_with_admission()`. The opt-in path
checks the validated frame before command payload parsing, then passes a single
decoded `RunRequest` to both the policy and dispatch. A typed policy refusal is
returned without a protocol response; the caller decides how to handle it.
Existing `handle_raw_frame()`, `serve_one()`, and `serve_available()` retain
their current behavior and have no new request or fuel limits.

Board targets such as Uno R4 supply the concrete HAL and descriptor. They can
either feed decoded raw frames into `BoardVmDevice` directly or wrap a UART, USB
CDC, BLE, TCP tunnel, or simulator byte stream with `DeviceStreamEndpoint`. The
stream endpoint reads one zero-terminated COBS wire frame, dispatches it through
the device, writes the encoded response frame, and keeps the transport itself
board-specific. Blocking transports can use `serve_one()`, while USB CDC-style
transports can use `serve_available()` to return quickly when no host byte is
ready. `serve_available()` calls only `try_read_byte()`, retains partial
frames across polls, and dispatches at most one complete frame per call. The
transport adapter must make `try_read_byte()` genuinely nonblocking (the trait
default delegates to the blocking `read_byte()`); `write_all()` and `flush()`
must also be bounded for the full call to return promptly. A blocking
`serve_one()` can resume a partial frame. Oversize input is discarded through
its terminating zero before a later frame is accepted.

Background `RUN` requests are scheduled into a resumable VM cursor and execute a
bounded instruction slice before returning `RUN_REPORT`. Firmware can call
`poll_background()` between transport events to continue the active program
without making the protocol server disappear behind a long-running bytecode loop.

A background slice is at most one lap and at most one waiting call. The
runtime checks an instruction budget only at slice entry, after a taken
backward jump, and when a capability call that may have waited returns
(every capability except the four `gpio` operations and `time.now_ms`). The
device gives every slice a budget of 1 (`DEFAULT_BACKGROUND_INSTRUCTION_SLICE`),
so a slice runs to the first of those the program reaches, or to the
program's end. It therefore executes at most the program's length in bytes
and waits at most once (BVM03, "Instruction Budget"). `poll_background`
clamps the budget it is given to that same 1: a caller cannot ask for more.

`poll_background` is synchronous: while a slice runs, the device serves no
frame. The one waiting call is therefore the longest the device is away from
`STOP`, `RESET_VM` and `PING`. The runtime lets no call sleep more than
65.535 seconds in total: one `time.sleep_ms`, or all the backoff of one
retrying DNS call, which is refused before it starts if it asks for more or
for more than 8 exchanges. Everything else a call waits for is a HAL call,
at most 32 per capability call, and the board's HAL owns those timeouts: a
HAL whose reads can block for ever can still keep the device away for ever.
A program of nothing but sleeps, with no loop, is stopped between any two
of them.

### Fuel limits are rounded up to a check point

An admission policy (`DeviceRequestAdmission`) that caps a foreground `RUN` at an
instruction budget `b` has not capped the run at `b` instructions. The
runtime stops at the first check point at or after `b`, so the run executes
at most `b - 1 + L`, where `L` is the program's code length in bytes. `L` is
at most the device's program capacity (`MAX_PROGRAM_BYTES`), so the excess is
bounded by a constant of the build. A policy that needs a hard ceiling `c`
admits budgets up to `c - MAX_PROGRAM_BYTES + 1`, or reads the module's length
and admits `c - L + 1`.

`STOP`, `RESET_VM`, program replacement, reboot, and reset-before-run propagate
runtime cleanup failures as error responses. A failed reset does not report
`STOPPED`, start another run, or request reboot; background work is cleared and
the runtime can retry the retained HAL resources on a later reset.

Hosted owners that need the same cleanup semantics may call
`BoardVmDevice::stop_and_reset()`. It clears the background cursor and delegates
the existing fallible runtime reset while retaining the device and failed HAL
resources in place for an explicit retry. This helper does not add a hardware
cleanup guarantee; external obligations remain the HAL owner's responsibility
after device destruction.

## Which capabilities a program may call

A program is admitted only if the HAL's `FEATURES` constant has the feature of
every capability id it calls (the `dns.exchange_udp*` calls need `udp` too).
The check is made once, at `PROGRAM_END`; `STORE_PROGRAM` and `RUN` rely on it.
The `DeviceDescriptor`'s list is what `CAPS_REPORT` tells the host, and
`table_lists_exactly` is what a board crate's tests hold it to. See BVM03,
"Callable capabilities and admission".

## PING endpoint behavior

The device answers both legacy empty PING requests and four-byte nonce-bearing
requests. It echoes the accepted payload exactly in PONG. Other admitted PING
payload lengths return the existing InvalidFrame error response with
program-independent sentinels; PING leaves the loaded program, board state, and
HAL unchanged. Envelope admission still occurs before command payload parsing.
