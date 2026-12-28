# BVM04g — Board VM SDK for the BEAM (Elixir, callable from Erlang)

**Status:** specified, implemented in `code/packages/elixir/board_vm`.
**Depends on:** [BVM01](BVM01-board-vm-protocol.md) (wire protocol),
[BVM02](BVM02-board-vm-bytecode-ir.md) (BVM1 bytecode, including locals and
`u32` operations), [BVM04](BVM04-board-vm-host-sdks.md) (host SDK shape),
[BVM09](BVM09-board-vm-protocol-conformance-corpus.md) (shared protocol
vectors), [BVM20](BVM20-interactive-to-native-benchmark.md) (benchmark
workloads).

## Why this SDK exists

Every earlier Board VM host SDK (Ruby, Python, TypeScript native) reaches the
board through the Rust `board-vm-language-core`: the host language is syntax
sugar and Rust owns the bytes. That is a fine engineering choice, but it hides
the claim Board VM actually makes: **the interface is the BVM1 bytecode and the
BVM01 wire protocol, not a Rust library.** Any language that can build bytes
and open a link can drive a board.

This SDK proves the claim from a language nobody calls a hardware language.
It is written in pure Elixir/Erlang — no NIF, no port program, no Rust — and
it must produce the same bytes as the Rust reference implementation. The BEAM
is a good fit for two reasons:

* **Binaries and pattern matching** make the encoders and decoders read like
  the tables in BVM01 and BVM02. `<<0x13, value::little-16>>` *is*
  `PUSH_U16 value`.
* **Supervision** maps onto an unreliable hardware link. A board link that
  drops, resets or corrupts a frame is a process that crashes and is restarted
  with a fresh handshake, instead of a client object left in an unknown state.

## Package

| Item | Value |
| --- | --- |
| Path | `code/packages/elixir/board_vm` |
| OTP app | `:coding_adventures_board_vm` |
| Root namespace | `CodingAdventures.BoardVm` |
| Runtime dependencies | none (OTP `kernel`, `stdlib`, `logger`) |
| Test-only dependency | `elixir/test_bootstrap` (the Elixir lane's PBT and fuzz engines) |

Erlang code calls the same modules by their full atom, for example
`'Elixir.CodingAdventures.BoardVm.Asm':assemble(Items, Opts)`. Every runtime
API takes and returns plain data (binaries, integers, atoms, tuples, maps and
lists) so it is usable from Erlang without Elixir structs or macros. Only the
DSL is Elixir-specific, because it is a compile-time macro.

## Layers

```
 DSL (compile-time macro)         Asm (data-driven, Erlang-friendly)
             \                       /
              v                     v
        Bvm1 module encoder + Validator  <-- Capability table, Target profiles
                        |
                        v
   Session (pure: request ids, request frames, response admission)
                        |
                        v
   Frame / Payload / Cobs / Crc / Uleb128 / StreamDecoder (pure codecs)
                        |
                        v
   Transport behaviour:  Tcp (:gen_tcp)  |  Fake (test link + Sim board)
                        |
                        v
   Board (GenServer, one per link)  under  BoardSupervisor
```

Everything above `Transport` is pure: no processes, sockets, clocks or
randomness. Host services enter only through the transport module and the
options the application passes to `Board.start_link/1` (rule 17 of
`CLAUDE.md`).

## 1. BVM1 encoder (`Op`, `Bvm1`, `Asm`, `Validator`)

### Instructions

`Op` encodes and decodes one instruction with binary patterns. Instructions are
tuples or atoms:

```
:halt | :nop | :push_false | :push_true | {:push_u8, n} | {:push_u16, n}
| {:push_u32, n} | {:push_i16, n} | {:push_bytes, offset, len} | :dup | :drop
| :swap | :over | {:jump_s8, off} | {:jump_if_false_s8, off}
| {:jump_if_true_s8, off} | {:call_u8, id} | {:call_u16, id} | :return_top
| {:local_get, i} | {:local_set, i} | :add_u32 | :sub_u32 | :mul_u32
| :and_u32 | :or_u32 | :xor_u32 | :shl_u32 | :shr_u32 | :eq_u32 | :lt_u32
| :nez_u32 | :bool_to_u32
```

Opcode bytes, operand widths and little-endian order are exactly BVM02's
tables. Decoding returns `{:ok, op, next_ip}`, `{:error, :unexpected_eof}` or
`{:error, {:unknown_opcode, byte}}`. `stack_effect/1` returns the same
`{pops, pushes}` pairs as the Rust IR `stack_effect`, including every
capability id the IR knows (unknown capability ids are `{0, 0}`, rejected
separately).

### Module

`Bvm1.encode(%{flags:, max_stack:, code:, const_pool:})` writes the BVM1
header, ULEB128 code length, code, ULEB128 constant-pool length and pool.
`Bvm1.parse/1` applies BVM02's error precedence exactly: `:too_short`,
`:bad_magic`, `{:unsupported_version, v}`, `{:reserved_flags, bits}`,
`{:reserved_header_byte, b}`, then `code_len` (`:truncated_uleb` for a
truncated or over-wide fifth byte), code range (`:length_out_of_bounds`),
`const_len`, constant-pool range, then `:trailing_bytes`.

### Validator

`Validator.validate(module, capability_ids, board_max_stack)` is a port of the
Rust IR `validate`: the same linear pass in the same order per instruction
(stack effect, local index, capability, constant-pool access, jump target) and
the same errors as tagged tuples (`:max_stack_is_zero`,
`:declared_stack_too_large`, `{:stack_underflow, ip}`, `{:stack_overflow, ip}`,
`{:local_out_of_range, ip}`, `{:unsupported_capability, id}`,
`{:const_pool_out_of_bounds, ip}`, `{:byte_buffer_too_large, ip}`,
`{:jump_target_out_of_bounds, target}`, `{:jump_target_not_boundary, target}`,
`{:decode, reason}`). The persistent-handles flag starts the depth at 1, as in
Rust. The validator answers boundary questions from a full decode of the code
(the BEAM has memory to spare; the Rust ring buffer is an embedded
optimisation, not a semantic difference).

### Assembler

`Asm.assemble(items, opts)` mirrors `board-vm-asm`: items are instructions
plus `{:label, name}` and `{:jump, name}` / `{:jump_if_false, name}` /
`{:jump_if_true, name}`. Pass 1 lays out offsets (every branch is two bytes),
pass 2 resolves `offset = target - (branch_ip + 2)`. Errors:
`{:unbound_label, name}`, `{:label_rebound, name}`, `:raw_branch` (a raw
`jump_*_s8` tuple passed as an item), `{:branch_out_of_range, ip, distance}`.
`opts` carries `max_stack`, `flags`, `const_pool`, the capability ids to
validate against and the board stack limit. The result is validated with
`Validator`; an `Asm` module that is returned has already passed the checks a
board applies before running it.

**Conformance:** the BVM20 workloads assembled from the same instruction list
as `code/fixtures/board-vm/esp32-bench/host/src/workloads.rs` are
byte-identical to the modules the Rust assembler produces (golden hex fixtures
in the package, regenerated by `bvm-bench emit` and recorded with the source
commit).

## 2. Protocol (`Crc`, `Cobs`, `Uleb128`, `Frame`, `Payload`, `StreamDecoder`)

* CRC-16/CCITT-FALSE (poly `0x1021`, init `0xFFFF`) over the raw frame; CRC-32
  IEEE (reflected, poly `0xEDB88320`) for `PROGRAM_BEGIN.program_crc32`.
* COBS exactly as BVM01: zero bytes are rejected in code and data positions;
  the encoder's `0xFF` block rule matches the Rust encoder byte for byte.
* ULEB128 `u32`: overflow when the fifth byte carries more than four payload
  bits or the shift passes 35; truncation is `:truncated_uleb`.
* `Frame.decode_raw/1` checks, in the Rust order: length < 8
  (`:input_too_short`), CRC (`:bad_crc`), version, reserved flag bits
  (`{:reserved_flags, bits}`, compressed counts as reserved in v1), payload
  length (`:payload_length_mismatch`). `Frame.decode_wire/1` requires the
  trailing zero (`:missing_terminator`; empty input is `:input_too_short`).
* `Payload` encodes and decodes every BVM01 payload and the nine `Value` tags
  with the same error categories as BVM09 (`:input_too_short`,
  `:trailing_bytes`, `:invalid_utf8`, `{:unsupported_value, tag}`,
  `{:invalid_bool, b}`, `{:reserved_flags, bits}` for run flags,
  `{:unsupported_value, policy}` for boot policy).
* `StreamDecoder` turns a byte stream into wire frames: it buffers at most
  `max_wire_bytes` (default 1024, the TCP server's bound) before a delimiter,
  then discards the oversize run and reports `:frame_too_large`, so a peer
  cannot make the host buffer grow without bound. Empty frames (two zeros in a
  row) are skipped, which is how COBS resynchronises after garbage.

**Conformance:** every row of `code/fixtures/board-vm/protocol/v1/frames.tsv`
is consumed: accepted rows decode to the listed fields and re-encode to the
exact input bytes (or the recorded `canonical=` bytes); rejected rows return
the exact category. `response-exchanges.tsv` drives the session admission
rules and `ping-session.tsv` the PING/PONG wire bytes.

## 3. Session (`Session`)

A pure value holding the next request id (starts at 1, wraps to 1, never 0).
Each request builder returns `{request_id, wire_frame, session}` with flags
`0x01`. `Session.admit_response/4` applies BVM01's session rules exactly:
success needs flags `0x02`, matching outer id and the expected type; an error
needs flags `0x06`, type `ERROR`, matching outer id and matching inner
`ErrorPayload.request_id`. Results:

| Outcome | Return |
| --- | --- |
| success | `{:ok, payload}` |
| correlated board error | `{:board_error, %{code:, request_id:, program_id:, bytecode_offset:, message:}}` |
| wrong outer id | `{:error, {:request_id_mismatch, expected, actual}}` |
| response flag bit with `response_required` | `{:error, {:response_flags_mismatch, flags}}` |
| not marked as a response | `{:error, :response_not_marked}` |
| error flag on a non-ERROR type | `{:error, {:error_response_wrong_type, type}}` |
| ERROR without the error flag | `{:error, :error_response_not_marked}` |
| inner id mismatch | `{:error, {:error_payload_request_id_mismatch, expected, actual}}` |
| other type | `{:error, {:unexpected_message, expected, actual}}` |

Response identity checks follow BVM01 "Host operation response mapping":
`PROGRAM_BEGIN`, `PROGRAM_CHUNK` and `PROGRAM_END` responses must echo the
request exactly; `HELLO_ACK` must select version 1 and echo the nonce; a
`RUN_REPORT`'s declared return count must not exceed the remaining payload
bytes before any value is decoded.

## 4. Transports and the board process

### Transport behaviour

```elixir
@callback connect(opts :: term) :: {:ok, state} | {:error, reason}
@callback send_frame(state, wire :: iodata) :: {:ok, state} | {:error, reason}
@callback recv_frame(state, timeout_ms :: non_neg_integer) ::
            {:ok, wire_frame :: binary, state} | {:error, reason}
@callback close(state) :: :ok
```

* **`Transport.Tcp`** — `:gen_tcp` in passive binary mode with
  `StreamDecoder`. Options: `host`, `port`, `connect_timeout_ms`,
  `send_timeout_ms` (default 5,000) and `max_wire_bytes`. Both directions
  have deadlines. A reply must arrive whole within the response timeout. A
  send to a peer that stops reading fails after `send_timeout_ms` and closes
  the socket (`send_timeout_close`). Without that, `:gen_tcp.send/2` would
  block the board process forever, out of its supervisor's reach. Used for a
  networked board or the Rust `board-vm-tcp-server`.
* **`Transport.Fake`** — talks to a `Fake.Link` process that owns a virtual
  board (`Sim`) and a fault plan. Faults are consumed one per request:
  `:pass`, `:drop` (no reply: the host times out), `{:corrupt, index}` (flip
  one bit of the reply's raw frame and re-frame it, so COBS still parses and
  the CRC fails), `:reset` (the link closes; the next `connect` succeeds with a
  fresh board), `{:garbage, bytes}` (bytes before the reply), `:duplicate`
  (the previous reply is sent again before this one), `{:reply, wire}` (send
  these exact bytes instead). The link records every request for assertions.
* **Serial** is not provided. Configuring a UART (baud, parity, raw mode)
  needs `termios`, which OTP does not expose without a NIF, port program or an
  `stty` subprocess; each of those breaks the "pure BEAM" constraint. Serial
  boards are reached through a TCP bridge (e.g. a serial-to-TCP proxy, or a
  networked board), and a serial transport is recorded as a gap, not faked.

### Virtual board (`Sim`)

`Sim` is an Elixir model of a board for tests and offline development: a BVM01
endpoint (request admission, HELLO, CAPS, upload with CRC32 and validation,
RUN, STOP, RESET_VM, PING in both forms) and a BVM02 interpreter with a
recording GPIO/time HAL. It records effects in the BVM20 trace shape
(`{1, pin, mode}` open, `{2, pin, level}` write, `{3, pin, level}` read,
`{4, pin, 0}` close, `{5, 0, ms}` sleep). It is a second, independent
implementation of the VM, so agreement with the Rust VM's trace is evidence for
both.

`BoardVm.simulate/2` runs a module on that interpreter for a developer. It
returns the same effects with names, as `{:gpio_open, pin, mode}`,
`{:gpio_write, pin, high?}`, `{:gpio_read, pin, high?}`,
`{:gpio_close, pin}` and `{:sleep_ms, ms}`, and the numeric triples as
`trace`.

The virtual board answers peers it does not trust, so it bounds what one
frame can buy:

- a RUN's `instruction_budget` is clamped to `max_instruction_budget`
  (default 1,000,000);
- the event history keeps the newest `max_events` (default 100,000);
- past the cap, a run counts its events in `events_dropped` instead of
  recording them.

`time_budget_ms` is not enforced, because the virtual board has no clock.

### Board process

`Board` is a `GenServer`, one per link. `init/1` connects the injected
transport, sends `HELLO` (version interval `[1, 1]`, host name
`"board-vm-beam"`, a nonce from the injected `:nonce` function) and
`CAPS_QUERY`, and keeps the descriptor.

BVM01 sets no minimum `max_frame_payload`. A board advertising less than
`:min_frame_payload` (default 32) is still refused at the handshake. Below
about 8 bytes every upload chunk would carry one byte, and a board could
stretch an upload into hours of round trips.

`start_link/1` links, like every OTP `start_link`. A failed handshake
therefore reaches the caller as an exit, so it belongs under a supervisor.
`start/1` starts the same process unlinked, for IEx, scripts and Erlang
shells.

Calls:

| Call | Wire |
| --- | --- |
| `info/1` | none (cached HELLO_ACK and CAPS_REPORT) |
| `ping/2` | `PING` (empty, or strict four-byte nonce) |
| `upload/3` | `PROGRAM_BEGIN`, `PROGRAM_CHUNK`×n (sized to `max_frame_payload`), `PROGRAM_END` |
| `run/3` | `RUN` → `RUN_REPORT`; the flags come from `reset_vm:` (default `true`), `keep_handles:` and `background:`, or from a raw `flags:` byte |
| `stop/1` | `STOP` → `RUN_REPORT` |
| `reset_vm/1` | `RESET_VM` |
| `load_and_run/3` | local validation against the board's advertised callable capabilities and stack limit, then upload and run |

**Failure policy.** A correlated board `ERROR` to `CAPS_QUERY`, `RUN`, `STOP`,
`PING` or `RESET_VM` is returned as `{:error, {:board, error}}` and the process
stays up. `error.reason` is BVM01's name for the code as an atom
(`:handle_not_found`, …; `:unknown` for a code the SDK does not know).
Anything that leaves the link state ambiguous — transport error,
timeout, malformed or uncorrelated response, identity mismatch, or any error
during upload — is returned to the caller as `{:error, reason}` and then the
process **exits** with `{:board_link_failed, reason}`. Its supervisor restarts
it, which reconnects and re-handshakes; nothing tries to resynchronise a
half-known session in place. A program that would fail validation on the board
is refused before any byte is sent: `{:error, {:invalid_program, reason}}`.

`BoardSupervisor` is a `Supervisor` (`:one_for_one`, configurable
`max_restarts`/`max_seconds`) that owns one `Board`. Nothing is registered
globally; names are caller-supplied.

## 5. DSL (`Dsl`)

```elixir
defmodule Bench do
  use CodingAdventures.BoardVm.Dsl, target: :esp32

  program :toggle do
    led = gpio_open(2, :output)
    loop n = u16(500) do
      gpio_write(led, (n &&& 1) == 0)
    end
    gpio_close(led)
  end
end

Bench.toggle()  #=> <<"BVM1", ...>>, built at compile time
```

`program name, opts do ... end` (or `program do ... end`, named `:program`)
lowers its block **at compile time** and defines `name/0` returning the module
binary, plus `__programs__/0`. The block is never evaluated as Elixir.

Lowering runs while the module *body* is evaluated, not when the `program`
macro expands. The macro emits a call to `Dsl.Lowering.compile!/6` followed by
a `def`. Module attributes such as `@led 2` have values only at that point:
`Module.get_attribute/2` inside a macro returns `nil` for them. A failure still
raises `CompileError` while the module compiles.

`Dsl.compile_ast(quoted, target, opts)` runs the same lowering at run time on a
quoted block. `attrs:` supplies the `@attr` values. This is how generated
programs, such as the BVM20 edit variants, are built.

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
| `a &&& b`, `a ||| b`, `a <<< b`, `a >>> b` | `AND/OR/SHL/SHR_U32` |
| `bxor(a, b)`, and `band/bor/bsl/bsr(a, b)` | `XOR_U32` (and `AND/OR/SHL/SHR_U32`); `a ^^^ b` is also accepted, but Elixir 1.18 deprecates the operator, so the workloads use `bxor/2` |
| `a == b`, `a < b` | `EQ_U32`, `LT_U32` |
| `a > b` | `a, b, SWAP, LT_U32` (left-to-right evaluation is preserved) |
| `a != 0` | `a, NEZ_U32`; `a != b` is `a, b, SUB_U32, NEZ_U32` |
| `a <= b`, `a >= b` | `>`/`<` followed by the boolean `not` below |
| `not c` | `c, BOOL_TO_U32, PUSH_U8 0, EQ_U32` |
| `a and b`, `a or b` | `a, BOOL_TO_U32, b, BOOL_TO_U32, AND_U32` (or `OR_U32`), `NEZ_U32`; both sides are evaluated, with no short-circuit |
| `to_u32(c)` | `c, BOOL_TO_U32` |
| `gpio_open(pin, mode)` … | capability call; arguments left to right, `CALL_U8 id` |
| `for _ <- 1..n do … end`, `for x <- n..1//-1 do … end` | rewritten to the two `loop` forms below before lowering; any other `for` is a compile error that names these two |
| `a \|> f(b)` | `f(a, b)`, rewritten before lowering, as in Elixir |
| `loop n do … end`, `loop x = n do … end` | counted do-while: `n`, `LOCAL_SET k`, body, `LOCAL_GET k, PUSH_U8 1, SUB_U32, LOCAL_SET k, LOCAL_GET k, NEZ_U32, JUMP_IF_TRUE top`; `n` must be a constant ≥ 1; `x` (read-only) counts down from `n` to 1 |
| `while c do … end` | `top: c, JUMP_IF_FALSE end, body, JUMP top, end:` |
| `if c do … else … end` | `c, JUMP_IF_FALSE else, then, JUMP end, else: …, end:` |
| `return e` | `e, RETURN_TOP` |
| `halt()` | `HALT` |
| a call whose result is unused | the call, then `DROP` |
| end of block | `HALT`, unless the last statement is `return` or `halt()` |

Capability calls are generated from the capability table (`gpio.open` →
`gpio_open/2`, `time.sleep_ms` → `sleep_ms/1`, `time.now_ms` → `now_ms/0`, and
the PWM, ADC, DAC, I2C, SPI, UART, CAN, RTC, watchdog, storage and LED-matrix
entries of BVM02). GPIO modes may be written `:input`, `:output`,
`:input_pullup`, `:input_pulldown`. A binary literal of at most 32 bytes is a
`PUSH_BYTES` slice of the module's constant pool.

### Compile-time checks

Each failure raises `CompileError` with the file and line of the offending
form:

* an unknown operation (with a "did you mean" suggestion for near misses) or
  wrong arity;
* a capability the target does not advertise — the target is a profile
  (`:esp32`, `:uno_r4_wifi`, `:pico`, `:blink_mvp`, `:any`) or
  `[capabilities: [...ids or names...], max_stack: n]`;
* a static type error: booleans where integers are needed (and the reverse), a
  handle where a number is needed, a `u32`-typed variable passed where the
  capability needs `u16` (variables are typed by the join of every value
  assigned to them anywhere in the program);
* reading an undefined variable, assigning a loop counter, a ninth local, a
  `loop` count that is not a constant ≥ 1, an out-of-range literal;
* a branch that does not fit in a signed byte;
* a declared `max_stack:` below the computed need or above the target's limit.

The computed `max_stack` is the deepest point of the same linear stack
simulation the validator uses. `max_stack:` may raise it: the Rust `mix`
workload declares 4 although it needs 3, so the DSL version declares
`max_stack: 4` to be byte-identical.

## 6. BVM20 workloads

`CodingAdventures.BoardVm.Workloads` writes `mix`, `toggle`, `pulse` and the
iteration-latency `edit(k)` (= `toggle` with count `10 + 2k`, lowered at run
time by `Dsl.compile_ast/3` from a quoted block) in the DSL. All are **byte-identical** to the modules `bvm-bench
emit` writes. They are also run on `Sim`, and their effect traces and return
values must equal both the Rust VM traces (`*.vmtrace`, including the executed
instruction count) and an independent Elixir model of `oracle.py`.

## 7. Verification

| Layer | Evidence |
| --- | --- |
| Unit | every opcode, payload, error category and session rule |
| Golden | BVM20 module bytes and Rust VM traces; `frames.tsv`, `response-exchanges.tsv`, `ping-session.tsv` |
| Property (`test_bootstrap` PBT) | instruction-sequence, `Bvm1`, COBS, ULEB128, frame and value round trips; one flipped bit in a raw frame is always rejected; a module the validator accepts never faults on bytecode or capabilities in `Sim.Machine`, checked with a generator built so most cases are accepted; random DSL arithmetic agrees with direct evaluation modulo 2³² on `Sim`. Assembler branch arithmetic is covered by unit tests (forward, backward, out of range) rather than a property |
| Fuzz (`test_bootstrap` fuzz) | `Frame.decode_wire`, every payload decoder, `Bvm1.parse` + `Validator` (+ execution of what validates), `StreamDecoder` and the `Sim` endpoint never raise and always return a tagged result. Negative controls (a planted crash, a false property) confirm that both engines fail closed |
| Fault injection, from above | compile errors for typos, missing capabilities, type errors, too many locals, long branches; refused uploads of invalid modules |
| Fault injection, from below | fake link drops, bit flips, resets, garbage, duplicates, wrong ids and oversized frames; the board process crashes and the supervisor restarts it into a working session. Hostile peers: a TCP peer that never reads (the send times out; a negative control without the timeout stays blocked), a board advertising almost no frame room, a RUN asking for `0xFFFFFFFF` instructions of a program that loops forever around a write |
| README | the README's leading examples are compiled and run by a test, so they stay true |
| Interop | an Erlang module (`test/support/*.erl`, compiled by Mix through `erlc_paths` in the test environment) assembles a program and drives a board through the public API |
| Coverage | `mix test --cover` threshold 95% over the library; test helpers are excluded |

No test replaces a module, function or global at runtime (CI-S16): the
transport, nonce source and simulated input levels are all injected.

## Out of scope / gaps

* Serial transport (see §4).
* An end-to-end test against the Rust `board-vm-tcp-server`: the crate is a
  library with no binary yet (`board-vm serve` is BVMS-63c, spec-only). The
  TCP transport is tested against an Elixir TCP endpoint hosting `Sim`, and
  the bytes against the shared corpora.
* Network capabilities (`0x3A..0x50`) are known to the validator's stack
  effects but are not exposed as DSL calls: BVM02 does not yet give their
  argument types.
* No hardware is touched by the package tests.
* `SUBSCRIBE`, `EVENT` and `LOG` are not implemented, here or in the Rust
  device, and BVM01 does not define their payloads yet. Until they exist a
  board cannot send a process a message, so the API cannot offer
  `handle_info/2`-style pin events. The README lists this with the other
  places where BVM1 or BVM01 forced a less idiomatic API: no subroutines,
  eight locals, 32-bit unsigned arithmetic with no division, no compound
  values on the board, no RUN arguments, results only at the end of a run,
  and one request in flight.
