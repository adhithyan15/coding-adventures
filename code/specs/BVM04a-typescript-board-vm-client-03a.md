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
  When the final COBS block contains exactly 254 nonzero bytes, the canonical
  encoding ends at that full block and does not append an empty code byte.
  Every code byte and each of its `code - 1` data bytes inside the encoded
  block must be nonzero. A literal zero is valid only as the final wire
  delimiter; `cobsDecode`, `decodeWireFrame`, and `decodeFrame` reject zero in
  any encoded-block position as `InvalidCobs`.
- The v1 flags are `response_required`, `is_response`, and
  `is_error_response`; reserved or compressed bits are rejected.
- ULEB128 input is bounded to unsigned 32-bit values and at most five bytes.
  Truncation and overflow are errors. Decoding accepts bounded non-minimal
  spellings because BVM01/Rust currently accept them; encoders always emit the
  shortest spelling. This slice does not impose a new canonical-wire rule.
- The session's default and hard maximum frame payload is 4096 bytes. The
  standalone frame/payload codecs accept an explicit limit up to the protocol's
  u16 maximum of 65,535 bytes, so the shared corpus can exercise 16,383/16,384
  ULEB boundaries. Raw minimum/outer-size checks precede a bounded private
  snapshot; the declared payload cap is validated from that snapshot. COBS
  encoding checks a minimum output bound before copying input, then computes
  exact canonical output length before allocating the result. The session
  receive buffer is derived from its independent 4096-byte policy and any
  smaller negotiated limit. For raw input within its
  outer encoded-size bound, after CRC, version, flags, and ULEB checks, a
  declared payload above the configured limit returns `PayloadTooLarge` before
  comparing the declaration with the remaining bytes; a length mismatch
  within the configured cap returns `PayloadLengthMismatch`.
- Payload strings are UTF-8. Decoding rejects malformed UTF-8 instead of
  replacement decoding and preserves a leading U+FEFF. Encoding rejects lone
  UTF-16 surrogates rather than allowing `TextEncoder` replacement.
- Every numeric field is validated at runtime as an integer in its wire range.
  The API rejects strings, booleans, fractions, `NaN`, infinities, and
  out-of-range numbers, and rejects `BigInt` without conversion; it does not
  coerce.
- Optional session/TCP numbers use defaults only when omitted or `undefined`;
  explicit `null` is invalid. TCP connection validates every local option and
  the complete encoded HELLO payload size before opening the caller-supplied
  endpoint. Host and session names are bounded before scanning UTF-16 input.
- Frame, payload, and COBS decode paths snapshot accepted byte input before
  parsing; returned payload bytes are owned by the decoded frame and do not
  alias the caller's `Buffer` or typed-array storage. Public byte inputs must be
  genuine `Uint8Array`/`Buffer` views over live, fixed-size backing storage.
  Resizable `ArrayBuffer`, growable `SharedArrayBuffer`, and detached backing
  stores are rejected as `InvalidField` before length checks or copying; fixed
  size shared views remain accepted. This keeps input bounds stable while a
  snapshot is validated and copied. A runtime that does not expose the required
  backing-state intrinsic getters fails closed by rejecting byte inputs; the
  bounded test run uses the repository-pinned Node 22.23.5 runtime.
  Proxies that lack a real Uint8Array internal brand and revoked proxies are
  rejected as typed input errors.
  A genuine `Uint8Array` subclass is still a caller-controlled input object:
  snapshotting it must not read its `constructor`, `length`, `byteOffset`, or
  indexed properties, or invoke `Symbol.species`. Use the captured intrinsic
  typed-array `length`, `byteOffset`, and `buffer` getters to validate the live
  view and its exact bounds. Make an exact bounded plain view over that backing
  store and copy with a species-free intrinsic operation; do not use
  `subarray`, `slice`, or another operation on the input whose species or
  property access can invoke hooks. Preserve prefix-copy semantics for an
  explicit length from zero through the view length. Tests cover zero, partial,
  and full prefix copies from a nonzero-offset view surrounded by guard bytes,
  as well as public decoding of a genuine subclass whose own `constructor`,
  `length`, `byteOffset`, and `buffer` getters and inherited `Symbol.species`
  getter record or throw. The public decoded result must remain correct, guards
  must not be copied, and no hook may run. An isolated source mutant restoring
  the input `subarray` copy must fail
  on the named hook assertion. The Node session must apply the same intrinsic
  length and snapshot rule to chunks from injected transports before inspecting
  bytes; a public HELLO exchange with a valid subclass chunk whose `length`
  getter throws must still complete without invoking it. This rule is about
  caller input objects; replacing trusted same-realm JavaScript intrinsics
  remains outside this slice's threat model.
  Option records that are Proxies must be rejected as `InvalidField` before
  reflection by using `node:util.types.isProxy`. The public options test must
  install counting or throwing `getPrototypeOf`, `ownKeys`, and
  `getOwnPropertyDescriptor` traps and prove that all remain uncalled. An
  isolated source mutant removing the early proxy check must fail this named
  assertion. This does not extend to arbitrary replacement of trusted runtime
  intrinsics.

## Session and transport behavior

`BoardVmSession.connect(transport, options)` sends a response-required HELLO,
then verifies the matching response type, response flag, request ID, selected
version, and echoed host nonce. `ping(nonce)` similarly requires a matching
PONG. A request ID is nonzero and wraps without using zero. Only one request
may be in flight; a concurrent request fails immediately with a typed error.
The in-flight guard covers the full public operation: response identity and
typed payload validation, plus synchronous session failure closure. A malformed
or mismatched PONG must close the session before another request can write.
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
`code/fixtures/board-vm/protocol/v1/frames.tsv` directly from the BVM09 corpus,
preserving its vector IDs and error categories for operations implemented by
03a. Expected wire bytes come from that independent reference corpus, not from
this implementation.

The deterministic suite covers the published CRC check vector; all 256 one-
byte values for bounded ULEB; every truncation prefix and overflow length; COBS
zero/run boundaries, all 121 raw strings of length zero through four over
`{0x00, 0x01, 0xFF}` against an independent block-list encoder, and all strict
truncation prefixes of valid frames; raw
header, CRC, flags, length, and payload-size rejection; HELLO/PING field type,
range, UTF-8, BOM, and surrogate boundaries; fragmented TCP replies; wrong
response ID/type/direction; overlapping requests; timeout; EOF; and close while
reading. Local TCP tests bind only to loopback and assert bounded completion and
socket cleanup. Package BUILD runs
`python3 ../../../scripts/board_vm_typescript_input_controls.py .` after the
positive suite. This external controller uses the repository process-tree
supervisor, compiles bounded isolated source mutants, and accepts only the
intended named TAP assertion as a semantic failure. The controller is a
build-time input outside the npm package, not runtime authority. Fuzzing is
deferred. For review qualification, setting
`BOARD_VM_TS_INPUT_CONTROL_EVIDENCE_DIR` to a fresh external directory retains
each mutant's emitted JavaScript, source, tests, package and inherited TypeScript
configs, pre-run hashes, and test output. The receipt hashes the exact pinned
compiler `--listFilesOnly` closure, including installed declaration inputs.

Coverage is reported for package source only, with tested and total line counts
and branch coverage where available. The hard floor is greater than 80%; target
is at least 95%. Fixture completeness alone does not satisfy coverage.

## Security accounting

The package is a network client and byte parser. Review surfaces include
`codec.ts` raw/COBS/ULEB/CRC parsing, `payload.ts` typed UTF-8 fields,
`session.ts` single-flight request correlation and deadlines, and `transport.ts`
explicit Node TCP. Tests name bounded parser, field, response-identity,
fragmentation, timeout, EOF, and close cases. This is not a formal CWE
exclusion, discharge, or VER31 tier claim. A review-only lane profile will
account for the complete registry-v2 ID set and local hazards, retaining open
gaps; check results and source hashes belong to the exact-head PR receipt.
The `required_capabilities` manifest declares the network connect/DNS access
used by the explicit TCP adapter and test-only read access to the shared fixture.
The package source analyzer does not scan the repository-level mutant
controller; its source and process-tree supervisor are exact build-tool inputs
instead. The shared `code/packages/typescript/tsconfig.base.json` is also an
exact SDK input because the package build and isolated mutants inherit it. This
is an analyzer scope limit, not a runtime capability claim. No exemption or
verification-tier claim is made.

### Capability accounting for builds and tests

Schema v1 of `required_capabilities.json` has no phase field. The SDK uses `net:connect` and `net:dns` for the caller-selected TCP endpoint. The shared-fixture `fs:read` entry and `proc:exec` entry for `python3` describe BVM09 validation. The current justification omits other build and test operations. `BUILD_windows` invokes `python` where `BUILD` invokes `python3`.

Both build files run `npm ci` and `npm run test:coverage`. Installation may fetch locked dependencies and run lifecycle scripts where present. Coverage runs the TypeScript compiler and Node test runner. TCP tests listen and connect on loopback. The external Python controller uses the repository process supervisor to run Node for compilation and selected TAP tests. It creates temporary mutant projects and can retain evidence in a designated directory.

Review and bound these operations separately in the build and test environment. This clarification leaves the manifest unchanged, grants no additional SDK authority and makes no claim about sandbox enforcement or provider qualification.

### Strict CWE-1321 source-form cleanup

At pre-cleanup source head
`0706c4472226866f93c8f7bebbacf07485006266`, the strict package analyzer
reported four CWE-1321 lexical findings: three COBS encoder placeholder writes
to `out[codeIndex]`, and one copy into the validation record through
`result[field]`. The COBS destination is a newly allocated exact-length
`Uint8Array`; `codeIndex` denotes a reserved code-byte slot. The validation
destination has a null prototype, and `field` is drawn from the fixed internal
`allowedFields` list after rejecting proxies, inherited records, unknown keys,
and accessors. This bounded remediation changes those source forms so the
unchanged analyzer can report zero findings for this package; it does not
establish that dynamic-key writes are safe generally, nor that CWE-1321 is
excluded from this SDK.

For COBS encoding, create one `DataView` over the fresh exact-size output and
write code bytes with a captured `DataView.prototype.setUint8` intrinsic and a
captured, non-overridable invocation helper. Do not allocate a temporary view or
byte array per COBS block. Each write must use an offset in the half-open output
range `[0, encodedLength)` and a code value from `1` through `255`. The encoder
may retain `codeIndex == encodedLength` as the end sentinel after a final full
254-byte block; the existing `endedWithFullBlock` path must skip its final code
write in that case. Never call `setUint8` with that sentinel offset. The output
bytes and public errors remain byte-for-byte equivalent to the existing
encoder.

For field validation, capture `Object.defineProperty` once and call it with its
target-first signature to populate the existing fresh null-prototype result
record. Do not dynamically read `Object.defineProperty` or bind the target as a
method receiver. Define each copied field as an own data property with
`writable: true`, `enumerable: true`, and `configurable: true`, matching the
current assignment semantics. Continue to copy only descriptor values from the
fixed internal allowlist and preserve the current rejection order and error
category for proxies, inherited records, unknown string or symbol keys,
accessors, and missing required fields. Do not expose the internal record or
change the exported API.

Qualification must compare public COBS output to independent exact expected
bytes for empty input; all-zero and all-nonzero runs of lengths 253, 254, 255,
and 508; and mixed zero/nonzero transitions around those run boundaries. For
all-nonzero runs, assert the exact code-byte sequence and every payload byte:
253 bytes start with `0xFE`; 254 bytes are exactly `0xFF` followed by 254 data
bytes; 255 bytes are `0xFF`, 254 data bytes, `0x02`, and the last data byte;
508 bytes are two `0xFF` blocks, each followed by 254 data bytes, with no
trailing empty code byte. These cases exercise the reserved-slot and final
full-block sentinel behavior. Include configured-cap acceptance and rejection
cases; round-trip agreement alone is insufficient.
Retain the existing BVM09 and independent finite COBS tests. An isolated
off-by-one code-slot mutant must fail a named expected-byte assertion. Public
encoding tests must continue to verify accepted field values and output bytes;
focused internal-record tests must verify null prototype and all three data
property flags. Preserve public tests for proxy traps remaining uncalled and
for unknown, symbol, inherited, and accessor fields being rejected. A named
field-copy/descriptor mutant must fail its expected public result or focused
record assertion. The analyzer's existing unsafe dynamic-key negative controls
must still report CWE-1321.

At implementation head
`9eda37653e9c68ba68c7a5a4a6770e9c18567714`, the actual strict analyzer
inspected the seven TypeScript files under `src/` and reported zero detected
weaknesses and zero undeclared capabilities. This is the analyzer result for
those enumerated files and current rules only. Keep the capability manifest
byte-identical. Do not describe this result as a universal CWE finding,
exclusion, discharge, proof, or package-wide security result. Tests, mutation
receipts, source coverage, and analyzer output must be regenerated for the
exact implementation source; the previously qualified pre-cleanup evidence
does not qualify a changed source tree.

## Later slice (03b)

03b is a separate review after 03a and server integration. It may add bounded
capability reporting, bytecode-module validation/building, PROGRAM_BEGIN/CHUNK/
END and RUN requests, lifecycle cleanup, and a small language-native facade.
Those features need their own API, transport, error, and coverage cases; 03a
must not be described as a complete Board VM SDK.
