# board-vm-session

Board VM for programs that can start a process but cannot use a C interface.

`board-vm-session` reads one request per line on standard input and writes one
response line per request on standard output. There is no FFI, no extension to
compile, and nothing to link: a language that can use pipes can upload and run
bytecode on a board. The protocol is specified in
[BVM04h](../../../specs/BVM04h-board-vm-session-protocol.md).

## Where it sits

```text
your program --lines--> board-vm-session --BVM01 frames--> board-vm-runtime
                        |  board-vm-asm / board-vm-ir   (assemble, validate)
                        |  board-vm-client              (protocol)
                        |  board-vm-serial              (serial ports)
                        |  board-vm-virtual             (sim://)
```

There is one VM, one bytecode format and one protocol; this crate only spells
them as text.

This crate is the library. The `board-vm-session` program is built from
[`board-vm-session-bin`](../board-vm-session-bin/README.md), which opens TCP
and Bluetooth as well as serial through `board-vm-cli`; this crate depends on
neither, so the SDKs that link this crate do not carry the command line.

## Try it

```sh
cargo build -p board-vm-session-bin
printf '%s\n' \
  'upload 1 asm push_u16:13 push_u8:1 call:gpio_open local_set:0 local_get:0 push_true call:gpio_write halt' \
  'run 1 100' 'quit' | ./target/debug/board-vm-session --endpoint sim://
```

```text
ok session version=1 connection=sim%3A%2F%2F board=esp32-devkit-v1 ...
ok upload program_id=1 bytes=25 crc32=ddef4217
ok run program_id=1 status=halted instructions=8 ... returns= events=gpio_open:13:output;gpio_write:13:high
ok quit
```

Two requests exist for hosts that measure or that run long programs:
`run <id> <budget> foreground` asks the device to finish before answering (a
plain `run` is a background run, which a real device slices), and `clock`
returns a monotonic microsecond count for languages without one. A board whose
firmware prints text on the same serial line needs
`--port <path> --console-prefix <text>` (BVM04h section 2.1).

`sim://` is the `esp32` profile; `sim://uno-r4-wifi`, `sim://pico` and
`sim://pico-w` choose another, and `sim://<scenario text>` (starting
`board <profile>`) wires parts, buttons and faults (BVM26 section 6). Only
`uno-r4-wifi` mirrors a firmware; the others are unqualified profiles and
show nothing about a board.

For a real board replace `--endpoint sim://` with `--port /dev/cu.usbmodem...`
(add `--board <id>` for board-specific serial settings) or
`--endpoint tcp://host:port`. `--timeout-ms` bounds each exchange.

## Behaviour worth knowing

- Standard output carries protocol lines only.
- Limits: 8192-byte lines, 504-byte modules (248 on `sim://` and any board with
  a 256-byte payload), 256 assembly words, program ids
  1..65534, budgets 1..10000000, 64 listed simulator events per response.
- After a transport or protocol error the connection is dropped and reopened
  by the next request, so a late answer can never be read as the next one.
  Nothing is retried for you. Reopening a serial port can reset some boards.
- On a serial port a start does not trust a freshly opened port: it
  sends HELLO with a new nonce until that HELLO is answered and the line is
  quiet, discarding old answers, console tails and anything a host driver
  replays, and it closes the port only once the line is quiet (BVM04h
  section 2.2). A start that cannot get in step says what it saw, for example
  `no answer to 3 HELLO in 1000 ms: the board sent nothing`.
- On serial and TCP one request cannot outlast `--timeout-ms` plus the
  time the line needs for one 65,536-byte console chunk (6.7 s at 115200 baud
  with the default timeout), however slowly or copiously the board sends.
- `sim://` is a virtual board over fake peripherals. It answers a background
  run `running` after one slice, as a board does, and goes on a few slices
  before each later request until the program halts or is stopped.

## The pieces

| Module | Job |
|---|---|
| `line` | bounded line reading |
| `request` | parsing and range checks |
| `assembly` | words to a validated BVM1 module |
| `session` | one request to one response |
| `transport` | simulator events and reconnection |
| `sim_link` | the `sim://` board behind the raw-frame transport, shared with `board-vm` |
| `link` | the same serial path as one call, for SDKs with a native extension |
| `sim` | the virtual board for those SDKs: wire frames in and out, and a BME280 read through `board-vm-drivers` |

## Using it from a native extension

Ruby and Python build their own frames and call `link` instead of running the
program (BVM04h 2.3):

```rust,no_run
use board_vm_session::link::{SerialOptions, WireLink};
let mut options = SerialOptions::new("/dev/cu.usbmodem101");
options.console_prefix = "#BVM".to_owned();
let mut link = WireLink::serial(options)?;
link.ping(None)?;
# Ok::<(), board_vm_session::link::LinkError>(())
```

An extension is entered through a C ABI, which a panic must not cross. The
`shared` module holds both nets: `enter` runs each exported entry and turns a
panic into an error, and `Shared<T>` holds a link or a board and discards it
when work on it panics. Its lock is not reentrant: never call back into a
holder from inside `with`.

Nothing here names the process's arguments or standard streams; a session
receives them.

## Tests

```sh
cargo test -p board-vm-session
```

End to end over `sim://`, seeded random and mutated request lines, injected
transport faults with recovery, and a session over a faulty serial line. The
program's own tests, a real TCP connection that goes silent among them, are in
`board-vm-session-bin`. Start-up synchronisation, the console filter
and `SerialLine` are tested where they live, in `board-vm-serial`.
