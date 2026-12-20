# BVM09 - Board VM Protocol Conformance Corpus, Slice 1

## Purpose

Board VM host SDKs must exchange the same bytes and agree on which malformed
inputs are rejected. The Rust protocol crate currently keeps its golden vectors
in Rust source, so another language cannot consume them without treating Rust as
the oracle. This spec defines an external, language-neutral corpus whose bytes
are derived by a small independent reference implementation.

This first slice covers BVM01 frame and payload behavior needed to establish the
cross-language boundary: CRC-16/CCITT-FALSE, COBS, ULEB128 payload lengths,
`HELLO`, `PING`, and bounded invalid input cases. Bytecode and the remaining
message payloads are follow-up corpus slices, not omissions from the eventual
all-language goal.

## Canonical Location and Ownership

The canonical fixture lives at:

```
code/fixtures/board-vm/protocol/v1/frames.tsv
code/fixtures/board-vm/protocol/v1/reference.py
```

This location follows BVM04's language-neutral `code/fixtures/board-vm/protocol/`
layout. The corpus belongs to BVM01, not to one SDK package. Its reference
implementation uses only Python's standard library and computes CRC, ULEB128,
COBS, and frame bytes itself. It must not invoke the Rust crate or rewrite
expected bytes from a Rust-produced result.

`reference.py --check` regenerates the expected text in memory and compares it
byte-for-byte with `frames.tsv`. It also checks the published CRC standard
vector `CRC-16/CCITT-FALSE("123456789") = 0x29B1`.

## TSV Schema

The UTF-8 file uses LF line endings and has no BOM. Its first line is exactly
`# bvm-protocol-corpus-v1`; its second line is exactly:

```
id	operation	input_hex	expected
```

The separators above are literal tab characters. Each subsequent
non-comment row has exactly four tab-separated fields and no quoting or escape
syntax:

| Field | Rule |
|---|---|
| `id` | Stable ASCII identifier matching `[A-Z][A-Z0-9_-]*`, unique in the file. |
| `operation` | One of `crc16`, `raw`, `frame`, `hello`, `hello_ack`, `capability`, `caps_header`, `program_begin`, `program_chunk`, `program_end`, `run_request`, `run_report_header`, `store_program`, `error`, `ping`, `pong`, or `value`. This names the decode boundary being tested. |
| `input_hex` | Lowercase, even-length hexadecimal bytes. `-` means the empty byte sequence. |
| `expected` | `crc16=<4 lowercase hex digits>`, `error=<stable category>`, or an operation-specific accepted value below. |

Accepted values are:

```
raw=v<version>,<flags>,<message-type>,<request-id>,<payload-hex-or->
frame=v<version>,<flags>,<message-type>,<request-id>,<payload-hex-or->
hello=v<version>,<flags>,<message-type>,<request-id>,<payload-hex-or->,<min-version>,<max-version>,<host-name-hex-or->,<nonce-u32-decimal>
ping=v<version>,<flags>,<message-type>,<request-id>,<payload-hex-or->,<nonce-u32-decimal>
hello_ack=<selected-version>,<board-name-hex>,<runtime-name-hex>,<host-nonce>,<board-nonce>,<max-frame-payload>
capability=<id>,<version>,<flags>,<name-hex>
caps_header=<board-id-hex>,<runtime-id-hex>,<max-program-bytes>,<max-stack-values>,<max-handles>,<supports-store-0-or-1>,<capability-count>
program_begin=<program-id>,<format>,<total-len>,<program-crc32>
program_chunk=<program-id>,<offset>,<bytes-hex-or->
program_end=<program-id>
run_request=<program-id>,<flags>,<instruction-budget>,<time-budget-ms>
run_report_header=<program-id>,<status>,<instructions-executed>,<elapsed-ms>,<stack-depth>,<open-handles>,<return-count>
store_program=<program-id>,<slot>,<boot-policy>
error_payload=<code>,<request-id>,<program-id>,<bytecode-offset>,<message-hex>
pong=<nonce>
value=unit
value=bool,<0-or-1>
value=u8,<value>
value=u16,<value>
value=u32,<value>
value=i16,<value>
value=handle,<value>
value=bytes,<hex-or->
value=string,<utf8-hex-or->
```

For the `raw` operation only, an accepted value may append
`;canonical=<raw-hex-or->`. This records the production encoder's canonical
bytes when the accepted decoder input has a different spelling, such as a
non-minimal but bounded ULEB128 length. The separator is a literal semicolon;
the payload fields before it retain their comma-separated grammar.

Each payload operation's accepted value is the independently specified semantic
field tuple for that decoder. Integers use unsigned decimal with no leading
zeroes (except signed `i16`), and string/byte fields use lowercase hex. A
consumer constructs the expected typed value from these fields, compares it to
the decoded value, then encodes the expected typed value and requires
byte-for-byte equality with `input_hex`. The `caps_header` and
`run_report_header` operations cover the header APIs; their valid vectors have
zero trailing array elements so the returned decoder is also checked for zero
remaining bytes. The `value` operation covers each tagged value variant as an
independent typed value.

Error categories are language-neutral snake-case names matching the protocol
layer that returned them: `input_too_short`, `missing_terminator`, `invalid_cobs`,
`truncated_uleb`, `uleb_overflow`, `payload_length_mismatch`, `bad_crc`,
`unsupported_version:<u8>`, `reserved_flags:<u8>`, `invalid_utf8`, and
`trailing_bytes`, `unsupported_value:<u8>`, and `invalid_bool:<u8>`. Numeric
suffixes carry the rejected version, reserved flag bits, enum tag, or boolean
value. Each language adapter maps these categories to its native error shape
without changing the vector identifier or bytes.

Integers are unsigned decimal with no sign or leading zeroes, except the
protocol version is prefixed by literal `v`. Message payload strings are
compared as their UTF-8 bytes and represented as lowercase hexadecimal; this
keeps the TSV unambiguous for empty strings, delimiters, and non-ASCII text.
Rows with an `error=` expectation call exactly the named operation: for example,
raw-frame truncation is tested by `raw`, missing COBS delimiter by `frame`, and
invalid UTF-8 inside a valid HELLO frame by `hello` with `error=invalid_utf8`.

## Required Slice 1 Vectors

The fixture must include:

- The published CRC-16 check string and its expected `0x29B1` result.
- Valid HELLO and PING frames with complete decoded fields and exact wire bytes.
- A frame-layer vendor extension tag in `0x80..0xFF`, which remains an opaque
  message type at the frame codec boundary. Device dispatch support is a
  separate layer and must not be inferred from this vector.
- Valid payload-length ULEB boundaries at 0, 127, 128, 16,383, and 16,384.
- A compatibility vector for bounded non-minimal ULEB128 length `80 00`, with
  the accepted decoded frame and canonical re-encoded raw bytes recorded.
- Every strict prefix of each valid wire frame, with the exact error category
  from the selected API stage (`input_too_short` for empty wire input;
  otherwise `missing_terminator` when the zero delimiter is absent).
- Every strict prefix of the valid HELLO and PING raw frames, including CRC;
  categories are `input_too_short` below the raw decoder's minimum frame size
  and `bad_crc` where a truncated prefix no longer carries its original CRC.
- Unsupported protocol version, reserved flags, truncated and overflowing
  ULEB, declared/actual payload-length mismatch, CRC mismatch, zero COBS code,
  zero inside COBS block data, truncated COBS block, and invalid UTF-8 in a
  HELLO name. The embedded-zero frame is constructed from raw bytes with a
  valid CRC, so its `invalid_cobs` expectation specifically tests COBS grammar.
- At least one payload decode truncation in HELLO and one invalid PING payload
  length, each tested at the payload decoder boundary.
- Semantic decode and independent encode checks for HELLO_ACK, a capability descriptor and CAPS_REPORT header,
  PROGRAM_BEGIN/CHUNK/END, RUN request and report header, STORE_PROGRAM,
  ERROR, PONG, and all nine tagged `Value` variants.
- Applicable malformed payload boundaries for every operation: short fixed
  fields, truncated ULEB or byte arrays, invalid UTF-8 and trailing bytes;
  invalid enum, boolean, run flags, and boot policy values.

The corpus records BVM01 behavior, including rejection of zero bytes inside
COBS code/data spans. It does not add canonicality rules that BVM01 does not
require (such as rejecting accepted non-minimal ULEB spellings) and does not
invent message-tag rejection in the raw frame codec.
`BVM01` specifies ULEB128 encoding but does not explicitly say whether a decoder
must reject non-minimal representations; this vector pins observed compatibility
behavior until that normative question is resolved.
When prose and the implementation disagree, stop and resolve the protocol
decision in BVM01 before changing the oracle or the implementation.

## Consumer and Source Routing

The Rust `board-vm-protocol` integration test reads `frames.tsv` directly and
calls the production codec and payload decoders. For accepted rows it checks
decoded fields, independently constructs the typed payload and frame, and
requires Rust encoding to equal the corpus bytes. For rejected rows it requires
the exact `ProtocolError` variant. A source mutation of either the corpus or a
tested production operation must fail this consumer. The Rust package `BUILD`
checks
`reference.py --check` and runs its Cargo tests.

The Go build-tool repository-input registry routes `frames.tsv` and
`reference.py` to `rust/board-vm-protocol`. It routes `ping-session.tsv` to
`rust/board-vm-device` and `rust/board-vm-loopback` only. Go tests verify
selection, Kiln export, fallback hash sensitivity, and missing-consumer failure;
they do not claim protocol-runtime behavior. A fixture-only edit selects the
actual Rust consumers without selecting unrelated dependents.

## Endpoint PING Session Corpus (addendum)

`frames.tsv` remains the codec and payload corpus defined above. Endpoint-level
request/response sessions are recorded separately in
`code/fixtures/board-vm/protocol/v1/ping-session.tsv`; this keeps the frame TSV
schema closed and avoids making protocol-codec consumers parse endpoint or host
expectations. The PING session fixture has exactly thirteen rows and the
following sixteen tab-separated columns, in this order:

```text
case	endpoint	request_payload_hex	request_wire_hex	response_type	response_flags_hex	response_request_id_le_hex	response_payload_hex	response_wire_hex	legacy_host_result	strict_four_host_result	strict_expected_nonce_hex	loaded_program_id_hex	program_state_effect	hal_state_effect	admission_note
```

Hex fields contain lowercase even-length bytes; `-` denotes an empty byte
sequence, while a blank field means that the field is not applicable to that
case. The response request ID field is explicitly little-endian. Each wire
field is a literal COBS-delimited frame with its CRC; consumers compare against
these bytes and do not derive expected responses through the production
encoder.

`endpoint` is either `device+loopback` or `host_only_response`. The nine
`device+loopback` cases cover legacy empty PING/PONG, a nonzero four-byte nonce,
a zero nonce, admitted payload lengths 1, 2, 3, and 5, and envelope rejections
for a zero request ID and response-direction flags. The seven admitted endpoint
exchanges require unchanged program and HAL state. Invalid admitted payload
lengths receive the existing `InvalidFrame` error with flags `0x06`, correlated
outer and inner request IDs, and the program-independent `0xFFFF` /
`0xFFFFFFFF` sentinels. Envelope-rejected requests receive no response and are
rejected before payload validation.

The four `host_only_response` cases are the three strict-four wrong-shape or
wrong-nonce responses and one legacy-empty request followed by a correlated
nonempty PONG. Their closed result values are `accept_empty`,
`accept_matching_nonce`, `reject_error`, `reject_wrong_payload_no_retry`,
`no_request`, and `not_applicable`. A strict-four host never retries an empty
PING after a mismatched response; a legacy-empty host accepts only an empty
PONG. These rows specify response expectations but do not claim a current host
SDK runtime consumer.

Rust Device and Loopback endpoint tests consume the nine endpoint cases; they
do not consume the four host-only rows. The Go build-tool repository-input
registry selects this fixture for exactly `rust/board-vm-device` and
`rust/board-vm-loopback`, exports it through Kiln, and includes it in fallback
package hashes. Go tests prove selector, export, lookalike rejection, missing
consumer failure, fixture hash sensitivity, and deletion behavior. They verify
build-input routing and do not execute endpoint or host protocol behavior. No
Python PING oracle is shipped or invoked by BUILD.

## Bounded Validation

This slice is deterministic, not fuzzing. It exhausts all truncation boundaries
of its valid HELLO/PING wire and raw frames, the listed ULEB width boundaries,
and the finite payload error cases in the table. Rust tests also verify exact
input and output bytes and decoded values. It does not yet exercise non-empty
CAPS_REPORT capability arrays or RUN_REPORT return arrays. Fuzz harnesses,
arbitrary random inputs, bytecode vectors, and per-language SDK consumers are
future slices. No proof or universal claim is made beyond these enumerated
cases.

## Later Slices

1. Add non-empty CAPS_REPORT and RUN_REPORT arrays, remaining message payloads,
   and related state/event cases.
2. Add BVM02 bytecode modules and invalid module cases.
3. Add Rust/Python/TypeScript/Go/Ruby/Lua and then remaining-lane consumers in
   separate language-sized PRs, each with a fixture-only build-selection test.
