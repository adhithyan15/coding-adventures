# BVM13 — C# Board VM protocol foundation

**Status:** proposed implementation contract (spec-first). This document records
required behavior and future verification gates; it does not report an implementation
or a passing build, test, selector, or coverage run.
This is a deterministic, hardware-free BVM01 codec slice. It is not a C#
session client or a Warrant lane implementation, and it makes no claim about
Warrant corpus v1/v2, a device, a transport, or a runtime sandbox.

**Parent work:** issue #20936 under #20869. At base `035882a9ff8e80d61141ffd71aa0ecf2d4d30946`, no C# Board VM protocol package or BVM13 specification exists. The existing authorities are [BVM01](BVM01-board-vm-protocol.md) (wire behavior) and [BVM09](BVM09-board-vm-protocol-conformance-corpus.md) (shared conformance corpus); this proposal does not change either. Their relevant base Git blob IDs are BVM01 `248bd24e80777471a68803f8c560cc4ad58181fc`, BVM09 `814f55a8181457ee0d2391a3b18961015e18fe9a`, fixture `code/fixtures/board-vm/protocol/v1/frames.tsv` `4259da45429fc09e4c62d927fb1b385ed6ee4289`, and oracle `code/fixtures/board-vm/protocol/v1/reference.py` `5e2aec58a30e1e41b5b5ef8de9125007c89e651b`. These are existing baseline inputs, not files introduced by this proposal.

## 1. Package and harness boundary

Create `code/packages/csharp/board-vm-protocol/` with namespace
`CodingAdventures.BoardVmProtocol`, a `net10.0` library, `BUILD`,
`BUILD_windows`, `README.md`, `CHANGELOG.md`, and
`required_capabilities.json`. Match the existing C# package conventions for
nullable reference types, implicit usings, tests excluded from library compile,
and the test-bootstrap dependency. The package is pure in-memory code and has
no runtime capabilities, filesystem, process, clock, or network access.
Do not add unsafe code, native dependencies, or a second protocol package.

The public surface contains immutable frame and payload values, configured
limits, CRC/COBS/ULEB primitives, checked slice readers/writers, the BVM09
Slice 1 payload codecs, and a closed typed protocol exception. It does not
contain session state, negotiation, retry, discovery, transport, serial/BLE/
TCP, device APIs, or runtime constraints. Frame decoding preserves opaque
message tags. It verifies CRC before reporting unsupported frame version or
reserved flags, matching BVM09 precedence. `HELLO_ACK.selected_version` is
preserved as an opaque byte; this codec does not negotiate it.

Tests use the existing C# test-bootstrap TAP/L0 console entrypoint and consume
the canonical fixture in place. Coverage must instrument that actual entry
point, or a separately reviewed adapter proven to invoke the same registered
L0 suite and validate its TAP results. A `dotnet test` invocation that reports
zero discovered tests is not evidence. The same run must retain a nonzero
executed-test count, named TAP outcomes, and a failing exit for an injected
test failure. The injected process witness must validate the complete TAP
disposition: all nine planned rows appear in order, exactly seven expected
rows pass, and only `bvm09-live-corpus` and `injected-failure-witness` fail
with their exact intended diagnostics. Unexpected stderr or a missing corpus
must fail the witness; an arbitrary nonzero exit is insufficient. Bind
original and instrumented production DLL identities, the
matching PDB and source checksums, test-runner and coverage tool versions, and
the exact host/SDK. Coverage includes only the package's production classes;
test-bootstrap and test classes are excluded. The existing C# data-store
tests demonstrate Coverlet MSBuild/test-SDK setup, but that setup does not by
itself prove it instruments the TAP console entrypoint. The package-owned `global.json` pins .NET 10 locally; this target and SDK pin
do not retarget existing C# packages. Do not silently
substitute source-line counting or a fabricated denominator. The package line
coverage target is at least 95%; report branch coverage separately and make
no branch threshold claim unless the actual tool records it.

The package owns its `global.json`, which pins SDK `10.0.404` with roll-forward
disabled. The workflow keeps the existing .NET 9 SDK setup for existing
packages and installs .NET 10 only when this package is selected or the plan
requests a full build. CI downloads the build-plan artifact before selecting
and installing the package-specific SDK, and that installation precedes any
package build. A checked-in standard-library Python selector is the single
decision implementation used by CI and its focused tests. It selects
the plan state for the executing runner's GOOS (`linux`, `darwin`, or
`windows`) from `platform_overrides` when that entry is present; otherwise it
uses the top-level state. `platform_overrides` may be absent or an object; an
explicit null or malformed platform override fails closed instead of falling
back. A forced plan or selected state with
`affected_packages: null` means full build and selects this package. A list
selects it only when it contains the exact package identity; an empty or
unrelated list does not. Missing `affected_packages`, malformed JSON, a
non-object plan or `platform_overrides`, a non-list/non-null value, or any
non-string list member fails closed. Test both directions where a top-level
empty list differs from a platform override. Preserve the selector process
exit status when the workflow appends its output. Route the selector and its
tests, together with the workflow that invokes the selector, as external
package build inputs so changes cannot leave this package on an old SDK
selection or cache key. The package's own hash includes and is verified to
change when its `global.json` SDK pin changes.

The plan's optional `force` field defaults to false; if present it must be a
boolean. A true value requires this package's SDK even when the affected list
is empty. Validate the selected plan state before honoring `force`, so a
malformed state still fails closed.

## 2. Byte slices, bounds, and ownership

Every Slice 1 payload decoder, including `CAPS_REPORT` and `RUN_REPORT` header
decoders, exposes a checked `byte[]`, offset, length, `Limits` overload. It
rejects a null array with typed `INVALID_ARGUMENT` before implicit conversion
to `ReadOnlySpan<byte>`; a null array must not silently become an empty span
and change the error to `input_too_short`. The span-based implementation is
shared by these public overloads. Reject negative coordinates, overflow, or
an extent outside the supplied input before reading or copying. Return a
decoded value and `bytesConsumed` relative to the supplied slice start where
the operation can leave a suffix. Tests include null, a valid value surrounded
by prefix/suffix bytes, an overflowing extent, and a truncated declared-length
field with no body.

For each consuming length-delimited byte/string field, validate both the
configured maximum and actual remaining bytes before copying, decoding, or
allocating. Aggregate collection decoding additionally proves the minimum
wire size for every element fits before reserving collection storage. The
header-only `CAPS_REPORT` and `RUN_REPORT` APIs parse and return their fixed
header and u32 count only: they consume no elements, allocate no collection,
and do not compare count with remaining bytes. A tiny valid header with a
nonzero count and no body is accepted by the header API. Aggregate collection
decoders are outside this slice; any later aggregate decoder must define its
own bounded allocation and missing-element contract in a separately reviewed
specification.

Let configured payload cap be `P`, with `0 <= P <= 65535`. Checked arithmetic
must precede all copies and output allocations. The raw frame maximum is
`N = P + 12`, including a bounded five-byte u32 ULEB spelling; non-minimal
bounded spellings are accepted as BVM09 requires. The maximum wire size is
`N + floor(N / 254) + 2`, including worst-case COBS overhead and delimiter.
Reject oversized raw/wire input before copying or COBS decoding/allocation.
Limits may tighten but never exceed the BVM01 u16 payload ceiling. Encoders
precompute and validate the complete output size, including every ULEB prefix,
fixed field and tail, before copying any input payload bytes. `limit` succeeds;
`limit + 1` fails before payload-sized copy/materialization. Constructor,
string, and byte-value APIs enforce the same configured budget.

Public immutable values own their data. Constructors copy mutable input arrays;
accessors return copies or immutable representations that cannot mutate stored
state; nested arrays and collections follow the same rule. If a public property
returns `ReadOnlyMemory<byte>`, tests use `MemoryMarshal.TryGetArray` to ensure
it cannot expose the backing array, or prove that the returned memory is a
fresh copy whose mutation cannot affect stored state. Mutating a source array
after construction or a returned copy cannot change a prior value or later
encoding. Encoders return fresh arrays. Tests cover aliasing through actual
public constructors, properties, decoder outputs and encode results.

Strings use strict UTF-8 on decode and strict UTF-16 validation on encode.
Malformed UTF-8 is rejected rather than replacement-decoded. Isolated high or
low UTF-16 surrogates are typed errors before output-sized allocation; a valid
supplementary scalar is encoded normally. Literal U+FFFD, U+0000, and ordinary
Unicode are valid unless a field-specific BVM01 rule says otherwise. Lengths
are UTF-8 byte lengths, not UTF-16 code-unit counts. Error messages never
include rejected payload bytes or input strings.

## 3. Wire API and protocol coverage

The API is equivalent in behavior to:

```text
EncodeFrame(Frame, Limits) -> byte[]
DecodeFrame(byte[], offset, length, Limits) -> DecodeResult<Frame>
CRC16(ReadOnlySpan<byte>) -> ushort
COBS encode/decode with delimiter handled at frame boundary
bounded u32 ULEB read/write
payload encode/decode for BVM09 Slice 1 operations
```

Names may follow C# conventions, but all paths share the same bounds and typed
errors. Payload decoders have the required checked array overloads from §2;
their internal span path is not a substitute for the public null-checking
overload. No overload may bypass the checked slice route. Unsigned wire octets
and integers are interpreted without sign extension; every narrowing
conversion is checked. Frame CRC covers the exact raw bytes defined by BVM01;
the final COBS zero delimiter is excluded.

Implement the BVM09 Slice 1 operations: raw frame, wire frame, CRC, ULEB,
COBS, HELLO, HELLO_ACK, capability descriptor, CAPS_REPORT header,
PROGRAM_BEGIN/CHUNK/END, RUN request/report header, STORE_PROGRAM, ERROR,
PING/PONG, and every tagged `Value` form. Frame decoding is payload-opaque:
even for a recognized message tag, it does not decode or reject malformed
inner payload bytes. The corresponding direct payload decoder tests those
bytes separately. Header-only counts retain their specified non-consuming
behavior. Preserve the entire u16 capability
descriptor flags field structurally, including `0x8008` and `0x800b`; this
does not assign meaning to those bits. Continue rejecting reserved frame and
RUN request flag bits where BVM01 says to reject them. Numeric inputs outside
their wire range are typed range errors and must not wrap or be reported as an
unsigned enum token.

## 4. Typed failures and precedence

Expose a closed `ProtocolErrorCode` (or equivalent stable enum) with the BVM09
categories: `input_too_short`, `missing_terminator`, `invalid_cobs`,
`truncated_uleb`, `uleb_overflow`, `payload_length_mismatch`, `bad_crc`,
`unsupported_version:<u8>`, `reserved_flags:<u8>`, `invalid_utf8`,
`trailing_bytes`, `unsupported_value:<u8>`, and `invalid_bool:<u8>`. Add
distinct typed categories for invalid arguments, configured limits, and
out-of-range public values. Preserve exact BVM09 categories on corpus rows.
Errors carry only the stable code and meaningful offset/numeric detail; they
must not retain mutable arrays or payload objects.

For frame decode, preserve the established order: validate envelope and COBS,
check the physical raw minimum, verify CRC, validate v1 version and reserved
flags, then check the declared ULEB payload extent and configured payload cap
before copying and returning opaque payload bytes. CRC precedes declared
extent checks because BVM09's compound-fault `RAW_TRUNCATE_HELLO_08` row has
both a short body and a bad checksum and requires `bad_crc`. Do not parse the
payload according to its message tag. The same compound-fault row is a direct
regression test for this order. For direct payload decoders, validate
configured cap and actual remaining input
before copy/decode; then validate field enum or semantic constraints; then
require exact payload consumption where the operation is a complete payload.
Header-only APIs parse only their header/count and are not aggregate body
decoders. Public encoder null/range checks happen before dereference, scan, or
allocation.

## 5. Shared corpus and independent oracle

Tests read `code/fixtures/board-vm/protocol/v1/frames.tsv` and
`reference.py` directly; they never copy or rewrite expected fixture data.
Run the reference `--check` independently. For every accepted row, compare
the public decoder's fields to the TSV semantic tuple and encode that expected
tuple to the exact input bytes. For accepted non-minimal ULEB rows, compare
the explicitly recorded canonical bytes. For each rejection row, call the
named public decoder and assert the exact stable category and suffix. Do not
let a later encoder rejection make a decoder rejection pass. For accepted
HELLO and PING rows, exercise the corresponding typed payload encoder and
frame its result; replaying the original opaque frame is not encoder coverage.

Pin the fixture's current 150 unique data rows: 149 codec rows plus one
numeric CRC oracle row, 34 successful expectations (33 codec plus that CRC
oracle) and 116 refusals across 17 operations. Derive and assert these counts
from the parsed fixture to catch drift; never treat the numeric CRC row as a
codec round-trip. Also test all 256 CRC input octets against independently
generated expected data (for example, a committed table generated with
Python `binascii.crc_hqx`); do not duplicate the production CRC shift/XOR loop
in the test oracle. Test all 256 `HELLO_ACK.selected_version` values for structural
preservation, the published `123456789 -> 0x29B1` vector, every required
strict prefix, and exact COBS vectors at lengths 253, 254, 255, and 508,
including terminal full-block behavior. The independent expected COBS bytes
must come from the committed Python reference or separate literal oracle, not
the C# encoder.

Add public API witnesses for: nonzero-offset slices and `bytesConsumed`;
checked extent overflow; empty/missing/truncated input; every relevant field
with declared length but no body; cap and cap+1; maximum bounded five-byte
ULEB including non-minimal form; overflow ULEB; malformed UTF-8 and isolated
UTF-16 surrogates; literal U+FFFD, NUL and supplementary Unicode; null and
out-of-range public values; full u16 capability flags; nonzero header counts
without body; exact payload consumption; input/output defensive ownership;
and result arrays that do not alias source arrays. Keep every generated loop
finite and report its precise domain. This is bounded conformance, not fuzzing.

## 6. Source routing, controls, and retained evidence

Extend the existing Go build-tool repository-input consumer registry for
`csharp/board-vm-protocol`. Register the exact C# package source and the
external authorities it consumes: BVM13, BVM01, BVM09, the fixture TSV,
`reference.py`, and any shared source/test-bootstrap input actually read by the
package build or tests. The shared `CodingAdventures.TestBootstrap.csproj`
uses the SDK default `Compile` glob (`**/*.cs`) and explicitly removes only
`tests/**/*.cs` and `cli/**/*.cs`. For the pinned Linux .NET SDK 10.0.404,
the selector contract includes the four observed ASCII suffix forms `.cs`,
`.cS`, `.Cs`, and `.CS`; suffix matching is ASCII case-insensitive. Root-only
`tests` and `cli` removals and SDK `bin` and `obj` exclusions are also
ASCII-case-insensitive. This is a Linux SDK contract to verify against actual
SDK evaluation before implementation acceptance; it makes no native-Windows
or non-ASCII case-folding claim. Its C# input set is therefore a namespace,
not a closed list of the source files present today: a newly added or removed
compilable `.cs` path below that project must select the C# consumer and alter
the C# package hash. The source hash must cover the actual compiled source
namespace while respecting the SDK default output/intermediate and hidden
folder exclusions; do not hash generated `bin/` or `obj/` files as compiled
source. Reject an included source symlink or unstable source inventory
fail-closed. The project file itself remains an exact hashed input, so changes
to its explicit include/remove rules invalidate the package. A safe exported
glob may over-select excluded `.cs` paths for Kiln cache invalidation, but the
live build selector and content hash must follow the compiled-source set.

For the current project and pinned SDK evaluation, exclusions are anchored at
the project root: root `tests/`, `cli/`, `bin/`, and `obj/` are excluded, as
are directories whose names begin with `.` at any depth. A dot-prefixed `.cs`
filename is still included, and nested directories named `tests`, `cli`, `bin`,
or `obj` are included. Keep these distinctions tied to the evaluated project
and SDK defaults rather than applying a repository-wide directory filter.
Bound discovery before sorting or accumulating an unbounded directory: read
directory entries in batches of at most 256, stop at 100,000 entries or 32 MiB
of repository-relative path bytes, and reject any path over 4,096 bytes. Bound
each included source at 8 MiB and the aggregate included source bytes at 128
MiB. Sort only the admitted source inventory before hashing, then verify the
inventory snapshot again after the read. These limits provide finite local
resource bounds; no claim is made here about hostile concurrent filesystem
mutation or behavior on other operating systems.

For every exact external input independently, a real tracked edit must select
the C# package and change its actual package hash; a nearby lookalike must
select neither nor change the hash. A production C# source edit must also
change its own package hash. Exercise the actual live selector, saved-plan
output/reload, and exported Kiln input registry/parser/planner key where those
paths consume the registry. Then execute the actual Kiln C# package target on
a supported runner, retaining the command, TAP results and status; registry
or plan-key coverage alone does not prove that Kiln executes the C# package.
Include a negative test or equivalent proving that a failing TAP result makes
the real Kiln target fail. Keep unrelated language consumers unchanged. C#
tests compare live fixture semantics; routing checks prevent stale cache reuse
and are not codec evidence.

Baseline and every one-change semantic mutant use an isolated source copy and
build/output directory. Before execution, persist commit/blob/mode membership,
source and test hashes, exact mutation diff, SDK/compiler/runner/coverage tool
identities and hashes, environment allowlist, argv/cwd, assembly hashes, and
expected outcome. Preserve the pre-execution manifest, raw stdout/stderr,
exit status, and post-execution assembly hashes. A control counts only when
the real public export reaches the named assertion and fails for the intended
semantic mismatch; compile, launch, timeout, and unrelated test failures do
not count. Mutants include changed CRC parameters/output, bypassed CRC check,
COBS zero/boundary acceptance, malformed UTF-8 acceptance, trailing-byte
acceptance, mutable frame aliasing, and moving input/copy or output guards
after payload-sized allocation. The cap-order control must use public small
limits and show the baseline refuses `limit + 1` before the observed
payload-sized materialization while the moved-guard mutant is detected.

Run all 150 rows and exact finite controls in the fresh package output tree;
retain the actual compiled assembly and matching coverage data. Coverage must
include only this production package's classes, with test/bootstrap classes
excluded and a pre-run class inventory bound to the report. Preserve test
source, package source, fixtures, toolchain, assembly, coverage report/data,
and raw logs outside disposable `bin/obj` cleanup. Report line and branch
denominators separately. Do not claim 95% unless the full production-source
denominator and matching executed assembly are present.

## 7. Explicit exclusions and release boundary

No arbitrary-input fuzzing, PBT claim, Warrant binding/corpus lane, proof,
universal CVE coverage, hardware execution, BLE/TCP/serial transport,
session API, device behavior, authentication, retry behavior, or runtime
constraint is included. No evidence transfers from Rust, Java, Go, or another
language. A later C# session/API slice must be separately specified and
reviewed. If .NET tooling is unavailable in a validation environment, that is an
execution limitation only; it does not authorize a package build hack or an
unverified coverage claim.
