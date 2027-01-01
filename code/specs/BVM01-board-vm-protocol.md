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

**Amended for [BVM27](BVM27-live-control.md) (live control).** The upload
messages, `RUN`, `STOP`, `RUN_STATUS`, the session number, the error codes
from `0x0006` and the flow-control rules below are the protocol BVM27
specifies. They are written here before the code, as the repository's rule
requires: at the time of this amendment the Rust protocol crate and the
device still implement the previous text for those parts (one echoed chunk,
no session number, no `RUN_STATUS`). BVM27's work items W2 to W8 bring the
code to this text, and no compatibility with the previous text is kept.

### Trust model

The protocol has **no security boundary**, and nothing in it should be read
as one (BVM27, "Trust model").

- **No request is authenticated.** Whoever can write to the link has full
  control: of the program, of every output the board can drive, of stored
  programs, and of the bootloader (`BOOTLOADER_REBOOT`). A second host on
  the same link is as trusted as the first.
- **CRCs, request ids, the session number and the nonces detect accidents
  only.** They are not secret and must never be used as a security value.
- **One host per session.** A session is what one `HELLO` started, and the
  protocol assumes one host uses it. `RUN` names its session so that hosts
  which each greet the board cannot run in, or be answered from, each
  other's sessions. That is protection against accidents, not isolation.
- **The separation holds only between hosts that each send `HELLO`.** The
  session number is in every `RUN_STATUS` answer. A host that never sends
  `HELLO` can read `session` there and act inside another host's session;
  the board cannot tell the two apart.
- **`already_loaded` is not a defence.** A CRC-32 collision is easy to make
  on purpose. Someone with the link can preload a different module with the
  same id, length and CRC, and an upload made without `force` then runs
  theirs.
- **The TCP server binds loopback only; a non-loopback bind is refused**
  (`NonLoopbackBind`, `board-vm-tcp-server`). Every local process can still
  reach it, and each has full control of the board.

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

### Host recovery on a byte stream

A failed exchange must not shift later ones. The host stream transport
(`board-vm-stream`) therefore:

- ignores lone delimiters, and gives up after a bounded number of them;
- discards an oversized reply up to its delimiter, within a byte budget;
- after a write that stopped part way, sends a delimiter before the next
  request so the two are not glued together;
- skips, a bounded number of times, a late or repeated reply to an earlier
  request, and while recovering also a damaged frame or the `request_id` 0
  error a device sends for input it could not decode. Any other mismatched id
  is returned to the caller.

It does not retry requests, and it has no overall deadline: each read is
bounded only by the stream's own timeout.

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

At most one **ordinary** request may be in flight on boards that do not
advertise `transport.pipelining`. Hosts must assume no pipelining until the
capability is reported.

While a `RUN` is in flight, the host may also have **one control request**
outstanding, and may have sent at most 64 bytes of control requests that the
board has not answered. The control requests are a closed list: `STOP`,
`RESET_VM`, `PING`, `HELLO`, `RUN_STATUS` and `BOOTLOADER_REBOOT`. This is
not pipelining: the board serves them between slices of the run, in arrival
order, and none of them starts work. `transport.pipelining` keeps its
meaning, any requests in flight, and no V1 board sets it. A host session
therefore accepts a response for either outstanding id while a `RUN` is in
flight, and drops a response to an id it has superseded (a request it
repeated under a new id during an upload, BVM27 1.6).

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
| `0x16` | `BOOTLOADER_REBOOT` | host -> board | empty |
| `0x17` | `RUN_STATUS` | host -> board | empty; answered with `RunStatus` |
| `0x18` | `PROGRAM_DROP` | host -> board | reserved for several program slots (BVM27 W14) |

Message types `0x80..0xFF` are board-vendor extensions. A portable host SDK
must not require them for core behavior.

`BOOTLOADER_REBOOT` is served by the device today (type `0x16` in
`board-vm-protocol`) and was missing from this table. It is answered with an
empty `BOOTLOADER_REBOOT` response and then the board enters its bootloader.
It is a control request: served while a program runs, never refused as
`Busy`, because a board must be recoverable while a program runs.

`RUN_STORED` starts a run, and no port serves it yet (every device answers
`UnsupportedMessage`). **Before any port implements it, it must get the
session checks `RUN` has**: `NoSession` until the first `HELLO` since boot,
and a `session` field checked for `StaleSession` before anything starts.
Without them a stored program could be started in a session its sender
never joined. Its payload gains `session: u32` in the change that
implements it.

`RESET_VM` has an empty request payload and a nonzero request id. A board must
reject a response-flagged frame as a request so an echoed acknowledgement
cannot reset the VM. A successful reset replies with an empty `RESET_VM`
response carrying the request id; a cleanup failure replies with `ERROR` and
the same request id, with `detail` set to `0xFFFFFFFF`. The response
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
session: u32
```

`session` is the number of the session this `HELLO` started. It is never 0,
and a reset does not restart it at 1: the first `HELLO` of a boot starts
session `board_nonce.wrapping_mul(0x9E37_79B1)` (1 if that is 0) and every
later `HELLO` starts the next number, skipping 0 when it wraps (BVM27 2.3).
The host keeps it and sends it in every `RUN`.

`board_nonce` must differ from one boot to the next; each port names the
source it takes it from (BVM27 2.3). It tells one boot from the next and is
not a security value.

A `HELLO` starts a session. Until the first `HELLO` since boot the board
answers `NoSession` to `RUN`, `PROGRAM_BEGIN`, `PROGRAM_CHUNK`,
`PROGRAM_END` and `STORE_PROGRAM`, so a host that gets `NoSession` in the
middle of a session knows the board reset. `max_frame_payload` must be at
least 96 on a live board, so that `HELLO_ACK` and `RunStatus` fit.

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
sentinels are `program_id = 0xFFFF` and `detail = 0xFFFFFFFF`, even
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
flags: u8         # bit 0: discard_first; bit 1: restart; bit 2: force;
                  # bits 3..7 must be 0
total_len: u32
program_crc32: u32    # CRC-32 (IEEE) of the whole module
```

The response is not an echo:

```
program_id: u16
state: u8             # 0 = receiving, 1 = already_loaded
next_offset: u32      # where the next chunk must start
max_chunk_bytes: u16  # the most bytes one chunk of this upload may carry
```

The board keeps one **staging upload** beside the loaded program. It does
not stop a run, release resources or clear the loaded program at
`PROGRAM_BEGIN` (except under `discard_first`, below); the previous program
stays intact and runnable until `PROGRAM_END` commits the new one. The
rules, in order, are BVM27 1.3:

- A foreground run in flight: `Busy`. A pending release: `BoardFault`.
- A run exists, on a port that serves no uploads while one does (its
  `run_time_max_chunk_bytes` is 0): `UploadsUnavailableDuringRun`.
- Unknown format or reserved flag bits: `InvalidFrame`. `total_len` shorter
  than a module header: `InvalidProgram`; above the board's
  `max_program_bytes`: `ProgramTooLarge`.
- A loaded program has the same id, length and CRC and `force` is clear:
  `already_loaded`, with `next_offset = total_len`. The host sends no chunks
  and no `PROGRAM_END`.
- The staging upload has the same id, format, length and CRC and `restart`
  is clear: `receiving`, with what it has received so far. This is how a
  host continues an upload, and what makes a repeated `PROGRAM_BEGIN`
  harmless.
- Otherwise a new staging upload starts if there is room. If there is not:
  `ProgramSpaceUnavailable`, or with `discard_first` the program this upload
  replaces is dropped first.

`max_chunk_bytes` is at most `max_frame_payload - 8`. It may be smaller
while a run exists on a port whose receive buffer drops what does not fit,
and the board states the value that applies to this upload; the host never
guesses it.

### `ProgramChunk`

```
program_id: u16
offset: u32
bytes: byte_array     # at most max_chunk_bytes
```

The response is an acknowledgement, not an echo of the bytes:

```
program_id: u16
offset: u32           # of the chunk acknowledged
len: u16              # of the chunk acknowledged
next_offset: u32      # offset + len
```

Chunks are **in order**: a chunk must start at the offset the board expects
(`ChunkOutOfOrder`, with `detail` = that offset, otherwise). Only the **last
accepted chunk** may be retransmitted: the same offset, length and bytes get
the same acknowledgement again. The same offset and length with different
bytes is `ChunkConflict`, and the staging upload is discarded. An empty
chunk or one above `max_chunk_bytes` is `InvalidFrame`; one that runs past
`total_len` is `ChunkOutOfRange`; with no staging upload for that id,
`NoUploadInProgress`.

`UploadDiscardedByRun` is the answer, once, to the next `PROGRAM_CHUNK` or
`PROGRAM_END` after a background `RUN` discarded the staging upload. That
happens only on a port whose chunk size is smaller while a run exists, when
the upload was begun at the idle size. It has a code of its own so that it
is not taken for a lost session; the host starts the upload again from
`PROGRAM_BEGIN`, which states the smaller size.

### `ProgramEnd`

```
program_id: u16
```

The response carries what the board holds:

```
program_id: u16
total_len: u32
program_crc32: u32    # computed by the board over the bytes it holds
```

The board checks that every byte arrived (`UploadIncomplete`, `detail` = the
bytes received), then the CRC (`ProgramCrcMismatch`), then the bytecode
structure. It also refuses, with `InvalidBytecode`, a module that calls any
capability id the board does not both advertise as `bytecode_callable` and
support (BVM03, "Callable capabilities and admission"), and with
`InvalidProgram` a module flagged for persistent handles, which a live
device does not load (BVM27 1.9).

A successful response means the upload is **committed**: the program is now
these bytes, and until this response the previous program was intact. The
commit releases everything the VM holds before the new program takes its
place (BVM22's release table); if that release fails the answer is
`BoardFault`, the staging upload is discarded and the old program stays
loaded. A repeated `PROGRAM_END` for a program that is already committed
gets the same acknowledgement.

### `RunRequest`

```
program_id: u16
flags: u8
instruction_budget: u32
time_budget_ms: u32
session: u32
```

Flags:

```
bit 0: reset_vm_before_run
bit 1: keep_handles_after_run
bit 2: background_run
bits 3..7: reserved
```

Interactive commands normally set `reset_vm_before_run`. Long-running
programs normally use `background_run`, which a board accepts only if it
advertises the `background_runs` feature (BVM22 bit 21);
`UnsupportedCapability` otherwise.

`session` is the number from the host's `HELLO_ACK`. A `RUN` is checked in
this order, and the first that applies answers it: it does not decode
(`InvalidFrame`); no `HELLO` since boot (`NoSession`); `session` is not the
board's current session (`StaleSession`: nothing starts, nothing is
released); its request id is that of the recorded run (below); then
everything else (`Busy`, the budgets, `ProgramNotLoaded`, the entry-depth
rule, a pending release).

**Both budgets limit the whole run**, in both modes, and each value means
the same thing in both:

| Value | `instruction_budget` | `time_budget_ms` |
| --- | --- | --- |
| 0 | executes nothing (BVM03) | refused, `BudgetNotAllowed` |
| `1 ..= cap` | that many, rounded up to a check point | that long, overshooting by at most one slice |
| above the cap, below `0xFFFF_FFFF` | foreground: refused. Background: allowed | the same |
| `0xFFFF_FFFF` | no limit. Background only; foreground: refused | the same |

The caps are per port and are in the host's table. A refused request gets
`BudgetNotAllowed` (`detail` = the cap it exceeded, or 0 for a zero time
budget) before anything runs. It is not clamped.

**A foreground `RUN` is answered when the run ends**, and the board serves
control requests while it runs. **`RUN` is safe to repeat**: a `RUN` with
the request id of the recorded run, in the session that started it and with
the same payload, does not run the program again. It is answered with the
one report when the run ends, the `running` report of a background run, or
the recorded report of a run that has ended. The same id with another
payload is `InvalidFrame`.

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
| `0x03` | `budget_exceeded` | Instruction or time budget expired; the time budget is enforced (BVM27 2.6) |
| `0x04` | `faulted` | Program halted with an error |

A `STOP` report carries the stopped run's instruction count and elapsed
time. A foreground `RUN` that is stopped by `STOP` is itself answered with a
report whose status is `stopped`, before the `STOP` is answered.

### `RunStatus`

The response to `RUN_STATUS` (empty request). It changes nothing and is
served in every state. It is how a host learns that a background run ended
on its own, and how it finds out what became of a `RUN` whose report it did
not receive, without sending `STOP`.

```
board_nonce: u32          # as in HELLO_ACK; a new value means the board reset
state: u8                 # 0 = no run since boot, 1 = in flight, 2 = ended
request_id: u16           # of that run's RUN
session: u32              # the board's current session; 0 = no HELLO since boot
run_session: u32          # the session the recorded run started in
mode: u8                  # 0 = foreground, 1 = background
end_reason: u8
dropped_responses: u16    # responses the board could not write; saturating
report: RunReport         # the running counts if in flight, else the final report
error_code: u16           # 0 unless the run ended with an ERROR
detail: u32
```

| `end_reason` | Meaning |
| ---: | --- |
| 0 | halted or returned a value |
| 1 | faulted |
| 2 | instruction budget (reported when both budgets are reached at one check point) |
| 3 | time budget |
| 4 | stopped by `STOP`, `RESET_VM` or `BOOTLOADER_REBOOT` |
| 5 | ended by `HELLO` (a foreground run whose host went away) |
| 6 | discarded by a new `RUN`, a replacing commit, `discard_first` or `STORE_PROGRAM` |

### `StoreProgram`

```
program_id: u16
slot: u8
boot_policy: u8
total_len: u32
program_crc32: u32
```

The request states what it expects to store. The board refuses with
`ProgramNotLoaded` unless the loaded program has that id, that length and
that CRC, and then writes nothing. This closes the accidental race in which
another host commits a program between this host's `PROGRAM_END` and its
`STORE_PROGRAM`; it is not a defence against a deliberate one (Trust
model).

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
detail: u32
message: string
```

`detail` was named `bytecode_offset`; its position and width are unchanged.
For run-time and validation errors it is still the bytecode offset. The
upload and run errors from `0x0210` give it the meaning listed with each
code below. If no program or detail applies, `program_id` is `0xFFFF` and
`detail` is `0xFFFFFFFF`.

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
| `0x0006` | `Busy` |
| `0x0007` | `NoSession` |
| `0x0008` | `StaleSession` |
| `0x0100` | `UnsupportedCapability` |
| `0x0101` | `ResourceBusy` |
| `0x0102` | `HandleNotFound` |
| `0x0200` | `InvalidProgram` |
| `0x0201` | `InvalidBytecode` |
| `0x0202` | `StackOverflow` |
| `0x0203` | `StackUnderflow` |
| `0x0204` | `BudgetExceeded` |
| `0x0210` | `ProgramTooLarge` |
| `0x0211` | `ProgramSpaceUnavailable` |
| `0x0212` | `NoUploadInProgress` |
| `0x0213` | `ChunkOutOfOrder` |
| `0x0214` | `ChunkOutOfRange` |
| `0x0215` | `ChunkConflict` |
| `0x0216` | `UploadIncomplete` |
| `0x0217` | `ProgramCrcMismatch` |
| `0x0218` | `ProgramNotLoaded` |
| `0x0219` | `UploadDiscardedByRun` |
| `0x021A` | `UploadsUnavailableDuringRun` |
| `0x0221` | `BudgetNotAllowed` |
| `0x0300` | `StorageUnavailable` |
| `0x0301` | `StorageFull` |
| `0x0400` | `BoardFault` |

What `detail` holds for the codes BVM27 adds:

| Code | `detail` |
| --- | --- |
| `ProgramTooLarge` | the board's `max_program_bytes` |
| `ProgramSpaceUnavailable` | arena bytes free now |
| `ChunkOutOfOrder` | the offset the board expects |
| `ChunkOutOfRange` | `total_len` |
| `ChunkConflict` | the chunk's offset |
| `UploadIncomplete` | the bytes received |
| `ProgramCrcMismatch` | the CRC the board computed |
| `ProgramNotLoaded` | the id that is loaded, or `0xFFFF` if none |
| `BudgetNotAllowed` | the cap exceeded, or 0 for a zero time budget |

`Busy` means the request was well formed and the board cannot serve it now
because a foreground run is in flight. `PayloadTooLarge` is for a frame
payload above `max_frame_payload`; it is no longer used for a module that is
too long, which is `ProgramTooLarge`.

## Flow Control

The board advertises `max_frame_payload` during `HELLO_ACK`. The host must keep
encoded payloads at or below that value. Every port's buffers are sized so
that a frame whose payload is at most `max_frame_payload` always fits, in
both directions (the compile-time assertions of BVM27 1.1).

The same bound holds for the board's responses. A board whose answer to an
intact request does not fit its own payload buffer replies `BoardFault` with
the message "response too large for the board", never `InvalidFrame`: the
fault is the board's, and `InvalidFrame` would send the host looking at the
wire. A `CAPS_REPORT` is one frame, so a board must advertise no more
capabilities than fit one; there is no paging yet.

A module of any length up to the board's `max_program_bytes` is uploaded as
chunks: the host splits it by the `max_chunk_bytes` the board stated in its
`PROGRAM_BEGIN` response, one chunk in flight at a time, each acknowledged
by offset and length. No upload response echoes module bytes, so "response
too large for the board" cannot happen for an upload.

While a foreground run is in flight the board answers `Busy` to every
request except the control requests (`STOP`, `RESET_VM`, `PING`, `HELLO`,
`RUN_STATUS`, `BOOTLOADER_REBOOT`), which it serves between slices. During a
background run it serves every request.

A response the board cannot write within its port's write deadline is
dropped and counted (`dropped_responses` in `RunStatus`); the board does not
block on a host that has stopped reading, and it never retries a response.
The host repeats instead, and these requests are safe to repeat: the upload
requests (`PROGRAM_BEGIN`, `PROGRAM_CHUNK`, `PROGRAM_END`), a `RUN` with the
same request id in the same session, `STOP`, `RUN_STATUS` and `PING`. The
others are not promised to be: a `RUN` with a new id runs again, `RESET_VM`
and `HELLO` change state each time, `STORE_PROGRAM` writes flash each time,
and `BOOTLOADER_REBOOT` reboots.

## Test Strategy

- Encode/decode golden vectors for every payload.
- CRC failure test with one flipped payload bit.
- COBS recovery test with garbage bytes before a valid frame.
- Request id round-trip tests.
- Max payload boundary tests.
- Retransmitted `PROGRAM_CHUNK` tests: the last accepted chunk only.
- The properties of BVM27 4.2 that are about this protocol: L1 to L4 and L15
  (upload), L9, L16 and L17 (requests in flight, `RUN` repeated, the
  record), L20 (a reboot is visible), L22 (`STORE_PROGRAM`).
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

- Authenticated sessions for wireless transports. Until then the trust model
  above holds: link access is full control. Wireless transports (BVM16) must
  not ship without an answer to authenticated uploads (BVM27, owner
  question 9).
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
| `PROGRAM_BEGIN` | `PROGRAM_BEGIN` | Program ID; `state` is a known value; `next_offset <= total_len`; while receiving, `1 <= max_chunk_bytes <= max_frame_payload - 8`. |
| `PROGRAM_CHUNK` | `PROGRAM_CHUNK` | Program ID, and the acknowledged offset and length are those sent; `next_offset == offset + len`. |
| `PROGRAM_END` | `PROGRAM_END` | Program ID; `total_len` and `program_crc32` equal the host's. |
| `RUN` | `RUN_REPORT` | Program ID equals the last successfully uploaded/requested ID; status and bounded returns are valid. |
| `STOP` | `RUN_REPORT` | Status is `stopped`; reported program ID may be zero when no program is loaded. |
| `RUN_STATUS` | `RUN_STATUS` | The `RunStatus` payload; `state`, `mode` and `end_reason` are known values. |

A response that breaks one of these identities is a protocol error and the
session is not reused: without the checks a board (or a corrupted response)
could make the host index past its module.

CAPS, RUN, and STOP board errors are recoverable when validly correlated.
Upload errors are no longer all fatal: the remote upload state is not
ambiguous, because the board states where it is. The host's recovery from
each (`ChunkOutOfOrder`, `UploadIncomplete`, `NoUploadInProgress`,
`UploadDiscardedByRun`, `Busy`, a lost response) is the table of BVM27 1.6.
`RUN` is repeatable by request id, and a `RUN` whose report did not arrive is
resolved with `RUN_STATUS` and the recovery of BVM27 2.8, which re-sends the
`RUN` only when the board is still in the host's session and its record
shows the request never started. Transport, malformed-response, identity,
cancellation, and deadline failures after dispatch are otherwise fatal under
the host session contract.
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
