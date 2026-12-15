# KILN15: Native request caller assertions

Status: scalar identity helpers and a private, unwired caller-owner provider foundation are implemented; live caller acquisition/orchestration, selector, and output activation remain unimplemented. The owner retains bounded caller metadata and does not attest to execution or lifecycle chronology. CLI and output activation require separate review and authorization.

## Purpose and limits

This contract defines how a future explicitly selected KILN14 audit obtains an expected `nativeaction.Request` from caller intent independently of `Prepared`, `Snapshot`, receipts, or `capture.products`. It compares captured facts with intended facts at the existing post-execution boundary before audit publication. It is not a receipt matcher, parser, cache decision, execution proof, or independent observer. Caller and producer projections may share canonical encoding, so identical projection bugs remain possible. A mismatch is a consistency refusal; it does not establish whether execution matched intent before the child ran.

The new acquisition path is gated separately. It does not alter current default execution, stdout, receipt versions, current v1/v2 selection guards, or existing old errors. It grants no host, SDK, site, Warrant, or cache authority. No new public bundle, constructor, loader, generic JSON/hash framework, CLI flag, output transport, or receipt type is introduced.

## Caller owner and states

The implementation shall use a private main-package owner with states Borrowed, InputsSealed, ProductsSealed, Consumed, and Retired. Proposed private coordination signatures are `sealNativeRequestInputs(run *nativePreparedRun) (*nativeRequestAssertion, error)`, `(*nativeRequestAssertion).sealProducts(collected []nativeCollectedOutput, test *nativeWorkspace) error`, and one-shot `takeExpectedForAudit() (nativeaction.Request, error)`. These names define coordination intent, not exported API.

Input sealing occurs after staging/workspace creation and before `prepareNativeCapture` calls `nativecapture.Prepare`. At this time the caller exclusively owns a stable intended plan, frozen inputs, staged runner facts, and actual initial phase creation-mode maps. It must check count headers before bounded metadata projection, then perform full plan admission and KILN14 eligibility before complete encoding buffers or installing a retained assertion. Bounded metadata projection required to call preflight is permitted after those header checks. It installs a complete owned Request atomically or returns nil/error. No partial seal escapes.

After existing successful transfer, which writes initial test copies and records their actual modes, but before the first test step, product sealing validates the entire sorted original collection against intended output paths and those recorded modes. It builds temporary bounded metadata and atomically installs all products; successful zero-output transfer explicitly installs an empty product set and enters ProductsSealed. Any failed, repeated, or out-of-order seal poisons/retires the owner; no partial or reusable assertion is available.

The existing build, test, finish, quiescence, residue, cancellation and cleanup flow remains authoritative. Only after existing successful finish and cleanup, and before `commitPublication`, may a separately authorized future KILN14 branch take the expected Request once and synchronously call `MakeNativeRequestReceipt(prepared.Capture.core, actualProducts, expectedRequest)` once. The owner itself proves none of the cleanup guards. The local expected Request is dropped after that call. No global retention, callback, alias, second Make, old Complete solely to create a bundle, or double stdout emission is permitted. Existing v2 Complete-once behavior remains unchanged.

Copy mutable slices, row containers and intended output paths into the owner. Strings and scalar identities are immutable value assertions under ordinary Go semantics. Inputs must remain exclusively unmodified during sealing/helper calls; this is not a concurrent-mutation defense. Do not retain payload bytes in assertion metadata or reopen files after cleanup. Hash already-owned original bytes. No unsafe aliases. Bound each new metadata slice by admitted row counts. Limits do not imply a Go heap or RSS cap.

## Request field acquisition

Use existing `nativeaction.Request`, `ExpectedSource`, `ExpectedStep`, `ExpectedProduct`, and `nativecapture.Identity`; add no fields. ExpectedStep has no mode. Every Identity has nonnegative int64 Size and exactly 64 lowercase hexadecimal SHA-256 characters. Check ranges before unsigned conversion or summation.

| Request field | Independent caller source and required rule |
|---|---|
| Package, Target | Intended owned NativePlan projected to closed `nativecapture.Plan`. Package is `.` or existing logical path, at most 4096 UTF-8 bytes. Target is existing ASCII identifier, at most 256 bytes. Preserve exact strings. |
| ExpandedPlan | Canonical KILN11 plan document including LF, derived from intended plan via PlanIdentity; never read from Prepared. |
| FrozenBuild | Exact bytes at `run.Frozen.Source.bytes[path.Join(package,"BUILD")]`; must exist, at most 1 MiB. Hash exact bytes without normalization; empty is allowed. |
| Runner, RunnerMode | Existing caller-owned staged `run.Executables.RunnerSize` and `RunnerSHA256` after current staging and Verify. One staged runner object; size >0 and <=64 MiB; mode exactly decimal 320 (0o500). No new open or remeasurement. This is an assertion from existing staging, not proof of host truth. |
| BuildSources, TestSources | Intended phase path lists, frozen bytes for those paths, and corresponding initial phase `creationModes[path]`. Preserve exact positional rows. Each source <=16 MiB; <=4096 unique paths and <=256 MiB unique union. Mode 0..4095 checked before uint32 conversion. Shared path has one content identity and may have distinct phase modes. |
| BuildSteps, TestSteps | Intended phase steps in ordinal order; index `j` <=255; builtin kind; name copy/mkdir/remove/write with existing arity/path rules. Effective argv is `[Name]+Argv`; cwd identity is SHA-256 of exact absolute `workspace.Path` UTF-8 bytes (no LF/normalization), length 1..4096, no NUL. There is no step mode. |
| TestProducts | Only after transfer: original `collected[i].Bytes`, exact path/Size/SHA and `test.creationModes[path]` from initial copy creation. <=256 rows, path <=256 bytes, each <=16 MiB, aggregate <=64 MiB. Verify Size equals original byte length and computed identity agrees with collection Size/SHA. Copy metadata only. Never inspect test-copy contents or derive expected values from `capture.products`. |

Full unchanged `nativecapture.PreflightPlan` must admit the stable intended plan. Its exact requirements include schema 1 and literal status `unresolved-structural`; build then test; build inputs/outputs equal top-level lists; test depends on Target+`:build`, declares no outputs, and has at least one step; build inputs are a subset of test inputs. Path lists are strictly increasing in byte order without duplicates. Logical paths are valid UTF-8, nonempty relative paths without NUL/control, backslash/colon, empty, `.` or `..` components, or `.git` components; package `.` is the sole exception. Source paths are at most 4096 bytes; output paths at most 256. Refuse ancestor collisions within test inputs or outputs and equality/ancestor collision between any output and test input. Target and step identifiers use ASCII letter/underscore first, then letter/underscore/digit/hyphen; step names <=64 bytes.

After full plan preflight, perform a separate early KILN14 eligibility check before encoding buffers: no declared tools and every step builtin. Existing KILN11 tool support remains unchanged. Builtin copy/write have two operands; mkdir/remove one. Path operands follow existing logical-path rules; write's second operand is payload text. Every operand is valid UTF-8 without NUL and <=1 MiB; empty is allowed only where current text/operand rules permit. Total steps across phases <=256; effective argv strings including each name <=65536. Validate raw relationships here; hashes do not prove them.

The unique source union equals the intended test input set because test inputs include build inputs. Require each selected path in frozen storage, without sorting or dropping caller rows. Any selected `BUILD` source must have the same identity as FrozenBuild. Ancestor/collision rules follow full intended plan. Every step in one phase uses that phase's exact workspace path. Hashing staged facts does not prove host truth, provenance, secrecy, freshness or isolation.

## Additive scalar helpers and canonical limits

Propose only these additive internal `nativecapture` helpers:

* `PlanIdentity(plan Plan) (Identity, error)`
* `EffectiveArgvIdentity(name string, operands []string) (Identity, error)`

Each returns only existing scalar Identity: exact canonical byte length including LF and ordinary SHA-256 of those canonical bytes. On refusal return zero Identity and error; retain no raw input. No domain separator, new semantic version, byte/digest bundle, Prepared accessor, or host dependency.

PlanIdentity first performs full unchanged PreflightPlan, including shared encoded-size admission, and supports the full existing KILN11 Plan domain including valid declared tools. It does not establish KILN14 builtin eligibility, stage facts or execution. Forward PreflightPlan errors unchanged; encoding failure returns no identity.

EffectiveArgvIdentity validates locally and in this order: name is existing identifier of 1..64 bytes; `len(operands)+1` <=65536 without overflow; each operand in order is valid UTF-8, has no NUL, and is <=1 MiB; exact canonical array including LF <=16 MiB. Encode `[name]+operands` with existing `writeEffectiveArgv` rules without first allocating an appended complete raw argv slice. It does not validate step kind, builtin arity/path, whole-plan tool membership, phase relationships or shared plan/argv aggregate. Those are caller responsibilities after full plan preflight and KILN14 eligibility. Fixed local error categories are `argv_identity/name`, `/count`, `/text`, `/byte_limit`, and `/overflow` if count arithmetic cannot be represented; diagnostics contain no operand text.

The caller checks shared canonical byte count S exactly as `len(writePlan(plan)) + sum(len(writeEffectiveArgv(step)))` across both phases and in order, each document including LF. Count using existing canonical escaping and checked small-limit arithmetic (`next <= limit-total`) before addition; require S <=16 MiB before any complete canonical plan/argv buffer or raw operand/source/product copy. Bounded metadata projection needed for preflight is permitted after header checks; make no zero-allocation claim. A standalone argv helper enforces its local cap but cannot establish aggregate S.

Canonical encoding is exactly existing KILN11 `encoding.go`: compact UTF-8, existing field order, identity size then sha256, quote/backslash and short control escapes, lowercase control and U+2028/U+2029 escapes, other valid UTF-8 unchanged, no normalization, HTML or slash escaping, canonical decimal integers, explicit arrays, one LF per standalone document. Plan uses the complete closed plan projection, not CLI pretty JSON. Effective argv places name first. Cwd hashes raw absolute bytes, not the array encoding. No generic JSON or identity framework.

## Product transaction and failures

Preserve existing transfer order: collect regular original build outputs under existing bounds; compute collection identity; write each new test copy with `writeNew(...,0o600,true)`; record actual initial creation mode; sort and return retained originals. Seal expected products only after this successful return. Requested 0600 is not the recorded mode.

Compare the complete returned path list to owned intended output paths in exact canonical order; reject missing, extra, duplicate, reordered, or basename-only associations. Check row and byte bounds before hashing. Require size and computed identity to match original bytes and collection metadata. Require an initial mode for each path and mode in 0..4095. Install temporary complete slice only after every check. Empty product set still requires successful transfer and explicit seal. Repeated/out-of-order seal is fixed state refusal and poisons owner. Transfer or later producer `takeProducts` failure invalidates expectation; it cannot reach audit boundary. Producer and expected product metadata have separate ownership despite referring to same originals.

Input errors on future KILN14 selection are admission-stage errors before capture/execution. Product association errors follow output-failure cleanup after build and before tests. Existing preparation, phase, cancellation, quiescence, residue and cleanup precedence remains. No audit publication follows any such error.

## Budgets and publication

Keep all independent limits: canonical Snapshot <=192 KiB and legacy v2 receipt <=256 KiB as enforced by Complete; shared plan/all-argv S <=16 MiB; unique source union <=256 MiB; products <=64 MiB. Late KILN14 Make retains per-phase R <=256 KiB including LF, P <=1 MiB, checked R+P <=1 MiB, and whole new receipt <=256 KiB including LF. There is no aggregate Snapshot-plus-receipt budget. Complete's Snapshot and legacy receipt allocations happen before expected comparison even when KILN14 does not use the returned receipt. Both phase and whole-output preflights precede new key/recipe/output buffers as in Make. Do not claim a process-memory cap.

Future Make mismatch or budget refusal yields no audit bytes or sink delivery. `commitPublication` remains after receipt construction and can still refuse cancellation/deadline. Successful commit, sink delivery and stdout preserve the existing sequence. Old v2 Complete-once behavior, current guards, default errors and publication order remain unchanged.

## Source-to-contract map and acceptance controls

The following source links identify exact contracts and functions to preserve; they do not release changes to those files.

| Contract | Source of truth |
|---|---|
| Request row types, expected-field checks and canonical receipt | [nativeaction/request.go](../programs/go/kiln/internal/nativeaction/request.go): `Request`, `validateExpected`, `MakeNativeRequestReceipt`, owned emitters; [request tests](../programs/go/kiln/internal/nativeaction/request_test.go) and [contract tests](../programs/go/kiln/internal/nativeaction/contract_test.go). |
| Phase recipe and key budgets | [nativeaction/map.go](../programs/go/kiln/internal/nativeaction/map.go): recipe, phase validation, measurement and key projection; [KILN13](KILN13-native-action-mapping.md) and [KILN02](KILN02-key-encoding.md). |
| Plan admission and existing preparation/completion | [nativecapture/capture.go](../programs/go/kiln/internal/nativecapture/capture.go): `PreflightPlan`, `planPreimageSize`, `Prepare`, `Complete`; [types](../programs/go/kiln/internal/nativecapture/types.go). |
| Canonical counting and bytes | [nativecapture/encoding.go](../programs/go/kiln/internal/nativecapture/encoding.go): bounded `measure`/`emit`, `writePlan`, `writeEffectiveArgv` and canonical string encoding. |
| Caller capture projection and actual invocation/product association | [nativecapture_project_linux_amd64.go](../programs/go/kiln/nativecapture_project_linux_amd64.go): `prepareNativeCapture`, `checkInvocation`, `takeProducts`, `finishExecution`. |
| Frozen intended plan and staged preparation | [nativefreeze_linux_amd64.go](../programs/go/kiln/nativefreeze_linux_amd64.go): `prepareFrozenNativePlan`; [nativebuild_linux_amd64.go](../programs/go/kiln/nativebuild_linux_amd64.go): `nativePreparedRun`, staging and `prepareNativeRunVersion`. |
| Initial modes and original product transfer | [nativeworkspace_linux_amd64.go](../programs/go/kiln/nativeworkspace_linux_amd64.go): initial creation-mode recording, `collectOutputs`, `transferNativeOutputs`. |
| Execution, cleanup and publication order | [nativebuild_run_linux_amd64.go](../programs/go/kiln/nativebuild_run_linux_amd64.go): `executePreparedNativeBuild`, `cleanupPreparedNativeRun`, `commitPublication` and sink/stdout sequence. |
| Compatible receipt and producer contracts | [KILN11](KILN11-native-snapshot-receipts.md), [KILN14](KILN14-native-request-audit.md), [KILN13 vectors](KILN13-native-action-mapping-example-vector.json) and [KILN14 vectors](KILN14-native-request-audit-example-vectors.json). |

Acceptance for a future implementation shall reuse existing KILN13 and KILN14 known answers unchanged. Compare new helper outputs to the fixed expected identities; do not regenerate expected data using the implementation under test. In KILN14 vector JSON, intended plan data is `cases[].typed_facts.plan` and independently stated request data is `cases[].caller_request`; expected identity values are `cases[].completed_snapshot.expanded_plan` and `cases[].completed_snapshot.phases[].steps[].argv`. Existing complete receipt evidence is `cases[].receipt_canonical_utf8`, `cases[].receipt_bytes_hex`, `cases[].receipt_size`, and `cases[].receipt_sha256`. Acceptance must check helper identity equivalence to existing canonical documents; shared S boundaries; identifier/text/UTF-8/count refusals; owned input mutation separation; zero/failed/repeated product seals; original-product versus test-copy mutation; wrong captured projection versus independently sealed intent; late Make budget refusal; and unchanged v1/v2 behavior and publication order. These are future acceptance controls, not tests run or new vector generation.

Before committing any normative specs, obtain independent full normative review and root acceptance. Implementation, tests, CLI/output activation and source publication require their respective later review and authorization.
