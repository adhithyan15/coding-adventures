# coding_adventures_board_vm

A Board VM SDK for the BEAM, callable from Elixir and Erlang. It is written in
plain Elixir: no NIF, no port program, no Rust.

Spec: [BVM04g](../../../specs/BVM04g-elixir-board-vm-sdk.md).

## Why this package exists

Board VM lets a microcontroller run small programs it receives over a wire.
The first host libraries were written in Rust, so it is natural to assume
that driving a board means linking that Rust code. This package shows that
assumption is wrong. A board understands only two things, and both are
documented byte formats:

1. **BVM1 bytecode** ([BVM02](../../../specs/BVM02-board-vm-bytecode-ir.md)): the
   program. It is a short header and one-byte opcodes with little-endian
   operands.
2. **The BVM01 wire protocol**
   ([BVM01](../../../specs/BVM01-board-vm-protocol.md)): framed request and
   reply messages. Each one is a small header, a payload and a CRC-16, sent
   COBS-encoded with a zero byte at the end.

Any language that can build a byte string and open a byte stream can drive a
Board VM board. Erlang's binaries and pattern matching are a very good fit,
and the whole stack here is about 4,800 lines of literate Elixir, explanations included.

## How a language without a hardware story drives a board

These are the steps for any language. This package does each one, and the
module that does it is named so you can read it as a worked example.

| Step | What you write | Here |
|---|---|---|
| 1. Encode instructions | One function per opcode: `push_u8 n` → `<<0x12, n>>` | `Op` |
| 2. Wrap a module | `"BVM1"`, version, flags, max stack, then length-prefixed code and constants | `Bvm1` |
| 3. Check it like the board will | The validator: stack depths, locals, capabilities, jump targets | `Validator` |
| 4. Frame a message | Header + payload + CRC-16, then COBS + `0x00` | `Frame`, `Cobs`, `Crc`, `Uleb128` |
| 5. Talk | HELLO, CAPS_QUERY, PROGRAM_BEGIN/CHUNK/END, RUN, and read each reply | `Session` |
| 6. Move bytes | Anything that carries bytes both ways: TCP, a serial port, a pipe | `Transport` |

The shared conformance corpus in
[`code/fixtures/board-vm/protocol/v1`](../../../fixtures/board-vm/protocol/v1)
was written by an independent Python reference. It tells you when your codec
is right, whatever language it is in. This package passes all of it,
byte-exact, and no Rust is involved.

## Layers

```
  your code ──► DSL (program :blink do ... end) ──► BVM1 bytes at compile time
                       │
                       ▼
  Board (GenServer, one per board) ◄── BoardSupervisor (restart, escalate)
      │  validates locally against the board's CAPS_REPORT
      ▼
  Session (request ids, reply admission) ── Frame / Payload / COBS / CRC
      │
      ▼
  Transport behaviour ─┬─ Transport.Tcp  (:gen_tcp)
                       └─ Transport.Fake (virtual board + fault plan, for tests)

  Sim + Sim.Machine — a virtual board: the BVM01 endpoint and the interpreter
```

## Usage

### Write a program

```elixir
defmodule Blink do
  use CodingAdventures.BoardVm.Dsl, target: :esp32

  @led 2

  program :blink do
    led = gpio_open(@led, :output)

    loop 10 do
      gpio_write(led, true)
      sleep_ms(250)
      gpio_write(led, false)
      sleep_ms(250)
    end

    gpio_close(led)
  end
end

Blink.blink()   #=> <<"BVM1", 1, 0, 2, 0, ...>>
```

The block is never run as Elixir. The `program` macro lowers it to bytecode
while `Blink` compiles, so the board's rules apply:

- there are eight local variables;
- integers are `u8`, `u16` or `u32`, and arithmetic wraps at 32 bits;
- only the capabilities the target advertises exist.

Breaking a rule is a compile error at that line:

```
** (CompileError) blink.ex:9: Board VM: unknown Board VM operation
   gpio_wirte/2; did you mean gpio_write/2?
** (CompileError) blink.ex:9: Board VM: target :esp32 does not advertise
   capability pwm.write (0x20), so pwm_write/2 cannot be used
```

The language:

- assignment, `loop n do`, `loop k = n do`, `while`, `if`/`else`, `return`
  and `halt()`;
- `+ - *`, `&&& ||| <<< >>>`, and `bxor/2` and the other `Bitwise` function
  names;
- comparisons, `not`, `and` and `or`;
- the width wrappers `u8/1`, `u16/1`, `u32/1`, `i16/1` and `to_u32/1`;
- `@attribute` constants;
- one function per capability, such as `gpio_open/2` and `sleep_ms/1`.

Targets are `:esp32`, `:pico`, `:uno_r4_wifi`, `:blink_mvp`, `:any`, or a
keyword list such as `[capabilities: [:gpio_digital, "time.sleep_ms"],
max_stack: 16]`.

### Try it without hardware

```elixir
CodingAdventures.BoardVm.simulate(Blink.blink())
#=> %{status: :halted, events: [{1, 2, 1}, {2, 2, 1}, {5, 0, 250}, ...], ...}
```

### Run it on a board

```elixir
children = [
  {CodingAdventures.BoardVm.BoardSupervisor,
   name: MyApp.BoardSup,
   board: [name: MyApp.Board,
           transport: {CodingAdventures.BoardVm.Transport.Tcp,
                       host: "192.168.1.40", port: 7000}]}
]

Supervisor.start_link(children, strategy: :one_for_one)

{:ok, report} = CodingAdventures.BoardVm.Board.load_and_run(MyApp.Board, Blink.blink())
report.status   #=> :halted
```

### From Erlang

```erlang
{ok, Module} = 'Elixir.CodingAdventures.BoardVm.Asm':assemble(
    [{push_u8, 2}, {push_u8, 1}, {call_u8, 1}, {call_u8, 4}, halt],
    [{max_stack, 2}]),
{ok, Board} = 'Elixir.CodingAdventures.BoardVm.Board':start_link(
    [{transport, {'Elixir.CodingAdventures.BoardVm.Transport.Tcp',
                  [{host, "127.0.0.1"}, {port, 7000}]}}]),
{ok, Report} = 'Elixir.CodingAdventures.BoardVm.Board':load_and_run(Board, Module).
```

`test/support/board_vm_erlang_client.erl` is a complete Erlang caller.

## Failure policy

Hardware links fail in ways a client object cannot recover from in place. A
board can reset halfway through an upload, a bit can flip, or a reply can
never arrive. `Board` applies one rule to all of these: answer what can be
answered, and crash when the link's state is ambiguous.

- **A board error is an answer.** A correctly correlated `ERROR` to PING,
  RUN, STOP or RESET_VM is returned as `{:error, {:board, error}}`, and the
  link stays up.
- **Ambiguity is fatal.** These make the link's state unknown:
  - a timeout;
  - a bad CRC;
  - a reply with the wrong id or shape;
  - a transport error;
  - any failure during an upload.

  The caller gets `{:error, reason}`, then the process exits with
  `{:board_link_failed, reason}`. The supervisor restarts it, and the new
  process reconnects and handshakes from scratch. If the link keeps failing,
  the restart intensity runs out and the problem escalates.
- **Bad programs never leave the host.** `load_and_run/3` validates the
  module against the capabilities and stack limit the board reported, before
  any byte is sent.

## Testing

```bash
mix deps.get && mix test --cover
```

The suite has 333 tests and covers 98% of the library's lines:

- **Shared corpus.** All of BVM09: 150 frame and payload vectors, 10 reply
  admission rows, and 13 PING-session rows. The nine endpoint rows run
  against the virtual board and are compared byte for byte.
- **BVM20 golden workloads.** The DSL output is byte-identical to the Rust
  `board-vm-asm` output (`test/fixtures/bvm20/golden.tsv`, with provenance).
  The Rust VM traces are reproduced event for event, with the same
  instruction counts, and a plain-Elixir oracle model agrees.
- **Properties.** These use the lane's own engine, `test_bootstrap`:
  - encodings and framing round-trip;
  - one flipped bit is always caught;
  - a validated module never faults on bytecode or capabilities;
  - random DSL arithmetic matches Elixir arithmetic modulo 2^32.
- **Fuzzing.** Also with `test_bootstrap`. It covers the wire decoder and
  every payload decoder, module parse, validate and execute, the virtual
  board endpoint, and the stream decoder's bound. Negative controls confirmed
  that both engines fail closed.
- **Faults from above.** Typos, missing capabilities, type errors and
  resource limits are compile errors. Unrunnable modules are refused locally.
- **Faults from below.** Drop, corrupt, reset, line noise, duplicate, stray
  and forged replies, with supervisor restart and escalation. A loopback TCP
  server tests trickled bytes, silence, a closed connection and a flood.
- **Erlang interop.** An Erlang module assembles, uploads and runs a program.

Nothing is monkey patched ([CI-S16](../../../specs/CI-S16-no-monkey-patching.md)).
Transports are injected, and faults are data passed to the fake link.

## Gaps

- **No serial transport.** The BEAM has no portable serial API. A serial
  port needs either a NIF or a port driver (for example `circuits_uart`),
  and this package rules out both. Bytes can still reach a USB board through
  any byte pipe that implements the four-function `Transport` behaviour:
  `connect`, `send_frame`, `recv_frame` and `close`. A serial-to-TCP bridge
  is one example.
- **No TCP board server in Rust yet.** BVMS-63c is spec-only. This package
  tests `Transport.Tcp` against its own loopback virtual board instead.
- **Network capabilities are not in the DSL.** `0x3A`–`0x50` have stack
  effects but no typed argument lists yet.

## Where it fits

It is a sibling of the Rust, TypeScript, Ruby, Java and C# Board VM packages,
and shares their fixtures. It depends on nothing outside the BEAM. Its only
test dependency is `../test_bootstrap`.
