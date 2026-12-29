# BVM01 - Board VM Binary Protocol

## Overview

The Board VM protocol is the language-neutral binary contract between a host and
a board runtime. It is designed for byte streams such as UART, but it can also
run over packet transports such as BLE, TCP, USB bulk endpoints, or WebSerial.

The protocol has two layers:

1. **Transport framing**: turns unreliable byte streams into bounded frames with
   length, request ids, and CRC protection.
2. **Message payloads**: describe board discovery, capability reports, program
   upload, execution, logging, events, and errors.

The payloads are intentionally small and schema-like. Language SDKs should be
thin wrappers around the same messages, not bespoke remote-control APIs.

## Layer Position

```
Host SDK / CLI / REPL
        |
        v
BVM01 binary protocol
        |
        v
Transport adapter: UART / USB CDC / BLE / TCP / WebSerial
        |
        v
Board VM runtime
        |
        v
Board HAL
```

The protocol depends on BVM02 for bytecode payloads but does not depend on any
specific host language or board.

## Encoding Rules

All multi-byte fixed-width integers are little-endian.

Variable-length unsigned integers use ULEB128:

```
0..127        -> one byte
128..16383    -> two bytes
16384..2^21-1 -> three bytes
```

Strings are encoded as:

```
len: uleb128
bytes: UTF-8, no trailing NUL
```

Byte arrays are encoded as:

```
len: uleb128
bytes
```

Boolean values are one byte:

```
0x00 = false
0x01 = true
```

Unknown enum values must be rejected with `UnsupportedValue`, not silently
coerced.

## Transport Frame

For byte-stream transports, every frame is COBS encoded and terminated with
`0x00`.

```
wire_frame:
  cobs(raw_frame || crc16_le) 0x00

raw_frame:
  version: u8
  flags: u8
  message_type: u8
  request_id: u16
  payload_len: uleb128
  payload: bytes[payload_len]

crc16_le:
  CRC-16/CCITT-FALSE over raw_frame
```

COBS gives the receiver a reliable frame boundary and lets it recover after
garbage bytes. Within the encoded block, every code byte is nonzero and each
code byte is followed by exactly `code - 1` nonzero data bytes. A decoder must
reject a zero byte in a code or data position; the only literal zero in the wire
form is the delimiter after the encoded block. The terminating zero byte is not
part of the CRC.

Packet transports may omit COBS if the packet layer already preserves message
boundaries, but they must preserve the same `raw_frame || crc16_le` bytes.

### Version

Version is a single byte for v1:

```
0x01 = Board VM protocol v1
```

Future incompatible revisions use a new version byte. Hosts must fail the
handshake if the board reports no mutually supported version.

The host's `HELLO` advertises its offered version interval. A high-level host
client accepts `HELLO_ACK.selected_version` only if that value is both inside
the outstanding offer and implemented by that client. The v1 Rust client
currently offers `[1, 1]` and implements only version `1`, so `1` is the only
accepted selection. Structural payload decoding may preserve any `u8` version
value; semantic negotiation validation belongs to the high-level handshake.

### Flags

```
bit 0: response_required
bit 1: is_response
bit 2: is_error_response
bit 3: compressed_payload
bits 4..7: reserved, must be 0
```

Compression is reserved for larger future payloads. v1 senders must not set
`compressed_payload`.

### Request ID

`request_id` correlates responses with requests. The host allocates nonzero
request ids. The board copies the id into the response. `0` is reserved for
unsolicited events and logs.

A host sets `response_required` when it expects a correlated command response.
This bit is request-side expectation metadata; it is not authentication or
authorization and does not change the board request-admission rules below.

At most one request may be in flight on boards that do not advertise
`transport.pipelining`. Hosts must assume no pipelining until the capability is
reported.

At the high-level session boundary, a successful response has flags exactly
`FLAG_IS_RESPONSE` (`0x02`), a nonzero outer request id equal to the outstanding
request, and the expected response message type; `ERROR` is not a successful
response type. An error response has flags exactly
`FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE` (`0x06`), message type `ERROR`, and
an `ErrorPayload.request_id` equal to both the outer frame id and the
outstanding request id. Thus `response_required` is clear on every response.
Other structurally valid flag combinations are not admitted as session
responses. A response whose transport-reported byte count is larger than the
provided response buffer is rejected before slicing or frame decoding. Each
failure is surfaced as a typed client error.

A structurally valid frame with a session-invalid flag combination is a
response-admission error, not a structural `ReservedFlags` codec error. If the
Rust client has no existing error variant that accurately represents a
response-flag mismatch, it uses a distinct typed client error and records the
source-compatibility impact of adding a public enum variant for downstream
callers with exhaustive matches.

These are session rules, not generic-codec rules. A structural frame decoder
validates the version, CRC, and reserved/compressed flag bits, but does not
infer direction, response kind, message type, or request correlation from the
flags. In particular, values `0x00..=0x07` remain structurally decodable; the
high-level session applies the rules above.

Before this tightening, the Rust host client permitted
`FLAG_RESPONSE_REQUIRED` on response flags `0x03` and `0x07`. TypeScript and Go
session clients already rejected those combinations. Current board responders
emit success flags `0x02` and error flags `0x06`. A third-party emitter using
`0x03` or `0x07` will no longer interoperate with a conforming host session.

### Board request admission

A board admits a frame to command dispatch only when its `request_id` is
nonzero, neither `is_response` nor `is_error_response` is set, and the message
type is host-to-board or bidirectional. The board-only message types are
`HELLO_ACK`, `CAPS_REPORT`, `RUN_REPORT`, `STATE_REPORT`, `EVENT`, `LOG`, and
`ERROR`; `PING` and `PONG` are bidirectional. Unknown and vendor-extension tags
continue through envelope admission when their ID and direction are valid, so
normal dispatch can report them as unsupported.

A frame rejected by this admission check causes no command dispatch or device
state change. The board returns a local admission error without writing an
`ERROR` frame: request ID zero cannot correlate a response, and replying to a
response or an `ERROR` frame can create an error loop. Frame decoding, including
CRC validation, happens before admission, and the generic codec remains able to
decode response frames and opaque message tags for host-side use. Inbound
request admission is unchanged by the session response-flag rules above.

## Message Types

| Type | Name | Direction | Payload |
|---:|---|---|---|
| `0x01` | `HELLO` | host -> board | `Hello` |
| `0x02` | `HELLO_ACK` | board -> host | `HelloAck` |
| `0x03` | `CAPS_QUERY` | host -> board | empty |
| `0x04` | `CAPS_REPORT` | board -> host | `CapsReport` |
| `0x05` | `PROGRAM_BEGIN` | host -> board | `ProgramBegin` |
| `0x06` | `PROGRAM_CHUNK` | host -> board | `ProgramChunk` |
| `0x07` | `PROGRAM_END` | host -> board | `ProgramEnd` |
| `0x08` | `RUN` | host -> board | `RunRequest` |
| `0x09` | `RUN_REPORT` | board -> host | `RunReport` |
| `0x0A` | `STOP` | host -> board | empty |
| `0x0B` | `RESET_VM` | host -> board | empty |
| `0x0C` | `STORE_PROGRAM` | host -> board | `StoreProgram` |
| `0x0D` | `RUN_STORED` | host -> board | `RunStored` |
| `0x0E` | `READ_STATE` | host -> board | `ReadState` |
| `0x0F` | `STATE_REPORT` | board -> host | `StateReport` |
| `0x10` | `SUBSCRIBE` | host -> board | `Subscribe` |
| `0x11` | `EVENT` | board -> host | `Event` |
| `0x12` | `LOG` | board -> host | `Log` |
| `0x13` | `ERROR` | board -> host | `ErrorPayload` |
| `0x14` | `PING` | either | `Ping` |
| `0x15` | `PONG` | either | `Pong` |

Message types `0x80..0xFF` are board-vendor extensions. A portable host SDK
must not require them for core behavior.

`RESET_VM` has an empty request payload and a nonzero request id. A board must
reject a response-flagged frame as a request so an echoed acknowledgement
cannot reset the VM. A successful reset replies with an empty `RESET_VM`
response carrying the request id; a cleanup failure replies with `ERROR` and
the same request id, with `bytecode_offset` set to `0xFFFFFFFF`. The response
is sent only after the runtime has released all resources it can close.

## Payloads

### `Hello`

```
min_version: u8
max_version: u8
host_name: string
host_nonce: u32
```

The board replies with the selected version and echoes the nonce. A high-level
host client accepts the reply only when `HelloAck.host_nonce` exactly equals
the nonce from its outstanding `HELLO`. A mismatch is a typed client error and
the handshake does not succeed. The nonce correlates this reply with the host
request; it is not authentication, proof of board identity, or replay
protection. `board_nonce` remains an opaque value to the host in v1.

### `HelloAck`

```
selected_version: u8
board_name: string
runtime_name: string
host_nonce: u32
board_nonce: u32
max_frame_payload: u16
```

### `Ping` and `Pong`

The `PING` and `PONG` payloads have two interoperable endpoint forms. A `PING`
request with an empty payload is the legacy liveness form and receives a
successful `PONG` with an empty payload. A `PING` request with exactly four
payload bytes carries a little-endian `u32` nonce and receives a successful
`PONG` whose payload is the exact same four bytes. The four-byte payload codec
remains strict: it accepts exactly four bytes and emits exactly four bytes.

The endpoint may support both forms. A legacy Rust or older-hardware session
may continue to use empty PING/PONG. Every nonce-bearing strict-four host
(including Go) sends only the four-byte form, requires the exact four-byte echo,
and must not silently downgrade to empty PING. This is a fixed v1 behavior
profile, not a new negotiation mechanism or advertised capability; v1 or old
hardware alone does not prove nonce support. The nonce correlates a response
and is not authentication, identity proof, or replay protection.

Frame decoding and CRC validation happen first. A request that fails board
envelope admission (zero request ID, response/error flags, or a board-only
direction) receives no reply and never reaches PING payload validation. For an
admitted PING, payload lengths other than exactly zero or four are invalid at
the command-payload boundary and use the existing `InvalidFrame` error
(`0x0001`, `"invalid frame"`). This is not a new error category and does not
become an envelope rejection; it causes no program or board-state change. A
board-facing error response uses flags `0x06`, the same outer request ID, and
an `ERROR` payload whose inner request ID matches; its program-independent
sentinels are `program_id = 0xFFFF` and `bytecode_offset = 0xFFFFFFFF`, even
when a program is loaded.

A successful PONG uses flags `0x02`, the matching outer request ID, and either
an empty payload or the exact four-byte little-endian echo. `PING` does not
inspect, run, reset, or alter a loaded program. A legacy empty-form host
accepts only the empty PONG. A strict-four host rejects a wrong-length,
wrong-nonce, or empty downgrade as a response-contract error and does not retry
with empty PING.

The byte-level payload codec vectors remain in BVM09's existing `frames.tsv`
corpus. Complete endpoint session exchanges use the separate
`ping-session.tsv` corpus now specified in BVM09. It is separate from the
codec-only frame corpus: `frames.tsv` remains closed and unchanged. The session
corpus contains thirteen literal cases; Rust Device and Loopback endpoint tests
consume the nine endpoint cases. Four host-only response expectations document
the profiles without claiming runtime qualification for a host SDK.

### `CapsReport`

```
board_id: string
runtime_id: string
max_program_bytes: u32
max_stack_values: u8
max_handles: u8
supports_store_program: bool
capability_count: uleb128
capabilities: CapabilityDescriptor[capability_count]
```

`CapabilityDescriptor`:

```
id: u16
version: u8
flags: u16
name: string
```

> Proposed change: see [BVM22](BVM22-static-capability-tables.md), which replaces the reported capability list with a 64-bit feature set in `HELLO_ACK` and host tables keyed by board id.

Capability reports include both bytecode-callable operations and protocol-level
runtime features. The `flags` field identifies which kind a descriptor is:

```
bit 0: bytecode_callable
bit 1: protocol_feature
bit 2: board_metadata
bits 3..15: reserved
```

Portable bytecode-callable ids below `0x1000` are assigned by BVM02. Portable
protocol feature ids use `0x7000..0x7FFF`. IDs at or above `0x8000` are
board-vendor extensions.

Initial protocol feature ids:

| ID | Name | Meaning |
|---:|---|---|
| `0x7001` | `program.ram_exec` | upload and run volatile bytecode programs |
| `0x7002` | `program.store` | store bytecode in board nonvolatile memory |
| `0x7003` | `transport.pipelining` | more than one request may be in flight |

### `ProgramBegin`

```
program_id: u16
format: u8        # 0x01 = BVM bytecode module
total_len: u32
program_crc32: u32
```

The board allocates or clears a temporary upload buffer for `program_id`.

### `ProgramChunk`

```
program_id: u16
offset: u32
bytes: byte_array
```

Chunks may be retransmitted. The board must treat a retransmit of identical
bytes at the same offset as success.

### `ProgramEnd`

```
program_id: u16
```

The board validates length, CRC, and bytecode structure. It also refuses, with
`InvalidBytecode`, a module that calls any capability id the board does
not both advertise as `bytecode_callable` and support (BVM03, "Callable
capabilities and admission"). A successful response means the program is ready
to run from volatile storage.

### `RunRequest`

```
program_id: u16
flags: u8
instruction_budget: u32
time_budget_ms: u32
```

Flags:

```
bit 0: reset_vm_before_run
bit 1: keep_handles_after_run
bit 2: background_run
bits 3..7: reserved
```

Interactive commands normally set `reset_vm_before_run`. Long-running stored
programs normally use `background_run`.

### `RunReport`

```
program_id: u16
status: u8
instructions_executed: u32
elapsed_ms: u32
stack_depth: u8
open_handles: u8
return_count: uleb128
returns: Value[return_count]
```

`elapsed_ms` is how long the run has taken, in milliseconds on the board's
clock: from the start of the RUN request that began the run to the moment
the report is made. A background run's reports all measure from that RUN, so
they grow from slice to slice. A STOP report gives how long the stopped run
had been running, or 0 if nothing was running. The clock is a 32-bit
millisecond counter that wraps, so the device computes the difference with
wrapping subtraction. It is never the clock reading itself; a host must not
read it as the board's uptime.

The declared return count is untrusted. Before reserving storage for decoded
values, a decoder MUST establish that the count is representable as a host
index and no larger than the number of encoded bytes remaining, since each
`Value` consumes at least its one-byte tag. The count alone MUST NOT drive an
unbounded allocation. A host client reports an impossible count or fallible
reservation failure through its typed client error; the Rust language-core
decoder reports an impossible count as a malformed response through the
existing `RuntimeError` category. In either case, the per-value decoder still
validates each complete encoding and the report decoder still rejects trailing
payload bytes. This constraint applies even when a transport or frame-size
limit is also enforced.

Status:

| Value | Name | Meaning |
|---:|---|---|
| `0x00` | `halted` | Program reached `HALT` |
| `0x01` | `running` | Program is still running in background |
| `0x02` | `stopped` | Program stopped by host |
| `0x03` | `budget_exceeded` | Instruction or time budget expired |
| `0x04` | `faulted` | Program halted with an error |

### `StoreProgram`

```
program_id: u16
slot: u8
boot_policy: u8
```

Boot policy:

```
0x00 = store only, do not run at boot
0x01 = run at boot after runtime initialization
0x02 = run at boot only if no host connects during grace period
```

### `ErrorPayload`

```
code: u16
request_id: u16
program_id: u16
bytecode_offset: u32
message: string
```

If no program or bytecode offset applies, `program_id` is `0xFFFF` and
`bytecode_offset` is `0xFFFFFFFF`.

## Value Encoding

`Value` is used in run returns, state reports, and events.

```
tag: u8
payload: depends on tag
```

| Tag | Type | Payload |
|---:|---|---|
| `0x00` | `unit` | empty |
| `0x01` | `bool` | u8 |
| `0x02` | `u8` | u8 |
| `0x03` | `u16` | u16 |
| `0x04` | `u32` | u32 |
| `0x05` | `i16` | i16 |
| `0x06` | `handle` | u16 |
| `0x07` | `bytes` | byte_array |
| `0x08` | `string` | string |

The first MVP should only require `unit`, `bool`, `u8`, `u16`, and `handle`.

## Error Codes

| Code | Name |
|---:|---|
| `0x0001` | `InvalidFrame` |
| `0x0002` | `UnsupportedVersion` |
| `0x0003` | `UnsupportedMessage` |
| `0x0004` | `PayloadTooLarge` |
| `0x0005` | `BadCrc` |
| `0x0100` | `UnsupportedCapability` |
| `0x0101` | `ResourceBusy` |
| `0x0102` | `HandleNotFound` |
| `0x0200` | `InvalidProgram` |
| `0x0201` | `InvalidBytecode` |
| `0x0202` | `StackOverflow` |
| `0x0203` | `StackUnderflow` |
| `0x0204` | `BudgetExceeded` |
| `0x0300` | `StorageUnavailable` |
| `0x0301` | `StorageFull` |
| `0x0400` | `BoardFault` |

## Flow Control

The board advertises `max_frame_payload` during `HELLO_ACK`. The host must keep
encoded payloads at or below that value.

The same bound holds for the board's responses. A board whose answer to an
intact request does not fit its own payload buffer replies `BoardFault` with
the message "response too large for the board", never `InvalidFrame`: the
fault is the board's, and `InvalidFrame` would send the host looking at the
wire. A `CAPS_REPORT` is one frame, so a board must advertise no more
capabilities than fit one; there is no paging yet. For larger bytecode modules, the host
uses `PROGRAM_CHUNK`.

If the board is busy running a foreground program, it may return `BoardBusy`.
If the board is running a background program, it must still accept `STOP`,
`PING`, and `READ_STATE` unless it has faulted.

## Test Strategy

- Encode/decode golden vectors for every payload.
- CRC failure test with one flipped payload bit.
- COBS recovery test with garbage bytes before a valid frame.
- Request id round-trip tests.
- Max payload boundary tests.
- Retransmitted `PROGRAM_CHUNK` tests.
- Unknown message and unknown enum tests.
- Cross-language conformance: every SDK encodes the same payload to identical
  bytes before COBS and CRC.
- Structural `HELLO_ACK` decoding accepts every possible `selected_version`
  byte (`0..=255`); the high-level Rust `BoardVmClient::hello` API accepts only
  the offered, implemented v1 value (`1`). Drive all 256 values through that
  public client API using a validly framed response with the requested nonce.
- For nonce validation through `BoardVmClient::hello`, prove matching boundary
  values `0`, `1`, and `u32::MAX` succeed; prove boundary mismatches
  `(host=0, ack=1)`, `(host=1, ack=0)`, and
  `(host=u32::MAX, ack=u32::MAX ^ 1)` fail. Keep these boundary cases separate
  from a named test that rejects every one-bit flip of a fixed nontrivial
  32-bit nonce (all 32 bit positions), so the nonce guard mutant must fail on a
  one-bit case rather than a boundary case.
- Run real public-API guard mutants in an isolated source/build copy: bypassing
  selected-version validation must fail the 256-value version matrix, and
  bypassing nonce validation must fail the single-bit mismatch matrix. The
  named assertion must be the relevant typed client error, not a generic
  transport or compile failure.

## Future Extensions

- Authenticated sessions for wireless transports.
- Optional payload compression for large constant tables.
- Multiplexed request streams for boards with RTOS support.
- Binary trace streaming for instruction-level debugging.
- Negotiated vendor extension schemas.

## Host operation response mapping (BVM04e additive)

The following host-operation checks add no wire tags and do not change
request-only board admission. Operation requests use flags exactly `0x01` and
nonzero IDs. Successful responses use flags exactly `0x02`, matching outer ID,
expected response type, and the identity checks below. ERROR is decoded only
with flags exactly `0x06`, type `ERROR`, matching outer ID, and matching inner
`ErrorPayload.request_id`.

| Request | Response | Required identity |
|---|---|---|
| `CAPS_QUERY` | `CAPS_REPORT` | Complete bounded header and declared descriptors, preserving order and duplicates. |
| `PROGRAM_BEGIN` | `PROGRAM_BEGIN` | Program ID, format, total length, and CRC32 declaration echo. |
| `PROGRAM_CHUNK` | `PROGRAM_CHUNK` | Program ID, offset, length, and exact bytes echo. |
| `PROGRAM_END` | `PROGRAM_END` | Program ID echo and no trailing payload. |
| `RUN` | `RUN_REPORT` | Program ID equals the last successfully uploaded/requested ID; status and bounded returns are valid. |
| `STOP` | `RUN_REPORT` | Status is `stopped`; reported program ID may be zero when no program is loaded. |

CAPS, RUN, and STOP board errors are recoverable when validly correlated.
BEGIN, CHUNK, and END board errors are fatal because remote upload state is
ambiguous. Transport, malformed-response, identity, cancellation, and
deadline failures after dispatch are fatal under the host session contract.
This mapping does not define a compiler, software-blink module, transport,
hardware behavior, or provider qualification.

### Endpoint PING session corpus

The endpoint session corpus is separate from codec-only frames.tsv at
code/fixtures/board-vm/protocol/v1/ping-session.tsv. Device and Loopback may
opt into this profile. An opted-in endpoint accepts legacy empty PING/empty
PONG and exactly four nonce bytes echoed unchanged. This does not imply support
on other hardware. Fixture response IDs use explicit little-endian hex column
response_request_id_le_hex. Host results use closed values: accept_empty,
accept_matching_nonce, reject_error, reject_wrong_payload_no_retry, no_request,
or not_applicable. Invalid admitted lengths return InvalidFrame; structural,
version, CRC, envelope and size admission precedence stays unchanged. Strict
four-byte hosts reject wrong-shape or wrong-nonce PONG without retry; legacy
empty hosts accept only empty PONG.

The fixture includes both profile mismatches: a legacy-empty request followed
by an unsupported nonempty PONG, and strict-four wrong-length/wrong-nonce PONG
responses. Each rejection has no fallback retry.
