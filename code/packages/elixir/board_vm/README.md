# coding_adventures_board_vm

Drive microcontrollers from Elixir or Erlang with ordinary BEAM tools. A
board is a supervised process. A program is a function in your module,
checked when the module compiles. Results come back as `{:ok, _}` and
`{:error, _}` tuples you pattern match on.

There is one Board VM, and it is written in Rust. This package reaches it
through a NIF built on the shared Rust crates, so the bytecode the DSL
emits, the frames a `Board` sends and the virtual board the tests run on
are all the same code an ESP32 runs. Elixir keeps what the BEAM is good at:
the API, the compile-time DSL, supervision and errors you can match on.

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

The same calls work against the virtual board, which is how the tests run.
The virtual board is the Rust crate `board-vm-virtual`: the firmware's own
dispatcher, interpreter and HAL adapter over fake peripherals, which records
what a program did to the pins:

<!-- readme-test -->
```elixir
alias CodingAdventures.BoardVm.{Board, Workloads}
alias CodingAdventures.BoardVm.Transport.Fake

{:ok, link} = Fake.Link.start_link()
{:ok, board} = Board.start_link(transport: {Fake, link: link})

{:ok, %{status: :halted, returns: [u32: 991_168_396]}} = Board.load_and_run(board, Workloads.mix())
```

Over `Transport.Fake` a background run goes on between requests, as on a
board. A `Sim` used directly moves only on `Sim.poll/2` or `Sim.link_time/1`.

## Which virtual board, and faults

`Sim.new/1` is the `:esp32` profile unless told otherwise. `:uno_r4_wifi`,
`:pico` and `:pico_w` are the others, and `:scenario` describes one as text,
with parts wired to it and faults to inject:

<!-- readme-test -->
```elixir
alias CodingAdventures.BoardVm.Sim

sim =
  Sim.new(scenario: """
  board uno-r4-wifi
  i2c 0 0x76 bme280
  fault i2c 0 0x76 stuck
  """)

# The bus sticks when a program first uses it, and the board hangs: no reply,
# Sim.hung?/1 true, until Sim.restart/1.
false = Sim.hung?(sim)

# What no program on the board could reach is refused when it is loaded.
message =
  try do
    Sim.new(scenario: "board esp32\ni2c 0 0x76 bme280")
  rescue
    error in ArgumentError -> error.message
  end

"scenario line 2: " <> _ = message
```

Only `:uno_r4_wifi` mirrors a firmware, limits included: GPIO output on D13
only, the header I²C bus, and no answer to `CAPS_QUERY` (so a `Board` cannot
start on it yet). The others are **unqualified**: GPIO and time only, and
nothing run on them is evidence about a board.

## A board on a USB cable

`Transport.Serial` drives a real microcontroller over its serial port. The
port code is the Rust host's (`board-vm-serial`), reached through the NIF:

```elixir
alias CodingAdventures.BoardVm.{Board, Workloads}
alias CodingAdventures.BoardVm.Transport.Serial

{:ok, board} =
  Board.start_link(
    transport:
      {Serial, path: "/dev/cu.usbmodem101", baud: 115_200, console_prefix: "#BVM"}
  )

:ok = Board.ping(board)
{:ok, %{status: :halted}} = Board.load_and_run(board, Workloads.mix())
```

Names differ by system: `/dev/cu.usbmodem...` on macOS, `/dev/ttyACM0` on
Linux, `COM3` on Windows.

**Starting in step.** Many boards reset when their port opens, and a freshly
opened port may still be delivering an earlier session's replies, half a
frame, the tail of a console line, or (seen on macOS with a CP210x bridge)
old input replayed by the driver. So the transport opens the port (8N1, DTR
asserted), clears the input, waits `settle_ms` (default 2,000; 0 to skip),
clears again, and then **synchronises**: it sends `00` and a HELLO with a
fresh random nonce, discards everything that is not a `HELLO_ACK` echoing one
of this start-up's nonces, asks again after 250 ms, doubling, at most 8
times, and waits for the line to go quiet. A failure says what was seen:
`{:sync_failed, {:silent, seen}}`, `{:unanswered, seen}` or
`{:never_quiet, seen}`; `seen.faster_than_line` means more arrived than the
baud rate can carry.

**Closing** waits until nothing has arrived for 50 ms, for at most a second,
on every way out, a failed start included. Closing a USB serial adapter while
the board is still sending can leave the macOS driver replaying input to the
next open. A port that is never closed (its process was killed) is drained
the same way when it is garbage collected.

**Console text.** Some firmware, the BVM20 bench firmware among them, prints
text on the same wire, each piece ended by `0x00` like a frame. With
`console_prefix: "#BVM"`, every `0x00`-terminated chunk that *contains* that
text is discarded before frame decoding. "Contains", because boot noise has
no terminator and arrives glued to the first chunk. Without the option
nothing is filtered. A protocol frame that happened to contain the text would
be discarded too.

**Limits.** A path is 1..1024 printable bytes, a baud rate 300..4,000,000, a
prefix 1..32 printable ASCII characters. With a prefix, a chunk over 65,536
bytes, or more than 16 console or empty chunks with no frame between them,
ends the link. A first answer must come within `sync_timeout_ms` (default
3,000). A reply frame is at most `max_wire_bytes` (default 1,024). One frame
must be written within `write_timeout_ms` (default 5,000). A bad or unknown
option is a typed error and nothing is opened. No port call waits longer than
its timeout: a board that stops reading gives `{:send_failed, :short_write}`.

**Failures** (`{:open_failed, _}`, `{:send_failed, _}`, `:timeout`, `:closed`
when the cable is pulled, and the rest listed in the module docs) follow the
failure policy below: the caller is told, the board process exits, and a
supervisor opens the port again.

The port operations are a behaviour, `Transport.Serial.Port`, handed in
through `backend:`. The tests give it a scripted port with a virtual board
behind it, script every dirty-line fault above against an injected `clock`
and `nonce`, and run the real one on a pseudo-terminal.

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

## Who owns what

| Concern | Owner | Here |
|---|---|---|
| Encoding instructions, assembling, decoding modules | Rust: `board-vm-asm`, `board-vm-ir` | `Asm` (labels by name), `Native` |
| Validating a module like a board does | Rust: `board-vm-ir` | `Asm.validate/3` |
| Stack effects, capability ids and descriptors | Rust: `board-vm-ir`, `board-vm-language-core` | `Capability` (names for the DSL) |
| Framing: header, payload, CRC-16, COBS | Rust: `board-vm-protocol`, `board-vm-host` | `Session`, `Native` |
| Running programs (the virtual board) | Rust: `board-vm-device`, `board-vm-runtime` | `Sim`, `simulate/2` |
| Reply admission (ids, types, echoes) | Elixir | `Session` |
| Opening, reading and writing a serial port | Rust: `board-vm-serial` | `Transport.Serial.NativePort` |
| The DSL, typo-safe errors, supervision, transports | Elixir | `Dsl`, `Board`, `Transport` |

Elixir never builds or parses a frame or a module byte by byte. It asks
Rust, and Rust reports what it built: a request comes back with its wire
bytes, the echo the board must send, and its payload length. That last one
is how `Session.program_chunk/5` sizes upload chunks to a board's frame
limit without knowing the payload layout.

### The NIF's three promises

`CodingAdventures.BoardVm.Native` has 20 functions. Each one keeps these:

1. **Bad input is an `ArgumentError`, never a crash.** Every argument is
   type- and range-checked before Rust sees it, and every input is bounded:
   65,536 instructions, a 1 MiB module, 70,000 wire bytes, 65,536 callable
   ids. An integer out of range is refused, not truncated. The Elixir API
   above `Native` turns these into values where a caller could pass a typo
   (`Session.request/2` returns `{:error, {:bad_request, request}}`).
2. **A Rust panic is a value.** Every call runs inside `catch_unwind`, so a
   panic returns `{:error, :native_panic}` and the BEAM carries on. A
   virtual board that panicked while locked answers `{:error,
   :sim_poisoned}` from then on; other boards are unaffected. A serial port
   whose NIF panicked is closed, its unsent output discarded so that the
   close cannot wait for the tty to drain. The deliberate-panic NIFs the tests use exist
   only in a test build (the `panic-probe` cargo feature): build with
   `cargo build --release --locked --features panic-probe` before `mix test`.
   `BUILD` deletes that library when the tests end, passing or not, then
   rebuilds without the feature and `check_release.exs` confirms that.
3. **Long calls run on dirty schedulers.** Assembling, validating,
   decoding modules and replies (a peer chooses the reply), building
   requests (a `PROGRAM_BEGIN` checksums the whole module), and every call
   that takes a virtual board's lock run on dirty CPU schedulers.
   The tests measure this with `:erlang.statistics(:scheduler_wall_time)`.
   A 4-million-instruction run spends 98.6% of its time on dirty
   schedulers, and an Elixir loop of the same length serves as a negative
   control.

Each virtual board is a NIF resource, freed when nothing holds it. One
board serves concurrent callers behind a mutex. Its work per call is
bounded: at most 100,000,000 instructions per RUN, fewer than twice the
board's RUN cap per `Sim.exchange/2`, and at most 1,000,000 recorded events.

`Board.upload/4` and `Board.load_and_run/3` check a module against what the
board advertised (`max_program_bytes`, callable capabilities, stack limit)
before sending a byte, so a program the board would refuse is an
`{:error, {:invalid_program, reason}}` and the board process stays up.

`Transport.Tcp` is plain TCP. BVM01 has no authentication (the HELLO nonce
correlates, it does not authenticate), so use it on a trusted network or
through a tunnel you trust.

## What the native route changed

These are the places where going native forced a design change that shows
from Elixir:

1. **The virtual board is `board-vm-virtual`, not `board-vm-loopback`.** The
   loopback's RUN_REPORT always says `return_count: 0`, and it keeps only
   128 events per exchange. The virtual board runs what boards ship.
2. **`ping/1` has no nonce.** The shared Rust host builds only the empty
   PING, and this SDK sends only frames Rust builds. The request id already
   ties the PONG to the PING. Passing `nonce:` is `{:error,
   {:unknown_option, :nonce}}`.
3. **The virtual board's sizes are its profile's.** `:esp32` holds 8,192
   program bytes, 32 stack values and 16 handles; its reply buffer is 256
   bytes, so one upload chunk carries at most 248 bytes of module.
4. **Reply admission stays in Elixir.** Rust has the admission rules only
   inside `board-vm-client`'s blocking exchange, which owns the transport.
   A `Board` owns its transport, so it applies the rules itself, to fields
   Rust decoded.
5. **The stream decoder stays in Elixir.** Cutting a byte stream at `0x00`
   is I/O buffering, and it bounds what a peer can make the host hold.
6. **Upload echoes are compared to what Rust says the board must send**
   (`expect`). Chunk echoes are compared by length.
7. **`simulate/2` takes `inputs: %{pin => high?}` instead of a
   `read_level` callback.** A NIF cannot call back into the BEAM in the
   middle of a run.
8. **Upload chunks are sized by measurement.** Elixir no longer knows the
   PROGRAM_CHUNK layout, so it asks Rust for the payload length of a
   candidate chunk and grows or shrinks it. The result is the largest chunk
   that fits, checked over every frame size from 0 to 20,000.
9. **`Native.encode_frame/4` was added** for vendor message types and for
   tests that need frames no host would send.
10. **A malformed reply body keeps its header.** `decode_response` returns
    `{:malformed, reason}` as the body, so admission can still apply
    BVM01's order: id first, then type, then body.
11. **Background runs need `Sim.poll/2`.** The device runs a background
    program in slices, so the virtual board's clock is the caller's.
12. **The fake link corrupts a COBS data byte** instead of re-framing a
    damaged frame, because there is no Elixir COBS encoder to do it with.
13. **A RUN above the virtual board's budget cap is refused without a
    reply**, as the device's admission does. The exchange result lists it
    under `refused`.
14. **A pin nobody holds reads as its pull says**, and as noise with no
    pull. With that, the BVM20 workloads reproduce the Rust VM traces
    exactly.

Two findings about the Rust side came out of the property tests:

- **Every runtime fault is the same error on the wire.** The device sends
  INVALID_PROGRAM (`0x0200`) with the message "runtime rejected program"
  for a stack underflow, a stack overflow and a type mismatch alike. Only
  the bytecode offset tells them apart. A background run's poll does keep
  the kind (`{:runtime, :stack_underflow, ip}`), and the tests check that
  both paths agree on the offset.
- **The validator does not promise a fault-free run.** It checks a module
  in one linear pass. A loop that drops more than it pushes validates and
  then underflows on its second trip. The property test allows exactly
  this class of fault and no other.

## Layers

```
  your code ──► DSL (program :blink do ... end) ──► BVM1 bytes at compile time
                       │                               (Asm → NIF → board-vm-asm)
                       ▼
  Board (GenServer, one per board) ◄── BoardSupervisor (restart, escalate)
      │  validates locally against the board's CAPS_REPORT (NIF → board-vm-ir)
      ▼
  Session (request ids, reply admission) ── NIF → board-vm-host, -protocol
      │
      ▼
  Transport behaviour ─┬─ Transport.Tcp  (:gen_tcp)
                       ├─ Transport.Serial (NIF → board-vm-serial)
                       └─ Transport.Fake (virtual board + fault plan, for tests)
                                │
                                ▼
  Sim: a virtual board. NIF → board-vm-virtual (firmware code over fakes)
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
cd native/board_vm_native && cargo build --release
cp target/release/libboard_vm_native.dylib ../../priv/board_vm_native.so   # .so on Linux
cd ../.. && mix deps.get && mix test --cover
```

`BUILD` and `BUILD_windows` do the same. The suite has 352 tests and 7
doctests. It needs `python3` on Unix, to make a pseudo-terminal.

- **Coverage.** The Elixir library is at 97.4% of its lines. `Native` is
  left out because its function bodies are stubs that the NIF replaces when
  the module loads, so no test can run them. To cover the Rust behind it,
  the NIF crate is built with `-C instrument-coverage` and the same suite
  runs against it. It was last measured
  before `sim.rs` became a wrapper over `board-vm-virtual`, which has its own
  tests in Rust.
- **Shared corpus.** All of BVM09 runs through Rust: 59 wire vectors from
  `frames.tsv` through `decode_response` and `encode_frame`, 10 reply
  admission rows, and the PING session's nine endpoint rows against the
  virtual board, byte for byte.
- **BVM20 golden workloads.** The DSL output is byte-identical to the Rust
  `board-vm-asm` output (`test/fixtures/bvm20/golden.tsv`, with
  provenance). Run on the virtual board, the workloads reproduce the Rust
  VM traces event for event, with the same instruction counts. A
  plain-Elixir oracle agrees, so a bug in the one VM would still show.
- **Properties.** These use the lane's own engine, `test_bootstrap`:
  - what the assembler accepts disassembles to exactly what went in;
  - frames round-trip through Rust, and one flipped bit is never accepted
    unchanged;
  - upload chunks are the largest that fit, at any offset and frame size;
  - a validated module never faults on bytecode or capabilities;
  - random DSL arithmetic matches Elixir arithmetic modulo 2^32.
- **Fuzzing.** Also with `test_bootstrap`. Random bytes go to
  `decode_response` (and on to admission), to `decode_module` and
  `validate`, which must agree, and into a virtual board's stream, which
  must stay usable. Random terms go to `assemble`. The stream decoder's
  bound is checked too. Negative controls confirm the engines fail closed.
- **The NIF's promises.** Every NIF, in every argument position, is given
  a matrix of wrong terms: pids, references, funs, improper lists,
  oversized binaries, integers just past each range. The result must be an
  `ArgumentError` and nothing else; a classifier that is itself tested on
  negative controls decides this. Panics are injected through test-only
  probes: one that panics while holding a board's lock, and one that panics
  in a named serial NIF. 5,000 boards are
  created and dropped, 64 processes share one board, and a ticker process
  must keep its schedule while a 60-million-instruction run is in progress.
- **Foreground against background.** Each kind of return value and several
  runtime faults run both ways; the reports must agree.
- **Faults from above.** Typos, missing capabilities, type errors and
  resource limits are compile errors. Unknown options are refused, not
  ignored. Unrunnable modules are refused locally.
- **Faults from below.** Drop, corrupt, reset, line noise, duplicate, stray
  and forged replies, with supervisor restart and escalation. A loopback TCP
  server tests trickled bytes, silence, a closed connection and a flood.
- **Erlang interop.** An Erlang module assembles, uploads and runs a
  program, and frames a message through the NIF.

Nothing is monkey patched ([CI-S16](../../../specs/CI-S16-no-monkey-patching.md)).
Transports are injected, faults are data passed to the fake link, and the
panic probes are NIF functions of their own.

## Gaps

- **Serial is tested without hardware.** The package tests use a scripted
  port and a pseudo-terminal, never a device.
- **The default virtual board is unqualified.** `:esp32` offers GPIO and
  time only and mirrors no firmware. It stays the default until the Uno R4
  WiFi firmware answers `CAPS_QUERY` or `Board` stops sending it.
- **A background run advances only on `Sim.poll/2`,** also behind the fake
  link, where a board's loop would advance it on its own.
- **No TCP board server in Rust yet.** BVMS-63c is spec-only. This package
  tests `Transport.Tcp` against its own loopback virtual board instead.
- **Network capabilities are not in the DSL.** `0x3A`–`0x50` have stack
  effects but no typed argument lists yet.

## Where it fits

It is a sibling of the Rust, TypeScript, Ruby, Java and C# Board VM packages,
and shares their fixtures. Its native extension depends on
`../../rust/erl-nif-bridge` and the Board VM crates in `../../rust`
(`board-vm-asm`, `-host`, `-ir`, `-language-core`, `-protocol`, `-runtime`,
`-serial`, `-virtual`). It adds no Hex dependency; its only test dependency is
`../test_bootstrap`.
