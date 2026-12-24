# D21l — Exact registry inputs before generated guard fixture builds

Work item #22050 under #22032, prerequisite to #22051. Commit before tests,
Go/model/boundary/projection or Node script changes. Stack on reviewed D21k
ff1ba101ebb6618d1b4a435f7b9b6b1a7aacc501 plus actual main
d484eb12c97efd5d397ac6b9a5239ea7776d7ca3 in normal merge
91a34ccb06c7d402302a3c3a0ec8368ec67ca8b1. Preserve both incoming board-vm
files exactly; they are unrelated to this work. No emitter/guard/consumer is
implemented here. Source-input selection is not runtime permission or origin.

## 1. Nine fixed registry source inputs, one existing consumer

Preserve both D21e catalog/schema inputs. Add the following nine exact paths
for typescript/capability-ts-generator; the inventory below is descriptive.
Use UTF-8 path order for the new boundary row and the full eleven-path Go
selector/fallback/export list (retaining the two original paths' relative order):

- code/packages/typescript/capability-registry/src/bytes.ts
- code/packages/typescript/capability-registry/src/errors.ts
- code/packages/typescript/capability-registry/src/host.ts
- code/packages/typescript/capability-registry/src/index.ts
- code/packages/typescript/capability-registry/src/internal.ts
- code/packages/typescript/capability-registry/package.json
- code/packages/typescript/capability-registry/package-lock.json
- code/packages/typescript/capability-registry/tsconfig.json
- code/packages/typescript/capability-registry/required_capabilities.json

No directory/glob/package wildcard, test source, dist output, external SDK or
other owner input. Return fresh owned input slices. Extend the existing exact
Go consumer matcher/fallback/hash/graph/plan paths, retaining raw-path semantics:
deleted old exact paths still select; near-miss versions/extensions/siblings/
backslashes/directories do not. Preserve discovery/filtering/missing-consumer
refusals and prerequisite expansion without dependents. No new backend/store/
executor, mutable global input list or package-manager dependency.

The original repository-origin row repository-typescript-snapshot-catalog-inputs
must remain byte-equivalent, including its original two inputs/reason. A first
sync attempt appending lane source there refused REPOSITORY_SOURCE_ROLE_INVALID
before writing: repository origin cannot describe language-lane package source.
This explicit refinement precedes the correction and preserves that rule.
Add one separate row typescript-snapshot-registry-fixture-inputs with origin
typescript, the same exact consumer root and existing owner identifier, no
descendant/excluded roots, and exactly the nine cross_package_exact inputs in UTF-8 path order. A second
sync attempt refused the descriptive inventory order before writing; this
refinement preserves the canonical-order requirement. Insert it in stable identifier order without reordering existing rows.
No schema/model exception is added. Keep every other ordered row/input/scope/
language registry/schema exact. Regenerate
all derived projections/counts/pins/cases using the unchanged sync-boundary tool
and prove idempotence; never guess numeric deltas or overwrite current main
with a stale whole-side baseline. Historical narrative digests remain historical.

## 2. Actual fixed trusted compiler fixture, no generated guard yet

Add one explicit generator test plus a fixed owned MJS child driver. Acquire
only the nine literal foreign paths relative to that test location, using
bounded cooperative regular-file reads: final-component no-follow when
available, before/opened/after/selected identity/size/time agreement, one owned
buffer capped65,536+1 per file and a fixed524,288-byte aggregate. Reject empty/
missing/non-file/symlink/oversized/substituted input with fixed diagnostics;
close only owned descriptors and clean only the owned fixture directory.
These checks do not provide atomic ancestor resolution, hostile-source freezing
or a qualified host filesystem adapter. No public path/provider/limit option.

Copy only those source/config/metadata bytes into an owned private fixture.
Validate actual package/own lock/version0.2.0, root/host exports, zero runtime
dependencies, empty required capabilities and exact compiler/type/transitive
dev-lock identities against the generator's own existing lock. The selected
TypeScript compiler is the existing generator's pinned development tool. Its
fixed argv compiles the copied actual registry sources with copied tsconfig,
into that owned tree; no shell, fixed10s timeout/64KiB output cap, no dependency
install or compiler/provider/import/global/host/env/limit replacement.

A fixed child Node driver imports only that freshly compiled five-module graph
and demonstrates existing memory issuer + fresh context registration + exact
read-only verification/read/close, unregistered second context and wrong pair
refusal. Its program/config/input are owned fixed test data, never an arbitrary
supplied-code launcher or untrusted fault-plan loader. Inspect actual emitted
root/host runtime exports and relative module graph; do not call a fake compiler
or substitute a registry copy authored to pass. Preserve private memory/sim
origin and D21j lifecycle; this fixture grants no host resource.

Add this one test to existing npm test/coverage scripts. Preserve generator
package version0.3.0, all core/catalog/JSON/byte/types/binding code and original
tests, compiler config and exact three dev lock identities. Preserve ALL
registry source/tests/metadata/config/BUILD bytes. No generated-runtime artifact
or public emitter API is added. Parent generator coverage does not measure
child registry execution; report that scope honestly. Exclude both compiled
test sources and the fixed source MJS driver from generator-library coverage,
matching the already established registry package convention. Registry unit/pack
coverage remains tied to its separately reviewed measured source/test head.

## 3. Tests first, real boundaries and existing model

Add Go owned-temp controls before source changes. Establish all eleven inputs
before baseline hashing; independently change each same-length inert file,
restore it and assert functional cache equality/difference. Missing/type changes
follow existing fixed hasher behavior; inspect it rather than guessing refusal.
Never mutate real shared files or research hash weaknesses. Verify exact path
selection/filtering/deletion/near misses, fresh slices, exports and no dependent
expansion with actual public helpers.

Update existing D21e corpus input case/model controls coherently or add one
focused case if needed; commit tests before implementation. Retain all unrelated
case bodies and projection policy. Run corpus validate (not-run is not executed),
full relevant Python schema/model/boundary contracts, sync --check and exact
derived-count/digest/projection/source preservation proofs. Do not run actual
native build cases or mark unavailable backends passed.

Use the genuine existing `/workspace/.tools/go/bin/go` version1.26.1 and private development
PowerShell7.7.1 selected only in explicit child PATH/telemetry-off environment.
Run -count=1 focused selection/cache/consumer/export tests, full hasher/graph/
plan/discovery contracts, production build and go vet. Metadata-only CLI may
export selection/plan, never execute BUILD. C#/Swift absence stays unexercised,
not passing. No new SDK acquisition, Rust/native/LLVM/container/private actual
evidence execution or qualified-TCB premise.

Run generator production build/all old+new tests with meaningful coverage,
registry regressions where changed assembly warrants them, taxonomy/portability/
compiler metadata, scoped policy, Ruff/docs/lessons/whitespace and exact owned
delta/lock/unchanged-peer proofs. This input row authenticates neither original
source nor selected program policy. Full source/compiled/dispatch/effect/origin/
CI freshness, closed one-owner bundling, live observation, Warrant and hardware
F13 remain independently blocking under #22032/#21161. No qualification.

Independent exact-head review and a verified private bundle precede further
local work. Restore borrowed physical checkout clean. Active #22047/#22048
failures/conflicts/actual merges first, #22029 next freed main slot; max two
queued PRs, fresh-main integration/checks/review before delivery. Reprioritize
before #22051. No registry/key/account/enrollment/signing/F13 operation.

## Blocked intermediate checkpoint: exact historical narratives

After origin and canonical-order corrections, the unchanged sync tool refused
the old digest in two exact native changelog integration paragraphs. No
projection was written. Keep their historical text/counts/digest unchanged;
#22052 must specify/test/review exact-block narrative recognition without
whole-file exclusions or weakening live pins. Only then normally merge that
reviewed prerequisite, rerun synchronization and full affected checks. The
intermediate D21l branch is explicitly incomplete, not ready or qualified.

## Resumption with the reviewed synchronizer and fresh upstream

Normal merge5cfd644307 imports reviewed #22052 head
b740495161b384f6bfb84e62b6c6079cfd0bdb64; retain both exact discovery lesson
addenda when their append-only paragraphs conflict. Exact historical bytes and
all live pin rules remain as reviewed. Prior sync failures remain failures.

A fresh fetch then observed main9833a1a84cd62ae38151639d39cc4a249e5da049,
which adds32 unrelated C# board protocol/build/CI/SDK-selector paths. Normal
merge579cb8e1027ca5f41d95f0c2dcefcc1b09041c3e retains them. Preserve all
32 upstream blobs/modes exactly except the shared repository_inputs.go, whose
only additional owned differences are the specified exact11-input snapshot
helper/matcher/table description. Prove that delta against actual9833, not
an older whole-side copy. Do not modify upstream main.go, regression tests,
workflow, SDK pins or C# package files.

Run relevant focused root Go metadata/selection/guard tests plus full unchanged
hasher/graphdiff/plan/discovery, production build/vet and dry-run metadata CLI requested with
-language typescript. Do not run new unrelated C# native regression/SDK acquisition
lanes merely to obtain an all-root result. Locally absent C#/Swift remain
unexercised; no passing-native claim. The exact boundary/sync/Node fixture/full
Python checks and independent final-head review still must complete.

## Exact provenance universes for final validation

The D21e two-input catalog consumer is itself reviewed local work, not yet on
main9833. Reconstruct the approved b740 source plus incoming920→9833 Go changes,
then compare only the specified D21l helper/matcher/description extension. Do
not assume the catalog helper already exists on upstream main or classify its
reviewed additions as a new D21l change. The49-row desired boundary minus the
new TypeScript-origin row must equal b740's48 ordered rows, not main's earlier
fixture without D21e. All32 latest incoming blobs are exact9833 except that
shared Go source whose exact combined baseline is proven separately.

Successful corrected synchronization derives49boundaries,73inputs,515scopes,
545build-source authorizations and boundary digest
454a4580a5e7efcb39b8890117f987537e63acde7723f36271f47cf0c6062de4. The
language registry digest remains dd4c5c02625d1ee106222b28fd1c3f44468804e927d153902f6d77e04453928b.
The210-case corpus remains valid/not-run with zero executions/adapter readiness.
These are metadata results, not native conformance or source authentication.

## Closed copied compiler configuration before invocation

The copied tsconfig is one declared input, but must not itself cause additional
undeclared source/config reads or output writes. Before invoking the compiler,
assert the exact current closed JSON profile: compilerOptions targetES2022,
module/moduleResolutionNode16, strict/skipLibCheck/forceConsistentCasingInFileNames/
declaration/noEmitOnError true, outDir dist, rootDir src, lib[ES2022], types[],
and include[src/**/*.ts], with no additional keys. Also require package type
module and existing exact main/types paths. These assertions consume owned
parsed JSON, never caller objects. No extends/plugins/files/JS expansion, host
Node types, parent output/root or wider include may enter the compiler fixture.

Add direct serialized/ordinary data controls before the helper implementation:
the exact profile admits; independently altered output/root/types/include,
extends, plugins, allowJs and files refuse before any subprocess. This private
test helper is not a library config/backend option or a qualified compiler
sandbox; actual reviewed source/import/effect/origin checks remain separate.
Re-run Node build/all fixture tests, scoped policy and final metadata/docs
checks after this refinement. The251-test intermediate result at4cd remains
tied to that head; later code/test evidence must be bound to final identities.

The observed metadata export at4cd exits0 with empty stderr and includes a
full6458-package catalog plus affected build-tool consumers across languages,
even with -language typescript requested. Both Node consumers are affected.
This planner catalog/filter behavior is not an execution/confinement claim;
no package BUILD, C#/Swift/Rust candidate or SDK acquisition ran. Rebuild the
metadata tool at the final reviewed source head before recording final output.


## Current-main integration supersedes the old blocked-history prerequisite

This delivery starts from reviewed guard-format head
`a78df08f2c2e1ba33adc316071abc81323e97997`, on actual memory-registry main
`646773b4a91aa4873310bf5f1478f91882e00c21`. D21i/registration/format shelves
retain their own main-dependency and fresh-review requirements. Current
PR22199/22213 checks, conflicts and actual merges interrupt local work; max two
main PRs. Earlier baseline/priority references above describe the original shelf.

Current main has neither the complete old D21m historical block nor its full
old digest in either native changelog. The unchanged pre-D21m synchronizer
passes its baseline check. The original blocked-checkpoint/resumption paragraphs
are historical: do not import #22052's now-unneeded matcher, exclusions, lint
change or registry/test entry. Preserve the entire current sync source and both
current native histories. Validate the actual desired row with that scanner;
if it refuses, retain the failure and investigate before any projection write.

The current forty-eight ordered boundary rows are exactly the original desired
change's before-image. Add only the original nine-input TypeScript-origin row;
removing it must recover every current ordered field and row. Derive projections
and counts through the unchanged synchronizer, rather than copying old outputs.
Current C#/Swift source-collection fixture inventory repairs stay intact.

Preserve the current catalog fixture's `code/nested/` near-miss path. Retain that
repair while adding the original new registry candidates and expected files;
place the new nested registry near miss under `code/nested/` too. Preserve all
other current fixture inputs; only synchronized expected digests/counts may
change elsewhere. Extend only the reviewed Go snapshot input helper/matcher/
description region, preserving every other current-main Go change verbatim.

Commit this complete original contract and integration refinement before Go/
model/fixture or Node changes. Use a real existing-API selection regression red
before metadata/selector implementation. Run the actual registry compiler fixture
only after its nine foreign inputs have been declared. All twenty registry
package entries, pure generator source, exact development locks, schemas,
capabilities, policy and unrelated CI/main paths remain unchanged.

The fixed copied compiler profile and byte ceilings remain mandatory. Metadata
selection, compiler/test success and declared source paths authenticate neither
source nor policy and activate no generated guard or consumer. Full source/
compiled/import/effect/origin, native/browser confinement, Warrant and hardware
F13 checks remain open; no package is qualified or published.


## Resumed after actual role-DATA delivery

Normal integration `a8b199ade031e7dc316257e4557029f507068a7f` brings actual
role-DATA main `699914957bf00f97a5296a2a5f706653e3f5297d` into committed tests
`18f0fd6165d79835242d6b8e77abeceea4355d84`. All ten incoming entries are exact;
Go selector/tests, synchronizer and boundary inputs are unchanged, so the genuine
committed selection red remains tied to those identical inputs before code.

The actual baseline command is
`python3 -B code/scripts/build_tool_conformance.py sync-boundary --check`.
It produced the explicit in-sync result at reviewed consumer-documentation head
`100e896bbf651b2d085bc004e206b1e2be08dd83`, on that actual role main. Sync,
boundary and both native-history entries match the selected baseline. The earlier
direct helper invocation was a no-op, not a passing check; its claim is invalidated
and its correction recorded in a scoped lesson. Use this real dispatcher for the
desired-boundary plan, synchronization and idempotence checks. Keep the scanner
unchanged; current main does not need the old D21m exact-history exemption.


## Local fixture scope and required regression evidence

The current local metadata lane runs patch-free JSON/schema/model/owned-source
fixtures and direct real synchronization, plus the fixed compiler/Go metadata
controls. Legacy test closures using imported/global mocks or standard-stream
replacement are not locally executed or counted as migrated. Separate execution/
workspace/CLI class exclusions are lane boundaries, not monkey-patching findings.
The exact selection/exclusion inventory is retained with the run evidence.

Existing full CI regressions remain required on the delivery head. This scope
choice changes no workflow command, job, skip flag, ratchet entry or cap. Follow-up
#22221 separately tracks owned replacements for genuine legacy monkey-patching.
The obsolete historical-block task #22052 is closed as not planned: original
shelves remain preserved, while this delivery keeps the stronger unchanged scanner
and all current native history, with real desired-plan/check/idempotence evidence.

Measure generator-library coverage separately from the fixed compiler helper
and child registry execution. C#/Swift conformance and all native/consumer/source/
origin/F8/F13 qualification remain unavailable. Validate the corpus as not-run,
and bind production Go build/vet/scoped selection coverage and metadata-only
exports to the final committed source head; never dispatch a package BUILD.


The Go program README also requires a scoped correction: its D21e section said
the generator consumed exactly two files. Update only that section to describe
the complete eleven-path union, preserving every other README byte. This is a
documentation correction for the specified selector, not another source relation.

### Linked-worktree build evidence

The final local Go build must name the actual clean delivery worktree commit.
If automatic VCS discovery selects its enclosing checkout, preserve that
rejected observation and explicitly scope the existing linked Git directory
and worktree to the child build process. Require the embedded revision to
match the observed committed source before running metadata-only exports.
These local records do not authenticate origin or qualify a consumer/runtime.

## Actual registration, fresh guard design and current boundary context

This local refresh starts from reviewed guard-format PR #22308 head
b9a80337bf6a714ee997ddeb4686a1ad8f292bc0, on actual main
383ceb83137669952f870229c10dd756ef41328c. Registration PR #22265 is actually
merged at 84d1be669a8757f3ced3f3a62940418643857b48, with its sixteen own
mode/blob entries exact to reviewed 0f3dfaca077374c34eb8eedad8faf33fd37139e4.
Guard-format remains an open design delivery; preparing this local slice does
not make that design main-available. Archive-budget #22301 and guard-format
#22308 retain priority for failures, conflicts and actual merges. Keep at most
two main PRs and retain a reviewed private shelf while both are open.

Preserve the entire 309-line reviewed registry-input contract from
1c93af0763f3f75d051e80de47f9aa33e7a7a160 as this document's exact prefix,
including its historical observations and explicit deprecation of old #22052.
The unchanged actual dispatcher baseline now confirms current inputs in sync:
python3 -B code/scripts/build_tool_conformance.py sync-boundary --check.
Do not import obsolete matcher exemptions, policy entries or replacement tests.

Current main retains forty-eight ordered boundary rows but adds the exact
code/programs/rust/brick-proofs cross-consumer scope inside an existing row.
Preserve every current ordered row, field and top-level value, then add only
the reviewed nine-input registry row. The old whole desired boundary and its
digests/counts are historical inputs, not bytes to overwrite current data.
Derive fresh projections, inventories and pins through the unchanged real
synchronizer. Native C#/Swift source repairs and current code/nested near misses
must remain intact; preserve complete current native changelog prefixes before
the exact original D21l payload with explicit separators.

Commit this contract before the exact reviewed owned Go selector regression
and fixed TypeScript fixture/driver. Demonstrate an actual missing-registry-
input selection red against unchanged production bytes before extending only
the snapshot helper/matcher/description. Execute the fixed trusted registry
compiler fixture only after all nine foreign inputs are declared. Existing
compiler/profile/byte limits, exact locks, all twenty registry entries and
eighteen unchanged generator entries remain independently checked. No new
emitter, guard/consumer activation or wider source relation is introduced.

Run fresh relevant trusted Node/Go/metadata-Python checks, meaningful scoped
coverage, actual sync check/idempotence, Ruff, complete-context policy and full
view documentation. Record retained legacy graphdiff matcher controls and
other excluded closures honestly; #22221 remains separate. Build the final
committed Go tool with explicit child-only linked Git/worktree binding; require
its embedded revision before metadata-only plan/graph/step exports, with each
schema decoded independently. No package BUILD or native conformance runs.

Before shelving, perform independent exact-head security review, verify a
named bundle, preserve every owned output and compare all 354 observed shared
ignored entries before restoring the borrowed checkout clean. Source identities,
metadata and compiler/memory tests remain distinct from authenticated origin,
closed source/compiled/dispatch/effect binding, confinement, Warrant, F8/F13 or
package qualification. No Q factory/capture, private actual evidence, native
SDK, container, candidate, registry, device, key, signing or approval action.

The fresh unchanged synchronization plan derives49boundaries,73inputs,516scopes
and546build-source authorizations, with the language registry digest unchanged.
Thirty existing projection/pin/fixture outputs are regenerated, including the
current source-collection fixture after its fourteen owned candidate additions
and nine expected registry files. These current measurements supersede the
historical515/545 counts while retaining every current upstream scope.


## Main delivery after actual guard and archive-budget merges

Guard-format PR #22308 is actually merged at
431480563f154f0488e8ea9a707e2dd13132a57d, after archive-budget PR #22301 at
9d951f65437b545dacb890acb03e4cd35016414a. This delivery normally merges that
actual main into reviewed c4d5cb04ec75d7f7a7edc298642285a34835558d, producing
1013a3f10ceafa74ceec3b2187493098324d32e1. Preserve this document's entire
370-line reviewed prefix as historical preparation evidence; its statements
that those PRs were open describe that earlier checkpoint, not current status.

All fifty-six reviewed own paths retain their exact modes and blobs at this
integration, including all thirty derived outputs and the nine-input registry
row. Keep all newer actual-main paths and its entire shrink-only policy ledger,
including the archive-budget reduction and other upstream removals. The actual
unchanged sync-boundary dispatcher confirms the integrated inputs are in sync.
Use its existing versioned semantic digest function; formatted JSON file bytes
are a different observation. This is delivery of the existing reviewed behavior,
so preserve its original genuine expected-red evidence without manufacturing a
new failure for an unchanged API.

Before pushing, freshly run the fixed trusted TypeScript registry fixture and
library controls, focused Go selector/internal-contract checks and vet, selected
pure metadata Python fixtures, scoped policy, Ruff and complete documentation
checks. Independently review the exact final head. Build the committed Go tool
with explicit child-only linked Git/worktree binding and verify its embedded
full revision and unmodified source before metadata-only exports. Retain each
export schema's own invariants; do not dispatch package BUILD commands.

Keep the two-PR limit and interrupt delivery for actual merges, failures or
conflicts. Archive final and original reviewed shelves after a twice-observed
actual merge with native required gates, preserve every owned output, and remove
only the clean owned worktree. No Q execution/capture, native SDK, candidate,
container, registry, signing, key or approval action is authorized. Source and
fixture evidence still does not qualify origin, effects, confinement, consumers,
Warrant, F8/F13 or any package release.


## Changelog sharding after the current repository standard changes

Actual main advanced to 948d2e4422e55f2766a9c70e3162ac3eefa94157 in #22271,
introducing the required sharded package-changelog standard. Normally merge
that main into the reviewed f55ae7a3f32b1e68b68cf785b947e188e56f1b04 delivery,
preserving this entire 407-line specification prefix and every newer main path.
The original runtime, fixtures, test inputs, projections and policy ledger remain
exact; this is a documentation-format integration, not a new API or semantic red.

Migrate the three changelogs touched by D21l through the existing repository
sharder in their own byte-preserving commit. The TypeScript generator remains
newest-first at level two; the C# and Swift program histories retain their
existing append order at level two. Rejoining shards must reproduce the entire
pre-migration committed file byte for byte, including original D21l payloads and
current count appendices. Do not edit or normalize historical prose or assert
that partition correctness alone proves meaningful section ownership.

Register only these three fixed document plans in the existing CLI data table,
without changing the splitter, paths, writers, readers or bounds. Ignore the
three optional local rendered views and stop tracking them; maintain the
existing generated-view attributes. The human-language-data package already has
shards: add one independent existing-format changelog shard for its new plan
records after the migration commit. No bulk reshard or rendered-view commit.

Verify the existing CLI on these exact paths, meaningful original-byte round
trips, unique ranks/filenames and the full current documentation context. Carry
runtime checks only by exact source/test/input identity, retaining all failures,
exclusions and legacy debt. Run scoped policy and independent review on the
new final head before updating the existing PR normally. Rebuild the final Go
metadata tool with exact full source identity and unmodified status before its
metadata-only exports. All earlier source/origin/effect/consumer/F8/F13 and
release-qualification limitations remain open; no registry or signing action.


## Preserve the current Python bootstrap boundary during PR integration

Main dcdc4dcae5d3e7c908b45b1e2ce1e48798b290da ports remaining Python tests
to the repository bootstrap and intentionally removes three exact roots from
the existing Python workspace source-input boundary. This integration retains
that upstream membership change rather than restoring obsolete scope roots.
The complete reviewed 441-line specification above remains the exact prefix.

Normally merge this main into reviewed D21l head
7d49d271334fc612aeeb01b2ed231760996f8720. Preserve all upstream source/test
changes, the complete latest policy ledger including every shrink/deletion and
cap731, and the already main-available direct Python child bytecode fix. No
unrelated package tests or native builds are part of this integration.

Keep D21l's exact nine registry fixture/source/configuration inputs and its
generator-only boundary record. All forty-eight upstream boundary records
retain their current ordered data. Recompute semantic boundary digest, counts,
generated projections and fixed corpus expectations through the existing
sync-boundary dispatcher. The merged rows, not either side's stale generated
projections or count pins, define the result. No source collector algorithm,
registry admission bound, language registry or public API changes are intended.

Retain all original generator runtime/test inputs and the three byte-exact
sharded histories. Preserve the three fixed document plans and every existing
shard. Add a separate package changelog shard only if describing this integration
requires one; never append to a shared rendered view.

Run the changed-context metadata corpus checks, scoped Go checks, dispatcher
check, policy, current documentation and whitespace checks. Carry earlier Node
runtime evidence only through exact executable source/test/input identities.
Obtain independent exact-head security review before normal push to the same
PR. Rebuild the final metadata-only Go tool with exact source revision and
unmodified status before exports. No full package BUILD dispatch, native SDK,
source acquisition, Q/candidate/container, registry, key or signing operations.
This conflict repair does not qualify source, effects, origin, consumers or a
package release. Existing exclusions and retained policy findings remain open.


## Current-head CI guard repair after bootstrap integration

The expected AFE delivery head's Ubuntu job157105499658 failed three actual
append-only documentation guard assertions. The current152-plan table adds
these changelogs, but their deletion-glob and tracked-aggregate entries were
missing from `.github/workflows/human-languages-books.yml`:

- `code/packages/typescript/capability-ts-generator/CHANGELOG.md`
- `code/programs/dotnet/build-tool-csharp/CHANGELOG.md`
- `code/programs/swift/build-tool/CHANGELOG.md`

This is guard-table drift, not a permitted deletion or aggregate resurrection.
Preserve the real failed job; do not rerun/cancel it, weaken the tests, waive
checks, widen allowances or change historical shards. Commit this repair
contract before touching the workflow. Normal-merge fresh actual main
7041d8a93ef0c4852a394dc8df37b82eab6b2d8b and preserve all incoming source/ledger identities.
Resolve any actual README conflict by retaining both current upstream text
and the reviewed registry-input section; no force/rebase or unrelated changes.

Add exactly the three current shard globs to the existing deletion list and
three paths to the existing continued `git ls-files` aggregate invocation.
Preserve all old entries/order, mutable-plan exclusions, whole-entry matching,
line continuations and the rest of the workflow/security/permission behavior.
Validate every current plan, not only the three new literals. Keep original
CLI/tests/limits/policy assertions exact; no runtime feature or new API/red.

Run the focused guard contract and full current152-plan documentation check,
lessons/quirks/whitespace and applicable safe metadata/source-preservation
checks. Avoid full mixed JS3 suites; selected text-only controls must not run
imported-state mutation hooks. Carry earlier123/Go controls only through
unchanged source/test/input identities, or rerun justified scoped controls
for actual integration changes. Rebuild a source-bound Go metadata exporter
for the final exact head and verify plan/graph/steps without dispatching BUILD.
Require renewed independent exact-head security review before normal push;
verify remote head and protected squash auto-merge/current native CI. Keep
all source/effect/origin/consumer/F8/F13/private advisory qualification gaps.


## Retain the newer shrink-only policy baseline during pending CI

Main reduced a shared policy cap while this delivery was in CI. The actual
policy comparison rejects the older branch cap as growth against current main.
Preserve this complete specification before normally integrating fresh main
bc1108f03891200f1cd9bd9b552b07ce7bf72a09. Keep the entire current policy
ledger byte-identical, including every newer cap and upstream record deletion.
Retain all unrelated incoming sources and approved dependency shrinks exactly.
No allowance, waiver, ratchet logic, generator interface or runtime test changes
belong to this repair. Renew focused metadata/source/documentation verification
and independent exact-head review before normally pushing this existing PR.
