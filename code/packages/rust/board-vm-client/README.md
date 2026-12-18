# board-vm-client

Transport-independent host client for Board VM sessions.

This crate turns the lower-level host frame builders into a blocking request /
response client over a tiny raw-frame transport trait. Serial, WebSerial, BLE,
TCP, and test loopbacks can all implement the same trait without changing the
session logic.

The client owns fixed-size request and response buffers selected through its
const-generic parameters. A transport writes one encoded response into the
provided response slice and returns the number of bytes written. Client methods
such as `hello`, `query_caps`, `upload_program`, and `run` build protocol
requests, exchange a frame, and decode the corresponding report.

The high-level `hello` methods accept only a selected protocol version that
the client offered and implements, and require the board to echo the request's
host nonce. Both checks happen after structural payload decoding; the nonce is
a correlation value and does not authenticate the transport peer.

```rust,ignore
use board_vm_client::{BoardVmClient, RawFrameTransport, TransportError};

struct SerialTransport { /* serial port state */ }

impl RawFrameTransport for SerialTransport {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        // Send the complete request and place one complete response in
        // `response_out`; report its actual encoded length.
        todo!()
    }
}

let mut client: BoardVmClient<_, 256, 512, 512> =
    BoardVmClient::new(SerialTransport { /* ... */ });
let board = client.hello(0x1234)?;
let descriptor = client.query_caps()?;
client.reset_vm()?;
```

RUN report decoding validates the untrusted return count against the remaining
encoded payload before allocating and reports reservation failures as client
errors. Transport response lengths are checked against the supplied buffer.
Error responses must be response-marked `ERROR` frames with matching outer
and inner request ids before the client exposes them. Ordinary responses must
also carry the response marker and match the outstanding request id and expected
message type. These checks harden the transport-to-client boundary against
malformed or inconsistent frames; they do not authenticate the transport peer.

`reset_vm()` sends the empty BVM01 `RESET_VM` request through the existing
`HostSession` writer. It returns success only for an empty, response-marked
`RESET_VM` frame with the matching request ID. A correlated board cleanup error
is returned as `ClientError::Board`; a nonempty successful payload is returned
as `ClientError::Protocol(ProtocolError::PayloadLengthMismatch)`. The client
does not retry the reset or invalidate the supplied transport after a refusal.

The legacy `ping()` operation likewise accepts only the response-marked PONG
with the matching request ID and an empty payload. A nonempty PONG is a
`ProtocolError::PayloadLengthMismatch`; the client does not retry the exchange
or consume another response after that refusal.

The crate has no direct operating-system, network, process, clock, or hardware
capabilities. Those belong to the `RawFrameTransport` implementation supplied
by the application.

## Literal upload reply oracle

The integration test `tests/upload_reply_oracle.rs` covers the existing PROGRAM_CHUNK program-id, offset, and byte-length checks and the PROGRAM_END program-id check, using literal request and reply frames. It does not cover PROGRAM_BEGIN echo validation or exact PROGRAM_CHUNK byte comparison; those remain separate correctness work.

Run the client integration suite and lint with:

```sh
cargo test --frozen -j1 -p board-vm-client --all-targets -- --test-threads=1
cargo test --frozen -j1 -p board-vm-client --all-targets --release -- --test-threads=1
cargo clippy --frozen -j1 -p board-vm-client --all-targets -- -Dwarnings -Dunknown-lints
```
