# BVM04a — TypeScript Board VM Client, Slice 03a

## Purpose

This slice adds the first native TypeScript host client for Board VM. It speaks
BVM01 directly over Node.js byte streams and TCP; it does not call a Rust
library or subprocess. This is a bounded foundation for the later complete SDK,
not an upload/run or hardware-facade implementation.

## Public scope

The package is `@coding-adventures/board-vm-client`, under
`code/packages/typescript/board-vm-client`. Its exported surface is limited to:

- bounded raw-frame and COBS wire-frame encode/decode, CRC-16/CCITT-FALSE, and
  bounded ULEB128 encode/decode;
- typed BVM01 `HELLO`, `HELLO_ACK`, `PING`, and `PONG` payload codecs;
- a transport-injected `BoardVmSession` that performs HELLO and PING/PONG; and
- an explicit Node TCP adapter taking a caller-supplied host and port.

The package must have no Rust bridge and no third-party runtime dependencies.
No discovery, shell command, bytecode compiler, GPIO facade, upload, execution,
storage, capability negotiation, or publish operation is part of 03a. The
follow-up slice is tracked in BVM04b and starts only after this core and the
Board VM server are integrated.

## Codec contract

The wire contract follows BVM01 and the Rust `board-vm-protocol` decoder:

- Protocol version is `1`; fixed-width integers are little-endian; CRC is the
  two-byte little-endian CRC-16/CCITT-FALSE over the raw frame without CRC.
- A byte-stream frame is COBS(`raw || crc`) followed by one `0x00` delimiter.
- The v1 flags are `response_required`, `is_response`, and
  `is_error_response`; reserved or compressed bits are rejected.
- ULEB128 input is bounded to unsigned 32-bit values and at most five bytes.
  Truncation and overflow are errors. Decoding accepts bounded non-minimal
  spellings because BVM01/Rust currently accept them; encoders always emit the
  shortest spelling. This slice does not impose a new canonical-wire rule.
- The default frame payload maximum is 4096 bytes. Both input and output sizes
  are checked before copying or growing buffers; the maximum encoded frame and
  session receive buffer are derived from that limit.
- Payload strings are UTF-8. Decoding rejects malformed UTF-8 instead of
  replacement decoding and preserves a leading U+FEFF. Encoding rejects lone
  UTF-16 surrogates rather than allowing `TextEncoder` replacement.
- Every numeric field is validated at runtime as an integer in its wire range.
  The API rejects strings, booleans, fractions, `NaN`, infinities, and
  out-of-range numbers; it does not coerce.

## Session and transport behavior

`BoardVmSession.connect(transport, options)` sends a response-required HELLO,
then verifies the matching response type, response flag, request ID, selected
version, and echoed host nonce. `ping(nonce)` similarly requires a matching
PONG. A request ID is nonzero and wraps without using zero. Only one request
may be in flight; a concurrent request fails immediately with a typed error.
The API validates both inbound and outbound payloads against the negotiated
maximum.

Every request has a finite timeout. A timeout, EOF during a frame, malformed
frame, mismatched response, or transport error closes the session and releases
its transport. `close()` is idempotent and unblocks a pending read. The TCP
helper requires an explicit host and port, performs no discovery, and uses an
ordinary Node TCP socket without TLS. Its documentation must state that it is
for trusted networks; callers are responsible for choosing and authorizing the
target.

The injected transport contract transfers ownership to the session. `read()`
returns one bounded nonempty chunk or `null` for EOF; `write()` resolves only
after the bytes are handed to the transport; `close()` must unblock pending
reads. A returned chunk larger than the bounded receive allowance is rejected
before it is copied.

## Deterministic validation

Tests compile TypeScript once and execute emitted JavaScript using the pinned
Node.js runtime and `node:test`. They consume
`code/fixtures/board-vm/protocol/v1/frames.tsv` directly after the BVM07 corpus
is committed, preserving its vector IDs and error categories. Expected wire
bytes come from that independent reference corpus, not from this implementation.

The deterministic suite covers the published CRC check vector; all 256 one-
byte values for bounded ULEB; every truncation prefix and overflow length; COBS
zero/run boundaries and all strict truncation prefixes of valid frames; raw
header, CRC, flags, length, and payload-size rejection; HELLO/PING field type,
range, UTF-8, BOM, and surrogate boundaries; fragmented TCP replies; wrong
response ID/type/direction; overlapping requests; timeout; EOF; and close while
reading. Local TCP tests bind only to loopback and assert bounded completion and
socket cleanup. Mutations of named expectations and guarded branches must be
shown to fail. Fuzzing is deferred.

Coverage is reported for package source only, with tested and total line counts
and branch coverage where available. The hard floor is greater than 80%; target
is at least 95%. Fixture completeness alone does not satisfy coverage.

## Security accounting

The package is a network client and byte parser. Its threat review covers
CWE-20, CWE-400, CWE-754, CWE-190, CWE-116, CWE-252, CWE-362, and CWE-665
through bounded buffers, checked field/range validation, strict framing,
single-flight state, deadlines, and close/error handling. CWE-78 and CWE-94
are excluded by the absence of process execution and dynamic evaluation;
CWE-1321 is excluded by constructing only typed records and never merging
untrusted properties into prototype-bearing objects. The `required_capabilities`
manifest declares the narrowly scoped network connect/DNS capability used by
the explicit TCP adapter. These deterministic tests are not formal proof or a
VER15 discharge and do not authorize a VER31 tier.

## Later slice (03b)

03b is a separate review after 03a and server integration. It may add bounded
capability reporting, bytecode-module validation/building, PROGRAM_BEGIN/CHUNK/
END and RUN requests, lifecycle cleanup, and a small language-native facade.
Those features need their own API, transport, error, and coverage cases; 03a
must not be described as a complete Board VM SDK.
