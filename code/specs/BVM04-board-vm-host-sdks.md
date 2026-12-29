# BVM04 - Board VM Host SDKs

The first TypeScript host-client implementation is split into reviewable
protocol/session slice [BVM04a](BVM04a-typescript-board-vm-client-03a.md) and
deferred program/facade slice [BVM04b](BVM04b-typescript-board-vm-client-03b.md).
03a does not provide upload, execution, or a complete hardware SDK.

## Overview

Board VM is useful only if it feels natural from many programming languages.
The host SDK contract defines how JS, Python, Ruby, Java, Lua, and CLI clients
talk to the same board through the same binary protocol and bytecode IR.

The SDKs are language-native at the surface, but boring underneath:

```
language API -> shared operation model -> BVM bytecode/protocol -> transport
```

The board must not know which language produced the bytes.

## Layer Position

```
User code in JS / Python / Ruby / Java / Lua
        |
        v
Language-specific SDK facade
        |
        v
Shared BVM client model
        |
        v
BVM01 protocol + BVM02 bytecode
        |
        v
Serial / WebSerial / BLE / TCP
        |
        v
Board VM runtime
```

## SDK Layers

Each SDK should be split internally into five layers.

| Layer | Responsibility |
|---|---|
| Transport | Open/read/write bytes for serial, WebSerial, BLE, TCP, etc. |
| Codec | Encode/decode BVM01 frames and payloads |
| Client | Request/response, timeouts, retries, board descriptor cache |
| Compiler | Turn high-level operations into BVM02 bytecode |
| Facade | Language-native `board.pin(13).output()` style API |

Only the facade should feel different across languages. The codec and compiler
must be validated by shared golden vectors.

## Reference API Shape

The language-specific spelling can vary, but the conceptual API should be the
same.

```typescript
const board = await BoardVm.connect({ path: "/dev/tty.usbmodem101" });
const led = await board.pin(13).output();

await led.high();
await board.sleepMs(250);
await led.low();

await board.eject("blink", async program => {
  const led = await program.pin(13).output();
  while (true) {
    await led.high();
    await program.sleepMs(250);
    await led.low();
    await program.sleepMs(250);
  }
});
```

Equivalent Python:

```python
board = await BoardVm.connect(path="/dev/tty.usbmodem101")
led = await board.pin(13).output()

await led.high()
await board.sleep_ms(250)
await led.low()
```

Equivalent Ruby:

```ruby
board = BoardVm.connect(path: "/dev/tty.usbmodem101")
led = board.pin(13).output

led.high
board.sleep_ms(250)
led.low
```

All three examples must eventually encode the same operations.

## Device abstractions (BVM26)

Added for BVM26 (device abstractions: sensors, drivers and composed
systems), in its wording. It is a proposed design; this section records
what it asks of a host SDK so that the two documents agree before code.

Think of four floors in a building. Each floor talks only to the one below:

```text
 4  composition   schedule, filter, threshold, several devices   (your language)
 3  device        a typed object: temperature in °C, g, pressed  (your language)
 2  driver        one part's register map and arithmetic         (Rust, once)
 1  bus           I²C / ADC / PWM / GPIO operations              (Board VM calls)
```

- **Floors 1 and 2, the bus and the drivers, are written once, in Rust**
  (`board-vm-drivers`): each part's register map, its arithmetic, the
  transactions it sends, and the typing of its faults.
- **Floors 3 and 4, device objects and composition, are written in each
  language**, idiomatically, as thin layers over that one implementation.
- **No language package may re-implement a driver's register map, its
  arithmetic or the transaction it sends.**
- A language reaches the Rust drivers in one of two ways: Python, Ruby and
  Elixir through their native extension; Lua and AWK through
  `board-vm-session` (BVM04h). There is no third.

Its scope is Python, Ruby, Elixir, Lua and AWK. The TypeScript, Go, Java, C#
and C clients are out of scope for it.

**Handles: authority is per part.** The facade's entry points for a device
are sealed handles, each for one part, and each can be claimed once:

```text
board.i2c(1).device(0x76)          one address on one bus
board.pin(13).output()             one pin, one mode
board.pin(2).input(pull="up")
board.pin("A0").analog()
board.pin(9).pwm()
```

A device accepts only handles, never the board. The reference shape above
uses the same spelling.

**Errors.** BVM26 has one taxonomy across the five languages: every error
carries a `kind`, an `effect` (`not_sent` or `unknown`: whether the board
may have acted) and a `message`, and the fields that apply. No BVM26 kind
has the name of a BVM04h kind; its table maps every BVM04h kind and every
board code to one of its own. The fields this document's "Error Handling"
preserves are carried inside it (`board_code`, `offset`).

**Outputs.** An SDK must not let an output's object claim more than the
board has answered for: an actuator's state is `driven`, `unknown` or
`not_driven`, each with the host-clock time of the board answer that
established it. A first drive follows latch before direction (BVM14).
Whether an output stays driven across programs is BVM26's session-held
resources (BVM22 bit 22), pending the owner's approval.

## Live control: uploads, runs and stopping (BVM27)

Added for [BVM27](BVM27-live-control.md). Every SDK with a client layer
implements this; the Rust client is the reference.

**Upload.** `upload(program_id, module, policy)` sends a module of any
length up to the board's `max_program_bytes`:

- It refuses locally a module longer than the host table's
  `max_program_bytes` (`ModuleTooLarge { len, max }`), and any payload above
  the board's `max_frame_payload`.
- It splits the module by the `max_chunk_bytes` the board states in its
  `PROGRAM_BEGIN` response, one chunk in flight, and checks every value a
  response carries before using it (BVM01, "Host operation response
  mapping"). A response that fails a check is a protocol error and the
  session is not reused.
- The **policy** says whether the upload may drop the program it replaces
  when both do not fit (`discard_first`), and whether to send the bytes
  even if the board already holds them (`force`; every flow that ends in
  `STORE_PROGRAM` sets it).
- The recovery from each upload error is BVM27 1.6. Upload errors are no
  longer all fatal.
- `UploadReport` gains `chunks`, `retries`, and
  `replaced: Fresh | Atomic | Discarded | AlreadyLoaded`.

**Run, stop, wait, status.**

```rust
let run = client.start_run(program_id, flags, budgets)?;   // RUN sent
run.stop()?;                    // may be called while the run is in flight
let report = run.wait()?;       // the RUN's report
```

- `run()` remains, as `start_run(..)?.wait()`.
- `wait_or_stop(&StopSignal)` takes a flag another thread may set (a Ctrl-C
  handler); it sends `STOP` when the flag is set and collects both reports.
- `status()` sends `RUN_STATUS` and returns the board's last-run record. It
  is how a host learns that a background run ended on its own.
- Every `RUN` carries the session number from the client's own `HELLO_ACK`.
- The client checks both budgets against the host table's caps and the
  `background_runs` bit before sending (`BackgroundRunsUnsupported`).
- Deadlines are derived from what was asked for (BVM27 2.8). When a
  foreground `RUN` passes its deadline the client asks `RUN_STATUS`; it
  sends the `RUN` again only when the board is still in its session and the
  record shows the request never started.

**New client errors.** `SessionLost` (another `HELLO` has happened; the
outcome of the `RUN` is unknown), `BoardReset` (the boot nonce changed, or
the board answered `NoSession`; the run is gone and is not sent again),
`BoardUnresponsive`, `BoardBusy`, `LinkLost`, `ModuleTooLarge`,
`PayloadExceedsBoardLimit`, `BoardFrameLimitUnusable`, `ResponseTooLarge`,
`BackgroundRunsUnsupported`. In each of the first three the client reports
and leaves the decision to its caller, because a second run of a program
that moves an actuator is worse than an error.

**New board codes.** Every SDK maps `0x0006 Busy`, `0x0007 NoSession`,
`0x0008 StaleSession`, `0x0210` to `0x021A` and `0x0221 BudgetNotAllowed`
(BVM01) to a named error. `ErrorPayload.bytecode_offset` is renamed
`detail`; the preserved field list below carries it under that name, and an
SDK presents it as a bytecode offset only for run-time and validation
errors.

## REPL Contract

The first CLI REPL can be line-oriented:

```
bvm> connect /dev/tty.usbmodem101
connected arduino-uno runtime=bvm-rust-0.1
bvm> caps
bvm> gpio 13 output
handle 1
bvm> write 1 high
ok
bvm> sleep 250
ok
bvm> write 1 low
ok
bvm> eject blink examples/blink.bvm
stored slot 0 boot=run
```

The REPL is not the protocol. It is a friendly host client that uses the same
messages and bytecode as every SDK.

## Simulated Board Endpoint (`sim://`)

A person with no hardware must be able to run the whole REPL loop. The
`sim://` endpoint scheme selects an in-process board instead of a serial port,
socket, or radio:

```
$ board-vm sim                          # same as: board-vm repl --endpoint sim://
board-vm> caps
board-vm> blink
[sim] D13 open Output
[sim] D13 HIGH
[sim] sleep 250 ms
[sim] D13 LOW
board-vm> stop
```

Contract:

- The simulated board is the loopback board (`board-vm-loopback`): it speaks
  the real wire protocol and runs uploaded bytecode on the real runtime with a
  recording fake HAL. The simulator adds no protocol behaviour of its own.
- It is attached behind the same `RawFrameTransport` trait as serial, TCP, and
  Bluetooth, so `repl`, `smoke`, and `bootloader-reboot` accept `sim://`
  unchanged. `smoke` reports `transport=simulator`.
- After each exchange the host prints every new HAL event as `[sim] D<pin>
  <HIGH|LOW|open|read|close>` or `[sim] sleep <ms> ms`, capped per exchange so
  a runaway program cannot flood the terminal.
- `sim://` cannot be combined with `--port`, and `board-vm sim` takes no
  `--port`/`--endpoint`.
- `eject blink --out <path>` never needs a board, so it works unchanged beside
  the simulator.
- A mistyped REPL line prints `error: ...` and re-prompts; it does not end the
  session, because for the simulator that would discard the board's state.

## Board Discovery

SDKs should support explicit and assisted connection.

Explicit:

```
connect(path="/dev/tty.usbmodem101", baud=115200)
```

Assisted:

```
discover()
  -> list serial ports
  -> try HELLO on likely ports
  -> return BoardDescriptor entries
```

Discovery must be conservative. It should not spam arbitrary serial devices
with long messages. A single short `HELLO` with timeout is acceptable.

## High-Level `HELLO_ACK` Validation

Successful structural decoding of a `HELLO_ACK` is not sufficient to establish
a host session. The high-level Rust client validates the decoded values
against the outstanding `HELLO` before returning `HelloAckInfo`:

- `selected_version` must be inside the outstanding offer and supported by the
  client. The current Rust client offers and implements only version `1`, so
  it accepts `1` and rejects every other `u8` value.
- `host_nonce` must exactly echo the nonce from that same outstanding request.
  The nonce is a correlation value, not authentication or replay protection.
- Unsupported selected versions and nonce mismatches return typed client
  errors. Use `ProtocolError::UnsupportedVersion(selected_version)` through
  the existing `ClientError::Protocol` wrapper for the unsupported version;
  use a narrowly typed client error carrying expected and received nonce values
  for a nonce mismatch. Do not report a nonce mismatch as a transport error,
  frame request-id mismatch, or message-type mismatch.
- A failed validation returns an error from that handshake operation. This
  contract does not promise that the client closes, resets, or invalidates the
  transport or a wider session; the current API does not implement such
  lifecycle behavior.

The protocol decoder remains structural: direct `decode_hello_ack` calls may
decode all 256 `selected_version` values. The high-level API is the semantic
boundary that enforces the outstanding offer and implementation support.

CLI operations must stop at a failed initial handshake. `smoke` must not query
capabilities, upload, run, ping, or stop after a bad acknowledgment. `repl`
must return the handshake error without displaying the prompt or consuming
scripted REPL commands. `bootloader-reboot` must not issue
`BOOTLOADER_REBOOT`. Test these flows with an actual public CLI routine and a
transport that records request types; a bad acknowledgment must produce only
the one `HELLO` exchange. The REPL may have printed its connection label before
attempting `HELLO`, but it must not enter its command loop on failure.

## Golden Vectors

The repository should contain shared fixtures:

```
code/fixtures/board-vm/protocol/
  hello.json
  hello.raw.hex
  caps-report.json
  caps-report.raw.hex

code/fixtures/board-vm/bytecode/
  blink.json
  blink.hex
  gpio-write-high.json
  gpio-write-high.hex
```

Every SDK must prove:

1. JSON model -> bytes equals `.hex`.
2. bytes -> JSON model equals `.json`.
3. High-level blink builder -> `blink.hex`.

The Rust client handshake tests additionally drive the high-level public
`BoardVmClient::hello` API over a real `RawFrameTransport` response for all 256
selected-version bytes, with an independently specified acceptance table.
Check matching nonce boundaries (`0`, `1`, and `u32::MAX`) and the three
boundary mismatches separately from a named test for all 32 single-bit
mismatches of a fixed nontrivial nonce. The nonce-guard mutant must be run
against that single-bit test and fail on one of its 32 cases.
Include one public-API source mutant per validation guard: a version-check
bypass must fail the exhaustive version matrix, and a nonce-check bypass must
fail the single-bit mismatch matrix. Keep each mutant isolated from the real
checkout and require the named public assertion to fail.

CLI acceptance tests use bad HELLO acknowledgments through the public smoke,
REPL, and bootloader-reboot routines. They assert that no request following
HELLO is written (including capability query and `BOOTLOADER_REBOOT`) and that
the handshake error is returned. These tests prove operation ordering only;
they do not claim transport invalidation after an error.

This is the mechanism that keeps Ruby, Python, JS, Java, Lua, and Rust honest.

## Eject Contract

An SDK can eject in three ways, depending on board support and host tooling:

| Eject mode | Requirement | SDK action |
|---|---|---|
| `store` | board reports `supports_store_program` | upload module with `force` and send `STORE_PROGRAM` with the module's length and CRC-32, which the board checks against what it holds (BVM27) |
| `firmware` | board package supports firmware generation | emit or flash runtime + embedded module |
| `artifact` | user wants files only | write bytecode module and manifest |

The eject manifest:

```json
{
  "format": "board-vm-eject-v1",
  "board_id": "arduino-uno",
  "runtime": "board-vm-rust",
  "program": "blink.bvm",
  "bytecode_sha256": "...",
  "capabilities": ["gpio.digital@1", "time.sleep@1"],
  "entry": "main"
}
```

SDKs must validate the program against the board descriptor before ejecting.
Firmware upload and artifact handoff must use the Rust-owned target upload
profile for the selected board. Language SDKs can wrap that profile in native
ergonomics, but they should not hard-code whether a board flashes through
Arduino CLI, ESP ROM serial upload, UF2 mass storage, or another adapter.
SDKs should ask the Rust language core for the upload plan so artifact kind,
serial or mount-path requirements, bootloader reset behavior, Arduino CLI
platform/FQBN metadata, board-specific port hints, and transfer steps remain
shared across Ruby, Python, Lua, Java, JS, and future CLIs. Arduino CLI plans
must preserve whether the board expects an onboard USB serial bridge, a native
USB bootloader port, or an external serial adapter so frontends do not infer
that from board names.
For Arduino CLI targets, SDKs should use the Rust-owned execution plan after
port and firmware-image selection so argv construction, reset delegation, and
runtime rediscovery expectations stay shared even when the language layer owns
the final process launch. SDKs should ask Rust for the process-launch contract
derived from that plan so executable, argv, stdio capture modes, success exit
codes, and rediscovery hints stay uniform across language adapters. SDKs should
feed the resulting Arduino CLI exit code, stdout, and stderr back into Rust
language core so upload status, retryability, port-selection, board-package
install, firmware-artifact, and rediscovery hints stay shared too.
After a successful Arduino CLI upload, SDKs should also ask Rust for the
runtime handoff port. Native USB targets should use Arduino CLI's reported
`New upload port:` value when present and otherwise keep the Rust-owned
rediscovery hint with the selected upload port; USB serial bridge and external
adapter targets should reuse the selected port.
For runtime serial connections, SDKs should ask Rust for the serial open plan
before touching the OS port. That plan keeps baud rate, timeout, stale-byte
clearing, DTR/open-settle behavior, endpoint scheme, and Board VM wire protocol
shared across CLI, Ruby, Python, Lua, Java, JS, and future frontends while the
language adapter still performs the platform-specific open/read/write call.
When a frontend receives a `serial://...` endpoint string from that plan or from
a user-facing CLI surface, it should parse the endpoint through the Rust-owned
serial endpoint helper and then apply the same serial open plan instead of
maintaining a parallel endpoint scheme table.
TCP endpoint strings should follow the same boundary: frontends should ask Rust
for `tcp://...` or bare `host:port` endpoint metadata and keep their local code
to the platform-specific socket open/read/write call.

Selector handling follows the same ownership boundary. If a frontend receives
an Arduino CLI FQBN such as `arduino:renesas_uno:nanor4`, it should ask the Rust
language core to resolve that selector instead of maintaining a language-local
board mapping. Shared package selectors may return multiple board targets so
variant choices, such as Opta Lite/RS485/WiFi, remain explicit.

## Error Handling

Every SDK maps protocol errors to language-native exceptions or result types,
but preserves:

```
code
name
request_id
program_id
detail          (was bytecode_offset; BVM01)
message
```

Session response admission follows BVM01: a successful reply has flags exactly
`0x02` (`is_response`), a nonzero outer request id matching the outstanding
request, and the expected response type. An error reply has flags exactly
`0x06` (`is_response | is_error_response`), type `ERROR`, and an inner
`ErrorPayload.request_id` matching that same outer and outstanding id. The
`response_required` bit is clear on all replies. Generic frame codecs remain
structural and do not perform these session checks.

A complete SDK decodes a valid `ERROR` payload into its language-native remote
error while preserving the fields above. A deliberately limited protocol or
session slice that has no remote-error payload API may instead return its
existing typed exchange failure and close the session. It must not accept an
error reply as the expected successful response; that failure path is not
credit for decoding or mapping the remote error payload.

High-level APIs should fail early where possible. If the board does not report
PWM, `board.pwm(...)` should fail before sending bytecode.

SDK response decoders must treat collection counts such as `RUN_REPORT`
`return_count` as untrusted. Before reserving a collection, they must validate
the count's integer conversion and prove that the remaining payload can encode
at least that many values. Impossible counts must use the SDK's existing
malformed-response/error surface; they must not trigger an allocation attempt
whose size is derived from a small malformed frame. A frame-size limit alone
does not replace this semantic count check.

## Concurrency

The protocol does not require pipelining in v1. SDKs should serialize requests
unless the board descriptor reports `transport.pipelining`.

One exception is not pipelining ([BVM27](BVM27-live-control.md) 2.4): while
a `RUN` is in flight a client may have one control request outstanding
(`STOP`, `RESET_VM`, `PING`, `HELLO`, `RUN_STATUS`, `BOOTLOADER_REBOOT`),
and may have sent at most 64 bytes of them unanswered. The session then
accepts a response for either outstanding id; a repeated response for a
control id it has already completed is dropped, and any other id is a
protocol error. A sync client offers this through `run.stop()` from another
thread or `wait_or_stop`; an async client through its ordinary calls.

Language-specific async support:

| Language | Default |
|---|---|
| JS/TypeScript | Promise-based |
| Python | asyncio first, sync wrapper optional |
| Ruby | sync first, fiber support later |
| Java | blocking client first, CompletableFuture later |
| Lua | sync first |
| Rust host | sync client first, async feature later |

## Ruby and Python serial transport

`coding_adventures_board_vm` (Ruby) and `board_vm_native` (Python) reach a
board on a serial port through their native extensions, which call
`board_vm_session::link` ([BVM04h 2.3](BVM04h-board-vm-session-protocol.md)).
The start-up synchronisation, console-text filter, per-exchange deadline and
quiet close are therefore the ones the session program uses; neither SDK
implements serial behaviour of its own. Each SDK offers the link as a
`SerialTransport` with the `transact(frame, timeout_ms)` shape its session
layer already accepts, plus `ping` and `close`. The transport takes the link
itself as a constructor parameter, so tests pass a fake.
Ruby's default serial transport is this one (it replaces an `stty` and
`File.open` implementation that had never run on a board); Python callers
pass it as `transport=`.

Each SDK also has a small program builder in its own style (a block in Ruby,
a `with` statement in Python). The builder only writes assembly words; Rust
assembles and validates them. The builders are tested to produce modules
byte-identical to the BVM20 bench host's `mix`, `toggle` and `pulse`.

## Public API

The conceptual client interface:

```rust
pub trait BoardVmClient {
    fn connect(target: ConnectTarget) -> Result<Self, ConnectError>
    where
        Self: Sized;

    fn descriptor(&self) -> &BoardDescriptor;
    fn upload(&mut self, program: BytecodeModule) -> Result<ProgramId, ClientError>;
    fn run(&mut self, program: ProgramId, options: RunOptions) -> Result<RunReport, ClientError>;
    fn store(&mut self, program: ProgramId, slot: u8, boot: BootPolicy) -> Result<(), ClientError>;
    fn reset_vm(&mut self) -> Result<(), ClientError>;
}
```

### `reset_vm` response contract

The Rust `BoardVmClient::reset_vm` operation writes an empty `RESET_VM`
request with the next nonzero session request ID. It returns `Ok(())` only for
an empty `RESET_VM` response whose outer request ID matches the request and
whose response flag is set. A correlated `ERROR` remains a typed board error;
wrong message type, request ID, response direction, malformed frame, or
nonempty `RESET_VM` response must remain a typed client refusal. A nonempty
success payload is malformed even though the outer message and request ID
match. In Rust, report a nonempty successful payload through the existing
`ClientError::Protocol(ProtocolError::PayloadLengthMismatch)` variant rather
than adding another `ClientError` variant.

The client delegates request-ID allocation and frame encoding to
`HostSession::reset_vm_frame` and response-envelope validation to the existing
checked exchange path. Each invocation performs one raw-frame exchange. A
refusal does not report cleanup success, silently consume an error, invalidate
or promise recovery of the caller's transport, or add retry behavior. A caller
may invoke the operation again; the session generates the next request ID and
applies the same checks to the next exchange.

The high-level hardware facade:

```rust
pub trait BoardFacade {
    fn pin(&mut self, pin: u16) -> PinBuilder;
    fn sleep_ms(&mut self, ms: u16) -> Result<(), ClientError>;
    fn compile_program<F>(&mut self, build: F) -> Result<BytecodeModule, CompileError>;
}
```

## Test Strategy

- Golden protocol vectors in every SDK.
- Golden bytecode vectors in every SDK.
- Fake transport tests for request/response and timeouts.
- Descriptor-driven unsupported-operation tests.
- REPL smoke tests using a fake board.
- Cross-language parity test: JS, Python, Ruby, Java, Lua builders all emit the
  same blink bytecode.
- Live control ([BVM27](BVM27-live-control.md)): the upload splitter and its
  recovery table against a scripted board; the deadline recovery of 2.8,
  one test per branch, including that the `RUN` is sent again in exactly
  one case; own-codec clients run BVM09's fault scripts.

## Future Extensions

- Generated SDK codecs from a compact schema.
- Browser WebSerial client.
- Notebook integrations for Python and JS.
- Graphical pin explorer.
- Timeline view of events/logs returned by the board.
- Source maps from host code to bytecode offsets for debugging.
