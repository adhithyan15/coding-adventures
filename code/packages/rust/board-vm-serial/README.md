# board-vm-serial

Serial-port transport for Board VM host clients.

The crate opens an OS serial device with the `serialport` crate, wraps it in
`board-vm-stream` COBS framing, and implements the `board-vm-client`
`RawFrameTransport` trait.

Example host shape:

```rust
use board_vm_client::BoardVmClient;
use board_vm_serial::{BoardSerialTransport, SerialConfig};

let config = SerialConfig::new("/dev/ttyACM0").baud_rate(115_200);
let transport = BoardSerialTransport::<_, 1024>::open(&config)?;
let mut client: BoardVmClient<_, 512, 768, 768> = BoardVmClient::new(transport);
let hello = client.hello(0x1234_5678)?;
```

The crate does not assume Arduino, USB CDC, or UART semantics beyond "a byte
stream with read/write timeouts". Board detection and flashing remain separate.
Hosts that need CDC-style connection signaling can opt into
`SerialConfig::dtr_on_open(true)`, and smoke tools can request
`clear_on_open(true)` plus a short `settle_on_open(...)` delay to drop stale
bytes before a fresh protocol session.

## Testing without a port

`BoardSerialTransport::open_with` and `touch_bootloader_with` take the port
opener and the sleeper as arguments, and need only `SerialControl` (clear the
buffers, set DTR) from the port. `open` and `touch_arduino_bootloader` pass the
operating system's. `tests/faults.rs` passes a fake that records every step and
fails whichever one a test asks for.

## Getting in step (`sync`)

`sync::open_in_step` is the start-up every Rust front end uses (`board-vm`,
`board-vm-session` and the Ruby and Python extensions, BVM04h 2.2): `00`, a
HELLO with a fresh nonce, discard until it is answered, and close only once
the line is quiet. `line::SerialLine` adapts an opened port to it, with the
clock and nonce source beside it. `console` drops a board's text chunks.
`BoardSerialTransport` by itself does none of this: a host that uses it
directly should call `open_in_step` on the port instead.

## What the timeout bounds

`SerialConfig::timeout` (or a later `set_timeout` on the port) limits the
operations that wait on the board, so a hung board or a USB-CDC device that
only NAKs produces an error instead of a stuck program.

| operation    | bound                                                    |
|--------------|----------------------------------------------------------|
| `read`       | each call returns data, or `TimedOut` after `timeout`    |
| `read_exact` | one `timeout` for the whole buffer                       |
| `write`      | returns a partial count, or `TimedOut` after `timeout`   |
| `write_all`  | one `timeout` for the whole buffer                       |
| `flush`      | `timeout` for the driver's output queue to empty         |
| `set_break`  | `timeout` to drain, else `TimedOut` and no break         |
| drop         | last handle: drain, then discard (see below)             |

`read_to_end`, `read_to_string` and other loops over `read` are bounded per
call only: a board that keeps sending keeps them going.

## A send error does not mean "not delivered"

A `write_all` that times out may have sent the front of a frame, leaving it
truncated on the wire. A timed-out `flush` may leave the whole frame queued, to
arrive later. Do not blindly retry: resynchronise first. For a Board VM
board, clear the output buffer (`clear(ClearBuffer::Output)`), write a lone
`00` to end any half frame in the board's decoder, then send `HELLO` with a
fresh nonce and discard everything until it is answered.
(`board-vm-session` does this each time it opens a port.)

This does not cancel what the board already received. It still carries out
those requests, and a program running in the background keeps running until
`STOP` or `RESET_VM`; `HELLO` stops nothing.

## `set_break` and clones

`set_break` waits for the output queue to empty and then starts the break.
Do not write through another handle (`try_clone`) while it runs: the two
steps are not locked together, and bytes written in between make Linux wait,
with no limit, for them to leave.

## Dropping and cloning

Clones made with `try_clone` share the device's one output queue, so dropping a
clone neither waits nor discards. The last handle to be dropped waits for the
queue to empty for its `timeout`, but never less than 1 s and never more than
5 s, and only then discards what is left.

On Linux that is not the whole story: `close(2)` on a tty may wait up to
`closing_wait` (30 s by default) regardless of `O_NONBLOCK`, and `cdc-acm` may
keep transfers in flight after `tcflush`. Dropping a port to a NAKing board may
therefore take about 35 s. This, and the behaviour of `set_break`, has not yet
been verified on Linux hardware.

## Other things to know

- Sending a frame is a `write_all` followed by a `flush`, so it can take up to
  twice the timeout. Receiving reads byte by byte, so each byte of a response
  gets its own timeout, up to the transport's `WIRE_BYTES`.
- A large write at a low baud rate needs a timeout long enough for the whole
  buffer (about 87 us per byte at 115200 baud).
- A `write_all` timeout carries a `SerialWriteTimeout { written, total }`,
  reachable with `io::Error::get_ref`. The frame-level API reports it as an
  I/O error.
- Unix: the descriptor is kept in `O_NONBLOCK` mode, because `serialport`'s
  poll-then-blocking-write does not bound the write.
- Windows: `serialport`'s `COMMTIMEOUTS` already bound each `WriteFile`; this
  crate adds the single deadline for `write_all`, never passes the driver a
  zero timeout (which would mean "no timeout"), and does not call the unbounded
  `FlushFileBuffers`. Clones share one set of `COMMTIMEOUTS`, so clones used
  concurrently can run under each other's timeout and stretch a bound to the
  longer of the two.
- A stream you pass to `BoardSerialTransport::from_stream` keeps whatever
  behaviour it already had; only ports opened with `open` are covered.

## Tests

```sh
cargo test -p board-vm-serial
```

No board is needed. `tests/sync.rs` and `tests/console.rs` run start-up
synchronisation and the console filter against scripted lines
(`tests/common/fake_line.rs`, which `board-vm-session` shares); `tests/line.rs`
and `tests/pty.rs` run `SerialLine` and the bounded port against
pseudo-terminals (Unix only). Tests that start threads live under `tests/`, not
`src/`, because the capability analyzer counts everything under `src/` towards
the crate's manifest.
