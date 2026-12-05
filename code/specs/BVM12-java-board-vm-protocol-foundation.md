# BVM12 — Java Board VM protocol foundation

**Status:** implementation contract for the first Java Board VM package slice.
This document specifies a deterministic, hardware-free BVM01 codec package. It
is not a Java session client or a language-lane adoption claim for Warrant
corpus v1 or v2.

**Parent work:** issue #20932, under #20869. The current source tree has no
`code/packages/java/board-vm-protocol` package. BVM00 lists a future
`board-vm-java` host package; BVM04 describes eventual SDK layers. This slice
implements the protocol codec foundation only. Request lifecycle, transport,
retry, timeout, discovery, TCP/BLE/serial I/O, device access, session APIs, and
runtime constraints remain later work (BVMS06 Java).

## 1. Wire authority and package boundary

BVM01 is the wire authority. This package implements its v1 byte encoding and
structural payload decoding; it does not revise BVM01 or infer device dispatch
semantics from a frame codec. BVM09 defines the shared v1 conformance corpus and
its stable row/error grammar. The canonical input is
`code/fixtures/board-vm/protocol/v1/frames.tsv`, with
`reference.py --check` verifying the committed bytes using an independent
Python standard-library implementation. Java tests consume the committed TSV
as-is through production exports. They must not regenerate expected values
from Java production output or copy the fixture into the package.

Use the package name `java/board-vm-protocol` and Java namespace
`com.codingadventures.boardvmprotocol`. Its public surface is limited to
immutable frame/value types, bounded byte readers and writers, CRC/COBS/ULEB
primitives, BVM01 payload codecs covered by BVM09 Slice 1, and typed protocol
errors. It has no transport, process, filesystem, environment, or network
capability requirement. Frame decoding validates the v1 version byte after CRC
verification and preserves opaque message tags. Structural `HELLO_ACK` decoding
preserves its selected-version byte; negotiation, command direction, request
admission, retries, and board state are outside this package.

## 2. Byte and ownership rules

Java `byte` is signed. Every wire octet is interpreted with
`Byte.toUnsignedInt`; narrowing to a byte occurs only after an explicit range
check or a documented low-eight-bit encoding operation. Fixed-width integers
use BVM01 little-endian order. Public integer fields use Java types whose range
matches the wire field, or a wider type plus explicit range validation. A
conversion must never silently sign-extend a wire `u8`, `u16`, or `u32`.

Every decode entry point accepts an explicit byte array and offset/length (or a
bounded immutable slice) and validates null, offset, remaining length, and the
configured input budget before reading. Every consuming length-delimited byte
or string field checks the declared length against both its configured limit
and the actual remaining input before copying, decoding, or allocating. A
truncated declared-length field with no body bytes is a required small witness.
No allocation may be driven by an untrusted length/count until it has been
checked against the applicable protocol limit and available input. Aggregate
collection decoders also prove that the minimum encoding for each element fits
in the remaining input. Header-only count parsing is the only exception: it
consumes no elements, allocates no collection, and returns its consumed offset.
Arithmetic for `offset + length`, frame
sizes, COBS expansion, and encoded allocation sizes is checked before addition
or allocation. The maximum v1 payload representable by the BVM01
`max_frame_payload: u16` field is 65,535 bytes; a configured client limit may be
lower, never higher. For a configured maximum payload `P`, all size arithmetic
is checked before any copy or allocation. The worst-case raw size bound is
`N = P + 12` bytes, allowing a bounded five-byte u32 ULEB spelling, which may be
non-minimal but is not inherently malformed.
The maximum wire bound is `N + floor(N / 254) + 2`, including worst-case COBS
overhead and the delimiter. Reject raw and wire inputs above their respective
bounds before copying, decoding COBS, or allocating output. `Limits` can tighten
these values but cannot relax the absolute payload ceiling. Frame construction and encoding take the active `Limits` (or an equivalent
immutable configured bound) and check it before copying or allocating; no public
constructor may first clone bytes that exceed its configured limit. String encoders validate UTF-16 and encoded UTF-8 byte length
before allocating the final wire array.

The immutable public `Frame` and payload values own their bytes. Byte-array
constructor inputs are copied, and byte-array accessors return copies. Nested
byte arrays and lists receive the same treatment. Mutating an input after
construction or an array returned by an accessor cannot change a previously
constructed value or later encoding. Encoders return a fresh array. No API
retains caller-owned mutable arrays.

String decoding uses a UTF-8 decoder configured to report malformed and
unmappable input. A literal encoded U+FFFD is valid; malformed input that would
otherwise be replaced by U+FFFD is rejected. String encoding validates Java
UTF-16 input with a UTF-8 `CharsetEncoder` configured to report isolated high
or low surrogates before output allocation; a valid supplementary character
is encoded as its normal four-byte UTF-8 sequence. Strings use BVM01 ULEB byte
length and have no trailing NUL terminator. U+0000 inside a string remains
valid unless a specific BVM01 field rule says otherwise. Error descriptions do
not embed the rejected payload or raw byte contents.

## 3. Codec contract

The package provides a small stateless codec surface equivalent to:

- `encodeFrame(Frame, Limits) -> byte[]`
- `decodeFrame(byte[], offset, length, Limits) -> Frame`
- bounded ULEB128 read/write for BVM01 unsigned lengths
- CRC-16/CCITT-FALSE over the exact raw frame bytes
- COBS block encode/decode, with the frame delimiter handled at the frame
  boundary
- payload encode/decode for the BVM09 Slice 1 operations

Each payload decoder also has a checked `(byte[], offset, length, Limits)`
overload; the whole-array convenience overload delegates to it. Slice
validation rejects null arrays, negative coordinates, and overflowing or
out-of-range extents before reading or copying. Header-only `bytesConsumed` is
relative to the supplied slice start and excludes prefix or suffix bytes.

Payload encoders validate their value object and `Limits` before dereferencing
fields. Numeric fields are range-checked against their declared wire width
before enum validation, so negative or too-large values produce the Java typed
range error rather than an unsigned-wrapped enum token. Variable-length output
must fit the configured payload limit before copying input fields.

Names may follow repository Java style, but the public contract and behavior
must remain equivalent. The frame wire form is exactly BVM01:

```
wire = COBS(raw_frame || crc16_le) || 0x00
raw_frame = version:u8 || flags:u8 || message_type:u8 || request_id:u16_le
            || payload_len:ULEB128 || payload[payload_len]
crc16_le = CRC-16/CCITT-FALSE(raw_frame)
```

The codec verifies CRC before validating raw-frame version and flags. A frame
version other than `0x01` is rejected as `unsupported_version:<u8>` (for
example, `unsupported_version:2`); reserved flag bits are also rejected only
after CRC validation. Tests cover an unsupported-version frame with valid CRC
and the same frame with bad CRC, requiring `unsupported_version:2` and
`bad_crc` respectively. Frame message-type bytes remain opaque. A structural `HELLO_ACK`
payload preserves every selected-version byte because negotiation belongs to a
later client layer. These cases are tested separately. Complete payload decoders validate exact payload consumption and reject trailing
bytes. Header-only decoders instead return their consumed offset and leave any
aggregate body to the caller. The codec also rejects malformed COBS blocks,
zero bytes within the encoded
block, missing delimiters, truncated/overflowing ULEB, payload length mismatch,
bad CRC, invalid UTF-8, invalid booleans, unsupported payload enum/tag values,
and values outside declared wire ranges using BVM09 categories where
applicable.

`CapabilityDescriptor.flags` is a structural u16 in this slice. The codec
preserves all 16 bits during decode and encode, including reserved-bit
patterns, without assigning meaning to them or declaring them valid for a
higher-level client. This matches the existing structural Rust codec; semantic
validation remains with the layer that interprets capability descriptors.

ULEB128 is bounded to the widths required by the field being decoded. A
non-minimal bounded encoding is accepted when its decoded value fits the
field and `Limits`; five-byte u32 spellings are not inherently malformed. The
Java codec must preserve each compatibility spelling recorded by BVM09 and must
not invent a canonicality rejection that differs from the existing corpus. Its
canonical re-encoding is the minimal form recorded by the corpus. CRC is CRC-16/CCITT-FALSE (poly `0x1021`, initial
`0xffff`, MSB first, no reflection, no final xor), serialized little-endian.
COBS is checked for all-zero, zero-containing, truncated, and boundary blocks
specified by BVM09. Add exact independent-reference cases using byte `0x01`
repeated 253, 254, 255, and 508 times; the 254-byte terminal run emits `0xff`
without an additional empty block, matching the committed reference
implementation. Store exact expected encoded bytes as test literals from an
independent reference, not from production output.
The final zero delimiter is not covered by CRC.

The first package slice implements the BVM09 Slice 1 boundaries: frame, raw
frame, CRC, ULEB payload length, COBS, HELLO, HELLO_ACK, capability descriptor
and CAPS_REPORT header, PROGRAM_BEGIN/CHUNK/END, RUN request/report header,
STORE_PROGRAM, ERROR, PING/PONG, and all nine `Value` variants. It preserves
opaque message tags and structural `HELLO_ACK.selected_version` values, while
rejecting unsupported frame protocol versions after CRC validation. It does not implement
higher-level HELLO negotiation or session behavior. BVM01's rule that a host
accepts only an offered and implemented version belongs to the later Java
client layer.

The `CAPS_REPORT` and `RUN_REPORT` header decoders only parse their fixed
fields and ULEB count. They do not reserve a collection, compare the count to
remaining bytes, or consume array elements. They return the count and exact
consumed offset so a caller can validate/decode the aggregate separately. A
nonzero count in a minimal header is valid at this layer even when no body bytes
remain; aggregate decoding then reports the missing element. Tiny input
witnesses prove this boundary without permitting count-driven allocation. When
an aggregate decoder is added, it must prove the count fits a Java index, is no
larger than the remaining bytes (each element consumes at least one tag byte),
and is within `Limits` before reserving or growing a collection. Failures map to
the typed malformed-response category. No count alone may drive an unbounded
allocation. For all other collection counts, use equivalent minimum-encoded-size
and configured-limit checks.

## 4. Typed errors

A public `ProtocolException` carries a stable enum/code and the offending byte
offset when meaningful. The closed error set covers the BVM09 names:
`input_too_short`, `missing_terminator`, `invalid_cobs`, `truncated_uleb`,
`uleb_overflow`, `payload_length_mismatch`, `bad_crc`,
`unsupported_version:<u8>`, `reserved_flags:<u8>`, `invalid_utf8`,
`trailing_bytes`, `unsupported_value:<u8>`, and `invalid_bool:<u8>`. Additional
Java-only argument, limit, and range errors may be distinct typed categories;
they must not replace a more specific BVM09 category for a corpus row.
Public encoders reject null value objects and out-of-range numeric fields with
these typed errors before field-specific enum validation or allocation.

The exception has an explicit `serialVersionUID` and stores only simple
serializable diagnostic fields (for example enum, offset, and numeric detail).
It does not retain mutable arrays or payload data. Tests assert the typed
category and relevant detail, not just that an arbitrary exception was thrown.

## 5. Shared conformance and independent checks

The Java consumer reads the live `frames.tsv` from the repository path and
executes every accepted and rejected row at the named public operation. Add
exact repository-input registrations for BVM12, BVM01, BVM09, `frames.tsv`,
`reference.py`, and the Java consumer using the existing Go build-tool routing
mechanism. A focused build-tool test changes each registered external input
(BVM12, BVM01, BVM09, `frames.tsv`, and `reference.py`) independently and proves
that each edit both selects `java/board-vm-protocol` and changes its actual
package hash. A nearby lookalike must do neither. Also prove a real edit to a
Java production source changes its actual package hash. These are stale-test
prevention checks, not codec conformance evidence. For accepted rows, compare decoded fields to the TSV
semantic tuple and independently encode those fields back to the exact input
bytes. For rows with canonical non-minimal ULEB spelling, compare the canonical
bytes named by the corpus. For rejected rows, require the exact stable error category and, where specified,
its value suffix. It also runs the fixture's Python
`reference.py --check` as a separate oracle check; the Java build must not
rewrite fixture files.

At this specification snapshot, `frames.tsv` contains 150 unique data rows: 149
codec rows and one numeric CRC oracle row across 17 operation labels. There are
34 successful rows (33 codec rows plus the numeric CRC row) and 116 rejection
rows. Tests derive totals from the live fixture and reject duplicate IDs. The
numeric CRC row is compared to its expected number; it is not treated as a codec
re-encoding case. The corpus run is bounded by its finite row set. In addition, Java tests
enumerate all 256 octet values through the public CRC export against an
independent CRC-16/CCITT-FALSE reference, and all 256 structural
`HELLO_ACK.selected_version` byte values to confirm preservation without
pretending to negotiate them. Header corpus rows require zero unconsumed bytes,
while separate direct tests prove nonzero counts return a header extent without
checking or allocating the missing array body. Also test declared byte/string
lengths with no body bytes, malformed and valid UTF-16 (isolated surrogate,
U+FFFD, U+0000, supplementary scalar), configured `limit` and `limit + 1`, and
maximum five-byte u32 ULEB input. The implementation must exhaust every strict
prefix required by BVM09 for the valid HELLO/PING wire and raw frames, plus the
finite BVM09 ULEB, COBS, length, malformed-payload, boolean, enum, and
trailing-byte cases. This is bounded conformance evidence,
not arbitrary-input testing or fuzzing.

Named source-bound controls must run the real production export and fail at the
relevant semantic assertion, not at compilation, launch, or a generic test
failure. Before each control executes, retain hashes for its exact source
archive/delta, test sources, compiled class files, executable/tool inputs, and
arguments/context. Compile each control in a unique isolated build directory;
never reuse a baseline build output for a mutant. At minimum, isolated
one-change production mutants cover: a changed
CRC polynomial/initialization or output bit; bypassed CRC verification; a
COBS boundary/zero validation bypass; accepting malformed UTF-8; removing an
exact payload-consumption check; and mutable-array aliasing in frame
construction or access. Each control records its exact mutation, source/tool
identity, command, stdout, stderr, and exit status before it is interpreted.
A size-guard mutant that removes or moves copying/COBS allocation before the
cap must fail a named small-limit control. Exercise configured bounds at
`limit` and `limit + 1` for public input and output paths; the latter must be
refused before copy/allocation, as shown by a test-only allocation observer or
an equivalent deterministic control. A mutation is rejected only when the named
corpus/test assertion catches the intended behavior change. Controls do not execute a fake codec or
compare only the oracle against itself.

The CRC Warrant v2 fixture at
`code/specs/fixtures/board-vm-crc-warrant-v2/` is a separate neutral corpus
artifact. Consuming it does not by itself create a Java v2 runner, native
binding, manifest, lane qualification, or observed-call claim. This slice does
not claim Java adoption of Warrant v1 or v2.

## 6. Java package and verification conventions

The package follows current Java package metadata and test bootstrap:
`build.gradle.kts`, `settings.gradle.kts`, `BUILD`, `BUILD_windows`,
`required_capabilities.json`, `README.md`, and `CHANGELOG.md` (or the repository's
current changelog shard convention). Build output goes under `gradle-build/`;
the root `BUILD` file is reserved by this repository. Both platform BUILD
scripts use the existing `java/test-bootstrap` dependency, bounded Gradle
execution and the shared JVM bootstrap lock where applicable. Do not add a new
test framework or replace the current TAP L0 harness.

The existing Java lane targets Java 21 and uses Gradle; the environment audited
for this specification has a Java 21 runtime but no `javac` or `gradle` on
`PATH`. Implementation qualification therefore requires the repository's
actual Java toolchain/bootstrap and cannot be inferred from this audit. Do not
install dependencies or toolchains as part of this specification stage.

Use the current JaCoCo version already pinned by `java/test-bootstrap`
(0.8.14) if available through the normal Java build. The actual test entrypoint
is the package `JavaExec` task `runTests` that invokes the TAP L0 suite; Gradle
`test` is intentionally disabled and must not be used as the coverage source.
Attach JaCoCo to `runTests`, retain its execution data, bind it to the exact
matching compiled test classes and the entire production class set, and report
the full production-library line and branch coverage. Set a 95% production-library
line-coverage target for this bounded codec slice, with an explicit threshold
and full production source denominator. Cover branches where meaningful
for finite input boundaries; list residual host, I/O, and toolchain-dependent
gaps. Do not inflate coverage with tests that only mirror private branches,
claim 95% branch coverage, or count tests of the test harness as codec coverage.
If current repository metadata or offline tool availability prevents an
accurate JaCoCo run, report the gap and keep the threshold unqualified until a
real supported run is available.

## 7. Security boundaries and gaps

The library processes caller-supplied byte arrays in memory. Relevant weakness
classes include integer conversion/overflow (CWE-190, CWE-704), out-of-bounds
reads/writes (CWE-125/CWE-787), untrusted length/count allocation and
algorithmic cost (CWE-400/CWE-407), malformed input/deserialization
(CWE-20/CWE-502), incompatible value tags (CWE-843), and mutable aliasing or
concurrent caller mutation (CWE-362/CWE-367 assumptions). The package has no
network, filesystem, device, process, authentication, cryptography, or session
surface. These are package boundary notes, not CWE exclusions or a universal
security claim. Tests must state their finite domains and retain gaps such as
unobserved concurrent mutation, JVM/runtime differences, and any unavailable
coverage/reporting tool.

## 8. Deferred work

The next Java session slice may build a BVM01 request/response client and
transport abstractions after this codec package is independently reviewed.
That work must implement offered-version and nonce validation, request
correlation, negotiated payload bounds, deadlines, and transport ownership in
its own contract. TCP, sockets, BLE, hardware, virtual-server sessions,
long-running runtime behavior, fuzzing, and release/CVE claims are not part of
this foundation.
