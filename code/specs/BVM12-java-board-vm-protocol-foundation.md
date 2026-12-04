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
capability requirement. Frame structural decoding preserves opaque message tags
and version bytes as BVM01 specifies; negotiation, command direction, request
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
configured input budget before reading. It must not allocate from an untrusted
length/count until it has checked the value against both the applicable
protocol limit and available input. Collection counts are also bounded by the
minimum one-byte encoding per element. Arithmetic for `offset + length`, frame
sizes, COBS expansion, and encoded allocation sizes is checked before addition
or allocation. The maximum v1 payload representable by the BVM01
`max_frame_payload: u16` field is 65,535 bytes; a configured client limit may be
lower, never higher. The codec checks this limit before payload allocation.

The immutable public `Frame` and payload values own their bytes. Byte-array
constructor inputs are copied, and byte-array accessors return copies. Nested
byte arrays and lists receive the same treatment. Mutating an input after
construction or an array returned by an accessor cannot change a previously
constructed value or later encoding. Encoders return a fresh array. No API
retains caller-owned mutable arrays.

String decoding uses a UTF-8 decoder configured to report malformed and
unmappable input. Replacement characters are not accepted as repair. Strings
are encoded as UTF-8 bytes with BVM01 ULEB byte length and no trailing NUL
terminator. A NUL inside a string is not rejected unless a specific BVM01 field
rule says otherwise. Error descriptions do not embed the rejected payload or
raw byte contents.

## 3. Codec contract

The package provides a small stateless codec surface equivalent to:

- `encodeFrame(Frame, Limits) -> byte[]`
- `decodeFrame(byte[], offset, length, Limits) -> Frame`
- bounded ULEB128 read/write for BVM01 unsigned lengths
- CRC-16/CCITT-FALSE over the exact raw frame bytes
- COBS block encode/decode, with the frame delimiter handled at the frame
  boundary
- payload encode/decode for the BVM09 Slice 1 operations

Names may follow repository Java style, but the public contract and behavior
must remain equivalent. The frame wire form is exactly BVM01:

```
wire = COBS(raw_frame || crc16_le) || 0x00
raw_frame = version:u8 || flags:u8 || message_type:u8 || request_id:u16_le
            || payload_len:ULEB128 || payload[payload_len]
crc16_le = CRC-16/CCITT-FALSE(raw_frame)
```

The codec validates exact payload consumption and rejects trailing bytes at a
payload decoder boundary. It rejects malformed COBS blocks, zero bytes within
the encoded block, missing delimiters, truncated/overflowing ULEB, payload
length mismatch, bad CRC, reserved flag bits, invalid UTF-8, invalid boolean
values, unsupported payload enum/tag values, and values outside their declared
wire ranges using the stable BVM09 categories where applicable.

ULEB128 is bounded to the widths required by the field being decoded. A
non-minimal but bounded encoding that BVM09 records as accepted remains
accepted; its canonical re-encoding is the minimal form recorded by that
corpus. The Java codec must not invent a canonicality rejection that differs
from the existing corpus. CRC is CRC-16/CCITT-FALSE (poly `0x1021`, initial
`0xffff`, MSB first, no reflection, no final xor), serialized little-endian.
COBS is checked for all-zero, zero-containing, truncated, and boundary blocks
specified by BVM09. The final zero delimiter is not covered by CRC.

The first package slice implements the BVM09 Slice 1 boundaries: frame, raw
frame, CRC, ULEB payload length, COBS, HELLO, HELLO_ACK, capability descriptor
and CAPS_REPORT header, PROGRAM_BEGIN/CHUNK/END, RUN request/report header,
STORE_PROGRAM, ERROR, PING/PONG, and all nine `Value` variants. It preserves
opaque frame message tags and structural version values. It does not implement
higher-level HELLO negotiation or session behavior. BVM01's explicit
negotiation rule that a host accepts only an offered and implemented version
belongs to the later Java client layer.

For `RunReport.return_count`, prove the count fits a Java index, does not exceed
the remaining number of encoded bytes, and is within `Limits` before reserving
or growing a collection. Failures map to the typed malformed-response category;
no count alone may drive an unbounded allocation. For all other collection
counts, use equivalent minimum-encoded-size and configured-limit checks.

## 4. Typed errors

A public `ProtocolException` carries a stable enum/code and the offending byte
offset when meaningful. The closed error set covers the BVM09 names:
`input_too_short`, `missing_terminator`, `invalid_cobs`, `truncated_uleb`,
`uleb_overflow`, `payload_length_mismatch`, `bad_crc`,
`unsupported_version:<u8>`, `reserved_flags:<u8>`, `invalid_utf8`,
`trailing_bytes`, `unsupported_value:<u8>`, and `invalid_bool:<u8>`. Additional
Java-only argument, limit, and range errors may be distinct typed categories;
they must not replace a more specific BVM09 category for a corpus row.

The exception has an explicit `serialVersionUID` and stores only simple
serializable diagnostic fields (for example enum, offset, and numeric detail).
It does not retain mutable arrays or payload data. Tests assert the typed
category and relevant detail, not just that an arbitrary exception was thrown.

## 5. Shared conformance and independent checks

The Java consumer reads the live `frames.tsv` from the repository path and
executes every accepted and rejected row at the named public operation. Add
exact repository-input registrations for `BVM12`, BVM01, BVM09, `frames.tsv`,
`reference.py`, and the Java consumer, using the existing Go build-tool routing
mechanism. A focused build-tool test must prove that each routed fixture/spec
edit selects `java/board-vm-protocol` and a nearby lookalike does not. This is
source-selection and stale-test prevention; it is not codec conformance evidence
by itself. For
accepted rows it compares decoded fields to the TSV semantic tuple and
independently encodes those fields back to the exact input bytes. For rows with
canonical non-minimal ULEB spelling it compares the canonical bytes named by
the corpus. For rejected rows it requires the exact stable error category and,
where specified, its value suffix. It also runs the fixture's Python
`reference.py --check` as a separate oracle check; the Java build must not
rewrite fixture files.

The corpus-driven run is bounded by the finite checked-in row set. In addition,
Java tests enumerate all 256 octet values through the public CRC export against
an independent CRC-16/CCITT-FALSE reference, and all 256 structural
`HELLO_ACK.selected_version` byte values to confirm that the payload decoder
preserves `u8` values without pretending to negotiate them. The implementation
must exhaust every strict prefix required by BVM09 for the valid HELLO/PING
wire and raw frames, and the finite BVM09 ULEB, COBS, length, malformed-payload,
boolean, enum, and trailing-byte cases. This is bounded conformance evidence,
not arbitrary-input testing or fuzzing.

Named source-bound controls must run the real production export and fail at the
relevant semantic assertion, not at compilation, launch, or a generic test
failure. At minimum, isolated one-change production mutants cover: a changed
CRC polynomial/initialization or output bit; bypassed CRC verification; a
COBS boundary/zero validation bypass; accepting malformed UTF-8; removing an
exact payload-consumption check; and mutable-array aliasing in frame
construction or access. Each control records its exact mutation, source/tool
identity, command, stdout, stderr, and exit status before it is interpreted.
A mutation is rejected only when the named corpus/test assertion catches the
intended behavior change. Controls do not execute a fake codec or compare only
the oracle against itself.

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
(0.8.14) if available through the normal Java build, and report actual
production-library line and branch coverage from the executed report. Set a
95% production-library line-coverage target for this bounded codec slice, with
an explicit threshold and source denominator. Cover branches where meaningful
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
