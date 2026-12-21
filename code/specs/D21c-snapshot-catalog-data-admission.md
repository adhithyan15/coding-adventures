# D21c — Strict snapshot-operation catalog DATA admission

Work item #22031, stacked on independently reviewed D21b. Commit before code,
shared catalog/schema or package metadata. This is a pure DATA receiver in the
planned TypeScript capability-ts-generator package, not generation, a grant,
issuer/guard, host adapter, runtime check or release qualification. D21a's other
profiles and proposed arg targets remain unavailable. F8 and existing schema-v1
semantics stay unchanged. No registry/key/account or Rust/native execution.

## 1. Shared catalog format

Add D21a's planned `code/specs/schemas/capability_operations.v1.json` and its
closed Draft2020-12 schema `capability_operations.schema.json`. Exact root keys:
`schema` = `capability-operations-v1`, integer `version` =1, and `profiles`, an
array of exactly one profile. Exact profile keys/values:

| Key | Admitted data |
| --- | --- |
| id | `single-snapshot-read-v1` |
| category / action | `fs` / `read` |
| methods | ordered exact `["read","close"]` |
| target_form | `single-resource-label-v1` |
| semantics | `snapshot-sequential-reservation-v1` |
| ceilings | exact keys `read_bytes`, `reserved_bytes`, `read_attempts` |

Ceilings are positive true integers, respectively at most 65,536 / 8,388,608 /
4,096; `read_bytes <= reserved_bytes`. The checked-in catalog uses those upper
bounds. Lower positive ceilings satisfying the relation are admitted DATA;
changing reviewed catalog bytes still changes the trusted generator input and
requires future identity/policy checks. The parser never authorizes that change.
No custom method, unsupported profile or arbitrary semantics string is accepted.
The JSON Schema describes this same closed shape and numeric bounds; the pure
receiver additionally enforces the cross-field relation, which is stated in
the schema description rather than pretending standard JSON Schema expresses it.

## 2. Requirement projection is a subset of existing schema v1

Public APIs take explicit byte arguments only: `decodeOperationCatalog(bytes)`
and `admitReadRequirement(manifestBytes, catalogBytes)`. No filesystem, provider,
parser/limit callback, default backend or resource opens. A new empty-capability
manifest describes the generator package itself as pure computation.

The manifest root requires exactly `version`, `package`, `capabilities` and
`justification`, with optional `$schema` and `banned_construct_exceptions` only.
Version is integer 1. Package follows the existing shared language/name pattern,
with at most 128 ASCII characters. Justifications are well-formed Unicode strings
of 10..1024 Unicode code points. Optional `$schema` must exactly equal the current
shared required_capabilities.schema.json URL; optional exceptions must be an
empty array. Empty requirements, any exception, extra field or broader action
are explicitly unsupported by this read-requirement projection; this does not
make them invalid under the broader shared manifest schema.

Capabilities is exactly one object with `category`, `action`, `target`,
`justification`; category/action must be fs/read. The concrete target is a
single ASCII resource label matching `[a-z][a-z0-9_-]{0,63}` (for example input).
That is a strict portable single-component subset of the existing target string
syntax, not a new reserved target interpretation. Absolute/multi-component/
glob/arg:/URL/parent/sibling selection strings refuse. Target admission is DATA;
a trusted future binding must still prove the actual selected resource and
program scope and cannot substitute arbitrary native paths. Profile choice is
fixed here, not supplied through a caller-defined operation mapping.

Return deeply frozen owned projections, with stable canonical JSON strings
(sorted ASCII schema keys, compact standard string escaping, no normalization,
LF) preserving admitted manifest/catalog data. Both carry `authorization` and
`eligibility` equal to `not-evaluated`. No source digest or canonical text is
presented as authenticated origin. Error code/message is fixed for input/JSON,
catalog or manifest refusal and never includes caller text, paths or errors.

## 3. Strict bounded JSON and input ownership

Both documents are nonempty genuine same-realm Uint8Array views over ordinary
ArrayBuffer, at most 16,384 bytes, copied after size admission. Shared buffers,
views with nonstandard direct prototypes, proxies/foreign objects and detached/empty data refuse. Use the native typed-array element-kind getter (exactly Uint8Array) before
view length/buffer observations without caller property/iteration hooks;
never coerce an arbitrary object. Built-in/intrinsic integrity is a VM assumption,
not established cold-import or kernel isolation evidence.

Before allocation beyond the small admitted copy, apply that byte bound. Parse
UTF-8 strictly with BOM retained (and consequently rejected as non-JSON). Admit
standard JSON whitespace; reject duplicate keys including escaped equivalents,
trailing text/commas, invalid/truncated syntax/escapes, raw controls, malformed
UTF-8, lone surrogates, non-safe integers, negative zero, fractions/exponents,
NaN/Infinity. Use null-prototype objects. Container nesting is at most 8; scalars
do not add container depth. Count every JSON value and every object key against
a maximum 1,024 nodes, before adding the next value/key. All strings/work are
bounded by input size. Never use JSON.parse as the document trust boundary.

Adapt the established pure recursive Reader approach from warrant-corpus jsonio,
with fixed smaller limits/node accounting and fixed errors; do not import that
module, which also owns filesystem/crypto/process-boundary utilities. Reference
its provenance in source; leave its source and behavior unchanged. No shared
mutable regex cursor, global host replacement or arbitrary execution seam.

## 4. Semantics reserved for the later binding implementation

The catalog semantics tag specifies a finite immutable snapshot, independent
cursor/budgets per delegated handle, copied result bytes and sticky explicit
EOF. Positive short reads are allowed; zero bytes without EOF refuses as Io.
Read reserves the requested bytes and one attempt before delegation; neither is
refunded on short reads/errors/EOF. This is conservative acquisition accounting,
not a promise that a byte quota always permits consuming that many source bytes.

Future binding limits are explicit positive integers within catalog ceilings.
Guard/resource/profile checks precede closed state, request integer/per-read
bounds, single-flight Busy check, remaining reservations/attempts and debiting.
A valid read after sticky EOF still debits and returns empty EOF without provider
work. A concurrent read/close refuses Busy without delegation or state change.
Close is idempotent once closed; with no read in flight it marks logically closed
before its one cleanup delegation. Cleanup failure reports Io and remains closed;
it is not successful resource cleanup. Read after close refuses without provider
work. Fixed error kinds are InvalidRequest, Denied, Closed, BudgetExceeded, Busy,
Interrupted, Io and Unsupported. Unknown provider returns/errors map to Io without
stringifying caller errors. Async never-resolving provider/deadline enforcement
requires separately observed program orchestration, not a hidden timer capability.

These semantics are named DATA only in this slice. #22033 must specify its exact
issuer/grant protocol, limits wire format, cancellation and implementation checks
before code; this catalog alone cannot prove the later implementation correct.

## 5. Package and acceptance

Use self-contained strict TS configs (no shared-config dependency), explicit
Node built-in test scripts and package-owned compiled output directories, pinned
TypeScript/Node types as dev inputs only, empty runtime dependency tables and
portable BUILD/BUILD_windows recipes. Include README, changelog, required manifest
and lockfile. No new shared build-input boundary is acquired by extending a
parent config. Verify actual package discovery and relevant repo contracts.

Tests cover complete/lowered catalog and requirement positives; exact field/
profile/operation/ceiling/order/type/target refusals; UTF-8, escaped duplicates,
numeric/prototype/surrogate and complete raw-document controls; actual byte/depth/
node boundaries; same-realm input callback/mutation isolation and frozen output.
Measure meaningful focused coverage (at least 95% lines/branches/functions), run
compiler/build/tests, applicable policy/docs/lessons/whitespace and shared-schema
compatibility checks, and independently review the exact completed head. No test
patches imports, globals, env, streams, providers or fixed limits. Candidate-only
policy zero findings is not a global pass or restored CI-S16 enforcement.

Preserve reviewed D21b non-lesson source exactly; the existing discovery lesson
adds the immediately observed failed nonexistent warrant-directory search, with
no implementation/build result claimed. Fresh-main review/free-slot/warehouse
preservation holds remain. Future #22032–#22034 and all complete-effect/origin/
native/browser/runtime/F13 checks remain required, not passed by this data slice.

The new standalone package also changes the portability auditor's exact project
inventory controls. Preserve the auditor and invariant zero-problem assertions;
update only the actual newly classified project/count expectations in its
repository contract test, with a named explanation. The first complete run
failed at the old total 546 versus actual 547; a lesson records this integration
obligation. These counts are test inventories, not security or effect verdicts.

## 6. Standalone delivery after actual D21b merge

Deliver the reviewed catalog DATA slice onto actual main
7669072073d192a960b7f26b2fa8ecd6be8de79a after D21b#22057 merged as
72672be3fdcc75ab6b58819d1a6d103bab4f868a. This copied delivery does not
make the original warehouse53177253d4daf4e82dd165cc025f622ec7b437aa an
ancestor. Preserve and remotely archive both histories after actual merge.
Commit this complete normative spec before tests, source, schema or metadata.

Preserve the reviewed package's fourteen files, catalog/schema and own changelog
byte-for-byte, including the actual native Uint8Array element-kind fix. Keep
version0.1.0, exact dev lock records, empty runtime dependency tables/capabilities,
self-contained compiler configs and portable recipes. Do not include later
warehouse types/binding/registry/generator features or their metadata.

Reproduce only the original portability test's four explained inventory changes
against fresh main. First measure actual baseline inventory and validate the
expected one added standalone project/compiler without changing any auditor
logic, source classification or zero-issue assertions. Preserve every other
line of that test and all main source/config/schema/CI/build-tool behavior.
The original five new lessons remain exact; retain the current discovery lesson
prefix and append only its reviewed eight-line catalog investigation appendix.

Run fresh build/six complete catalog groups/95%library coverage, targeted
TypeScript metadata and shared-taxonomy tests, independent actual schema/catalog
correspondence, scoped policy/Ruff/docs/lessons/whitespace and exact preserved
blob/mode proofs. Original data receiver has no foreign shared-file fixture
reads; those are separately specified later build-input work, not included here.
Require a fresh independent exact-final-head security review before normal push,
attached PR and protected squash auto-merge. Native required gates, actual merge
verification, remote archive reachability and clean OWNED checkout cleanup
remain completion requirements. No catalog admission is capability certification,
runtime adoption, source/CI authenticity, F8 qualification or publication.

Actual standalone delivery observations: six complete Node groups/zero skips,
100%library lines/functions and99.46%branches;28targeted taxonomy/TypeScript
metadata tests pass. The actual shared catalog validates against its schema and
corresponds through the real pure receiver; a changed action refuses. Fresh
inventory becomes547projects/203standalone emitters/203isolated emitters/
559compiler locks with zero issues; the only four count edits equal the original
reviewed test bytes. Four TS paths have zero scoped policy findings; the touched
Python test retains its one unchanged baseline finding. Ruff/docs/3001lessons/
whitespace pass; all24copied blobs and the original normative spec prefix match.

A fresh main-source Go build-tool binary ran only the explicit dry-run metadata
plan: exit0/stderr0,6457discovered packages, exactly this one TypeScript package
affected. No BUILD recipe was executed by that check. This records discovery,
not runtime/toolchain qualification. All existing main schemas/auditor/Go/CI
behavior stays unchanged. Fresh origin/main remains the stated766907baseline.
