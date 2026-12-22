# VER35ex — Exact owned archive-input composition before implementation

Implementation #22113 under reviewed external DESIGN #22111/VER35ew
0800ddd7bafae05e425b476e6b815d19a32bb763 and test migration #22109.
Feature basef78066119c9f413d8e19303614f61e0e8de76037 is a normal integration
of reviewed archive controls06a679c95c4ab49b8cec2dc90eead9d03664c591 and main
6f8a9430d4771aa56e05146cd5fd87b656a72727. All nine prior own mode/blobs and
ten incoming-main mode/blobs are exact. Unrelated Go code was not inspected or
executed. Commit this exact contract BEFORE tests or implementation. Two main
PRs #22104/#22107 and dependency-ready deliveries interrupt this local work.

## 1. Public compatibility and private interfaces

Public `inspect_artifact(artifact,*,expected_root=None)` and
`artifact_members(artifact)` retain signatures, root/format/error precedence,
fixed archive limits and returned InspectedArtifact members/hash/length.
Existing `_artifact_file(path)` compatibility still yields its borrowed BinaryIO
view, including fileno/close semantics used by existing callers/tests. It never
transfers descriptor ownership. Keep every ver35_candidate pin helper unchanged.

Add private explicitly injected composition ONLY in release_gate.py:

- `_borrow_artifact_file(path,open_regular,wrap_view)` is a context manager.
  open_regular(path) returns the existing owning descriptor lease. wrap_view
  accepts that descriptor with exact rb/buffering0/closefdFalse arguments and
  returns the context-managed borrowed view. Both collaborators are required;
  no internal concrete backend defaults or public caller overrides.
- `_ArtifactInput(view,snapshot)` is a borrowed read/metadata interface, where
  view.read(count) supplies bytes and snapshot() supplies an os.stat_result-like
  complete metadata snapshot under an explicitly trusted adapter contract.
  The core never obtains fileno/path/open/close/descriptor operations from it.
  Construction is inert; no host service is acquired. The native application
  boundary supplies the actual fstat callback over its own borrowed descriptor.
- `_inspect_archive_input(root,input)` performs the existing before/read/after
  archive algorithm using read(count) and snapshot(), with no host acquisition.
  Root is the already validated expected root from the application wrapper.
  This private function is not a caller-authenticated verifier or permission.
- `_inspect_artifact_with(artifact,*,expected_root,open_regular,wrap_view,
  snapshot)` combines root admission, borrowing and input construction. Its
  snapshot(view) collaborator remains in the selected application adapter;
  the core receives only a zero-argument bound snapshot. Public inspect_artifact
  composes the existing trusted native operations at its application boundary.

Do not introduce a package, default store/executor/filesystem framework, wire
schema, mutable global factory or callback picked by archive metadata. Native
adapter operations remain scoped to exactly one selected input and the trusted
procfs/host; a provider implementing the interface cannot establish those facts.
Generated Python host interfaces remain a documented migration gap, not a
claim satisfied by this manual bridge. No source/capability/backend grant.

## 2. Preserve ownership, parsing and errors

Use the existing owning ExitStack choreography: acquire the regular descriptor
lease, construct and enter its borrowed view, yield/use the view, close that
view, and close the owning lease in finally with no consumer exception passed
to its exit. Preserve CandidateError mapping to the existing fixed pinned-input
GateError. A wrapper construction/enter/read/exit failure still closes the
owner; view close never closes the numeric descriptor. No descriptor retry,
ownership transfer, hidden fallback or usable result after cleanup failure.
Preserve BaseException propagation and cleanup attempts, including interrupts.
A close failure is unresolved release, not a successful/quiescent certificate.

Keep before/read/after regular-single-link/size checks, exact stamp fields,
compressed identity from the actual consumed stream, length agreement, CRC,
tar termination/extensions/path index/padding, fixed budgets and canonical
semantics unchanged. Move the existing parser body mechanically; only replace
its direct fstat/fileno access with the injected snapshot and read source. All
private budget/path/PAX helpers and constants stay exact. No algorithm/profile
widening or exception-code/message change for real native inputs. Metadata
snapshots are trusted adapter outputs; invented ones prove branch behavior,
not real kernel events, race freedom, origin or host qualification.

The actual application still uses unmodified Linux O_PATH/no-follow/held
current-process procfs/exact inode admission before readable open and its final
pin checks. Unsupported hosts/facilities refuse without a weaker backend.
CAS02 storage read-open profiles are not substituted. Public APIs receive no
factory/provider/limit argument. The existing native boundary is not broadened.

## 3. Tests before code; migrate only the remaining three sites

Keep #22109's actual-cap original fixtures and all unaffected production/tests/
allowances exact. Before implementation, add owned collaborator tests showing
missing private API (actual expected-red), then exercise:

1. Unsupported owning lease refuses before wrapper/read/snapshot acquisition;
   zero owned recording calls and unchanged fixed error mapping.
2. Explicit view wrapper raises a harmless private OSError after a real owned
   fixture descriptor lease starts. Existing cleanup invalidates that actual
   descriptor exactly once after successful close; diagnostics omit private
   provider messages. No imported fdopen/close spies or fake flags as proof.
3. Owned metadata callback supplies full before/after snapshots differing in
   an actual checked field, yielding refusal/no usable output. Separately use
   an owned wrapper to mutate an actual harmless fixture at a defined handoff
   and observe refusal; no race/ABA/kernel qualification claim.
4. Normal real archive members/hash/length match existing public interfaces;
   owning lease remains open after borrowed view close and closes afterwards.
   Read/parse/wrapper/context cleanup failures and BaseException retain their
   required propagation/cleanup ordering. Owned data doubles record exact
   sequences; they do not stand in for a real native sandbox.

Replace three existing archive test patch sites with these explicit owned
compositions; preserve their meaningful assertions and unrelated actual FIFO/
link/traversal/format checks. Shrink precisely the existing archive test PY2
allowance3->0 by removing its row only after actual scoped scan proves zero.
Preserve every other policy entry/cap/enforcement setting. Other pinned-input
legacy patch suites remain unchanged and are not executed in the local owned
fixture lane or claimed migrated. No imported/module/host/limit replacements.

Run relevant patch-free original/new real-cap archive controls and new owned
failure tests, scoped meaningful archive/adapter coverage, policy/registry
contracts and selected commands, Ruff/docs/lessons/whitespace, complete
preservation and independent exact-head security review. Preserve integration
and original reviewed heads in a verified bundle. No source/native SDK,
candidate, LLVM, container, private actual artifact inspection/execution,
installer/key/account/enrollment/registry/F13 or release qualification. Harmless
owned local .crate staging/reading is an explicitly scoped fixture operation.

## Reviewed budget-and-design preparation

This preparation starts from reviewed dependency
fb2ee0e6dddbdbd9e977eb950763891340066c17, containing the actual-cap budget shelf
dc94266246b4c4e5b1fec47dc7bdaa3c14a0567f and original seam design with both
README sections preserved. Actual main033dfe31 is included; these budget/seam
changes remain warehouse-only, not main availability. Preserve the full
original normative contract from 84efd90fe025249b35431a63effbaa87ed7e7d7c as this file's
prefix. Original code/test/policy feature-base inputs and six unchanged
prerequisites match this dependency exactly; its README additionally retains
the reviewed seam append. Preserve that full README prefix before appending
the exact original owned-input section. Preserve every other dependency input.

Commit exact original tests/companions and a fresh actual missing-private-API
red before copying the original runtime source. Keep all nine non-spec/non-
README original own mode/blobs exact, including real unchanged budgets and
the final archive policy-row removal3->0 with every other policy field exact.
Run only forty-five authorized harmless owned fixtures (fifteen new owned,
twenty now patch-free old, ten real-cap controls), relevant policy/selected
registry/Ruff/docs and independent exact-head source/AST/identity review.
Earlier meaningful scoped coverage applies by exact runtime/test/prerequisite
identity; no whole-gate or native qualification claim is introduced.

Selected descriptor invalidity and recorded lease-exit counts are finite
observations; they do not prove every native lifetime closed exactly once.
A failed close remains unresolved. Fixed public diagnostic text does not imply
retained exception-context isolation, and a narrow Python interface does not
confine hostile same-process code or authenticate authority. Manual generation,
source/effect/origin/consumer/native/F8/F13 and release qualification stay open.
No native SDK/source/candidate/LLVM/container/device/private actual artifacts,
key/account/enrollment/registry or activation action occurs.

## Fresh owned-input preparation on current budget and design

This preparation starts from independently reviewed design
c7f82391fe9d37d4ee68bbbf851c3638c210c404, including reviewed budget
ef70d77e8599be9abe7c0b472dd0a03ab156b61d and actual main
43982abc8c9a932ccd8cba0441c9c0ce69a177e8. These selected dependencies remain
warehouse-only; actual main availability is not inferred. The complete
reviewed contract 2cad23c84b58140de0d90832bfe7c4e8084ac42e remains the exact
prefix, including its full original normative contract and historical input
observations. Historical exact-ledger claims do not describe this newer ledger.

All original own before-inputs match this selected dependency except the
intentionally newer current-main policy. Keep the exact reviewed production
source, both test modules, registry entry and original companion identities,
including the separately reviewed line-count lesson. Preserve the complete
selected README prefix before its exact original runtime section. Remove only
the current archive PY2 count-three row from the current ledger, preserving
every other byte, category cap, upstream deletion and enforcement setting.
Every other selected dependency input stays exact. Six unchanged pin, policy,
policy-test, budget-test and legacy pinned-test prerequisites remain exact.

Commit this complete contract before tests. Commit the exact new/migrated tests
and observe their actual missing-private-API failure before copying runtime
source. Run the forty-five authorized harmless fixture groups at the fresh
head: fifteen owned-input, twenty migrated original and ten actual-cap budget
controls. Do not execute the broader pinned legacy patch lanes. Measure fresh
scoped archive/adapter coverage and report its exact denominator and omissions;
no whole-gate or kernel qualification follows. Run scoped shrink-only policy,
pure policy contracts, selected registry contracts/commands, Ruff and full-view
documentation/lessons/quirks/whitespace checks, then independent exact-head
review. Preserve a verified bundle and all observed outputs before restoring
the borrowed checkout. Actual dependencies, free main-PR capacity and fresh
integration/review remain required for main delivery. Manual generation,
provider/host assumptions, exception-context limits, unresolved close outcomes,
source/effect/origin/consumer/native/F8/F13 and release blockers remain open.
No source factory, candidate, private actual source/artifact, native SDK, key,
account, enrollment, signing, registry or activation operation is performed.

## Active archive-budget PR and current seam design context

This refresh selects independently reviewed seam-design head
898138fff539dc7513a2704728b0c5a53acc5046, which normally integrates archive-budget
PR #22301 head b56e61ac2e405e66b55df7cee73d4bbdeef642f1 and actual main
884272449e7ba938e229595fec786b2a96ebfd25. These are selected local dependencies.
The budget PR is still open; local ancestry and temporary merge SHAs are not
actual main availability. The complete reviewed 186-line contract from
f8ac8c84c19233dda551c42e250a8502e1fe90b6 remains the exact prefix, including
original normative requirements and historical observations. Those older ledger
and README identity observations do not describe these intentionally newer inputs.

Every other own before-input matches the earlier selected c7 design context.
Preserve the exact reviewed production source, both test modules, original root
changelog, focused registry entry and six lesson identities. Append the exact
original runtime README section after the entire current prefix. Six pin/policy/
policy-test/budget-test/legacy-pinned-test prerequisites remain exact. The budget
fixture exists in the selected dependency, not on actual main; do not conflate
those facts or execute the broader pinned legacy lanes.

Commit this complete contract before the exact reviewed tests; demonstrate their
actual missing-private-API import failure before copying the production source.
Run fifteen owned-input, twenty migrated original and ten actual-cap budget
controls over harmless owned finite fixtures only. Real descriptor observations
are separately scoped from fabricated metadata branch controls; neither proves
all kernel races, lifetimes or platforms. No actual candidate/private artifact
or source acquisition/execution is authorized by these fixtures.

A zero-finding scan of the three changed Python sources must precede removing
exactly the current archive allowance-three record. Every other byte/cap/row,
including newer upstream deletions, remains exact. The final whole actual-main
ledger differs only by removal of its original archive allowance-seven record.
All other current-main paths outside the known dependency/runtime stack remain
exact. Run eighteen pure policy contracts, safe focused registry contracts and
only the owned-input registry command, measured scoped coverage, Ruff, complete
documentation/lessons/quirks/shards/whitespace and independent exact-head review.

Preserve a verified named bundle, inventory all owned outputs, verify unchanged
shared caches and restore the borrowed checkout. Active native CI/conflicts/
verified actual merges and #22314 next-slot delivery take priority; two main PRs
remain the limit. Actual dependency availability and fresh integration/checks/
review are required for delivery. Manual generated interfaces, attenuation/
sealing, trusted provider/procfs/host assumptions, exception contexts, unresolved
close outcomes, owner/race/effect/source/tool/origin/consumer/native/F8/F13 and
release eligibility remain open. No SDK, device, private actual capture, signing,
key, account, enrollment, registry or activation operation is introduced.


## Actual merged budget and current-main owned-input delivery context

This refresh normally merges reviewed archive seam design
a214ac016acf757dc4ebb6d6383c181171eab6f2, including actual main
95170cf394d828887791deaf6fb64eb3a7f19bea, into reviewed owned-input runtime
d59270fdcfc88e98aa3234ecd5248c087c5b909c. Preserve this entire 233-line
reviewed contract prefix and all thirteen non-spec own modes/blobs. Budget
PR #22301 is actually merged at 9d951f65437b545dacb890acb03e4cd35016414a;
the selected archive seam design remains a reviewed unmerged shelf. Do not
conflate local dependency presence with main availability or native qualification.

Keep the original spec-first/tests-first genuine missing-ArtifactInput red and
its source-preservation evidence. This unchanged API refresh introduces no
implementation adjustment and needs no manufactured red. All newer main paths
and the whole current shrink-only ledger remain intact except the exact archive
three-finding record this migration removes. Prove the complete current before
and after source pairs, original helper signatures/behavior, unaffected tests
and ownership/assertion sequences remain exact; never import an older full ledger.

Freshly execute only the forty-five approved fixture controls: fifteen owned
input, twenty now patch-free artifact inspection and ten original archive-budget
controls. Keep ResourceWarnings as errors. Derive actual scoped coverage from
captured execution over the named AST definition spans (222 statements and102
branch edges), separately naming the two decorator statements; claim no whole
module/native/provider coverage. Retain full real-limit controls and exact
pin-before-readable/no-follow/descriptor-identity/owner-cleanup behavior.

Run eighteen pure policy controls and the real three-source scan, requiring
zero incomplete/new/remaining findings for this removed record. Preserve artifact
allowance eight and all other rows/caps/upstream deletions byte for byte. Check
Ruff, the eight selected safe registry controls, unchanged existing command
entries plus the new fifteen-control entry, complete current documentation and
whitespace. Require independent exact-head review before a verified named shelf.

While PR #22331 and PR #22344 queue, open no third main PR and interrupt for
their failures, conflicts and actual merges. Recheck independent changelog ranks
at actual push time. Preserve every owned output and all 354 observed shared
ignored entries, then restore the borrowed checkout clean without removing it.
Only harmless explicitly owned finite metadata/archives/regular-file refusal
fixtures are authorized. No actual source/capture factory, SDK/candidate/native
artifact/container, signing/registry or origin/effects/ABA/failed-close/provider/
consumer/F8/F13/release qualification is introduced.


## Main delivery after the actual seam-design merge

Design PR #22358 actually merged as00aeaaa14188bafabcd15de09e7261c146c2a0d3,
with two fresh expected-head observations and both required native gates passed.
Its final/original thin commits are remotely archived and its clean owned
worktree is removed after custody. The archive-budget merge remains actual at
9d951f65437b545dacb890acb03e4cd35016414a. Delivery selects current main
a657488376e4b07d173df67df1c345d2ccf10746 and reviewed runtime shelf
ce52cf67381fc82ba02f2f3405c8a2618a894ef7; older unmerged-dependency observations
above are historical context, not current availability claims.

Keep the complete277-line reviewed contract as the exact prefix. Build a thin
feature branch from this current main and copy only the reviewed own runtime,
test, registry, lesson and changelog content. Preserve the reviewed source ref
and verified bundle; no rebase/force or duplicate obsolete dependency-design
shard is needed. Current main's complete design/guide/policy/configuration
remains intact outside the fourteen intended runtime paths.

Commit this full contract first, then the two exact reviewed test modules,
then the exact reviewed production file in a separate commit. The API is
unchanged from the reviewed warehouse implementation. Carry its original
genuine missing-API red only through matching original before/after/test source
identities; do not remove an API or manufacture a new red for this delivery.
Append the exact1597-byte runtime guide tail after the entire current main
prefix. Keep the other reviewed metadata/lesson/limit/declaration identities.
Select an unpublished root-shard rank after all current-main and active-own
reserved ranks, preserving its complete heading/body/mode. Recheck before push.

Run fresh45 owned finite fixture controls and18purepolicy, meaningful scoped
coverage/Ruff/current docs/lessons/quirks/whitespace and eight safe registry
controls. Only a fresh complete zero-finding scan of the three changed Python
sources permits removal of exactly the archive allowance-three record from
current main. Preserve every other byte/cap/row/upstream deletion, including
artifact-eight and remaining pinned debt. No whole mixed legacy/device suites,
actual candidate/private artifact, Rust/LLVM/container/SDK/source acquisition,
key/account/enrollment/registry/signing/F13 operation or new native qualification.

Renew independent exact-head security review and verified named bundle before
normal push/PR/immediate attachment/protected squash auto-merge. Babysit fresh
expected-head CI/conflicts/actual merge, maximum two own main PRs. Current #22344
head050443 and any current CI failure/actual merge interrupt lower-priority
warehouse work. All provider/failed-close/ABA/source/effects/origin/consumer and
release-qualification gaps remain open; required interfaces are not authority.


## Preserve newer main policy shrinks in the pending delivery

Main tightened its tracked-follow-up cap while this delivery was in CI. A
narrow actual policy comparison correctly rejects the older branch cap as
growth. Preserve this entire specification before integrating fresh actual
main 8ac0dd1a280a5c3bdf743af0600eed7ba30673d3 normally. Retain every incoming
shrink/deletion/cap and unrelated main path; only this delivery's resolved
archive-three record remains removed. Change no ratchet logic or executable
input, and manufacture no API red. Carry earlier runtime/coverage only through
exact source/test identities. Renew policy, documentation, preservation and
independent exact-head review before a normal push to the existing PR.
