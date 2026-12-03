# PF-047b — Board VM Browser WASM Demo

- **Status:** Proposed contract; no browser adapter, portfolio page, or WASM artifact is implemented by this specification.
- **Stable work item:** PF-047b in portfolio epic #20869. PF-047a (`sim://`) is already implemented; this is a separate browser presentation of the same in-process board.
- **Priority:** Independent design work. Board VM runtime reset, handle ownership, and protocol correctness remain ahead of the demo in implementation priority.

## 1. Purpose and boundary

PF-047b provides a static browser demo that runs the actual Rust Board VM
client, protocol, loopback board, runtime, and fake HAL in WebAssembly. A
worker runs a fixed onboard-LED example and returns the virtual board's typed
GPIO/time trace. The page animates that recorded trace so a visitor can see
the program's effects without a physical board.

The execution path is:

```text
static page -> same-origin module worker -> bounded WASM adapter
  -> BoardVmClient -> BVM01 raw frames -> LoopbackBoard<512, 8, 8>
  -> board-vm-runtime -> FakeHal event log
```

The adapter MUST delegate frame exchange and bytecode execution to the real
crates. It MUST NOT implement another protocol server, VM, or GPIO simulator.
It MUST NOT use the localhost TCP server: that server exists for exercising
real TCP SDK clients, while this demo is in-process like `sim://`. Neither path
is a physical-board transport. PF-047b makes no MCU, firmware, AOT, real-time,
or hardware-compatibility claim.

The existing implementation anchors are `board-vm-loopback::LoopbackBoard`,
`FakeHal`, and `FakeEvent`; `board-vm-client::BoardVmClient` and
`RawFrameTransport`; and `board-vm-host::BlinkProgram::onboard_led`. The CLI
simulator's `SimTransport` is a useful precedent for event-to-pin mapping and
bounded display, but is not linked into the browser UI.

## 2. Minimal adapter API

The WASM-facing API is demo-specific and intentionally does not accept an
arbitrary bytecode module, frame, URL, or HAL implementation.

```text
BrowserBoard::new() -> Result<BrowserBoard, DemoError>
BrowserBoard::run_blink(instruction_budget: u16) -> Result<DemoReport, DemoError>
BrowserBoard::reset() -> Result<(), DemoError>
```

`new` owns `LoopbackBoard<512, 8, 8>` behind a `RawFrameTransport` adapter and
the real `BoardVmClient`. It performs HELLO and CAPS through that client and
checks the returned descriptor against the loopback board expected by this
demo. It does not open a socket or consult browser APIs.

`run_blink` accepts only budgets from 1 through 1,000 instructions. It uses
the existing `BlinkProgram::onboard_led()` module writer, uploads the result
through BVM01, sends RUN with the requested bounded budget, then sends STOP
before returning. The upper bound is a deterministic VM instruction limit,
not a wall-clock guarantee. On an error after a successful HELLO, the adapter
attempts STOP, discards that run's event storage, and returns a fixed error
code. It never returns arbitrary Rust error text or input data.

`reset` discards and recreates the in-memory board/client session. The browser
uses it when the user requests a fresh run or when it recovers from a worker
failure. Since the board is only in memory, terminating the worker also
discards the entire simulated board state.

`DemoReport` contains only bounded scalar values and typed event records:

```text
run_status, instructions_executed, virtual_elapsed_ms, stop_open_handles,
events[0..24], omitted_event_count
```

An event is one of `gpio_open(pin, output)`, `gpio_write(pin, high|low)`,
`gpio_read(pin)`, `gpio_close(pin)`, or `sleep_ms(duration)`. The adapter maps
HAL tokens to pins using the observed open events; token values are not a UI
identity. The event vector is copied and then `FakeHal::clear_events()` is
called after every exchange, including error cleanup. No event history grows
across runs.

The worker accepts only structured messages of the form
`{type: "run", request_id, instruction_budget}` or
`{type: "reset", request_id}`. `request_id` is an unsigned 32-bit integer;
the complete structured request is capped at 1 KiB before dispatch. Unknown
fields, message types, or out-of-range budgets produce a fixed `invalid_request`
error. Responses use structured clone data, never HTML or arbitrary text.

## 3. Resource limits

| Resource | Limit and enforcement |
|---|---|
| Uploaded demo program | Fixed `BlinkProgram::onboard_led()` only; encoded module must fit the loopback's 512-byte program slot. No user-supplied module bytes. |
| Loopback runtime | `LoopbackBoard<512, 8, 8>`: 512 program bytes, stack depth 8, at most 8 handles. |
| BVM frame payload | At most the loopback's advertised 256-byte payload. The client uses fixed 768-byte request and response buffers; adapter inputs cannot enlarge them. |
| VM execution | At most 1,000 instructions per RUN; accepted budget is 1–1,000. This bounds VM work only, not browser scheduling time. |
| HAL events | At most 1,008 records per run: one HAL event per executed instruction plus no more than eight handle-close records from STOP. Tests must pin this bound for the fixed blink module/runtime path. The returned trace contains at most 24 records and an exact omitted count. |
| Worker message | At most 1 KiB, checked before conversion or allocation in WASM. No module, text, or path fields are accepted. |
| WASM artifact | At most 2 MiB raw. Generated worker bundle, including embedded WASM bytes, at most 3 MiB before compression. |
| WASM linear memory | Declared maximum 64 MiB (1,024 64-KiB pages); instantiation fails closed if the module has no finite maximum or declares a larger one. |
| Wall-clock supervision | The parent page terminates the worker after 2 seconds for one request. This is a watchdog for a wedged worker, not a timing or throughput claim. A timed-out worker's result is ignored and its board state is discarded. |

These are application limits for one fixed demo. They do not establish a
general bound for arbitrary Board VM bytecode, every WASM host, or the wider
Rust workspace.

## 4. Independent behavior oracle

The primary expected GPIO/time trace is literal and is not derived from the
browser adapter's returned trace. It matches the existing loopback test for a
1,000-instruction onboard blink RUN:

```text
GpioOpen { pin: 13, mode: Output, token: 1 }
GpioWrite { token: 1, level: High }
SleepMs(250)
GpioWrite { token: 1, level: Low }
SleepMs(250)
```

The native adapter test and the browser test MUST independently assert this
ordered prefix. The run report must identify the fixed program and stay within
the requested instruction budget. After STOP it must report zero open handles;
this report is not evidence of physical pin cleanup. Trace overflow (more than
1,008 internal records) is a bounded `trace_limit` error, not silent truncation.
The UI may animate recorded `SleepMs` intervals at a visual 250 ms scale, but
must label them virtual time and not claim that the browser waited for those
durations while the VM ran.

## 5. Browser worker and static-page policy

The UI runs all WASM calls in a same-origin JavaScript module worker. The
worker bundle embeds the bounded `.wasm` bytes and synchronously instantiates
them; it does not `fetch` a separate WASM file. This makes `connect-src
'none'` compatible with loading WASM and prevents an exception for same-origin
API endpoints.

The static page and worker use a response-header CSP at least as strict as:

```text
default-src 'none';
script-src 'self' 'wasm-unsafe-eval';
worker-src 'self';
connect-src 'none';
style-src 'self';
img-src 'self' data:;
base-uri 'none';
object-src 'none';
frame-ancestors 'none'
```

The page has no inline script, inline style, `eval`, `new Function`, blob/data
worker, CDN, analytics, fetch, XMLHttpRequest, WebSocket, EventSource, WebRTC,
serial, Bluetooth, or other radio access. `wasm-unsafe-eval` is the narrowly
scoped CSP permission required to compile/instantiate WebAssembly; broad
`unsafe-eval` is forbidden. Only the page's same-origin static HTML, CSS,
JavaScript, and worker script may be requested. The generated WASM bytes are
inside the worker script. The demo has no backend or API endpoint.

Starting a run creates or uses one worker. A second run is not queued while a
run is active. The page can cancel at any point with `Worker.terminate()`;
because synchronous WASM cannot process a cancellation message until it yields,
the worker is terminated and replaced rather than joined or awaited. A late
message from an old worker is ignored by request ID. The 2-second watchdog
uses the same termination path. An ordinary completed run sends protocol STOP
inside the WASM adapter; cancellation destroys the in-memory board rather than
claiming that a STOP frame ran.

All visible messages are fixed UI strings selected by error code. The page
creates text nodes or writes to `textContent`; it never puts a worker message,
error, bytecode, or HAL value into `innerHTML`. Unknown error codes map to a
generic fixed message. This applies to the LED label and trace display too.

## 6. Artifact and source-drift contract

The static build generates the WASM module, wasm-bindgen glue, embedded worker
bundle, and a source manifest from a pinned Rust toolchain and pinned
wasm-bindgen toolchain. The manifest records the exact git revision and
SHA-256 of the source closure: the browser adapter, the `board-vm-client`,
`board-vm-host`, `board-vm-loopback`, `board-vm-runtime`, `board-vm-ir`, and
`board-vm-protocol` manifests and Rust sources, the workspace `Cargo.lock`,
Rust toolchain declaration, and the worker/loader sources. The producer owns
the path list; it does not hash all of `code/` or claim whole-repository
closure. WASM and bundle digests and the declared import/memory limits are also
recorded.

The clean-check gate regenerates artifacts from the current tracked source
and requires byte equality with the recorded artifact hashes and manifest.
Changing a listed source without refreshing the manifest must fail. A second,
semantic mutant gate changes the blink GPIO polarity or 250 ms delay, rebuilds
the artifacts and manifest through the real producer, and then requires the
independent browser trace oracle to fail. This proves the trace test consumes
the generated program path rather than merely checking fixture text. No manual
manifest refresh or edited expected trace can count as a passing control.

The WASM import table is checked against the exact generated glue allowlist;
no WASI or browser networking/storage imports are allowed. The generated
module must declare the finite memory limit above. Loader or binding changes
must refresh the source manifest through the real producer, not by hand.

## 7. Acceptance tests

1. **Native adapter tests.** Exercise HELLO, CAPS, fixed blink upload, RUN,
   STOP, reset, invalid budget, malformed worker command, trace cap, and
   event-history clearing through the real BoardVmClient/LoopbackBoard path.
   Assert the literal GPIO/sleep prefix above, bounded result shape, and zero
   open handles after a normal STOP.
2. **Generated artifact checks.** Build the pinned `wasm32-unknown-unknown`
   artifact and glue, verify imports and finite memory, enforce the artifact
   size ceilings, and run the source-manifest byte-equality check. A stale
   listed input and each rebuilt GPIO/sleep semantic mutant must fail through
   the real producer and consumer path.
3. **Actual-browser test.** Launch the generated static app in pinned headless
   Chromium from a loopback-only static file server. The test must observe a
   real `WebAssembly` module executing in the worker, assert the exact expected
   trace prefix and report bounds, exercise reset and worker cancellation, and
   fail on console errors or CSP violations. Intercept all requests: accept
   only same-origin static page assets and the worker script; assert no request
   to any API/backend path or foreign origin. The server serves files only and
   is not part of the demo runtime.
4. **Policy and safety negatives.** The browser test attempts a worker-side
   `fetch` and a blob worker; CSP must block them and no request may reach the
   test server. Over-limit instruction budgets and worker messages fail before
   execution. Attempting memory growth beyond the declared maximum fails.
   Injected error-shaped strings are rendered as literal text and never create
   DOM elements.
5. **Static output.** The portfolio integration remains a later static-page
   task. When that page is implemented, it must retain the same CSP and
   network/resource budgets; this PF spec alone does not certify the site,
   publish an artifact, or make a deployment claim.

## 8. Explicit non-goals

- Replacing, merging with, or changing the terminal `sim://` endpoint (PF-047a).
- Replacing or duplicating the TCP virtual-board server used by SDK tests.
- Arbitrary user-authored bytecode, a generic browser SDK, device discovery,
  real serial/TCP/WebSocket/WebSerial/WebBluetooth connections, or board
  flashing.
- MCU, native firmware, or AOT execution and any timing claim about physical
  hardware.
- Implementing or deploying the portfolio page as part of this spec-only
  change.
