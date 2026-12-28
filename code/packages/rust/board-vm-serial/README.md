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

## What the timeout bounds

`SerialConfig::timeout` (or a later `set_timeout` on the port) limits every
operation that can wait on the board, so a hung board or a USB-CDC device that
only NAKs produces an error instead of a stuck program.

| operation   | bound                                                      |
|-------------|------------------------------------------------------------|
| `read`      | returns data, or `TimedOut` after `timeout`                |
| `write`     | returns a partial count, or `TimedOut` after `timeout`     |
| `write_all` | one `timeout` for the whole buffer                         |
| `flush`     | `timeout` for the driver's output queue to empty           |
| drop        | `timeout` to drain, then unsent output is discarded        |

Things to know:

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
  `FlushFileBuffers`.
- A stream you pass to `BoardSerialTransport::from_stream` keeps whatever
  behaviour it already had; only ports opened with `open` are covered.
