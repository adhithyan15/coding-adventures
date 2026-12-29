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

A caller can use `descriptor.require_callable(0x0002, 1)` before binding a
driver that needs version 1 of the GPIO write operation. The lookup requires
one row for that numeric ID, the bytecode-callable flag, and the exact version.
It returns a typed refusal if the ID is missing, repeated, of the wrong kind,
or at another version. Display names and unknown flag bits are ignored. Use
`query_caps()` for the complete advertised inventory, including duplicates
and unknown entries. Refresh the report after a connection or firmware change.
Operation matching establishes advertised support. Device identity, authority,
and device-side admission are separate checks.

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

upload_program() validates that the PROGRAM_BEGIN acknowledgement echoes
the requested program ID, BVM format, module length, and CRC32. It validates
the PROGRAM_CHUNK acknowledgement against the exact uploaded bytes before
sending PROGRAM_END, and the PROGRAM_END acknowledgement against the requested
program ID. A literal wrong-ID PROGRAM_END reply is covered by the regression
oracle after the valid HELLO, CAPS, BEGIN, and CHUNK exchanges. A supported
identity mismatch returns the existing same-tag
ClientError::UnexpectedMessage; unsupported format values keep their protocol
decoding error. A refusal stops the upload without sending the next request.
