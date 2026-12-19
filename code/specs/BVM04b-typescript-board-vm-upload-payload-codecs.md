# BVM04b addendum — TypeScript PROGRAM payload codec proposal

## Status and scope

This codec-only contract was committed before implementation. The private
candidate source contains typed payload codecs for `PROGRAM_BEGIN`,
`PROGRAM_CHUNK`, and `PROGRAM_END`; no test or runtime result is claimed here.
It does not add a session upload method or dispatch any program operation. The
qualified CAPS contract remains the predecessor and its earlier evidence does
not transfer to this changed source.

BVM02 names the bytecode specification. The module format's four-byte magic is
ASCII `BVM1`, followed by version `0x01`. BVM01 `ProgramBegin.format` is also
`0x01`; neither field is called a BVM2 wire format.

This slice does not parse, construct, validate, or execute a BVM1 module; compute
or verify its CRC; inspect CAPS descriptors; upload, retry, run, store, stop, or
reset a program; or make session-lifecycle, hardware, or server-compatibility
claims. `programCrc32` is an opaque u32 payload field here. BVM04b's
pre-dispatch module and capability checks remain prerequisites for a later
session operation. In particular, a raw `Uint8Array` codec is not a validated
module type.

## Typed payloads

The proposed payload API adds `ProgramBegin`, `ProgramChunk`, and `ProgramEnd`
records and matching encode/decode functions in the existing payload module.
The names below describe fields; existing package naming conventions may choose
camel-case variants without changing wire bytes.

`ProgramBegin` is exactly eleven bytes:

```
programId: u16 little-endian
format: u8, exactly 0x01
totalLen: u32 little-endian
programCrc32: u32 little-endian
```

The encoder rejects any format other than `0x01` with the package's typed
`UnsupportedValue` error. The decoder preserves structural decode errors and
also rejects `0x02` as `UnsupportedValue(2)`. It does not infer that the bytes
following the declaration are a valid module or that the CRC matches them.

`ProgramChunk` contains `programId: u16`, `offset: u32`, and a byte array encoded
as canonical shortest ULEB128 length followed by exactly that many bytes. Its
payload size is `6 + ULEB_bytes(byteLength) + byteLength`. An empty byte array
is structurally valid. This is a payload codec rule only; it does not authorize
sending an empty chunk as part of a session upload.

`ProgramEnd` is exactly `programId: u16`. All three decoders reject trailing
bytes and return the package's typed `InputTooShort`, `TruncatedUleb`,
`UnsupportedValue`, or `TrailingBytes` errors at the corresponding boundary.

`programId` accepts the complete u16 domain, including `0` and `0xffff`; BVM01
does not reserve those values for a program ID. `totalLen`, `offset`, and
`programCrc32` accept the complete u32 domain. Outer frame request-ID rules are
outside these payload functions.

## Bounds and byte ownership

Every encoder and decoder uses the existing frame-payload limit validation and
never allocates a payload or decoded byte array larger than the caller's
`maxFramePayload` (default 4096, protocol maximum 65535). Before copying an
untrusted chunk, validate it as an allowed Uint8Array, obtain its intrinsic
byte length, and check the exact encoded size with checked arithmetic. Do not
call caller-overridable `map`, `slice`, iterators, species, indexed getters, or
custom conversion hooks. The encoder emits bytes owned by the returned payload;
the decoder returns an owned byte array that does not alias its input.

Encoders use the shortest ULEB128 length. Decoders accept bounded, valid
nonminimal ULEB spellings where BVM01 permits them, then require exact payload
consumption. A literal `81 00` length spelling for a one-byte chunk is accepted
and decodes to the same value as canonical `01`; re-encoding that value emits
`01`. Truncated or overflowing ULEB values retain their typed decode error.

For a payload ceiling `M`, the maximum chunk byte count is the greatest `n`
whose encoded payload size `6 + ULEB_bytes(n) + n` is at most `M`. If even the
empty chunk payload does not fit (`M < 7`), there is no fitting chunk. The
finite oracle includes:

| M | Maximum chunk bytes |
|---:|---:|
| 7 | 0 |
| 8 | 1 |
| 127 | 120 |
| 128 | 121 |
| 133 | 126 |
| 134 | 127 |
| 135 | 127 |
| 136 | 128 |
| 4096 | 4088 |
| 16391 | 16383 |
| 16392 | 16383 |
| 16393 | 16384 |
| 65535 | 65526 |

This helper is a pure bounded sizing rule. It does not allocate a chunk or
sequence requests.

## Corpus and independent oracles

Tests consume all eleven existing BVM09 `program_begin`, `program_chunk`, and
`program_end` rows from
`code/fixtures/board-vm/protocol/v1/frames.tsv`, without changing the corpus:

- `PROGRAM_BEGIN_V1`, `PROGRAM_BEGIN_TRUNCATED`,
  `PROGRAM_BEGIN_UNSUPPORTED_FORMAT`, `PROGRAM_BEGIN_TRAILING`;
- `PROGRAM_CHUNK_V1`, `PROGRAM_CHUNK_TRUNCATED`,
  `PROGRAM_CHUNK_TRUNCATED_LENGTH`, `PROGRAM_CHUNK_TRAILING`;
- `PROGRAM_END_V1`, `PROGRAM_END_TRUNCATED`, `PROGRAM_END_TRAILING`.

For each accepted row, construct the expected typed record independently,
compare semantic fields, and encode that expected record to require byte-for-
byte equality with the TSV input. For each rejected row, assert the precise
package error class/code, not merely that decoding threw. Keep fixture-reading
corpus tests separate from source-mutant tests because isolated mutant copies
contain package files but do not include external fixtures. Preserve all other
BVM09 rows and consumers unchanged.

Add inline literal tests for program IDs `0`, `1`, `0x7fff`, `0xffff`; u32
fields at `0`, `1`, `0x7fffffff`, and `0xffffffff`; zero- and one-byte chunks;
ULEB boundaries 127/128 and 16383/16384; the maximum standalone 65535-byte
payload; the valid nonminimal `81 00` input; exact-cap and one-byte-over-cap
payloads; proxy/getter/hook refusals; and output/input ownership after caller
mutation. Use a test-side independent expected-size calculation, not the
production helper, for the boundary table. A fixed illustrative declaration
for ID `0x1234`, format 1, length 36, and CRC `0xBAD6949E` has literal BEGIN
payload `34 12 01 24 00 00 00 9E 94 D6 BA`; a CHUNK at offset zero begins
`34 12 00 00 00 00`, followed by its canonical length and literal bytes; END
is `34 12`. These are payload examples only, not a module-validation or CRC
oracle.

Compiled negative controls must each mutate one production guard and fail one
named exact test at the intended assertion: accepting format 2 must fail
`PROGRAM_BEGIN_UNSUPPORTED_FORMAT`; ignoring trailing data must fail a named
BEGIN/CHUNK/END trailing-row assertion; omitting the chunk payload bound must
fail the exact-cap/one-over-cap test; and returning an aliased chunk must fail
the owned-copy mutation test. A compiler, import, fixture-path, or unrelated
transport failure is not an accepted control result.

## Later operation prerequisites

A later `BoardVmSession.uploadProgram` design must add, before dispatch, a
package-owned BVM1 structural validator or a real validated-module type whose
constructor validates BVM02, plus successful CAPS snapshot checks for
`program.ram_exec` and `maxProgramBytes`. It must separately specify upload
request ownership across awaits, deadline/cancellation and close behavior,
correlated upload ERROR fatality, no-retry behavior, request-ID lifetime, and
exact BEGIN/CHUNK/END response identities. This payload-codec slice claims none
of those behaviors and does not complete BVM04b or BVMS-03b.
