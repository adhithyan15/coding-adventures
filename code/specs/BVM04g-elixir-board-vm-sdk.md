# BVM04g — Board VM SDK for the BEAM (Elixir, callable from Erlang)

**Status:** specified, implemented in `code/packages/elixir/board_vm`.
**Depends on:** [BVM01](BVM01-board-vm-protocol.md) (wire protocol),
[BVM02](BVM02-board-vm-bytecode-ir.md) (BVM1 bytecode, including locals and
`u32` operations), [BVM04](BVM04-board-vm-host-sdks.md) (host SDK shape),
[BVM09](BVM09-board-vm-protocol-conformance-corpus.md) (shared protocol
vectors), [BVM20](BVM20-interactive-to-native-benchmark.md) (benchmark
workloads).

## Why this SDK exists

The owner's goal: hardware should be easy to build and use, idiomatically, from
any language. This SDK shows what that looks like from a language nobody calls
a hardware language. Pin I/O is ordinary Elixir: processes, supervision, pipes,
pattern matching and compile-time errors for typos.

**There is one VM, and Rust owns the bytes.** Like the Ruby, Python and
TypeScript SDKs, this one reaches the board through the shared Rust layer
(`board-vm-language-core`, `board-vm-host`, `board-vm-ir`, `board-vm-asm`) via a
native extension. The Elixir side supplies everything a BEAM developer touches:
the DSL front end, typo-safe errors, the board process, supervision and the
transports. The Rust side supplies everything that must agree byte for byte
with a board:

| Concern | Owner |
| --- | --- |
| BVM1 instruction encoding, label resolution, module header | Rust (`board-vm-asm`, `board-vm-language-core::build_raw_module`) |
| Bytecode validation (stack, locals, jumps, constant pool, capabilities) | Rust (`board-vm-ir::validate`, `collect_required_capabilities`) |
| Disassembly and per-instruction stack effects | Rust (`board-vm-ir::decode_next`, `stack_effect`) |
| BVM01 request frames (COBS, CRC, payloads, request ids) | Rust (`board-vm-language-core::build_*_wire_frame`, `board-vm-host` for `PING`/`RESET_VM`) |
| BVM01 response decoding | Rust (`board-vm-language-core::decode_wire_response`) |
| The virtual board | Rust: the firmware's own dispatcher, `board-vm-device`, on `board-vm-runtime` |
| DSL syntax, names, argument kinds, compile errors | Elixir |
| Which reply answers which request; when to give up on a link | Elixir (`Session`, `Board`) |
| Sockets, timeouts, supervision, fault injection | Elixir (`Transport.*`, `Board`, `BoardSupervisor`) |

### What changed, and why (2026-12-28)

The first version of this package was pure Elixir/Erlang. It had its own BVM1
encoder and validator, its own BVM01 codec and its own BVM02 interpreter
(`Sim.Machine`). It matched the Rust bytes, but it was a second VM. The owner's
direction: "We obviously shouldn't have two VMs", and "There is only one VM".
Two implementations of the same bytes and semantics drift. Whichever one is
not the one boards run becomes the one that is wrong.

So the second VM, and every Elixir module that existed only to build or check
bytes, was removed (`Op`, `Bvm1`, `Validator`, `Crc`, `Cobs`, `Uleb128`,
`Frame`, `Payload`, `Sim.Machine`). The native extension is built on the repo's
own `erl-nif-bridge` (no Rustler, no OTP headers), the same way as the other
`code/packages/elixir/*_native` packages. The claim the package still makes:
**a language binds the one Rust core once, and its developers then drive
hardware in their own idiom.** The protocol and bytecode remain documented
interfaces (BVM01, BVM02), but this SDK no longer re-implements them.

The BEAM is still a good fit for the parts it keeps. A board link that drops,
resets or corrupts a frame is a process that crashes and is restarted with a
fresh handshake, not a client object left in an unknown state.

## Package

| Item | Value |
| --- | --- |
| Path | `code/packages/elixir/board_vm` |
| OTP app | `:coding_adventures_board_vm` |
| Root namespace | `CodingAdventures.BoardVm` |
| Native crate | `native/board_vm_native` (a `cdylib`, loaded by `CodingAdventures.BoardVm.Native`) |
| Rust dependencies | `erl-nif-bridge`, `board-vm-ir`, `board-vm-asm`, `board-vm-language-core`, `board-vm-host`, `board-vm-protocol`, `board-vm-device`, `board-vm-runtime` (all in-repo path dependencies; no crates.io) |
| Runtime Hex dependencies | none |
| Test-only dependency | `elixir/test_bootstrap` (the Elixir lane's PBT and fuzz engines) |

`BUILD` builds the crate with `cargo build --release`, copies the library to
`priv/board_vm_native.so` (`.dll` on Windows), then runs Mix. Mix does not build
Rust itself, for the same reason as the other native packages: `elixir_make`
would have to be compiled before Mix can load it.

Erlang code calls the same modules by their full atom, for example
`'Elixir.CodingAdventures.BoardVm.Asm':assemble(Items, Opts)`. Every runtime
API takes and returns plain data (binaries, integers, atoms, tuples, maps and
lists), so Erlang can use it without Elixir structs or macros. Only the DSL is
Elixir-specific, because it is a compile-time macro.

## Layers

```
 DSL (compile-time macro)         Asm (data-driven, Erlang-friendly)
             \                       /
              v                     v
   Native.assemble / validate / decode_module / stack_effect   (Rust)
                        |
   Session (request ids, reply-to-request admission)  --->  Native.encode_request /
                        |                                   decode_response  (Rust)
                        v
   Transport behaviour:  Tcp (:gen_tcp)  |  Serial (NIF)  |  Fake (test link + Sim)
                        |                                 |
                        v                                 v
   Board (GenServer, one per link)  under  BoardSupervisor
                                                Sim = board-vm-device + SimHal (Rust)
```

No Elixir module above `Transport` opens a socket or port or reads a clock, and none
uses randomness. Host services enter only through the transport module and the
options the application passes to `Board.start_link/1` (rule 17 of
`CLAUDE.md`). The native library touches no host service at all: it computes
on its arguments, and the virtual board's clock is a counter. The one
exception is the `serial_*` functions, which open the port the application
names when it chooses `Transport.Serial`.

## 1. The native extension (`Native`)

`CodingAdventures.BoardVm.Native` loads `priv/board_vm_native` in `@on_load`.
Its functions are the only way the package reaches Rust:

| Function | Scheduler | Rust |
| --- | --- | --- |
| `assemble(items, max_stack, flags, const_pool, callable_ids, board_max_stack)` | dirty CPU | `board_vm_asm::Assembler` → `build_raw_module` → `parse_module` + `validate` + required-capability check |
| `validate(module, callable_ids, board_max_stack)` | dirty CPU | `parse_module`, `validate`, `collect_required_capabilities` |
| `decode_module(module)` | dirty CPU | `parse_module`, `decode_next` |
| `stack_effect(instruction)` | normal | `stack_effect` |
| `encode_request(next_request_id, request)` | dirty CPU | `build_*_wire_frame`; `HostSession::ping_frame` / `reset_vm_frame` + `encode_wire_frame` |
| `decode_response(wire)` | dirty CPU | `decode_wire_frame` + `decode_frame` (header and payload), then `decode_raw_response` (body) |
| `encode_frame(flags, message_type, request_id, payload)` | normal | `encode_raw_frame` + `encode_wire_frame` |
| `sim_new(opts)` | normal | `BoardVmDevice<SimHal, 4096, 32, 8>` + `DeviceStreamEndpoint` |
| `sim_exchange(sim, bytes)`, `sim_poll(sim, budget)`, `sim_set_input(sim, pin, level)` | dirty CPU | the device, behind a `Mutex` |
| `serial_open(path, baud)`, `serial_clear_input(port)`, `serial_write(port, bytes, timeout_ms)`, `serial_read(port, max, timeout_ms)`, `serial_close(port)` | dirty I/O | `board-vm-serial` (`serialport`) |
| `panic_probe()` | normal | none: a test probe that panics on purpose (§7) |
| `sim_poison_probe(sim)` | dirty CPU | none: a test probe that panics while holding a board's lock (§7) |

That is 18 functions: five on dirty I/O (`serial_*`, the only ones that
touch a host device), nine on dirty CPU (`assemble`, `validate`, `decode_module`,
`encode_request`, `decode_response`, `sim_exchange`, `sim_poll`,
`sim_set_input`, `sim_poison_probe`) and four normal (`stack_effect`,
`encode_frame`, `sim_new`, `panic_probe`). `encode_request` is dirty
because a `PROGRAM_BEGIN` computes a CRC-32 over a module of up to 1 MiB.
`decode_response` is dirty because a peer chooses its frame, and a 65 KB
report of minimal entries takes about 5 ms to decode.
`sim_set_input` and `sim_poison_probe` are dirty because they take the
board's lock, which a long `sim_exchange` may hold. (Security review,
2026-12-28: `encode_request`, `decode_response` and `sim_poison_probe`
were first registered normal.)

The probes exist because a panic cannot be injected from outside without
patching Rust, which CI-S16 rules out. They panic inside the same
`catch_unwind` guard as every other entry point. `sim_poison_probe` panics
while holding a board's lock, to prove the poisoned-lock path.

### Safety rules (a NIF must never take the BEAM down)

1. **Shape, then bounds, then Rust.** Every argument is checked for its term
   type and its range before any Rust library sees it. A term of the wrong
   shape raises `ArgumentError` (`badarg`) in the calling process. A
   well-formed value that Rust refuses comes back as `{:error, reason}`.
2. **Bounded inputs.** An instruction list holds at most 65,536 items. A module
   is at most 1 MiB. A wire frame is at most 70,000 bytes (BVM01 payloads are
   `u16`-sized), and a constant pool at most 65,535 bytes. Larger inputs are
   refused before anything is allocated for them. Lists are walked with the
   bound in hand, so an improper or cyclic-looking list cannot run unbounded.
3. **No panic crosses the boundary.** Every entry point runs inside
   `catch_unwind` with `panic = "unwind"`. A panic becomes `{:error,
   :native_panic}`. The virtual board sits behind a `Mutex`, and a poisoned
   lock reports `{:error, :sim_poisoned}` from then on. It never unwinds into C.
4. **Long work goes to dirty schedulers.** Any call whose cost grows with its
   input, and every call that runs bytecode, is flagged
   `ERL_NIF_DIRTY_JOB_CPU_BOUND`, so it cannot stall a normal scheduler, and
   so is every call that parses peer bytes. The four normal ones are O(1) or
   encode one caller-built frame of at most 65,535 payload bytes (about
   0.24 ms measured).
5. **Bounded work per call.** The virtual board refuses a RUN whose
   `instruction_budget` exceeds `max_instruction_budget` (default 1,000,000,
   at most 100,000,000). The refusal goes through `board-vm-device`'s own
   admission hook (`DeviceRequestAdmission::admit_run`), so the device's
   state is not touched. One `sim_exchange` serves at most 32 frames and
   stops once the RUN budgets it admitted reach `max_instruction_budget`, so
   it runs fewer than twice that many instructions; the remaining frames
   wait. A background slice is bounded by the device itself. The HAL records
   at most `max_events` events (default 100,000, at most 1,000,000) and
   counts the rest as dropped.

These rules are tested from Elixir (§7), including a fuzzer that sends random
terms of every shape to every NIF and requires a tagged result or an
`ArgumentError`, never a crash of the test VM.

## 2. Bytecode (`Asm`, `Capability`, `Target`)

### Instructions

Instructions are plain terms, the same vocabulary as before the native rewrite:

```
:halt | :nop | :push_false | :push_true | {:push_u8, n} | {:push_u16, n}
| {:push_u32, n} | {:push_i16, n} | {:push_bytes, offset, len} | :dup | :drop
| :swap | :over | {:jump_s8, off} | {:jump_if_false_s8, off}
| {:jump_if_true_s8, off} | {:call_u8, id} | {:call_u16, id} | :return_top
| {:local_get, i} | {:local_set, i} | :add_u32 | :sub_u32 | :mul_u32
| :and_u32 | :or_u32 | :xor_u32 | :shl_u32 | :shr_u32 | :eq_u32 | :lt_u32
| :nez_u32 | :bool_to_u32
```

The NIF maps each term to a `board_vm_ir::Op`. An out-of-range operand or an
unknown atom is `{:error, {:invalid_instruction, term}}`, never a truncated
byte.

### Assembler

`Asm.assemble(items, opts)` takes instructions plus `{:label, name}` and
`{:jump, name}` / `{:jump_if_false, name}` / `{:jump_if_true, name}`. Label
names may be any term. Elixir numbers them in order of first appearance, and
the NIF feeds `board_vm_asm::Assembler`. Errors are reported with the caller's
names: `{:unbound_label, name}`, `{:label_rebound, name}`, `:raw_branch` (a raw
`jump_*_s8` tuple passed as an item), `{:branch_out_of_range, ip, distance}`,
or `{:validate, reason}` from the Rust validator. `opts` carries `max_stack`,
`flags`, `const_pool`, the callable capability ids (default GPIO and time), and
the board stack limit (default 32).

Validation is `board_vm_ir::validate` with every capability family allowed,
followed by an exact check that each `CALL` id the module makes (from
`collect_required_capabilities`) is in the callable set. A module `assemble/2`
returns has passed the checks a board applies before running it.

`Asm.validate/3` and `Asm.disassemble/1` expose `validate` and `decode_module`.
Validation errors are tagged tuples named after the Rust variants
(`:max_stack_is_zero`, `{:stack_underflow, ip}`,
`{:stack_depth_mismatch, ip}` (two paths reach `ip` at different depths),
`{:unsupported_capability, id}`, `{:decode, {:unknown_opcode, b}}`, …). Module
parse errors are `{:module, reason}` (`:bad_magic`, `:trailing_bytes`, …).

### Capability table and targets

`Capability` is the DSL front end's signature table: id, dotted name, family
and argument kinds (`:pin`, `:u16`, `:bool`, `:handle`, …). It knows names and
types, which Rust does not. It does **not** carry stack effects: those come
from `Native.stack_effect/1`, and a test requires every signature's arity and
result to agree with Rust's `{pops, pushes}`. `Target` profiles (`:esp32`,
`:pico`, `:uno_r4_wifi`, `:blink_mvp`, `:any`, or a keyword list) are sets of
callable ids plus a stack limit.

**Conformance:** the BVM20 workloads assembled from the same instruction list
as `code/fixtures/board-vm/esp32-bench/host/src/workloads.rs` are
byte-identical to the modules the Rust assembler produces (golden hex
fixtures). That is now true by construction, since both go through
`board-vm-asm`. The test still pins it, so the DSL's lowering cannot drift.

## 3. Session (`Session`) and the wire

`Session` is a pure value holding the next request id (starts at 1, wraps to
1, never 0). `Native.encode_request(next_id, request)` builds the wire frame,
where `request` is one of:

```
{:hello, host_name, nonce} | :caps_query | :ping | :stop | :reset_vm
| {:program_begin, program_id, module} | {:program_chunk, program_id, offset, bytes}
| {:program_end, program_id} | {:run, program_id, flags, instruction_budget, time_budget_ms}
```

It returns `%{request_id:, wire:, next_request_id:, expect:, payload_len:}`.
`expect` is the body a correct echo must decode to (for example the
`PROGRAM_BEGIN` echo with the CRC-32 Rust computed), or `nil`. Elixir therefore
compares decoded terms and never computes a CRC. `payload_len` is the frame's
payload length as Rust measured it.

`Session.request/2` wraps the NIF and returns `{:error, {:bad_request,
request}}` where the NIF raises `badarg`, so a malformed request is a value.

**Sizing upload chunks.** Elixir does not know the `PROGRAM_CHUNK` payload
layout, so `Session.program_chunk/5` finds the largest chunk that fits a
board's `max_frame_payload` by measurement. It starts at
`min(remaining, max)` bytes, asks Rust for the `payload_len`, and grows or
shrinks the chunk until it settles, in at most eight tries. A test checks
that the result is maximal for every frame size from 0 to 20,000 at several
offsets. A board too small for a one-byte chunk is `{:error,
{:frame_payload_too_small, max}}`.

`Native.encode_frame/4` builds a frame of any type, flags and payload (at
most 65,535 bytes). The typed builders are what a host sends; this one is
for vendor message types and for tests that need a frame no host would
build.

`Native.decode_response(wire)` returns `%{request_id:, message_type:, flags:,
response_required:, is_response:, is_error:, body:, payload:}`.
`message_type` is an atom for the types BVM01 names and an integer
otherwise. `body` is `{:hello_ack, map}`, `{:caps_report, map}`,
`{:program_begin | :program_chunk | :program_end, map}`, `{:run_report, map}`
(with `returns` as `[{kind, value}]`), `{:error, map}`, `{:raw,
payload_len}`, or `{:malformed, reason}`. A malformed body keeps the header
fields, so admission still checks the id and type first, as BVM01 orders
them; `Session.admit/3` then reports `{:malformed_response, reason}`.
`payload` is the raw payload bytes.

`Session.admit/3` applies BVM01's session rules to that decoded map. This is
the one piece of protocol logic kept in Elixir. Rust has it only inside
`board-vm-client`'s blocking `exchange_checked`, which owns the transport and
cannot call back into the BEAM. It compares fields that Rust has already
decoded:

| Outcome | Return |
| --- | --- |
| success | `{:ok, body}` |
| correlated board error | `{:board_error, %{code:, request_id:, program_id:, bytecode_offset:, message:}}` |
| wrong outer id | `{:error, {:request_id_mismatch, expected, actual}}` |
| response flag bit with `response_required` | `{:error, {:response_flags_mismatch, flags}}` |
| not marked as a response | `{:error, :response_not_marked}` |
| error flag on a non-ERROR type | `{:error, {:error_response_wrong_type, type}}` |
| ERROR without the error flag | `{:error, :error_response_not_marked}` |
| inner id mismatch | `{:error, {:error_payload_request_id_mismatch, expected, actual}}` |
| other type | `{:error, {:unexpected_message, expected, actual}}` |

**Conformance:** `ping-session.tsv` fixes the PING request bytes from
`encode_request` and the device endpoint's reply bytes from the virtual board.
`response-exchanges.tsv` drives `decode_response` plus `Session.admit/3`.
`frames.tsv` is the Rust protocol crate's own conformance corpus and is tested
there. This package checks that every accepted response row decodes through
the NIF to the listed fields.

## 4. Transports and the board process

### Transport behaviour

```elixir
@callback connect(opts :: term) :: {:ok, state} | {:error, reason}
@callback send_frame(state, wire :: iodata) :: {:ok, state} | {:error, reason}
@callback recv_frame(state, timeout_ms :: non_neg_integer) ::
            {:ok, wire_frame :: binary, state} | {:error, reason}
@callback close(state) :: :ok
```

* **`Transport.Tcp`**: `:gen_tcp` in passive binary mode. Options: `host`,
  `port`, `connect_timeout_ms`, `send_timeout_ms` (default 5,000) and
  `max_wire_bytes`. Both directions have deadlines. A reply must arrive whole
  within the response timeout. A send to a peer that stops reading fails after
  `send_timeout_ms` and closes the socket (`send_timeout_close`).
* **`Transport.Fake`**: talks to a `Fake.Link` process that owns a virtual
  board (`Sim`) and a fault plan. Faults are consumed one per request:
  `:pass`, `:drop`, `{:corrupt, index}`, `:reset`, `{:garbage, bytes}`,
  `:duplicate`, `{:reply, wire}`. `{:corrupt, index}` changes one COBS data
  byte (never a code byte or the delimiter), so the frame stays well formed
  and the reply fails its CRC inside the NIF (`{:malformed_response,
  :bad_crc}`). There is no Elixir COBS encoder to re-frame a damaged frame
  with. The link records every request's wire bytes, and `Link.events/1`
  returns what the virtual board's programs did.
* **`StreamDecoder`** splits a byte stream at BVM01's `0x00` delimiter and
  buffers at most `max_wire_bytes` (default 1024) before one. It is kept in
  Elixir because it is I/O buffering, not decoding. It never looks inside a
  frame, and every frame it yields goes to `Native.decode_response/1`. A
  frame without a delimiter within the limit is discarded as
  `:frame_too_large`.
* **`Transport.Serial`**: a serial port by path. Options: `path`, `baud`
  (300..4,000,000, default 115,200), `console_prefix` (1..32 printable
  ASCII), `settle_ms` (0..60,000, default 2,000), `write_timeout_ms`,
  `sync_timeout_ms` (1..60,000, default 3,000), `max_wire_bytes`, `backend`,
  `sleep`, `clock` (milliseconds) and `nonce`; anything else, or a value out
  of range, is a typed error and nothing is opened. Connect opens the port
  (8N1, DTR asserted), clears the input, waits `settle_ms`, clears again and
  synchronises (below). The port operations are the `Transport.Serial.Port`
  behaviour (`open`, `clear_input`, `write`, `read`, `close`); the default,
  `NativePort`, is the NIF over `board-vm-serial`'s settings, on dirty I/O
  schedulers. Reads wait in slices of at most 100 ms under one deadline per
  reply. A write never blocks past its timeout: on Unix the NIF keeps the
  descriptor non-blocking (`serialport` would leave it blocking, and a
  blocking `write(2)` to a board that stopped reading never returns), and
  unsent bytes are offered again until `write_timeout_ms`. A port in use by
  another process answers `:busy` to read, write and clear.
* **Synchronising** (`Transport.Serial.Sync`, after `board-vm-session`'s
  `sync.rs`). A newly opened line may carry answers to an aborted session, a
  half frame, a console tail, or input replayed by the host driver; clearing
  does not remove what is still on its way. The host sends `00` and a `HELLO`
  with a fresh nonce (request id `0xB000` upward, which the board process
  never uses) and discards everything that is not a `HELLO_ACK` echoing a
  nonce of this start-up. It waits 250 ms, doubling, for at most 8 `HELLO`s;
  `sync_timeout_ms` bounds the wait for a first answer. Then the line must be
  quiet for 50 ms within 200 ms, or it asks again. Failures are
  `{:sync_failed, reason}`: `silent`, `unanswered` or `never_quiet`, each with
  the time, HELLOs, bytes, stale frames and whether input came faster than the
  line can carry, or the port's own error.
* **Quiet close** (`Transport.Serial.Line`). Closing a CP210x adapter while
  bytes are arriving was measured to leave the macOS driver replaying old
  input to the next open, which `tcflush` does not clear. Every way out of the
  transport first reads and discards until 50 ms of silence, for at most 1 s.
  A port resource dropped without `close` is handed to a thread that does the
  same before closing it (a NIF destructor must not wait).
* **Console filtering** (`Transport.Serial.ConsoleFilter`, a pure module).
  Some firmware prints `0x00`-terminated text on the protocol's wire. With a
  `console_prefix`, a chunk that *contains* it is discarded before the
  `StreamDecoder` sees the bytes (boot noise has no terminator and arrives
  glued to the first chunk). A chunk over 65,536 bytes, or more than 16
  discarded or empty chunks with no frame between them, is a transport error. The
  filter sits below the decoder because a console chunk may be far longer
  than `max_wire_bytes`.

### Virtual board (`Sim`)

`Sim` is a handle to a native resource: `board_vm_device::BoardVmDevice` with
4,096 program bytes, 32 stack values and 8 handles, the device's GPIO-and-time
descriptor (`DeviceDescriptor::blink_mvp`, board id `"beam-sim"`), and
`SimHal`. This is the same dispatcher the ESP32, Pico and Uno R4 firmware run,
on the same `board-vm-runtime`. Request admission, upload with CRC-32,
validation against the advertised capabilities, RUN in the foreground and in
the background, STOP, RESET_VM and both PING forms all behave as they do on a
board.

`board-vm-loopback` (behind `board-vm-cli`'s `sim://`) was considered and not
used. Its RUN_REPORT always says `return_count: 0`, so a program's result, such
as the mix workload's checksum, would be invisible. Its HAL also keeps only 128
events per exchange. `board-vm-device` has neither limitation, and it is the
code that boards ship.

`SimHal` is the only Rust written for this package that boards do not also
run. It is a recording `BoardHal`:

- `gpio_open` hands out tokens and remembers each token's pin;
- `gpio_write` and `gpio_close` record the pin;
- `gpio_read` returns the level set with `Sim.set_input/3`; an unset pin
  reads high if it was opened `:input_pullup` and low otherwise, so the
  BVM20 mix workload matches the Rust traces;
- `sleep_ms` advances a virtual clock and takes no time;
- every other capability is the trait's default `Unsupported`.

Events are named:

```
{:gpio_open, pin, mode}  {:gpio_write, pin, high?}  {:gpio_read, pin, high?}
{:gpio_close, pin}       {:sleep_ms, ms}
```

`Sim.trace/1` renders them as the BVM20 numeric triples (`{1, pin, mode}`
open, `{2, pin, level}` write, `{3, pin, level}` read, `{4, pin, 0}` close,
`{5, 0, ms}` sleep), so they compare directly with the Rust traces.

`BoardVm.simulate/2` runs a module on a fresh `Sim` through the real protocol:
HELLO, upload and RUN. It returns `%{status:, returns:, events:, trace:,
executed:, fault:}`. Options are `:budget` and `:inputs` (`%{pin =>
high?}`). The earlier `read_level` callback is gone, because a NIF cannot
call back into the BEAM in the middle of a run. A module the board would not
load raises `ArgumentError`.

`Sim.exchange/2` returns `%{reply:, events:, events_dropped:, refused:,
stream_errors:, pending:}`. A RUN above the budget cap gets no reply and is
listed in `refused`. `Sim.poll/2` gives a background run one slice. Its
`report` is `:idle`, a run report, or `{:error, why}`, where `why` is
`:invalid_program`, `:invalid_bytecode` or `{:runtime, kind, ip}`. The
background path keeps the runtime's fault kind. The device's ERROR frame for
a foreground fault does not: it sends INVALID_PROGRAM, "runtime rejected
program", for every kind. Background return values use the same encoding as
a RUN_REPORT, so the two paths agree, and a test runs every value kind and
several faults both ways.

### Board process

`Board` is a `GenServer`, one per link. `init/1` connects the injected
transport, sends `HELLO` (version interval `[1, 1]`, host name
`"board-vm-beam"`, a nonce from the injected `:nonce` function) and
`CAPS_QUERY`, and keeps the descriptor.

BVM01 sets no minimum `max_frame_payload`. A board advertising less than
`:min_frame_payload` (default 32) is still refused at the handshake. Otherwise
it could stretch an upload into hours of one-byte chunks.

`start_link/1` links, like every OTP `start_link`. `start/1` starts the same
process unlinked, for IEx, scripts and Erlang shells.

| Call | Wire |
| --- | --- |
| `info/1` | none (cached HELLO_ACK and CAPS_REPORT) |
| `ping/1` | `PING` (empty: the Rust host builds no nonce form) |
| `upload/3` | the same local check as `load_and_run/3`, then `PROGRAM_BEGIN`, `PROGRAM_CHUNK`×n (sized to `max_frame_payload`), `PROGRAM_END` |
| `run/3` | `RUN` → `RUN_REPORT`; the flags come from `reset_vm:` (default `true`), `keep_handles:` and `background:`, or from a raw `flags:` byte |
| `stop/1` | `STOP` → `RUN_REPORT` |
| `reset_vm/1` | `RESET_VM` |
| `load_and_run/3` | local validation (Rust) against the board's advertised `max_program_bytes`, callable capabilities and stack limit, then upload and run |

Caller input is checked before anything is sent. A bad option is
`{:error, {:bad_option, key, value}}`; an option the call does not take is
`{:error, {:unknown_option, key}}`, so a misspelling is not silently
ignored. The board process stays up. `:call_timeout` must be `:infinity`
or an integer in 0..4,294,967,295 (Erlang's receive limit; past it
`GenServer.call` would raise after the request was already queued). Start options (`:transport`,
`:response_timeout_ms`, `:nonce`, `:min_frame_payload`) are checked the
same way before any link opens, and `init/1` stops with the error. The
transport module must be loaded and export `connect/1`, and `:name` must be
an atom, `{:global, term}` or `{:via, module, term}`. A
`:nonce` function that returns a value outside `u32` stops it with
`{:bad_option, :nonce, value}`. `Transport.Tcp.connect/1` checks its own
options (a keyword list or map; `:host` 1 to 253 printable ASCII
characters with no spaces, or an address tuple; `:port` 1..65,535;
timeouts 1..3,600,000 ms; `:max_wire_bytes` 2..70,000) and returns the
same two errors.

A module is refused in the caller, before the call reaches the board
process, if it is larger than the NIF's 1 MiB bound:
`{:error, {:bad_option, :module, {:too_large, size}}}`.

**Failure policy.** A correlated board `ERROR` to `CAPS_QUERY`, `RUN`, `STOP`,
`PING` or `RESET_VM` is returned as `{:error, {:board, error}}`, and the process
stays up. `error.reason` is BVM01's name for the code as an atom
(`:handle_not_found`, …; `:unknown` for a code the SDK does not know).
Anything that leaves the link state ambiguous is returned to the caller as
`{:error, reason}`, and then the process **exits** with
`{:board_link_failed, reason}`. That covers a transport error, a timeout, a
response that is malformed (the NIF refuses to decode it) or uncorrelated, an
identity mismatch, and any error during upload. The supervisor restarts the
process, which reconnects and re-handshakes. A program that would fail
validation on the board, or is larger than its `max_program_bytes`, is
refused by both `upload/3` and `load_and_run/3` before any byte is sent:
`{:error, {:invalid_program, reason}}`, with `{:too_large, size, max}` for
size. The link stays up. (Security review, 2026-12-28: until then an
oversized `upload/3` reached the board, got `PAYLOAD_TOO_LARGE`
mid-upload and stopped the process, and a caller retrying it could
exhaust the supervisor's restart intensity.)

`BoardSupervisor` is a `Supervisor` (`:one_for_one`, configurable
`max_restarts`/`max_seconds`) that owns one `Board`. Its options are
checked like `Board`'s: `:board` is required, and an unknown key is
`{:error, {:unknown_option, key}}`.

When a board process exits abnormally, OTP logs its last message.
`Board.format_status/1` replaces a module in that message, and in the
`:sys` debug log, with `{:module_bytes, size}`. Three copies are out of
the callback's reach:

* `sys`'s own raw debug structure, which `:sys.get_status/1` and
  `:sys.log(board, :get)` also return (both need access to the node);
* requests still queued in the mailbox, which a SASL crash report lists;
* the request inside a caller's own exit reason, when its call times out
  or the board dies while it waits.

Do not rely on logs being free of program bytes. A board `ERROR`'s
message text is chosen by the peer and can appear in an exit reason; it
is at most 255 bytes.

Nothing is registered globally; names are caller-supplied.

## 5. DSL (`Dsl`)

```elixir
defmodule Bench do
  use CodingAdventures.BoardVm.Dsl, target: :esp32

  program :toggle do
    led = gpio_open(2, :output)
    for n <- 500..1//-1 do
      led |> gpio_write((n &&& 1) == 0)
    end
    gpio_close(led)
  end
end

Bench.toggle()  #=> <<"BVM1", ...>>, built at compile time by the Rust assembler
```

`program name, opts do ... end` (or `program do ... end`, named `:program`)
lowers its block **at compile time** and defines `name/0` returning the module
binary, plus `__programs__/0`. The block is never evaluated as Elixir.

Lowering runs while the module *body* is evaluated, not when the `program`
macro expands, because module attributes such as `@led 2` only have values at
that point. The Elixir front end turns the block into an instruction list and
a stack need. The NIF assembles and validates it while the module compiles, so
a failure is still a `CompileError` with the file and line. The NIF must
therefore load inside the compiler, which it does: `Native` has no dependency
the compiler lacks.

`Dsl.compile_ast(quoted, target, opts)` runs the same lowering at run time on a
quoted block. `attrs:` supplies the `@attr` values.

### Language

| Form | Lowering |
| --- | --- |
| `x = e` | `e`, `LOCAL_SET slot(x)`; slots in first-assignment order, at most 8 |
| `x` | `LOCAL_GET slot(x)`; reading before definition is a compile error |
| integer literal | smallest of `u8`/`u16`/`u32` that fits, unless the consuming capability argument is typed (`sleep_ms` takes `u16` → `PUSH_U16`) |
| `u8(n)`, `u16(n)`, `u32(n)`, `i16(n)` | that exact push; range-checked at compile time |
| `true`, `false` | `PUSH_TRUE`, `PUSH_FALSE` |
| `@attr` | the module attribute's compile-time value, lowered as a literal |
| `a + b`, `a - b`, `a * b` | `ADD_U32`, `SUB_U32`, `MUL_U32` |
| `a &&& b`, `a \|\|\| b`, `a <<< b`, `a >>> b` | `AND/OR/SHL/SHR_U32` |
| `bxor(a, b)`, and `band/bor/bsl/bsr(a, b)` | `XOR_U32` (and `AND/OR/SHL/SHR_U32`) |
| `a == b`, `a < b` | `EQ_U32`, `LT_U32` |
| `a > b` | `a, b, SWAP, LT_U32` (left-to-right evaluation is preserved) |
| `a != 0` | `a, NEZ_U32`; `a != b` is `a, b, SUB_U32, NEZ_U32` |
| `a <= b`, `a >= b` | `>`/`<` followed by the boolean `not` below |
| `not c` | `c, BOOL_TO_U32, PUSH_U8 0, EQ_U32` |
| `a and b`, `a or b` | `a, BOOL_TO_U32, b, BOOL_TO_U32, AND_U32` (or `OR_U32`), `NEZ_U32`; no short-circuit |
| `to_u32(c)` | `c, BOOL_TO_U32` |
| `gpio_open(pin, mode)` … | capability call; arguments left to right, `CALL_U8 id` |
| `for _ <- 1..n do … end`, `for x <- n..1//-1 do … end` | rewritten to the two `loop` forms below; any other `for` is a compile error that names these two |
| `a \|> f(b)` | `f(a, b)`, as in Elixir |
| `loop n do … end`, `loop x = n do … end` | counted do-while; `n` must be a constant ≥ 1; `x` (read-only) counts down from `n` to 1 |
| `while c do … end` | `top: c, JUMP_IF_FALSE end, body, JUMP top, end:` |
| `if c do … else … end` | `c, JUMP_IF_FALSE else, then, JUMP end, else: …, end:` |
| `return e` | `e, RETURN_TOP` |
| `halt()` | `HALT` |
| a call whose result is unused | the call, then `DROP` |
| end of block | `HALT`, unless the last statement is `return` or `halt()` |

### Compile-time checks

Each failure raises `CompileError` with the file and line of the offending
form:

* an unknown operation (with a "did you mean" suggestion) or wrong arity;
* a capability the target does not advertise;
* a static type error (booleans where integers are needed and the reverse, a
  handle where a number is needed, a `u32` variable where the capability needs
  `u16`);
* reading an undefined variable, assigning a loop counter, a ninth local, a
  `loop` count that is not a constant ≥ 1, an out-of-range literal;
* a branch that does not fit in a signed byte (reported by the Rust
  assembler);
* a declared `max_stack:` below the computed need or above the target's limit;
* anything else the Rust validator refuses.

The computed `max_stack` is the deepest point of a linear stack simulation over
the instruction list, using Rust's `stack_effect` for every instruction.

## 6. BVM20 workloads

`CodingAdventures.BoardVm.Workloads` writes `mix`, `toggle`, `pulse` and the
iteration-latency `edit(k)` in the DSL. All are **byte-identical** to the
modules `bvm-bench emit` writes. Run on `Sim` through the protocol, their events,
return values and executed-instruction counts must equal the Rust VM traces
(`*.vmtrace`). They also must equal an independent Elixir model of `oracle.py`
(the workloads' arithmetic written as ordinary Elixir, not a VM).

## 7. Verification

| Layer | Evidence |
| --- | --- |
| Unit | every instruction form through `assemble`/`disassemble`, every request through `encode_request`/the virtual board/`decode_response`, every session rule, every board call |
| Golden | BVM20 module bytes and Rust VM traces; `response-exchanges.tsv`, `ping-session.tsv`, accepted response rows of `frames.tsv` |
| Property (`test_bootstrap` PBT) | what `assemble` accepts disassembles to exactly what went in; frames round-trip through `encode_frame` and `decode_response`, and one flipped bit is never accepted unchanged; `program_chunk` sends the largest chunk that fits at any offset and frame size; a module the validator accepts never faults on bytecode or capabilities on the virtual board (run-time stack and type faults are allowed: the validator is one linear pass); random DSL arithmetic agrees with direct evaluation modulo 2³² on the virtual board |
| Fuzz (`test_bootstrap` fuzz) | random bytes into `decode_response`, `decode_module`, `validate`, and the virtual board's wire endpoint; random terms of every shape (deep, improper, huge, wrong-typed) into every NIF. Each returns a tagged result or raises `ArgumentError`. The VM never crashes and no NIF returns `:native_panic`. Negative controls (a planted crash, a false property) confirm that both engines fail closed |
| Fault injection, from above | compile errors for typos, missing capabilities, type errors, too many locals, long branches; refused uploads of invalid modules; bad options refused before any frame is built |
| Fault injection, from below | fake link drops, corrupted bytes, resets, garbage, duplicates, wrong ids and oversized frames: the board process crashes and the supervisor restarts it into a working session. Hostile peers: a TCP peer that never reads (with a negative control without the send timeout), a board advertising almost no frame room, a RUN asking for `0xFFFFFFFF` instructions (refused by the virtual board's admission, with a negative control at the limit) |
| NIF boundary | a junk-term matrix (pids, references, funs, improper lists, oversized binaries, integers one past each range) in every argument of every NIF must raise `ArgumentError` and nothing else, judged by a classifier tested on negative controls; panics injected through `panic_probe` and, under a board's lock, `sim_poison_probe`; scheduler time measured with `:erlang.statistics(:scheduler_wall_time)`, a long run landing on dirty schedulers and an Elixir loop of the same length on normal ones (negative control); a ticker process keeps its schedule during a 60-million-instruction run; 64 concurrent callers on one resource; 5,000 resources collected after their last reference; foreground and background runs agree on every return kind and several faults |
| README | the README's leading examples are compiled and run by a test |
| Interop | an Erlang module assembles a program and drives a board through the public API |
| Coverage | `mix test --cover` threshold 95% over the Elixir library; test helpers and `Native` (whose bodies are stubs the NIF replaces at load) are excluded. The Rust NIF crate is measured by building it with `-C instrument-coverage` and running the same suite against it; its own lines are reported separately. It has no `cargo test` of its own: every function in it takes or returns BEAM terms |

No test replaces a module, function or global at runtime (CI-S16): the
transport, the nonce source and the simulated input levels are all injected.

## Out of scope / gaps

* The serial transport is tested against a scripted port and a
  pseudo-terminal. Behaviour on a real board is checked by hand.
* An end-to-end test against the Rust `board-vm-tcp-server`: the crate is a
  library with no binary yet (`board-vm serve` is BVMS-63c). The TCP transport
  is tested against an Elixir TCP endpoint in front of `Sim`.
* Network capabilities (`0x3A..0x50`) are known to Rust's stack effects but are
  not exposed as DSL calls: BVM02 does not yet give their argument types.
* The virtual board's limits (4,096 program bytes, 32 stack values, 8 handles)
  are fixed when the crate is compiled, because `BoardVmDevice` takes them as
  const generics. It offers GPIO and time only.
* `PING` with a four-byte nonce can be answered by the virtual board but not
  sent: the Rust host builds only the empty form. `Board.ping/2` refuses a
  `nonce:` option as unknown.
* The device reports every runtime fault in the foreground as
  INVALID_PROGRAM ("runtime rejected program") with the offset, not as the
  fault's own BVM01 code. The background poll keeps the kind. This is a
  finding about `board-vm-device`, not something this package can change.
* No hardware is touched by the package tests.
* An upload has no overall deadline. Each reply has `response_timeout_ms`,
  and the chunk count is bounded by the board's `max_program_bytes` (at most
  1 MiB) over its `max_frame_payload` (at least `:min_frame_payload`), so a
  board that advertises a small frame and a large program can make one
  upload take many round trips.
* Request ids restart at 1 on every connection. TCP gives each connection
  a fresh stream, and `HELLO` is tied to its nonce. The serial transport clears
  stale input when it connects, so a leftover reply from the last
  session is not admitted for a request with the same id.
* `SUBSCRIBE`, `EVENT` and `LOG` are not implemented, here or in the Rust
  device, and BVM01 does not define their payloads yet. Until they exist a
  board cannot send a process a message, so the API cannot offer
  `handle_info/2`-style pin events. The README lists this with the other
  places where BVM1 or BVM01 forced a less idiomatic API.
