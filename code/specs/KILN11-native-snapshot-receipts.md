# KILN11 — Native snapshot audit receipts

## Scope and prerequisites

Add an opt-in, bounded fixture profile that associates a native success
receipt with producer-owned frozen inputs, staged executables, effective
commands, sealed configuration and transferred test inputs. The association
is an audit assertion by the trusted native producer, not an authenticated
observation or an action key.

Implementation depends on verified integration of
[KILN08](KILN08-verified-output-cas.md), preserving its retained original
products, injected output sink and publication order. This specification
does not activate the Python declared-package application or change its
`kiln-pilot-products/2` contract. A separately reviewed consumer contract must
precede any such adoption. No real SDK/package pilot adoption is claimed.

Preserve [KILN02](KILN02-key-encoding.md) schema 1, all legacy/traced vectors
and the standalone action-key API. The snapshot identity below uses ordinary
content SHA-256, not `actionkey.Key`. An executable digest is not a managed
archive digest, host check output or producer action key. Any future new tool
tag requires KILN02's specified schema evolution. Native key semantics,
cache/restore/skip policy, site replay, Warrant and release approval remain
separate work.

## Explicit command and compatibility boundary

Extend native `kiln build --check` with `--receipt-version 1|2`. Omission and
explicit `1` preserve the exact v1 receipt and existing admission/execution
behavior. Unsupported, malformed or repeated version selections refuse; a
requested v2 never retries v1, falls back to a different executor, or selects
an alternative output adapter. Unsupported native hosts retain their refusal.

The v2 schema is `kiln.native-run.v2`. Its exact top-level field order is:
`schema`, `package`, `target`, `build_steps`, `test_steps`, `tools`, `outputs`,
`snapshot`, `snapshot_sha256`. The first seven fields retain v1's meanings,
row schemas and ordering, with only the schema string changed. `snapshot` is
the object below; `snapshot_sha256` is its canonical standalone identity.
No raw source, argv, environment, configuration or absolute host path is
published. Logical input/output/tool names and byte identities are metadata;
their hashes are not a secrecy guarantee.

## Canonical bytes and byte identities

All objects are closed and emit keys in the orders defined here. Strings
must be valid UTF-8. Encoding uses compact JSON, no BOM or insignificant
spaces, and one final LF for each standalone document. Integers use ordinary
nonnegative decimal digits, without leading zeroes except `0`. Arrays are
always arrays, including `[]`; null, omitted fields, floating-point values
and alternate spellings are not accepted.

String encoding preserves UTF-8 without Unicode normalization. Escape quote
and backslash as `\"` and `\\`; use `\b`, `\f`, `\n`, `\r`, `\t` for those
control characters, and lowercase `\u00xx` for other U+0000–U+001F values.
Encode U+2028 and U+2029 as `\u2028` and `\u2029`. Do not escape `/`, `<`,
`>` or `&`; other valid non-ASCII characters remain UTF-8. Existing native
text/path admission still applies and may refuse strings encoding permits.

A byte identity is exactly `{size, sha256}` in that order: byte length and
64 lowercase hexadecimal digits of SHA-256 of those exact bytes. The record's
typed field names distinguish roles; introduce no new hash algorithm,
generic framing framework or configurable hash provider.

`snapshot_sha256` hashes the canonical standalone snapshot document,
including its final LF. When nested in the receipt, the same snapshot object
has no interior trailing LF. The receipt itself has exactly one final LF.
Config identities hash the exact retained sealed configuration bytes. Cwd
identities hash the exact absolute workspace path's UTF-8 bytes, without LF.
Effective argv identities hash a standalone canonical JSON array containing
`[step.Name] + step.Argv`, including its final LF. Config identity does not
replace argv identity: the sealed config contains no invocation argv.

## Closed expanded-plan projection

The plan byte identity uses this explicit projection, not automatic encoding
of an arbitrary future Go struct. Top-level fields, in exact order, are:

| Field | Exact value or shape |
|---|---|
| `schema` | integer `1` |
| `status` | `unresolved-structural` |
| `package` | admitted package-relative root, including `.` when applicable |
| `target` | admitted target identifier |
| `inputs` | resolved, strictly bytewise-sorted unique build source paths |
| `outputs` | strictly bytewise-sorted unique declared output paths |
| `tools` | strictly bytewise-sorted unique declared tool names |
| `phases` | exactly build then test, with the shapes below |

A phase's exact field order is `name`, `depends_on`, `inputs`, `outputs`,
`steps`. Build has name `build`, dependencies `[]`, inputs equal to top-level
inputs, and outputs equal to top-level outputs. Test has name `test`,
dependencies `[target + ":build"]`, resolved original source inputs equal to
the sorted union of build inputs and resolved test-only inputs, and outputs
`[]`. Build may have no steps; test has at least one. Step and argument order
remain execution order, never sorted. A step has exactly `kind`, `name`,
`argv`, in that order; `argv` contains operands only, excluding `name`.
Kind is `builtin` or `tool`, under KILN05's existing closed admission.

Every array is represented explicitly, including empty operands or build
steps. Apply the canonical rules above and exactly one final LF. The native
projector must use this closed shape and retain a guard against drift in the
current `NativePlan`, `NativePlanPhase` and `NativePlanStep` field sets.
Changed/unsupported projection semantics require a reviewed profile/schema
change; they must not silently enter or disappear from this identity.

## Snapshot schema and relationships

The snapshot's exact field order is `schema`, `profile`, `platform`,
`package`, `target`, `frozen_build`, `expanded_plan`, `source_files`, `runner`,
`tools`, `phases`.

- `schema` is `kiln.native-snapshot.v1`; `profile` is
  `linux-amd64-static-owned-snapshot/1`.
- `platform` has exactly `os`, `arch`, with values `linux`, `amd64`.
- `package` and `target` equal the plan and receipt values.
- `frozen_build` identifies the held raw BUILD bytes, before text
  normalization, even if BUILD is not selected as a source input.
- `expanded_plan` identifies the canonical closed plan projection above.
- `source_files` contains rows `{path, size, sha256}`, in that order,
  strictly sorted and unique by package-relative path. These identify exactly
  the selected original source-byte union, with no unselected file added.
- `runner` is `{size, sha256, mode}`; `tools` contains rows
  `{name, size, sha256, mode}`, sorted uniquely by name. They identify the
  actual staged bytes and verified mode `320` (octal `0500`). Tool names
  equal the plan's complete declared tool set and receipt tool names/digests.
- `phases` is exactly build then test. Each phase has field order `name`,
  `source_inputs`, `product_inputs`, `steps`, as specified next.

`source_inputs` contains sorted unique `{path, mode}` rows. Its paths equal
that plan phase's original source input paths and reference `source_files`.
Their union covers `source_files` exactly. BUILD appears there only when it
is selected; when selected its source size/digest equal `frozen_build`.
Mode is an exact integer from 0 through 4095, taken from the created regular
file descriptor's permission/special-mode bits. Do not substitute repository
executable metadata or assume the requested `0600` survived umask.

Build's `product_inputs` is `[]`. Test's is a sorted unique array of
`{path, size, sha256, mode}` rows. Ignoring the added mode, it equals the
receipt output array exactly and its path set equals the plan's declared
outputs. Those are the original build products actually transferred before
test entry. Empty products and an empty declared set remain valid. Original
source and output paths retain existing collision/ancestor refusal rules.

Each step row has exact field order `index`, `kind`, `name`, `argv`, `cwd`.
A tool row appends `action`, `configuration`, in that order; builtin rows
have neither field. Indices start at zero and are contiguous within each
phase. Kinds/names/order/counts equal the plan; counts equal the receipt's
phase counts. `argv` and `cwd` are byte identities. `action` is exactly `.`;
`configuration` is the actual sealed configuration's byte identity. All
step cwd identities in a nonempty phase must agree. Effective argv arrays
must match their plan steps exactly before their identities are accepted.

The pure encoder receives the closed plan projection and capture values,
validates all these relationships and recomputes plan/argv identities from
the supplied exact values. Supplied file/config/mode facts are not themselves
observations. The native projector independently derives them from the owned
bytes/handles and actual handoff described below. Malformed values, redundant
facts that disagree, missing/extra references and unknown variants refuse.

## Producer capture and resource boundaries

Use a private portable typed validator/encoder and a native application
projector. Do not create a public package or generic proof framework. Pure
logic accepts bounded values/bytes and returns canonical bytes/identity;
it performs no filesystem, environment, process, clock, randomness, stream
or FFI operation. SHA-256 remains pure computation, without a fake resource
interface. Caller-owned values may not mutate during synchronous projection;
the native producer retains owned immutable facts through publication.

The projector obtains raw BUILD and source identities from the exact
`frozenNativeSource` byte slices used by planning/materialization, after
selection settles. Do not reopen original source paths. Record each initial
phase source-file mode using `fstat` on its already-held creation descriptor
after writing and before closing. Require regular type; record actual mode.
This extra observation is v2-specific and must not alter v1 admission.

Use staged runner/tool size/digest and their existing readback, identity,
mode and static-ELF verification. Use exact retained `nativeSealedConfig.Bytes`
and its matching expected SHA. Freeze effective argv and cwd from the same
owned handoff values used for `ApplyBuiltin` or `RunNativeStep`; record all
builtins as well as tool steps. Keep existing executable/config/host checks.
The tool configuration identity covers actual encoded environment and roots,
including PATH, HOME, TMPDIR, locale, SOURCE_DATE_EPOCH, read-only/state roots,
masks and Kiln executable selection. It is not an independent capability
declaration enforcement report.

Collect test product identities from KILN08's retained original products;
record actual initial test-copy modes through their creation descriptors.
Complete that association before test entry. Test mutation/deletion of copies
must not change the recorded identities. Keep only bounded value facts after
workspace cleanup; never reconstruct the snapshot by reopening test copies.

The application explicitly selects existing native adapters. The existing
receipt `io.Writer` and KILN08 output sink are sufficient publication ports.
No filesystem handle or native-path resource authority/interface crosses into
the portable encoder; path strings in plan/argv values remain opaque data.
Declare changed
adapter operations through existing capability metadata where needed; a
manual bridge is not generated enforcement or an OS confinement proof.

## Admission budgets before allocation or execution

V2 preserves KILN05/KILN08 limits: BUILD 1 MiB; at most 4096 selected source
files, 16 MiB each and 256 MiB total; 32 caller tools, 64 MiB per executable
and 256 MiB including runner; 256 total steps; 256 outputs with 256-byte names,
16 MiB each and 64 MiB total. The extra frozen BUILD has its separate existing
BUILD budget when unselected. Config size retains the existing 16 MiB bound.

The v2 fixture profile additionally requires:

- snapshot standalone canonical bytes at most **192 KiB**;
- combined v2 receipt bytes at most **256 KiB**;
- expanded-plan bytes plus all effective-argv document bytes together at
  most **16 MiB**, including every final LF;
- package/source/cwd strings at most 4096 UTF-8 bytes each, target at most
  256 bytes, tool/step names at most 64 bytes;
- each argv operand at most 1 MiB before escaping and at most 65536 effective
  argv strings across the whole run, including step names.

Identity sizes are bounded by their role's actual resource limit. All counts,
sizes, totals and integer additions must be checked before retaining an extra
row or allocating a complete representation. Walk the typed values using
bounded counters; account for exact canonical string escaping (including
U+2028/U+2029), key punctuation, arrays, numeric widths and LFs before whole
JSON encoding. Apply this independently to plan/argv preimages, snapshot and
receipt. A whole `Marshal`/`Encoder` followed by a length check, or an encoder
that internally buffers behind a bounded writer, is insufficient admission.

Before any native child enters, require all fixed facts and a conservative
final-size template to fit. Declared product paths/counts are already known:
use maximum admitted size digit widths, 64-digit digest placeholders and
mode `4095` for their unknown final facts. This preflight must upper-bound
snapshot and combined receipt size, including nested versus standalone LF
handling. Recheck actual canonical lengths before publication. Refuse without
truncation, dropped fields, raised limits or v1 fallback. A valid larger v1
input may refuse this deliberately narrower v2 fixture profile.

## Failure and publication

The selected run still executes every build/test step. After successful
mandatory testing, positive descendant quiescence and successful cleanup,
encode the bounded complete snapshot and v2 receipt privately. Validate final
cross-field relationships and actual bounds. Then use the existing serialized
`commitPublication` decision, deliver retained products through the selected
KILN08 sink if requested, and perform the existing single stdout receipt write.

Capture, budget, input, tool, execution, transfer, test, cancellation,
quiescence or cleanup failure before commit publishes neither payload nor a
success receipt. Postcommit sink/close/short-write/stdout errors retain KILN08's
nonzero failure and bounded partial caller-file semantics; do not retry,
overwrite, roll back caller files or reinterpret a bundle as success. No
extra CAS index, companion snapshot file or receipt transport is introduced.

A v2 test consumer explicitly requests v2 and requires exit zero, one complete
canonical receipt, matching schema/profile/request identities, every invariant
above and the snapshot identity. A consumer that cannot qualify those facts
refuses. Possession of a digest or parsing a JSON object is insufficient.
Any actual product availability check still verifies original bytes through
KILN08. Current v1 Python/products behavior remains unchanged pending its
separate consumer contract.

## Acceptance and qualifications

Tests must exercise the internal portable core with in-memory values and
hand-computed canonical examples, all byte/count/escaping boundaries, exact
limits versus one over, altered identities, unsupported profiles, unknown
variants and every redundant-field/reference relationship. Check preflight
refusal before whole encoding/child entry, including escaping growth. Preserve
v1 byte goldens and existing lifecycle/export negative controls.

Native acceptance includes actual staged static fixture tools, builtin and
tool phases, frozen BUILD both selected and unselected, test-only sources,
literal/changed argv, config/cwd identity changes, actual creation modes under
different umasks, and original product association after test-copy mutation
or deletion. Every failed-test/capture/preflight/quiescence/cleanup/cancel
control verifies no precommit payload or receipt. The strict hosted Linux
fixture lane must run these controls without capability skips and independently
recompute expected capture identities from retained fixture evidence. Local
unsupported sandbox prerequisites are limitations, not replacement unconfined
acceptance. Codec-only tests do not qualify producer-owned association.

Retain the existing hosted sandbox `go test -json` stream for seven days in
an artifact identified by runner OS, workflow run and attempt, including when
the suite or its assertion step fails. A missing stream is an evidence failure.
The retained events must allow a reviewer to check the exact required
`TestSandboxNativeBuildCheck/captured-static-tool` execution and passing
outcome, absence of skips, and `KILN11_CAPTURE_VERIFIED` completion marker.
That marker reports the fixture's independent recomputation from owned facts
held in memory; the stream does not provide complete raw config/cwd/argv
preimages for an external reader to reconstruct those identities. Events may
include fixture diagnostics on failure. This retention adds no separate
raw-strace, configuration, source, product or compiler-archive upload.

The producer statement concerns owned phase-entry facts. It is not an atomic
whole-machine snapshot, continuous file observation, complete intermediate
state/read set, kernel/CPU/identity/clock/randomness closure or independent
proof of actual enforcement. Raw config digests bind this run's random private
paths; no normalization or path-independent/reusable key is claimed. Where
raw config/argv evidence is not retained, a reader cannot independently
reconstruct it from its digest. The trusted producer/caller can lie, replay
facts or misstate expected identities; no truth, authenticity, freshness,
determinism, cache eligibility, Warrant or approval authority follows.

## Caller-owned KILN14 expectations

A future explicitly selected KILN14 audit may compare its captured facts with a caller-owned expected request. The acquisition contract, field provenance, sealing lifecycle, bounds, refusal behavior, and acceptance controls are specified in [KILN15: Native request caller assertions](KILN15-native-request-caller-assertions.md). This cross-reference does not change KILN11 capture, canonical bytes, limits, receipt behavior, or current application selection.
