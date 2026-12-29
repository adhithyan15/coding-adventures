# PF-047b — Board VM Browser WASM Demo

- **Status:** Native adapter stage A is implemented in `code/packages/rust/board-vm-browser` and locally qualified against the merged BVMS00C runtime cleanup. WASM production/manifest stage B, browser worker/CSP stage C, and static-page/hosted-header stages D remain unimplemented and unqualified. The static products-site scaffold is on main; this work does not modify it.
- **Stable work item:** PF-047b in portfolio epic #20869. PF-047a (`sim://`) is already implemented; this is a separate browser presentation of the same in-process board.
- **Priority:** Independent design work. Board VM runtime reset, handle ownership, and protocol correctness remain ahead of the demo in implementation priority.
- **Implementation prerequisite:** reviewed and merged BVMS00C runtime reset/owned-handle cleanup (#20891). The demo MUST prove that STOP causes the real `FakeHal` to record GPIO close events; a zero `open_handles` report alone is not cleanup evidence.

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
the real `BoardVmClient<_, 256, 768, 768>`. It performs HELLO and CAPS through
that client and checks the returned descriptor against the loopback board
expected by this demo. It does not open a socket or consult browser APIs.

`run_blink` accepts only budgets from 1 through 1,000 instructions. It uses
the existing `BlinkProgram::onboard_led()` module writer (currently a 36-byte
module), uploads the result through BVM01, sends RUN with the requested bounded
budget, then sends STOP before returning. The upper bound is a deterministic
VM instruction limit, not a wall-clock guarantee. On an error after a
successful HELLO, the adapter attempts STOP, discards that run's event
storage, and returns a fixed error code. It never returns arbitrary Rust error
text or input data. After the BVMS00C prerequisite lands, STOP MUST be observed
to call `FakeHal::gpio_close` for every live token; the adapter must not
manufacture or simulate a close event itself.

`reset` discards and recreates the in-memory board/client session. The browser
uses it when the user requests a fresh run or when it recovers from a worker
failure. Since the board is only in memory, terminating the worker also
discards the entire simulated board state.

`DemoReport` contains only bounded scalar values and typed event records:

```text
demo_id="onboard-led-blink", run_status, instructions_executed,
stop_status, virtual_elapsed_delta_ms, stop_open_handles,
gpio_close_events, events[0..24], omitted_event_count
```

An event is one of `gpio_open(pin, output)`, `gpio_write(pin, high|low)`,
`gpio_read(pin)`, `gpio_close(pin)`, or `sleep_ms(duration)`. The adapter maps
HAL tokens to pins using opens observed in this session; the map is bounded by
the eight-handle limit and removes a token only after the real close event.
Unknown tokens fail closed. A fresh board begins with token 1; later runs on
the same board MUST be checked with the new token rather than assuming token 1.
`gpio_close_events` counts real `FakeEvent::GpioClose` observations across RUN
and STOP even when those records fall beyond the 24-entry display prefix.
`virtual_elapsed_delta_ms` is computed with checked subtraction from the
board's cumulative `now_ms` before and after this run. The event vector is
examined in place, at most the first 24 records are copied into the report,
the omitted count is computed from its bounded length, and then
`FakeHal::clear_events()` is called after each exchange. The whole unbounded
`Vec<FakeEvent>` MUST NOT be cloned or copied. No event history grows across
runs.

The worker accepts only structured messages of the form
`{type: "run", request_id, instruction_budget}` or
`{type: "reset", request_id}`. `request_id` is an integer from 1 through
`u32::MAX` (zero is reserved);
`instruction_budget` is an unsigned integer from 1 through 1,000. Before
calling generated WASM bindings, JavaScript MUST check `typeof value ===
"number"`, `Number.isSafeInteger(value)`, and the field's numeric range; it
MUST NOT coerce with `Number`, bitwise operators, or a `u16`/`u32` binding
conversion first. Reject `null`, strings, booleans, NaN, infinities,
fractions, negatives, zero as a request ID, `65537` as a budget, and `2**32`
as a request ID.

Admission is post-structured-clone: a worker can validate only after the
browser has cloned the message, so this limit is not a bound on the browser's
clone-time allocation. After clone, accept only a plain fixed-shape object
with exactly the allowed keys and primitive fields. Count its canonical
fixed-shape representation in schema order, defined as
`type=<tag>&request_id=<decimal>[&instruction_budget=<decimal>]` (literal field
names, the fixed `run`/`reset` tag, validated base-10 integer digits, and
delimiters), without generic `JSON.stringify`, getters, or input coercion; it
must be at most 1 KiB before WASM dispatch. This representation is tiny by
construction, but the limit is explicit and tested. Reject unknown
fields/message types immediately.
The request schema cannot carry module bytes, text, paths, or nested objects.
Responses use structured clone data, never HTML or arbitrary text.

## 3. Resource limits

| Resource | Limit and enforcement |
|---|---|
| Uploaded demo program | Fixed `BlinkProgram::onboard_led()` only; encoded module must fit the loopback's 512-byte program slot. No user-supplied module bytes. |
| Loopback runtime | `LoopbackBoard<512, 8, 8>`: 512 program bytes, stack depth 8, at most 8 handles. |
| BVM frame payload | At most 256 decoded payload bytes, matching HELLO's advertised limit. The current `LoopbackBoard::handle_raw_frame` does not enforce that advertisement globally, so the transport adapter MUST decode and reject oversized requests before dispatch and reject oversized responses before returning. |
| Client/frame buffers | Pin `BoardVmClient<_, 256, 768, 768>`; its payload, encoded request, and encoded response buffers are fixed at 256/768/768 bytes. The transport adapter independently caps incoming and outgoing encoded frames at 768 bytes and rejects lengths before slicing/copying. |
| VM execution | At most 1,000 instructions per RUN; accepted budget is 1–1,000. This bounds VM work only, not browser scheduling time. |
| HAL events | The fixed RUN budget permits at most 1,000 executed-instruction HAL events, plus at most eight actual close events from STOP. Tests must verify the one-event-per-instruction bound for this fixed module/runtime path and fail if exceeded. The returned trace contains at most 24 records and an exact omitted count; implementation examines the HAL vector in place and never clones it wholesale. |
| Worker message | After structured clone, accept only the fixed scalar schema described above; its canonical accepted representation is at most 1 KiB. This is not a bound on browser clone-time allocation. No module, arbitrary text, path, or nested object fields are accepted. |
| WASM artifact | At most 2 MiB raw. Generated worker bundle, including embedded WASM bytes, at most 3 MiB before compression. |
| WASM linear memory | Exactly one defined, unshared memory32; no imported or additional memory. It MUST declare a maximum no greater than 1,024 64-KiB pages (64 MiB). A binary-section parser MUST inspect all import and memory sections; `WebAssembly.Module.imports()` alone does not report memory maxima. |
| Wall-clock supervision | The parent page terminates the worker after 2 seconds for one request. This is a watchdog for a wedged worker, not a timing or throughput claim. A timed-out worker's result is ignored and its board state is discarded. |

These are application limits for one fixed demo. They do not establish a
general bound for arbitrary Board VM bytecode, every WASM host, or the wider
Rust workspace. The current `FakeHal` stores events in a `Vec`; its type is
not intrinsically capped. The 1,008-record bound is derived only from this
fixed program, VM budget, one-HAL-event-per-executed-instruction behavior, and
the eight-handle cleanup bound. If that premise changes, the producer must
stop accepting the result rather than trust a display truncation.

## 4. Independent behavior oracle

The expected GPIO/time behavior is literal and is not derived from the
browser adapter's returned trace. The fixed module is currently 36 bytes. Its
first three VM instructions push the pin, push the output mode, and call
GPIO-open. Therefore budgets 1 and 2 MUST report no GPIO open or close event;
budget 3 MUST report one open followed by one real close in STOP (after
#20891). For budgets with enough fuel to enter the loop, the known prefix
below matches the existing loopback test's 100-instruction background RUN:

```text
GpioOpen { pin: 13, mode: Output, token: 1 }
GpioWrite { token: 1, level: High }
SleepMs(250)
GpioWrite { token: 1, level: Low }
SleepMs(250)
```

The native adapter test and the browser test MUST independently assert these
budget boundaries. At each budget the run status is the background RUN's
`Running` report for budget exhaustion; STOP has its distinct `Stopped`
report. At budgets 1 and 2, STOP reports zero open handles and zero close
events because GPIO-open did not execute. At budget 3 and above, STOP reports
zero open handles and exactly one observed GPIO-close for the live token.
The trace prefix above is asserted only when the budget executed enough
instructions to reach those effects. The run report must identify the fixed
program and stay within the requested instruction budget. The
1,000-instruction browser run is a new acceptance point; its exact event count
and virtual-time sum MUST be obtained
from the actual producer during implementation and pinned against an
independent instruction-phase oracle before a numeric golden is committed.
Do not reuse or relabel the existing 100-instruction test as a 1,000-budget
receipt. The independent oracle MUST cover every accepted budget from 1
through 1,000, including the partial-loop boundaries, and report event counts
and `SleepMs` sums without calling the runtime or reading its trace to compute
expected values.

The dependency on BVMS00C/#20891 is mandatory: after STOP the trace MUST
contain the real `GpioClose` for every token that was opened, and the protocol
report must have zero open handles. These are separate assertions: a reported
handle count does not substitute for observing the HAL close. In the source
snapshot inspected for this spec, `Runtime::reset_vm` clears handle slots
without a HAL close, so the current `STOP` path does not meet this contract
and must not be marked as passing. Repeated runs on one
board MUST check token-to-pin mapping, cleared per-exchange event storage, and
virtual-time deltas; a fresh/reset board and a same-board second run are
separate cases. The UI may animate recorded `SleepMs` intervals at a visual
250 ms scale, but must label them virtual time and must not claim that the
browser waited for those durations while the VM ran.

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
img-src 'none';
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
message from an old worker is ignored unless both the originating Worker
object/generation and request ID match the currently active operation. Request
IDs may wrap or be reused; request ID alone is not a generation token. The
2-second watchdog uses the same termination path. An ordinary completed run
sends protocol STOP inside the WASM adapter; cancellation destroys the
in-memory board rather than claiming that a STOP frame ran.

The HTML document and worker script MUST both be served with the declared CSP
as HTTP response headers. Local Chromium acceptance uses a loopback static
server that sets and verifies those headers on each response. A static site
artifact or a successful local test does not prove that the production host
can emit them. The current GitHub Pages artifact/content workflow is not
accepted as a CSP delivery mechanism by itself; hosted delivery remains
blocked until browser-observed response headers meet this contract for both
the page and worker. No hosting configuration is added by this spec.

All visible messages are fixed UI strings selected by error code. The page
creates text nodes or writes to `textContent`; it never puts a worker message,
error, bytecode, or HAL value into `innerHTML`. Unknown error codes map to a
generic fixed message. This applies to the LED label and trace display too.

## 6. Artifact and source-drift contract

The static build generates the WASM module, wasm-bindgen glue, embedded worker
bundle, and an input/artifact manifest. The producer first resolves
`wasm32-unknown-unknown` dependencies and features from the locked workspace
with the exact production features. The hashed input closure MUST include
every reachable production, build, and procedural-macro crate's actual source
package and manifest; workspace/package manifests, `Cargo.lock`, `.cargo`
configuration, the exact `BUILD`/`BUILD_windows` invocation fronts,
target-specific cfg and feature resolution, Rust toolchain and target
components, wasm-bindgen/CLI, bundler and optimizer binaries/digests and
lockfiles,
adapter and embedding-site package manifests/lockfiles and bundler config,
worker/loader sources, generator scripts, and every file/environment input
read by build scripts or bundling. Build scripts and tools run under the
enforced closed-input policy in §6.1; an undeclared file read must be denied.
The environment policy guarantees that undeclared variables are absent; it
does not claim to detect a `getenv` call for an unset name. Tool identity uses
the pinned distribution/container digest and the digest of each executable
actually invoked; version strings alone are insufficient.
The producer must derive this closure from the resolved target graph plus
actual tool inputs; a hand-maintained list of only the Board VM crates is not
complete. Dev-only/test-only dependencies are not part of the shipped
artifact closure unless the generator actually consumes them.

Each manifest input has a canonical logical path plus content digest.
Repository inputs use workspace-relative paths; registry and tool inputs use
stable logical roots named below. Paths are normalized and sorted before
length-framed hashing; registry package checksums alone are not a substitute
for hashing the source actually compiled. The separately reviewed
import allowlist is an input. Generated artifacts and the manifest itself are
outputs, never members of the input closure. The manifest records the resolved
package IDs/features, compiler and target identity, input closure digest,
generated WASM/bundle digests, and the declared import/memory limits.
It MUST NOT contain the commit ID of the commit that contains that manifest:
that identity would be self-referential. The generated run receipt instead
records the checked-out Git revision, dirty-tree state, manifest digest,
producer command, relevant `BUILD`/`BUILD_windows` and CI gate identities, and
artifact digests outside the committed manifest. This
does not require hashing all of `code/` or claim whole-repository closure.

The clean-check gate regenerates artifacts from the current source/input
closure and requires byte equality with the recorded artifact hashes and
manifest. Changing a listed source without refreshing the manifest must fail.
A semantic mutant changes the blink GPIO polarity or 250 ms delay, rebuilds
the artifacts and manifest through the real producer, then executes the
generated module through its generated `wasm-bindgen` glue and an independent
trace oracle. If Stage B cannot execute the actual export through that
consumer path, the semantic mutant result remains pending for the Stage C
browser gate; it cannot be reported as a Stage B semantic pass. The actual
browser oracle remains independently required in Stage C. No manual manifest
refresh or edited expected trace can count as a passing control.

The WASM import table is checked by a real binary-section parser against a
separately reviewed, committed allowlist of exact function-import
module/name/kind triples. The allowlist is not generated from the same WASM
module being checked. Function imports are permitted only when their exact
triple is listed and their generated JavaScript implementation is reviewed;
prefix or module-wide wildcard entries are forbidden. No WASI or browser
networking/storage imports are allowed. All glue and worker wrapper bytes are
bound to the generated manifest, so an allowed import cannot silently gain a
new JavaScript implementation. Imported memory is forbidden. The same parser
reads the memory section and verifies the exact memory shape in §6.3; the
browser reflection API is not sufficient for this check. Loader or binding
changes must refresh the source manifest through the real producer, not by
hand.

### 6.1 Resolved build units and closed inputs

The target dependency inventory is anchored to `board-vm-browser`, the
production profile, and the exact enabled features. `cargo metadata
--filter-platform wasm32-unknown-unknown` and `cargo tree` are inventories,
not proof of what the build executed. Capture the actual locked target build
and its verbose compiler/build-script invocations. The closure includes every
selected WASM target crate, host-target build-script and procedural-macro
crate, and every file those units actually compile or read, including
`include_bytes!`/`include_str!` inputs and generated-source inputs. Record
target-specific cfg, feature sets, and the host/target unit distinction.

The isolated source mirror contains the actual workspace root manifest,
`Cargo.lock`, `.cargo` configuration, workspace member manifests and the
tracked target entrypoints Cargo inspects while loading the workspace, plus
the complete source for the resolved build closure and the exact `BUILD` and
`BUILD_windows` fronts. This mirrors real source bytes; no placeholders or
hand-written package substitutes are allowed. Hash these actual inputs, but
do not copy or hash unrelated package implementation trees merely to claim a
whole-repository closure. A changed workspace or dependency graph invalidates
the derived mirror and requires resolving it again.

Vendored registry inputs are addressed with stable logical identifiers such
as `registry/<crate>@<version>/<relative-path>` and their actual bytes are
hashed. Toolchain, target-component, compiler, `wasm-bindgen` CLI, bundler,
optimizer when invoked, and consumer-runtime executables use stable logical
names and executable digests. The OCI root-filesystem digest is recorded as a
system/tool input. The committed manifest contains no absolute host checkout,
cache, or temporary-directory paths. It may list workspace-relative logical
paths and content hashes; the exact Git revision and dirty-tree state belong
only in the external run receipt.

Pin the `wasm-bindgen` crate in the selected target graph and its CLI to the
same exact version; hash the actual CLI binary and the crate source compiled.
Pin the bundler and consumer runtime if used. An optimizer is not required if
the raw output meets the size ceiling; if one is invoked, its exact binary,
version, configuration, and inputs become closure members. Do not select an
import list or assume generated glue behavior from a version label alone.

### 6.2 Enforced sandbox and environment

The producer executes from a clean source mirror inside a pinned OCI
root-filesystem sandbox with network disabled. The sandbox mounts declared
inputs and toolchain roots read-only; only a private empty output directory
and private temporary/home/cache directories are writable. It receives no
host repository mount, host socket, undeclared inherited file descriptor,
credential, or ambient secret; only declared standard input/output channels
are available. Registry access is vendored and the build is locked and
offline. The source mirror contains no `.git` directory; build identity is
provided by the external receipt, not by a build script probing Git.

The runner starts the build with `env -i` and the exact documented variable
set and values needed by Cargo, rustc, the producer, and consumer. Undeclared
environment keys are absent. This does not make `getenv` calls observable; do
not claim that the producer detects attempts to read unset names. A benign
control that requires an undeclared variable must fail because the variable
is absent. A separate benign control that attempts to open an undeclared file
must receive a denied/missing-file result and fail its named assertion.

The filesystem and network sandbox enforces the boundary; syscall tracing is
an audit, not the enforcement mechanism. A pinned file/exec tracer runs in
the same sandbox as the build and follows all descendants. It records
successful and failed file opens plus executions. Successful reads and
executions map to a stable logical source/tool input digest or, for an
artifact created by a declared sandbox descendant during this run, to that
artifact's logical output path, content digest, and producing command. Writes
are permitted only under private output/temp roots. Kernel pseudo-files are
named individually under the pinned image/runtime contract. Failed lookups
are accepted only when the manifest names the exact logical path, operation,
and expected errno (for example, a Cargo optional-file probe returning
`ENOENT`); no directory-prefix allowance is sufficient. Unexpected opens,
resolutions, or executions fail the producer check. The tracer, runner, OCI
digest, and kernel-facing interfaces are recorded in the external run
receipt; host absolute paths are not written into the committed manifest.

The file-denial and unset-environment controls run through this same sandbox
entrypoint and environment construction. Two independent clean builds start
with empty output, target cache, temporary, and home directories and must
produce byte-identical WASM, glue, worker bundle, and input/artifact manifest.
Use a fixed source epoch/timezone/locale where required for deterministic
outputs. The Git commit identity is deliberately not injected into generated
artifacts or the committed manifest.

### 6.3 Binary structure and import authority

The parser validates the emitted core WebAssembly binary directly, including
magic/version, bounded section lengths, and the standard core section order
(including the DataCount section's specified position). Every non-custom
core section must be unique; custom sections may repeat in valid positions.
It rejects malformed lengths, duplicate non-custom sections, unsupported
memory flags, and custom page-size forms it does not implement. The parser
must not allocate from a declared section length until verifying that the
length fits within the bounded artifact. There must be exactly one
memory total, defined in the memory section: no imported memory and no second
defined memory. It must be unshared memory32 with an explicit maximum,
`minimum <= maximum <= 1,024` standard 64-KiB pages. Imported tables, globals,
and other non-function external resources are rejected. Each function import
must match exactly one separately reviewed allowlist entry by module, name,
and kind; no wildcard is allowed. The parser also rejects unallowlisted
function imports and every WASI, network, or storage capability.

This policy runs in the host-only `board-vm-browser-wasm-policy` component;
the checker is not linked into the browser WASM artifact. Its input API accepts
only the byte slice and the reviewed import allowlist. The artifact ceiling is
a fixed 2 MiB constant and cannot be widened by a caller argument. It rejects
oversized input before parsing. The allowlist is limited to 256 entries and
16 KiB combined UTF-8 module/name bytes, with duplicate `(module, name, kind)`
keys rejected before parse and indexed exact-key lookup. The check must not
clone unbounded caller strings or use prefix/module-wide matching.

The checker uses the existing `wasm-module-parser` for structural decoding,
but it MUST call its bounded parse API, not the legacy `WasmModuleParser::parse`
entry point. The bounded API carries a checked module-wide `max_total_locals`
budget across every function body and charges each local run before expanding
or appending it to an AST vector. It also retains the existing per-function
1,000,000-local rejection. The browser policy pins the aggregate limit to
262,144 locals. `parse()` remains behavior-compatible for existing callers;
it still has only the per-function cap and is not claimed to bound aggregate
local expansion. That legacy API gap is tracked separately; no untrusted demo
artifact may pass through it.

Parser positives include the actual built module and an in-memory fixture
with one defined unshared memory32, a finite allowed maximum, and two harmless
custom sections. Negatives
include imported or multiple memories, shared memory, memory64, missing
maximum, maximum above 1,024, minimum above maximum, malformed and duplicate
memory sections, duplicate standard non-custom sections, invalid ordering
(including DataCount), unsupported flags/page sizes, oversized/truncated
sections, non-function imports, and an unallowlisted function import. These
parser fixtures do not substitute for checking the actual generated binary.
The committed function-import
allowlist (for example,
`code/packages/rust/board-vm-browser/wasm/import-allowlist.json`) is reviewed
against the actual wasm-bindgen imports and their exact generated JavaScript
implementations before the first artifact is accepted. No names are
pre-approved from a crate/version guess.

The aggregate parser budget has a small safe regression independent of the
per-function ceiling: a valid two-function module with 2 locals in each body
parses at an injected total budget of 4; a second module with 2 locals and 3
locals parses each body below the old per-function limit but MUST fail at the
same aggregate budget of 4. A source mutant that resets the aggregate counter
for each body must be run against the named 5-local rejection assertion and
must fail it. No huge input or large-allocation stress case is needed. The
policy tests also pin the fixed 2 MiB input ceiling, exact allowlist entry and
byte-size boundaries, and duplicate rejection.

The in-repository parser establishes the encoded structure and policy fields;
it does not fully validate instruction streams or module typing. Run every
small binary fixture through a pinned independent WebAssembly engine using
`WebAssembly.validate`/`WebAssembly.compile`. Report these outcomes
separately: structurally malformed inputs rejected by the parser; structurally
accepted but engine-invalid inputs (for example, a well-formed function whose
body returns the wrong value type), rejected by the engine; engine-valid
modules rejected by the stricter demo policy; and modules accepted by both.
The engine-invalid/type-invalid fixture is not expected to fail the structural
parser. A bounded five-local module is engine-valid; it is rejected only by the
four-local injected parser limit in the parser unit control, so it is not
classified as malformed WASM. That 4/5 control qualifies the bounded parser
API, not a lower test limit on the public policy wrapper. The policy wrapper
must separately exercise its public entry point on a small allowed module and
show that production calls the bounded parser with its fixed constants. This
engine fixture gate is not a substitute for executing the actual generated
WASM export through its generated binding glue and the independent trace
oracle.

### 6.4 Generated-output boundaries

The producer binds output digests for the WASM module, generated
wasm-bindgen glue, and embedded worker bundle into the committed manifest.
Generated binaries/bundles stay in the disposable build-output directory and
are not committed as hand-maintained source artifacts. Only the deterministic
producer, worker/loader source, input manifest, and separately reviewed
function-import allowlist are maintained in source. If the Stage B consumer
runtime cannot execute the generated exports, defer semantic mutant
qualification to the real Stage C browser path and record the gap; do not
weaken the independent trace oracle or count a parser-only result as semantic
execution.

## 7. Acceptance tests

1. **Native adapter tests.** Exercise HELLO, CAPS, fixed blink upload, RUN,
   STOP, reset, invalid budget, malformed worker command, trace cap, and
   event-history clearing through the real BoardVmClient/LoopbackBoard path.
   Assert the literal GPIO/sleep prefix above, the exact 1/2/3 instruction
   open/close boundaries, bounded result shape, actual
   GPIO close event after STOP (after #20891), and zero open handles as a
   separate report assertion. Run every accepted budget 1–1,000 against an
   independent instruction-phase oracle with expected event counts and virtual
   sleep sums. Cover a fresh board, a second same-board run (including distinct
   token mapping and cumulative-time delta), and explicit reset/restart. Send
   over-768-byte encoded frames and over-256-byte decoded payloads through the
   actual adapter; assert rejection before board state changes, and similarly
   reject oversized responses before exposing them to the client.
2. **Generated artifact checks.** Build the pinned `wasm32-unknown-unknown`
   artifact and glue inside the closed producer sandbox, verify the actual
   binary against the exact function-import allowlist and memory contract,
   run parser negative controls, enforce artifact size ceilings, and compare
   two clean builds byte-for-byte. A stale listed input and each rebuilt
   GPIO/sleep semantic mutant must fail through the real producer and an
   actual generated-module consumer path. If the generated export cannot be
   executed in the Stage B consumer runner, defer that semantic mutant result
   to Stage C and do not mark it as a Stage B pass.
3. **Actual-browser positive test.** Launch the generated static app in pinned
   headless Chromium from a loopback-only static file server. The test must
   observe a real `WebAssembly` module executing in the worker, assert the
   exact expected trace prefix and report bounds, exercise reset and worker
   cancellation, verify the page and worker response CSP headers, and observe
   no console errors or CSP violations. Intercept all requests: accept only
   same-origin static page assets and the worker script; assert no request to
   any API/backend path or foreign origin. The server serves files only and
   is not part of the demo runtime.
4. **Separate policy/safety negative tests.** In a separate browser context or
   page that deliberately triggers violations, attempt worker-side `fetch`
   and a blob worker. Assert the precise `connect-src` and `worker-src`
   violation reasons and verify that no request reached the test server. Do
   not count expected violations from this negative run against the clean
   positive test. For both numeric fields, exercise null, strings, booleans,
   NaN, both infinities, fractions, and negatives; also test budget 65537 and
   request IDs zero and 2**32. Unknown keys and nested values fail before WASM
   dispatch. A binary-section parser rejects imported, additional, shared, or
   memory64 memories, a missing or over-limit maximum, and an import not
   present in the separately reviewed allowlist. A tiny real-browser memory fixture with a
   one-page maximum verifies that growing beyond that maximum fails without
   allocating the demo's full 64 MiB. Inject an error code containing markup;
   the UI shows its fixed generic message, includes no attacker-supplied text,
   and adds no DOM elements. A normal numeric HAL trace is rendered with
   `textContent`. Test stale
   responses with a prior Worker instance and a reused request ID; only the
   current Worker-generation/request-ID pair may update the page.
5. **Static output and hosting.** The portfolio integration remains a later
   static-page task. When that page is implemented, it must retain the same
   CSP and network/resource budgets. Before hosted acceptance, a browser test
   must observe the actual deployed HTTP headers on both HTML and worker
   responses. If the host cannot provide them, the demo must remain
   unhosted/blocked rather than treating artifact bytes or meta tags as an
   equivalent. This PF spec alone does not certify the site, publish an
   artifact, or make a deployment claim.

## 8. Staged implementation boundary

The first implementation slice is a native Rust crate at
`code/packages/rust/board-vm-browser`. Its public API is
`BrowserBoard::new()`, `BrowserBoard::run_blink(instruction_budget: u16)`, and
`BrowserBoard::reset()`, with typed `DemoError` and bounded `DemoReport`
values and public `DemoEvent` records. Export named limits for the 512-byte
program, stack 8, handles 8, 256-byte decoded payload, 768-byte encoded frame,
1,000-instruction RUN budget, and 24 returned trace records. `DemoError` uses
fixed variants and carries no arbitrary source/error text. It depends on the
real `board-vm-client`, `board-vm-host`, `board-vm-loopback`,
`board-vm-runtime`, `board-vm-protocol`, and `board-vm-ir` crates. The native
adapter uses the IR capability ID constants for its CAPS tuple checks; the
loopback's existing IR dependency remains the bytecode validator.
The stage uses no browser binding or platform export. It establishes the
protocol adapter, cleanup semantics, and native behavior oracle before any
WASM or page integration exists.

This native stage must check every budget from 1 through 1,000 against an
independent 11-instruction blink-loop phase model: GPIO-open is instruction 3;
within each loop the high write/sleep and low write/sleep occur at one-based
offsets 3, 5, 8, and 10. It checks instruction count, normalized event count,
the sum of virtual sleep durations, and token close behavior. Budgets 1 and 2
must not claim an open or close; budget 3 and above must observe one real
close after the reviewed runtime cleanup prerequisite. Fresh board, repeated
same-board, and reset behavior are separate cases. Frame admission is tested
through the actual native adapter before the loopback dispatch boundary.

### 8.1 Native adapter failure and qualification contract

The oracle uses literal bounds `1..=1_000` and a literal report prefix of 24;
it does not derive expected results from the adapter's exported constants.
Tests separately assert that the exported values remain 1,000 and 24. They
pin budgets 1, 2, 3, and 1,000, reject 0 and 1,001 before protocol exchange,
and compare every allowed budget against the independent phase model. Repeated
runs must observe distinct raw FakeHal tokens even though public traces
normalize those tokens to pins.

Construction verifies HELLO selected version 1, the echoed host nonce, the
loopback board nonce `0xB04D_1001`, board/runtime names, and the advertised
frame limit. Nonce correlation is not an authentication claim. It verifies
the actual CAPS board/runtime/limits and validates required
capability tuples by numeric ID, name, version, and flags: GPIO open `0x0001`,
GPIO write `0x0002`, GPIO close `0x0004`, and time sleep `0x0010` are
bytecode-callable version 1 capabilities; program RAM execution `0x7001` is a
protocol-feature version 1 capability. A matching name with a different ID,
version, or flags is a descriptor mismatch.

Every accepted RUN must finish protocol cleanup before returning any result,
including when the virtual clock wraps. `FakeHal::sleep_ms` advances its
`u32` clock with wrapping addition, while the public elapsed delta is a checked
per-run subtraction. The adapter computes the delta without returning early,
then captures the run trace and attempts STOP. Failed or unverified cleanup
takes precedence over `VirtualTimeOverflow`; after cleanup is confirmed,
an unrepresentable delta returns `VirtualTimeOverflow` instead of a successful
report. A deterministic rollover case advances the FakeHal clock to
`u32::MAX` with 65,537 `u16::MAX` sleeps, clears the setup log, and runs a
budget that executes one 250 ms sleep. It verifies a real close and a usable
fresh subsequent run or reset, with no wall-clock wait.

An empty token map is not evidence that STOP was acknowledged. The adapter
tracks an explicit cleanup-pending state after any STOP failure, including a
pre-dispatch transport error and a response lost after LoopbackBoard has
already processed STOP, even for budgets 1 and 2 with no GPIO token. New RUNs
remain quarantined until a successful STOP reports `Stopped`, reports zero
open handles, and all retained close candidates can be reconciled. `FakeHal`
logs `GpioClose` before its test-only close failure can be returned, so that
event is a close attempt; token custody is retired only after successful STOP
confirmation. Close candidates survive failed STOP responses so a retry can
confirm a close that occurred before its reply was lost. A pre-dispatch STOP
failure test is not evidence of a HAL close failure. On cleanup failure the
adapter retains the session and returns a typed error; `reset()` must obtain
the same verified STOP before replacing it.

Frame-boundary tests use the actual private transport. They pin 256-byte
decoded payload acceptance and 257-byte rejection, 768-byte response-buffer
acceptance and 767-byte pre-dispatch rejection, and encoded lengths 768 and
769 (the latter is rejected by the encoded-size guard). A deterministic
post-dispatch corrupted reply must fail through the returned-frame validator,
and an overreported response length must fail before slicing. The test records
that the valid request was dispatched before reply corruption, so deleting the
response-validation or reported-length guard makes the named test fail.

Before native publication, record whole-crate production-only source coverage
with the tool, exact source SHA, source/binary hashes, denominator, exclusions,
and retained raw profiles. Inline test code is excluded; production behavior
must not be excluded to improve the percentage. Run isolated source-bound
mutants in overlays separate from the real checkout: a GPIO polarity or sleep
duration mutation must fail the independent phase/time oracle; removing the
cleanup-pending guard, request-admission guard, or returned-frame validation
must fail its named regression. Keep each mutant's original source hash,
mutated hash, command, and output as separate receipts. Do not mutate the real
branch/worktree while a control runs.

Later stages are separate acceptance gates: (B) the target-resolved WASM
producer, manifest, binary-section/import checks, and source mutants; (C) the
same-origin worker, actual-browser CSP/network tests, cancellation, and static
portfolio embedding; (D) hosted page/worker response-header observation. The
native crate alone earns no WASM, browser, site, or hosted-demo claim.

### 8.1.2 Native Stage A2 public-input and constructor controls

Stage A2 closes two verification gaps in the native adapter without changing
its public API or adding a test-only transport hook.

The public integration test in `code/packages/rust/board-vm-browser/tests/native_behavior.rs`
constructs `BrowserBoard` through
`BrowserBoard::new()`, then calls `run_blink` with literal budgets `0`,
`1_001`, and `u16::MAX`. Each call must return exactly
`DemoError::InvalidInstructionBudget`. On the same board, a subsequent
`run_blink(1)` must succeed and match the independent budget-1 oracle: one
instruction, `Running` RUN status, `Stopped` STOP status, zero reported open
handles, zero close events, an empty normalized event trace, and zero virtual
elapsed delta. It then calls public `reset()` and verifies that
`run_blink(3)` succeeds with exactly a `GpioOpen { pin: 13, mode: Output }`
followed by `GpioClose { pin: 13 }`, one reported close event, zero reported
open handles, and normal RUN/STOP statuses. These follow-on assertions make stale
protocol/HAL effects from rejected budgets visible without inspecting private
transport state. The existing in-crate dispatched-frame counter remains a
separate private unit witness; it is not presented as public API evidence.
Expected error variants, event values, and sequence are literal contract
values, not values inferred from the subject implementation. The existing
all-budgets independent oracle remains unchanged.

The disposable constructor-control test is named
`public_constructor_rejects_bad_caps_with_descriptor_mismatch` and is added
only to `code/packages/rust/board-vm-browser/tests/constructor_descriptor_control.rs`
inside each isolated copy. It contains only the public constructor call and
the literal expected typed error; it cannot inspect `BrowserTransport`, the
loopback's internal descriptor structure, or private adapter state.

Constructor validation also receives a two-layer source-bound control. In an
isolated copy of the exact qualified package/dependency source closure, a
dependency fixture changes one required CAPS tuple while keeping the CAPS
wire response well-formed and decodable (for example, change only the flags
for `gpio.open` from bytecode-callable to protocol-feature). A control-only
integration test calls the public `BrowserBoard::new()` and asserts exactly
`Err(DemoError::DescriptorMismatch)`. The fixture edit must not change the
subject assertion or derive its expected error from the descriptor bytes.
This proves that the dependency can deliver a bad peer and that the subject
constructor rejects it with the specified typed error.

The subject-guard control uses that same bad-peer fixture and the same
control-only integration test, but applies a separately identified mutation
to the subject constructor that bypasses the CAPS `descriptor_matches`
rejection. The expected `DescriptorMismatch` assertion must then fail by
observing that construction succeeds. A failure caused only by the malformed
dependency fixture, compilation, or setup does not count as a killed subject
control. Record the unmodified subject pass and the guard-bypass failure as
separate named outcomes. The negative fixture and subject mutation are
confined to hash-recorded disposable copies; canonical package source and
public constructor behavior remain unmodified.

Before either control is applied, record the exact Git revision, workspace
`Cargo.toml` and `Cargo.lock`, the `board-vm-browser` package source and
manifest, and every path dependency source/manifest used by its resolved
locked package graph. At the reviewed native-stage graph this means the
`board-vm-ir`, `board-vm-client`, `board-vm-host`, `board-vm-loopback`,
`board-vm-protocol`, and `board-vm-runtime` package manifests and compiled
source, plus `board-vm-browser`; `board-vm-client` and `board-vm-loopback`
reuse members of that same set. Confirm this exact set from locked host-target
Cargo resolution on the tested head instead of assuming it remains stable.
Include any build script, generated source input, target-specific config, or
additional dependency if actual Cargo resolution/build commands use one.
Each control receipt records the per-file source hashes,
the single intentional fixture or subject mutation, target directory, Rust
toolchain identity, exact command, process status, and raw output. Build and
test the control copies with the repository's existing locked package
recipes; keep separate target directories for the baseline, malformed-peer
fixture, and subject-guard mutant. The constructor control test is injected
only into each disposable copy because the canonical in-process peer has a
valid descriptor; do not add an impossible public injection API merely to
make the fixture selectable. Review the named error assertion itself and
confirm that the guard-bypass run reaches and fails it.

Stage A2 reports the measured production-source coverage for the exact final
head and test command, including line/region denominators and any uncovered
branches. These cases close only the named public validation and constructor
guard gaps; they do not establish browser, WASM, physical-board, or exhaustive
package coverage.

### 8.2 Open decision: what the demo's instruction budget means now

**Status: undecided, and the crate's tests fail until it is decided.** This
section records a decision the owner has to make. Nothing in
`board-vm-browser` has been changed for it.

#### What changed underneath

`board-vm-runtime` no longer compares its budget before every instruction.
It checks at three kinds of check point: slice entry, immediately after a
taken backward jump, and when a capability call that may have waited
returns (BVM03, "Instruction Budget"). A run with budget `b` is stopped at
the first check point at which it has executed at least `b` instructions;
the reported instruction count is still exact. The fixed blink module is 3
setup instructions and an 11-instruction loop whose two sleeps return 5 and
10 instructions into each lap, so its check points, counted from the start
of the run, are

```text
lap k (from 0):   3 + 11k + 5     first sleep returned, LED high
                  3 + 11k + 10    second sleep returned, LED low
                  3 + 11k + 11    jumped back to the top of the loop

8, 13, 14,  19, 24, 25,  30, 35, 36,  ...
```

and a run with budget `b` executes up to the first of them that is at least
`b`.

| Budget | Executed before | Executed now | Board state at the stop, before | now |
| --- | --- | --- | --- | --- |
| 1, 2 | 1, 2 | 8 | pin not opened | opened, LED high, one sleep done |
| 3 | 3 | 8 | opened, never written | as above |
| 4 to 8 | 4 to 8 | 8 | part-way through the first half | as above |
| 9 to 13 | 9 to 13 | 13 | part-way through the second half | one full blink done, LED low |
| 14 | 14 | 14 | at the top of the loop | the same |
| 15 to 19 | 15 to 19 | 19 | part-way through the second blink | LED high, three sleeps done |
| 1,000 | 1,000 | 1,003 | part-way through the 91st | 91 blinks done, before the jump |

(An earlier form of this section, written when the backward jump was the
only check point inside a slice, gave 14 for every budget up to 14 and 1,004
for 1,000. The check point after a waiting call was added for a security
reason, described in BVM03, and moved these numbers.)

Sections 2, 3, 4, 8, 8.1 and 10 of this document, and the adapter, describe
the "before" columns. `run_blink` checks its own reports against them
(`instructions_executed == budget`, one open handle only from budget 3, no
more observer events than the budget) and so now refuses its own runs:
`run_blink(1)` returns `RunFailed` or `TraceLimit`.

#### Option A: the demo becomes lap-granular

The budget keeps its name and means "run at least this many instructions,
then on to the next sleep or the end of the lap". What a visitor of the page
sees change:

1. **The count shown is not the number typed.** A budget of 100 reports 101
   instructions executed; only budgets that are themselves check points
   (8, 13, 14, 19, ...) report themselves.
2. **The three teaching states at the bottom disappear.** Budgets 1 and 2
   ("nothing has happened yet: no pin is open") and budget 3 ("the pin is
   open and nothing has been written") all become "the LED is on and has
   been for one sleep". Every
   run opens D13, every STOP closes exactly one handle, and the zero-handle
   STOP paths (section 8.1's budgets 1 and 2) can no longer be reached from
   the page.
3. **A run stops only after a sleep.** A stop is either after the first
   sleep (LED high), after the second (LED low), or one instruction later
   at the top of the loop (LED low, nothing else different). "LED left
   high" and "one sleep of two done" can still be shown; a stop between a
   write and its sleep cannot. Virtual elapsed time still steps by 250 ms.
4. **1,000 budgets give 272 different outcomes.** Three per lap for 90
   laps and two in the 91st; budgets 4 to 8 are indistinguishable, and so
   on. A third of the outcomes (the stops at the top of the loop) differ
   from their neighbour only in the count. The control would be more honest
   as a number of half-blinks from 1 to 182.
5. **The stated limits move.** "At most 1,000 instructions per RUN" becomes
   at most 1,003 for this module (in general `budget - 1 + L`, BVM03). The
   event bound of one per instruction still holds against the executed
   count, not against the budget: 365 observer events at the top budget,
   plus the close.

What has to be rewritten: the three checks in `run_blink` and
`valid_run_observer_snapshot`; the independent phase oracle (section 4,
section 8), which reduces to a count of half-blinks; the literal 1/2/3 boundary
assertions; section 3's table; and the 15 tests listed below.

What it costs elsewhere: nothing. The runtime, the loopback board and real
boards all already behave this way, so the page shows what a board does with
the same `RUN` frame.

#### Option B: a separate single-step entry point

The runtime gains a second way to execute: exactly `n` instructions, checked
one by one, in a function of its own outside the hot loop. The loopback board
used by the demo runs through it. What changes for a visitor: **nothing**.
Every row of the "before" columns stays true, all 1,000 budgets stay
distinct, the teaching states and the mid-blink stops remain, and the 15
tests pass unedited.

What it costs elsewhere:

1. **Two execution paths to keep equal.** The stepping function must decode
   and execute every instruction exactly as the hot loop does, or the page
   demonstrates an interpreter that boards do not run. That needs a
   differential test (stepping `n` times against one slice, at every point
   where the two can be compared) and stays a standing obligation whenever
   an opcode changes.
2. **The page stops showing what a board does with the same frame.** A `RUN`
   with budget 3 sent to a real board executes 8 instructions; the demo
   would show 3. Either the demo says so on the page, or the protocol gains
   a distinct request (a `STEP`, or a flag on `RUN`) that boards may refuse,
   so that the two meanings never share one frame.
3. **`board-vm-loopback` has to choose.** Its `RUN` handler serves both this
   demo and the protocol tests. If it steps exactly, its own
   `public_observer` test goes back to 3 instructions for a budget of 3 and
   the loopback board stops being a model of a real board's `RUN`; if it
   does not, the demo needs its own entry into the loopback board.
4. **Footprint.** The stepping function is dead weight on a board unless it
   is compiled only for hosts.

It costs the hot loop nothing: the per-instruction check lives in the other
function.

#### Tests that fail while this is open

In `board-vm-browser`, 15 tests. Unit tests (13):
`adversarial_snapshot_controls::public_budget_bounds_remain_separate_from_snapshot_profile`,
`tests::bounded_observer_boundaries_preserve_counts_and_real_stop_close`,
`tests::every_allowed_budget_matches_the_independent_phase_time_and_close_oracle`,
`tests::failed_reset_keeps_the_existing_board_until_cleanup_retry_succeeds`,
`tests::high_budget_lost_stop_reply_recovers_after_hal_loss`,
`tests::high_budget_predispatch_stop_failure_recovers_after_hal_loss`,
`tests::invalid_budget_does_not_start_a_protocol_exchange`,
`tests::lost_stop_reply_quarantines_even_when_run_opened_no_handles`,
`tests::predispatch_stop_failure_quarantines_zero_handle_runs`,
`tests::repeated_runs_use_new_tokens_and_report_per_run_time_deltas`,
`tests::reset_recreates_the_real_board_only_after_cleanup`,
`tests::runs_the_real_loopback_blink_and_reports_real_stop_close`,
`tests::virtual_clock_wrap_reports_error_only_after_real_stop_close_and_recovery`.
Integration tests in `tests/native_behavior.rs` (2):
`public_adapter_matches_independent_oracle_for_every_allowed_budget`,
`public_invalid_budgets_leave_the_session_usable_through_run_and_reset`.

They fail because the adapter rejects its own runs, not because of a fault
in the runtime. They are left failing on purpose: each one states a product
behaviour that one of the two options keeps and the other removes.

## 9. Explicit non-goals

- Replacing, merging with, or changing the terminal `sim://` endpoint (PF-047a).
- Replacing or duplicating the TCP virtual-board server used by SDK tests.
- Arbitrary user-authored bytecode, a generic browser SDK, device discovery,
  real serial/TCP/WebSocket/WebSerial/WebBluetooth connections, or board
  flashing.
- MCU, native firmware, or AOT execution and any timing claim about physical
  hardware.
- Implementing or deploying the portfolio page as part of this spec-only
  change.

## 10. Reviewed bounded HAL-observer contract

The fixed closed-blink adapter treats `DemoReport::omitted_event_count` as
the presentation omission count, including events omitted from the retained
HAL prefix. It does not invent details for events the bounded observer could
not retain. RUN validation is limited to this closed profile: observer flags
must agree with a nonsaturated drop count; a dropping snapshot must retain the
128-event prefix; budgets 1–2 require an empty retained prefix and a RUN
report with zero open handles; budgets at least 3 require a first D13 output
open followed only by matching-token writes and 250 ms sleeps, a RUN report
with one open handle, and a real confirmed STOP close; and retained plus
dropped events must not exceed the requested instruction budget.

The observer is reset between RUN and STOP without clearing token custody, so
STOP observes a fresh real close. STOP observer loss, failed STOP, or an
unverified cleanup report preserves the existing cleanup quarantine and retry
contract. This section specifies the finite native closed-blink adapter only;
it makes no qualified runtime, browser, WASM, hardware, or physical-timing
claim.
