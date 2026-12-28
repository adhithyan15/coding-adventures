# VER35ev — Original archive controls without imported-state patches

Test-only #22109 under #21985/#21158. Baseline
75213cceda1f287542f755fdf5bfeb6a4ef7c2d5. Commit this specification before
editing tests/allowances. Actual #22104/#22107 failures/conflicts/merges and
main delivery slots interrupt this local work. No package qualification.

## 1. Preserve production and actual inspection semantics

Keep every production blob/mode, all fixed archive limits, imports, public APIs,
profile/refusal behavior, pinned regular input admission and cleanup unchanged.
`release_gate.inspect_artifact` still owns the real descriptor, original gzip
and tar parsing, CRC/termination and same-open identity; no new parser/backend/
provider or runtime hook is introduced for these tests. No source/native SDK,
compiler/container/candidate execution, extraction or private actual evidence.

At this baseline `test_release_artifact_inspection.py` has seven PY2 patch
sites. Remove precisely the Path.read_bytes spy and three sites from
`test_every_resource_budget_has_a_small_refusal_control`. Preserve all other
assertions/helpers/methods byte-for-byte. The first identity test still reads
original harmless fixture bytes and verifies exact members/compressed hash/
length plus the existing convenience API. It no longer claims a spy proves
that no path was reopened or that a host boundary is isolated.

Replace the old lowered-limit method with a separately registered direct-fixture
suite in `test_release_archive_budgets.py`; do not inherit/run old patched host methods
through that class. Compose owned memory readers/standard-library archive
builders and temporary harmless `.crate` files. No module/function/class/global/
limit/env/stream replacement. Fixed native limits stay unmodified.

## 2. Literal, independent budget controls

Pin real current limits in test data, not configurable production policy:
compressed64MiB, expanded128MiB, member8MiB, payload64MiB, headers20000,
PAX64KiB, path1024UTF-8 bytes/depth32, path-index40000nodes/16MiB metadata,
read operations100000. A positive original archive must precede targeted cases.

Exercise direct complete original archives for member8MiB and plus1; aggregate
payload64MiB and plus1 with every individual member within8MiB; 20000 headers
and plus1, including metadata headers counting; expanded128MiB zero padding
and plus1, streamed in owned builder chunks; PAX oversized header before body
allocation and a size-at-cap body that reaches the stricter schema refusal;
valid path depth32 and33, original UTF-8 path1024bytes and beyond, actual index
node population40000/40001. Metadata growth must reach its real16MiB cap in a
complete otherwise-supported path/header population; distinguish bracketing
that exact fixed ceiling from a claim of a maximum-schema positive fixture.

Test compressed size using an owned sparse oversized file refused before gzip
parsing; the same-file wrapper still gets positive real gzip archives in other
cases. Do not falsely claim an arbitrary 64MiB invalid stream is valid at cap.
Use the existing `_ArtifactBudget` with owned recording readers for downstream
allocation/read-operation boundaries at literal real caps, 100000 actual calls
and the100001st refusal before provider work. Smaller explicit private helper
instance limits already permitted by that helper are not global-limit patches;
do not confuse helper acceptance with a whole valid archive at every limit.

Target refusal messages/stages so another malformed header/empty archive/
checksum/path collision cannot stand in for the intended budget. Tight limits
and canonical schema interact: explain impossible simultaneous maxima rather
than altering production limits or counting a stricter earlier refusal as the
intended guard. Build large zero-padding compressed fixtures in bounded chunks;
no huge lists, executable payloads, host services other than explicit owned
fixture staging, or repeated expensive broad native suites.

## 3. Exact policy shrink and honest verification scope

Use the real scoped scanner to establish the original file PY2 count7->3 and
new test source0. Shrink only its existing allowance row count; preserve every
other row/category cap/enforcement setting. Preserve remaining three host
facility/fdopen/fstat fault controls exactly; their migration requires future
owned seams. No global policy-clean or runtime-isolation claim.

Run new direct controls and all patch-free methods of the existing archive
suite; do not execute unchanged imported-state host patches in the local pure
lane. Report that explicit scope. Preserve all existing positive/path/type/PAX/
framing/CRC/padding tests and validate the changed identity method. Scoped
coverage reports the unchanged archive parser's exercised lines/branches, not
whole-release-gate qualification. Run relevant policy-contract tests, exact
allowance-shrink/source-provenance, registry structure/new fixture check, Ruff,
docs/lessons/shards/whitespace, and independent exact-head security review.
The new suite explicitly stages owned temporary files and is therefore a local
fixture lane, separate from the pure core VER35 discovery glob. Runtime parser
behavior is unchanged; tests here are meaningful boundary
regressions, not an implemented isolation or capability certification layer.

Spec -> direct fixture tests/precise allowance shrink -> changelog/README ->
reviewed verified warehouse bundle. GitHub Issues track future host seam work
and delivery priorities. No SDK/native/private-artifact/key/registry/enrollment/
F13/consumer/owner-flow activation or release qualification.

## Current-main warehouse preparation

This test-only preparation normal-merges fetched main
033dfe31d22600a878b57523696473eabf2020af into reviewed budget shelf
06a679c95c4ab49b8cec2dc90eead9d03664c591. All eight original non-spec inputs/modes and the
complete normative spec prefix remain exact, as do every production helper,
all four production/policy prerequisites and every other current-main path.
The only intended policy delta remains the original archive-test row7->3;
all other current policy data and caps are preserved. Three unchanged legacy
host-patched methods remain excluded from this local fixture lane.

Repeat only the twenty-seven authorized owned fixture controls (ten actual
budget controls and seventeen patch-free original methods), scoped policy/
selected registry/Ruff/docs checks and independent exact-head review. Earlier
meaningful scoped parser/adapter coverage applies by exact production/test/
prerequisite identity; it is not whole-gate or native qualification. Owned
compressed inert fixtures neither extract nor execute any archive member.
Preserve all original actual-cap and intended-refusal-stage premises, including
PAX/metadata bracketing limits; do not call them a valid maximum schema.
No native/source SDK, candidate/LLVM/container/device/private actual artifacts,
keys/accounts/enrollment/registry or release qualification action occurs.

## Fresh main delivery after consumer-context design

This preparation retains the complete reviewed warehouse contract above. The
selected archive-budget shelf is dc94266246b4c4e5b1fec47dc7bdaa3c14a0567f.
Before an actual main PR, integrate the observed main and the merged consumer-
context design, remeasure incoming entries and repeat the scoped checks and
independent exact-head review. No third own main PR is queued.

The four production/policy prerequisites and the two modified test/doc before-
entries still match the currently observed main7cafe40c14984dda8b594504b549ee30211e2f3f.
Current policy contains unrelated upstream entry and category-cap changes.
Retain the ENTIRE actual-main ledger, including those caps and removals; apply
ONLY the reviewed archive test row's seven-to-three reduction. Do not restore
any deleted upstream row or copy an old whole ledger from a warehouse shelf.

This is a regression-test/fixture delivery with no production behavior change.
Keep the ten real-bound archive groups and seventeen patch-free old cases; the
three retained host-patching methods are not executed or called clean locally.
Use only owned harmless regular/.crate fixtures, not actual candidate artifacts,
source programs or private captures. No artificial expected-red is required.
Scoped archive parser coverage is distinct from whole release-gate coverage.
Full existing CI remains required and no release or F8/F13 qualification follows.

## Warehouse preparation before a main PR slot opens

The prepared delivery starts from actual main
`7cafe40c14984dda8b594504b549ee30211e2f3f`. Consumer-context PR #22217 is
still pending its final CI gate and registration PR #22265 is also pending;
no main PR is opened by this local preparation. Their actual merges, failures
and conflicts retain priority. Integrate the consumer design after its actual
merge and repeat head-bound checks/review before the next delivery.

The four production/policy prerequisites and the modified test/doc before-
entries are exact. Preserve the whole reviewed 111-line archive contract and
its prior context; copy the original test/doc/registry delta, compose only the
exact seven-to-three count change into the ENTIRE current ledger, and retain
all current category caps, upstream removals and other entries byte-for-byte.
Four workflow lessons document review-import and owned-checkout setup errors;
they add no production, test, gate or permission behavior.

The newly owned checkout is sparse: native Git rule matching, all 41,924
physical modes/blobs, index-tree equality and clean status were verified.
The interrupted baseline bytes and failed setup observations are retained
separately; neither is a semantic negative control. Unchanged learning files
are outside this view. Full documentation validation will use the existing
borrowed full checkout detached at this exact candidate, then restore it clean.
A sparse-view document check cannot substitute for that full verification.

This is regression coverage over existing behavior. Commit this refreshed
contract before test/ledger/doc changes; do not invent an expected-red for a
test-only delta. Use only owned inert files/archives and the existing explicit
fixture controls. Full CI and all source/origin/consumer/confinement/F8/F13
release blockers remain open. No candidate program, private capture, Q source
factory, native SDK, signing, publication or key enrollment may run.

## Current warehouse verification observations

Fresh local verification passes all 27 allowed fixture groups: ten real-bound
archive groups and seventeen patch-free original cases, with zero skips. The
three retained host-patching methods were not executed and are not called clean.
The production gate, candidate and policy implementations remain exact main.
The entire policy file is current-main bytes except the single count reduction
from seven to three; current category caps and upstream removals are preserved.

Eighteen pure ratchet/schema contracts pass. The two changed Python test paths
retain exactly three known findings and add none; the scoped shrink-only check
and Ruff pass. Archive helper/parser/pinned-adapter coverage is 197/200
statements and 99/102 branch edges using the prior definition-span scope;
including its one covered decorator counts 198/201 statements. This is not
whole release-gate coverage, source authenticity or a release verdict.

Eight registry shape/wiring contracts pass and all 49 current registry entries
validate structurally. Only the new ten-group archive-budget command was
invoked through the runner and passed. Full-view document-shard and lesson
checks pass at the candidate; sparse-view absence was not counted as a global
pass. The final documentation-only appendix requires its own full-view check.

No artifact member was extracted or executed. All inputs were owned harmless
files/archive bytes. Consumer #21286, complete source/effect/origin/compiled
contexts, runtime confinement, F8/F13 and package qualification remain open;
these finite regression controls do not authorize signing or publication.

## Main delivery after actual consumer-context merge

Consumer-context PR #22217 actually merged at
06e06eb3b19583696bef06b5207c6ba1984b1a41 from reviewed head
100e896bbf651b2d085bc004e206b1e2be08dd83. Two fresh raw observations, both
native required GitHub Actions success gates and all three exact actual-merge
entries were verified; final and original shelf refs were normally archived,
explicitly fetched and the clean owned worktree removed after complete output
custody. Broad parent #21286 remains open; qualified consumer contexts remain
empty. That design merge is not runtime enforcement or package qualification.

This budget delivery normally integrates reviewed shelf
ef70d77e8599be9abe7c0b472dd0a03ab156b61d with actual main
7201cbeaa163324c8778a8bc7af3adee4a8d3a8a at
3055eb853cf5e07c1c9c763dffe093bcf1fe3d3e. The entire 193-line reviewed specification
remains the exact prefix, including full original and earlier reviewed
normative prefixes. Earlier PR/integration/availability statements above are
historical observations, not current pending-state or identity claims.

Preserve all seven original non-spec/non-policy inputs and all eleven reviewed
non-spec/non-policy entries exactly. Preserve the four production/policy prerequisites
and every package/program/CI and other current-main path outside the known
budget delta. The WHOLE current-main policy differs only by the single archive
PY2 numeric count seven to three; retain every other byte, cap, upstream
deletion, ordering and enforcement setting. Production changes remain zero.
One separately recorded review-workflow lesson accompanies the delivery; its
private CLI-created bytes are preserved and no earlier review head changed.

Reproduce only twenty-seven permitted harmless original-byte fixture groups:
ten actual-cap groups and seventeen patch-free original methods. Three
host-patched methods remain unexecuted locally and retained by allowance
three; they are not reported passed or clean. No semantic expected-red is
manufactured for this test-only migration. Report fresh scoped parser/helper/
pinned-adapter coverage honestly, including missing branches and the explicit
decorator denominator; it is not whole-gate coverage or native qualification.
Run eighteen pure policy contracts, scoped shrink-only scan, Ruff, selected
registry contracts/only new registered command, full-checkout document/lesson/
quirk/whitespace checks at the final exact head, then mandatory independent
review before normal push/PR/attachment/protected squash auto-merge. Preserve
the two-main-PR limit and actual native CI outcomes. No member extraction or
execution, source factory, candidate, private actual source/artifact, SDK,
container, device, key, account, signing, enrollment, registry or F13 activation.
Source/effect/origin/consumer/native/F8/F13 and package release blockers remain
open; original-byte fixtures and source identities are not authority.
