# BVM04e — Go Board VM operations, Slice 03b

## Scope and relationship

This specification extends BVM04d 03a with a bounded operation layer over the
same injected raw-frame transport. It defines CAPS, program upload, RUN, and
STOP. It does not define a compiler, public TCP,
process execution, hardware access, firmware flashing, or a complete provider
or HAL. The caller supplies the IR bytes.

BVM04d 03a remains authoritative for constructor ownership, HELLO negotiation,
single flight, cancellation, Close, raw-frame limits, response precedence, and
PING. The 03a clarification in the companion document makes the first
post-HELLO operation ID rule explicit. This specification does not silently
rewrite 03a.

## Wire authority and operation tags

BVM01 v1 is the wire authority. The operations use these existing message
types: `CAPS_QUERY` 0x03, `CAPS_REPORT` 0x04, `PROGRAM_BEGIN` 0x05,
`PROGRAM_CHUNK` 0x06, `PROGRAM_END` 0x07, `RUN` 0x08, `RUN_REPORT` 0x09, and
`STOP` 0x0A. No new wire tag is introduced.

The existing protocol codec defines these payload shapes:

* `ProgramBegin`: `program_id:u16`, `format:u8`, `total_len:u32`,
  `program_crc32:u32`.
* `ProgramChunk`: `program_id:u16`, `offset:u32`, length-delimited bytes.
* `ProgramEnd`: `program_id:u16`.
* `RunRequest`: `program_id:u16`, `flags:u8`, `instruction_budget:u32`,
  `time_budget_ms:u32`; reserved RUN flags are rejected.
* `RunReport`: program ID, status, instruction/time counters, stack depth,
  open handles, return count, then bounded return values.
* `CapsReport`: board/runtime strings, maximum program bytes, stack/handle
  limits, store support, count, and descriptors.

The Rust protocol encoders/decoders are reference oracles only. The Go
implementation must use independent literal expected bytes and CRC32 IEEE
values rather than calling its own encoder to generate expected data.
The current Rust client is a compatibility reference, not proof of this
stricter host contract: its existing upload path does not compare every BEGIN
field, compares CHUNK length rather than bytes, and its STOP path does not
require the stopped status. Those behaviors must not be silently certified or
retroactively rebound to this Go operation contract.

## Public API and operation state

The operation layer provides:

```text
Capabilities(ctx) -> BoardDescriptor
Upload(ctx, programID, format, ir) -> UploadReport
Run(ctx, programID, options) -> RunReport
Stop(ctx) -> RunReport
```

`Capabilities` sends exactly one CAPS_QUERY and returns a bounded snapshot. It
must preserve descriptor order and duplicate IDs. Upload requires a successful
CAPS snapshot first; it does not generate implicit CAPS traffic. The snapshot
contains only the scalar `max_program_bytes` needed for upload admission plus
the bounded descriptor data. It is invalidated only by a new session, not by
an operation's local retry because retries are not implicit.

`Upload` accepts caller-owned IR bytes and keeps them stable through return.
The implementation must not mutate the caller slice before, during, or after
return, and must not retain it after return. Tests must use immutable snapshots
or synchronization rather than deliberately racing a caller mutation.
Format 1 is checked against the BVM02 structural parser: fixed header fields,
checked ULEB lengths, bounded sections, and no trailing bytes. This is a
structural admission check, not a semantic proof that the target can execute
the module. Other formats require a separately reviewed format authority.
For admitted bytes, compute CRC32/IEEE over exactly the caller-supplied module
bytes; this checksum is integrity framing, not authentication. There is no
separate conversion-failure path after the bytes have passed admission.

No convenience blink helper is included. A future software-blink operation
requires its own literal module and target-capability authority.

## Limits and exact preflight

Inherit 03a's local TX/RX defaults of 4096 and maximum 65535. After HELLO,
outbound payloads are limited by `min(local_tx, peer_max_frame_payload)` and
inbound data by local RX. A response callback is rejected before slicing when
its reported length exceeds `local_rx + 12`.

All arithmetic is checked before allocation or caller-byte copying. The
minimum operation payload sizes are BEGIN 11, END 2, RUN 11, and a minimum
RUN_REPORT header of 14 bytes. Each capability descriptor has a minimum
encoded size of 6 bytes. A chunk of `n` bytes has encoded payload size
`6 + ulebWidth(n) + n`; choose the largest nonzero `n` fitting
`min(local_tx, peer_max_frame_payload, local_rx)` and the remaining module
bytes. The response must fit local RX, including the exact echoed chunk bytes;
matching only the echoed length is insufficient. Module length must fit u32,
the finite local module cap (default 65535 bytes), and the private scalar
`max_program_bytes` before BEGIN dispatch. `program_id` is the nonzero u16
domain for this operation layer.

Preflight checks happen before I/O and before request-ID consumption: a missing
CAPS snapshot, nil/canceled context, invalid format, module over local or peer
limits, impossible chunk size, or invalid options
leaves session state and the next request ID unchanged. A payload cap refusal
is a typed SDK limit error, not a BVM09 parse error.

## IDs, single flight, and deadlines

Program IDs are payload identifiers and are distinct from session request IDs.
The first post-HELLO operation is request ID 2, including CAPS if it is first.
Every dispatched frame consumes exactly one next nonzero request ID; IDs wrap
65535 to 1 and are never reused while outstanding. Preflight failures consume
none. A concurrent operation returns typed Busy without transport traffic.

The complete operation, including format validation, CRC32 calculation, every
BEGIN/CHUNK/END exchange, response decoding, and gaps between chunks, uses one
effective finite deadline: the minimum of the caller deadline and configured
operation timeout. It is never reset per stage or chunk. Cancellation and
deadline are checked before each dispatch and after each callback. No mutex is
held during transport callbacks or caller-visible processing.

## Upload transaction and remote-state policy

Upload dispatches exactly BEGIN, one or more contiguous CHUNKs, and END. BEGIN
must echo every typed field, including program ID, format, total length, and
CRC32. Each CHUNK response must echo the program ID, canonical offset, exact
byte length, and exact chunk bytes. END must echo the program ID and have no
trailing payload.
The cursor advances only after a fully correlated successful response.

No retry, retransmission, rollback, overlap, gap filling, or implicit restart
is performed. A transport error, timeout, cancellation, malformed response,
wrong type/flags/ID, wrong echo, CRC mismatch, or a transport failure after
dispatch is fatal for the operation. A valid correlated CAPS, RUN, or STOP
ERROR is recoverable and leaves the session ready. A malformed response or a
BEGIN, CHUNK, or END
ERROR is fatal because remote upload state is ambiguous; this includes
failures between chunks or before END. Before any dispatch, only preflight
refusal is recoverable.
The client never reports a partially uploaded program as ready.

## RUN, STOP, and response mapping

RUN requires a successful upload snapshot and a previously successful upload
of the same nonzero program ID; a successful replacement updates that scalar.
It sends the typed request. Its
response must be a complete correlated RUN_REPORT. The return count must fit
both the host index type and remaining response bytes before allocation. Every
return value is decoded exactly once and trailing bytes are rejected.

STOP sends an empty request payload. Its correlated RUN_REPORT must identify the
board's reported program ID and have status `stopped`. The initial/no-program
reported ID may be zero and is not compared against a nonexistent request
program ID. A STOP success means only the protocol's stopped report; Close is
not a STOP guarantee and makes no claim that the board released resources.

Success responses use exactly flags `0x02`, the expected response message type,
matching outer request ID, and operation-specific payload identity. ERROR is
accepted only with exactly `0x06`, type ERROR, matching outer ID, and matching
inner `ErrorPayload.request_id`. A valid correlated CAPS, RUN, or STOP board
error leaves ready; a BEGIN, CHUNK, or END board error closes. Response-direction admission
does not change BVM01's request-only board admission.

Every operation request uses flags exactly `0x01` (`response_required`) and a
nonzero request ID. CAPS has no status. RUN and STOP statuses are checked
against the BVM01 status enum. RUN accepts only `halted`, `running`, `stopped`,
`budget_exceeded`, or `faulted` as defined by BVM01; STOP requires `stopped`.
Unknown status values, wrong program IDs, impossible counters, or malformed
return values are typed protocol failures. A valid STOP report may identify
program ID zero when no program was loaded.

## Error, cleanup, and ownership rules

Cancellation before dispatch performs no I/O and leaves state unchanged.
Cancellation, timeout, Close winning after a callback, or transport failure
after dispatch is fatal to the active operation; the session closes as required
by 03a and the transport's cooperative idempotent Close is called once outside
the lock. Stale callback success is never committed after Close/cancellation.
Cleanup errors remain distinct from the primary operation error. No operation
claims STOP as a cleanup fallback, and no operation retries after partial
remote state.

## Independent acceptance matrix

The implementation must preserve the 150 structural BVM09 rows and add
independently authored raw literals for: CAPS with one and duplicate
descriptors; BEGIN/CHUNK/END with full field echoes; multipart boundaries at
each ULEB width; RUN success with bounded returns; STOP with initial program ID
zero and stopped status; CAPS/RUN/STOP recoverable ERROR; BEGIN/CHUNK/END fatal
ERROR; malformed CRC32, format, ULEB, lengths, offsets, flags, types,
outer/inner IDs, statuses, values, and trailing bytes; local/peer TX and RX
cap plus-one; and request-ID wrap. Preserve ten response-admission templates
from BVM04d as classifier controls and add operation-specific payload identity
controls without deriving expected bytes from the subject encoder.

Add deterministic controls for missing CAPS, caller bytes changed during the
operation, one-flight Busy, cancellation at each stage and gap, Close race,
cooperative transport failure, and exact no-retry/no-rollback behavior. Derive
CRC16/COBS/raw expected bytes from a separate standard-library oracle. Do not
count Rust client or loopback observations as Go execution evidence.

## Qualification boundary

This specification grants no build, test, coverage, Warrant, provider,
hardware, full-language, or release claim. Publication remains blocked until
the applicable Warrant contract, real-export producer, shared provider, and
Go-v2 prerequisites are satisfied and separately reviewed.
