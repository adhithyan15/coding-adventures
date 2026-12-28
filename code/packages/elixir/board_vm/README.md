# coding_adventures_board_vm

Drive microcontrollers from Elixir or Erlang with ordinary BEAM tools. A
board is a supervised process. A program is a function in your module,
checked when the module compiles. Results come back as `{:ok, _}` and
`{:error, _}` tuples you pattern match on. The package is plain Elixir: no
NIF, no port program, no Rust.

Spec: [BVM04g](../../../specs/BVM04g-elixir-board-vm-sdk.md).

## Blink a pin

<!-- readme-test -->
```elixir
defmodule Blink do
  use CodingAdventures.BoardVm.Dsl, target: :esp32

  @led 2

  program :blink do
    led = gpio_open(@led, :output)

    for _ <- 1..3 do
      led |> gpio_write(true)
      sleep_ms(250)
      led |> gpio_write(false)
      sleep_ms(250)
    end

    gpio_close(led)
  end
end

# No board needed yet: run it on the virtual board.
%{status: :halted, events: events} = CodingAdventures.BoardVm.simulate(Blink.blink())

[{:gpio_open, 2, :output}, {:gpio_write, 2, true}, {:sleep_ms, 250} | _] = events
```

`Blink.blink()` returns the program as BVM1 bytes, built when `Blink`
compiled. The body is never run as Elixir. A mistake is a compile error at
its line, so it never reaches the board:

```
** (CompileError) blink.ex:11: Board VM: unknown Board VM operation
   gpio_wirte/2; did you mean gpio_write/2?
** (CompileError) blink.ex:11: Board VM: target :esp32 does not advertise
   capability pwm.write (0x20), so pwm_write/2 cannot be used
```

## Put it on a board

A board is a `GenServer`, so it goes in your supervision tree like any
other process:

```elixir
children = [
  {CodingAdventures.BoardVm.BoardSupervisor,
   board: [
     name: MyApp.Board,
     transport: {CodingAdventures.BoardVm.Transport.Tcp, host: "192.168.1.40", port: 7000}
   ]}
]

Supervisor.start_link(children, strategy: :one_for_one)

case CodingAdventures.BoardVm.Board.load_and_run(MyApp.Board, Blink.blink()) do
  {:ok, %{status: :halted}} -> :blinked
  {:error, {:invalid_program, reason}} -> {:refused_locally, reason}
  {:error, {:board, %{reason: reason}}} -> {:board_said_no, reason}
  {:error, _link_failure} -> :retry_soon
end
```

The board checks itself first. Before any byte is sent, the program is
validated against the capabilities the board reported, and a refusal never
leaves the host. If the cable drops, a bit flips or the board resets, the
board process crashes. Its supervisor then reconnects and handshakes again,
the way an OTP developer expects. The failure policy is described below.

The same calls work against the virtual board, which is how the tests run:

<!-- readme-test -->
```elixir
alias CodingAdventures.BoardVm.{Board, Workloads}
alias CodingAdventures.BoardVm.Transport.Fake

{:ok, link} = Fake.Link.start_link()
{:ok, board} = Board.start_link(transport: {Fake, link: link})

{:ok, %{status: :halted, returns: [u32: 991_168_396]}} = Board.load_and_run(board, Workloads.mix())
```

## The benchmark workloads

These are the three BVM20 workloads from `CodingAdventures.BoardVm.Workloads`.
They compile to **the same bytes** as the Rust versions that the benchmark
uploads to real ESP32, Pico and Uno R4 boards; the tests check this.

```elixir
defmodule CodingAdventures.BoardVm.Workloads do
  use CodingAdventures.BoardVm.Dsl, target: :esp32

  @led 2
  @input 4

  @mix_seed 0x1234_5678
  @mix_mul 1_664_525
  @mix_add 1_013_904_223
  @mix_shift 13
  @mix_iterations 256

  # Read a pin, stir a 32-bit state, write its top bit; return the state.
  program :mix, max_stack: 4 do
    led = gpio_open(@led, :output)
    input = gpio_open(@input, :input_pullup)
    state = @mix_seed

    for _ <- 1..@mix_iterations do
      state = state * @mix_mul + @mix_add + to_u32(gpio_read(input))
      state = bxor(state, state >>> @mix_shift)
      gpio_write(led, state >>> 31 != 0)
    end

    gpio_write(led, false)
    gpio_close(led)
    gpio_close(input)
    return state
  end

  # 500 alternating writes, as fast as the board can go.
  program :toggle do
    led = gpio_open(@led, :output)

    for n <- 500..1//-1 do
      gpio_write(led, (n &&& 1) == 0)
    end

    gpio_close(led)
  end

  # Five pulses: 100 ms high, 200 ms low.
  program :pulse do
    led = gpio_open(@led, :output)

    for _ <- 1..5 do
      gpio_write(led, true)
      sleep_ms(100)
      gpio_write(led, false)
      sleep_ms(200)
    end

    gpio_close(led)
  end
end
```

(The real module names its constants as attributes, `@toggle_writes` and
the like. `max_stack: 4` copies a header byte from the Rust workload.)

## The language inside `program`

It is a small subset of Elixir. Each form means what it means in Elixir,
within the limits of the board:

- assignment and rebinding, `if`/`else`, `while`, `return` and `halt()`;
- counted loops: `for _ <- 1..n do`, `for k <- n..1//-1 do`, or the
  shorter `loop n do` and `loop k = n do`. `n` is a constant;
- pipes: `led |> gpio_write(true)`;
- `+ - *`, `&&& ||| <<< >>>`, and `bxor/2` and the other `Bitwise`
  functions;
- comparisons, `not`, `and` and `or`;
- `@attribute` constants;
- the width wrappers `u8/1`, `u16/1`, `u32/1`, `i16/1` and `to_u32/1`;
- one function per capability: `gpio_open/2`, `gpio_write/2`,
  `gpio_read/1`, `sleep_ms/1`, `now_ms/0`, and the PWM, ADC, I2C, SPI,
  UART and other BVM02 capabilities.

Targets are `:esp32`, `:pico`, `:uno_r4_wifi`, `:blink_mvp`, `:any`, or a
keyword list such as `[capabilities: [:gpio_digital, "time.sleep_ms"],
max_stack: 16]`. To build a program from data at run time, quote it and
call `Dsl.compile_ast/3`; `Workloads.toggle_n/1` does this.

## Where the board's formats forced a less idiomatic API

Most of the API is ordinary OTP. These are the places where it is not, and
why. The owner asked for this list as a finding.

**Forced by the BVM1 bytecode**

1. **No functions inside a program.** BVM1's only `CALL` instructions call
   board capabilities. A program cannot call another piece of bytecode, so
   it is one flat block, and a `defp` helper cannot be called from inside
   `program`. Reuse has to happen at compile time, with module attributes
   or quoted fragments.
2. **Eight variables.** The VM has eight local slots, so a ninth variable
   is a compile error. Elixir developers never count variables.
3. **Numbers are 32-bit and unsigned.** `+`, `-` and `*` wrap modulo 2^32.
   There is no division or remainder (`rem(n, 2)` is written `n &&& 1`),
   and only `i16/1` can push a negative number. Elixir integers have no
   size limit.
4. **No tuples, lists, strings or maps on the board.** The stack holds
   integers, booleans, handles and byte slices. So `gpio_open/2` returns a
   bare handle rather than `{:ok, handle}`. A failed capability call stops
   the program with a fault instead of returning an error you can match
   with `case` or `with`.

**Forced by the BVM01 protocol**

5. **A program takes no arguments.** `RUN` carries a program id and
   budgets, nothing else. To change a parameter you build a new module and
   upload it: `Workloads.toggle_n(20)`, where `Board.run(board, :toggle,
   count: 20)` would be idiomatic.
6. **The board cannot send messages to a process.** BVM01 lists
   `SUBSCRIBE`, `EVENT` and `LOG`, but the Rust device and this SDK do not
   implement them yet, and BVM01 does not yet define their payloads. A pin
   change therefore cannot arrive as `{:board_vm, board, {:gpio, 4, true}}`
   in a `handle_info/2`; you run a program and read its result. This is
   the largest gap between Board VM and the BEAM's way of doing things.
7. **Results arrive only at the end of a run.** A `RUN_REPORT` carries the
   return value as typed pairs, for example `[u32: 991_168_396]`. Effects
   during the run, such as pin writes, are not reported; only the virtual
   board records them.
8. **One request at a time per board.** BVM01 allows one request in
   flight, so a `Board` serves calls in order. A long foreground run blocks
   other calls to that board. Background runs (`background: true`) and
   `stop/1` are the protocol's answer.

**Choices made here that could change**

- Counted `for` loops count down, because that is the loop the VM runs
  cheaply and the shape the Rust workloads use. `for k <- 1..n` with `k`
  used in the body is refused with a message rather than compiled into a
  slower loop.
- `and` and `or` evaluate both sides. The VM can branch, so short-circuit
  evaluation is possible; it is not written yet.
- A board error carries BVM01's name as an atom (`%{reason:
  :handle_not_found}`) next to its number. A code this SDK does not know
  becomes `:unknown`.

## Why this package exists: any language can do this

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

## From Erlang

```erlang
{ok, Module} = 'Elixir.CodingAdventures.BoardVm.Asm':assemble(
    [{push_u8, 2}, {push_u8, 1}, {call_u8, 1}, {call_u8, 4}, halt],
    [{max_stack, 2}]),
{ok, Board} = 'Elixir.CodingAdventures.BoardVm.Board':start(
    [{transport, {'Elixir.CodingAdventures.BoardVm.Transport.Tcp',
                  [{host, "127.0.0.1"}, {port, 7000}]}}]),
{ok, Report} = 'Elixir.CodingAdventures.BoardVm.Board':load_and_run(Board, Module).
```

`start/1` does not link the board to the shell. In an application, use
`start_link/1` under a supervisor. `test/support/board_vm_erlang_client.erl`
is a complete Erlang caller.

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

The suite has 343 tests and 7 doctests, and covers 98% of the library's lines:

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
