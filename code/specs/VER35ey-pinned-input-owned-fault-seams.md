# VER35ey — Scoped owned fault interfaces for pinned input lifecycles

DESIGN ONLY #22117 under #21985/#21158, after reviewed external archive
composition #22113 at84efd90fe025249b35431a63effbaa87ed7e7d7c. Baseline
maina853b813eed7a782552dc19c7470915ac53ccb19. Commit before companion docs
or future interface/code. Main #22114/#22116 failures/conflicts/actual merges
and two-PR limit interrupt local work. No production/API/limit/policy change or
additional native host qualification is established by this design.

## 1. Inventory source assertions, not just detector counts

Source-only scoped scan finds test_ver35_pinned_inputs.py PY2 count10 and
test_ver35_artifact_pinned.py count8. These are detector findings, not eighteen
independent operations/tests: one line contains multiple patches and the
artifact suite invokes PinnedInputsTests.opening, inheriting its open/support
replacement. No patched suite was executed for this design. Future migration
must audit this shared helper closure, not evade a lexical count by reformatting.

The shared opening helper records actual requested open flags/relative paths/
returned descriptors and checks final invalidation. Its support-table edit is
needed only because replacing os.open changes the callable's membership in
supports_dir_fd. An owned operation port must remove that test workaround,
while the real native adapter still derives actual support from the current
platform/flags/descriptor-relative operations. A fake support value cannot
qualify a platform or be passed from package data into production admission.

Preserve every original purpose and targeted positive premise:

- Exact original/empty/hash/collection behavior and partial three-byte reads;
  real byte limit and over-return refusal; held reader retains caller ownership.
- One leaf pin and one readable leaf, matching decimal pin selection and
  CLOEXEC; metadata-first refusal for FIFO/directory/link/hardlink/device kinds;
  no readable leaf call on those refused paths. Preserve actual safe fixtures
  separately from an owned trace that only models ordering.
- Unsupported platform, missing flag/dirfd support, parent traversal/root/
  symlink ancestors/missing path and invalid leaf name refuse before the
  corresponding acquisition; no weaker path-based or numeric-PID fallback.
- Exact held pin/read metadata agreement, even for a wrong regular inode with
  otherwise valid/identical gzip bytes; parser failure cannot substitute for
  identity refusal. Synthetic proc fixtures remain explicitly untrusted DATA.
- Path replacement at the pin/read handoff and metadata changes during normal
  lease lifetime refuse without opening the replacement. Keep reader post-
  stream stability distinct from the pin's own normal-exit stability check.
- Fixed proc self followed deliberately under held proc; its fd directory stays
  no-follow. Preserve one self/fd acquisition and the policy-specific flags.
- Failure at initial directory, pin, proc, self, fd and readable acquisition,
  stream reading and view wrapping releases each actually owned resource or
  refuses with unresolved cleanup. Preserve original private-message mapping.
- Borrowed archive FileIO uses buffering0/closefdFalse, can close its view while
  owner FD remains valid, then owner releases that lifetime once. Retain actual
  member/hash/length and convenience APIs; consumer errors and parse failures
  cannot become a usable inspection result.

## 2. Preserve the current nested exit semantics precisely

Native _open_directory maps OSError/ValueError from its guarded region to
CandidateError and closes its current owner in finally. _pin_regular checks
its final stamp after a normal return from yield, and always attempts pin close
in finally; it does NOT promise the post-yield check on an exceptional exit.
_read_pinned checks readable identity before yield and closes that descriptor
in finally. _read_descriptor has its own before/after stamp and byte guards.
Do not relabel any of these as unconditional successful final observation.

Archive borrowing deliberately closes the owning ExitStack WITHOUT passing a
consumer exception into its exits, allowing pin final checks independently
while preserving the consumer exception when cleanup succeeds. That ordering
is different from a direct native reader context. Preserve both existing error
contracts; do not force a universal exception policy that silently skips a
check, changes error identity or promotes failed cleanup into success.

A recorded close attempt or invalid numeric FD alone cannot prove every prior
lifetime closed once, especially if numbers were reused. Future owned traces
must distinguish acquisition roles/lifetimes from numeric adapter descriptors;
actual harmless descriptor observations remain separate. Close failure leaves
release unresolved, never permission to retry a possibly reused FD or claim
quiescence. Specify concrete error/cleanup precedence before implementation.

## 3. Proposed ownership boundary, without a new filesystem framework

Reuse the existing helper responsibilities and trusted application composition.
The future exact private interface is separately specified BEFORE code. Narrow
semantic operations should distinguish ancestor-directory traversal, leaf pin,
trusted proc self/fd and held-pin read-link acquisition, snapshots, bounded reads
and owned release. No generic caller-selected open flags, arbitrary parent
handles, write/list/delete/process/network or alternate proc-root option may
reach reusable lifecycle code. Each provider is bound to the selected resource
and necessary metadata walk; wider application authority is attenuated.

Closed operation choices and held-resource roles must preserve the actual
native flags, not merely rename an unbounded os.open callback. Native flags,
fileno and numeric FDs stay in the selected adapter/compatibility layer.
Explicit owned collaborators can record/fail semantic operations and controlled
handoff mutations. Their records, booleans, types and invented snapshots are
branch/lifecycle controls, not authenticated observations, grants, host support
or kernel confinement. Same-process Python objects are not unforgeable handles.

Keep current public/caller behavior and pinned profile until separately
reviewed integration. Do not add a parallel store/executor/backend-discovery
framework or implicitly use CAS02 storage's weaker read-open profile. Python
capability-interface generation is an explicit migration gap; manual ports do
not establish generated enforcement, complete effects or a pure-compute claim.
Actual injected reads retain their selected adapter's declared effects.

## 4. Acceptance and limits

This docs-only slice inspects committed source/pinned references and the real
scoped scanner, preserves every production/test/policy blob, appends docs and
runs docs/lessons/shards/whitespace plus independent exact-head review. No runtime
tests are needed. External #22113 is a reviewed warehouse reference, not main
availability or authority to replace the pinned native profile.

Future API/lifecycle contract -> tests before code -> preserve all assertions/
original bytes/caps -> independently review actual adapter and owned failure
controls -> shrink only exact now-zero policy rows. No imported/module/global/
host/env/limit patches, new allowances or exemption. Explicitly separate modeled
branches, real harmless fixture observations and unavailable cross-platform/
procfs/kernel/race guarantees. Source/staging/procfs/host trust, source/trait/
cfg/dependency/effects/origin/first-instruction/consumer/F8/F13 and release
qualification remain open. No native/source SDK/candidate/LLVM/container/private
actual artifact inspection/execution, device probe, installer/signing/key/
account/enrollment/registry or approval activation occurs in this design.

## Reviewed owned-archive dependency context

This documentation-only preparation starts from reviewed archive input shelf
2cad23c84b58140de0d90832bfe7c4e8084ac42e, retaining the actual-cap budget and archive
seam context plus actual main033dfe31. Those source changes remain warehouse-
only, not main availability. Preserve the complete original design from
3eed49fb2a300be1473b0e0918ea3dd6b5bd0eff as this file's prefix; preserve its original
root changelog and additive candidate README section exactly. Every other
selected dependency production/test/policy input stays unchanged.

Six original candidate/test/scanner/pin-contract/CAS source facts remain exact.
The selected release gate now uses the reviewed owned archive composition,
and the selected ledger has removed its archive-inspection allowance. These
two intentionally changed references come from the reviewed dependency; do
not relabel them unchanged original blobs. The original VER35ex contract is
retained as the full normative prefix of the selected dependency's spec.
Pinned-input and artifact-pinned source findings still count10 and8; no
patched method is executed or claimed migrated by this design.

For subsequent held-read/pin/directory work, apply only its exact selected
pinned-row delta to the current ledger. Preserve the absent archive key and
all other fields/caps; an older whole policy blob must not restore an allowance.
Temporary owned test operations are not generated attenuated capabilities or
authenticated handle services. Host/procfs/staging trust, arbitrary same-process
escapes, complete source/effects/origin/consumer and native/F8/F13 qualification
remain unresolved. Validate source/reference preservation, scoped inventory,
docs/shards/whitespace and independent exact-head review; no runtime tests,
SDK/source/candidate/container/device/private artifact/key/account/registry or
activation action is involved in this three-Markdown change.

## Fresh reviewed owned-archive and main context

This design is prepared on reviewed owned-archive head
f8ac8c84c19233dda551c42e250a8502e1fe90b6, which contains actual main
43982abc8c9a932ccd8cba0441c9c0ce69a177e8. The archive and its budget/design
prerequisites remain selected warehouse dependencies, not main availability.
The complete reviewed design 575593632d83a337e7b12c48ad4c2688d6e23c39 remains
this document's exact prefix, including its full original normative design
and historical source observations. Historical selected-ledger identities
are not identities of the newer current-main ledger.

All three design paths have identical before-inputs on the old reviewed
archive shelf and this selected dependency. Preserve original root changelog
and candidate README mode/blob identities and every other selected input.
Six original candidate/test/scanner/pin-contract/CAS references remain exact
across original, selected, actual-main and final contexts. The release gate
remains the exact reviewed owned-archive source; the entire selected policy
remains unchanged, retaining upstream deletions and its absent archive row.
Keep those two reviewed gate/policy references distinct from their older
original identities. Preserve the original archive contract's full prefix.

Use the unchanged scanner only as a source inventory: pinned-input PY2 count
ten and artifact-pinned count eight remain outstanding, with shared helper
closure and all original assertions preserved. No patched method is executed,
no row is shrunk and no runtime test or semantic expected-red is needed for
this three-Markdown increment. Run full-checkout documentation, lessons,
quirks and whitespace checks and independent exact-head source/design review.
Preserve a verified named bundle and observed outputs, then restore the
borrowed checkout. Actual dependencies, a free main-PR slot and fresh
integration/checks/review remain required before delivery. Interface
generation, host/provider/staging/procfs assumptions, unknown close outcomes,
source/effect/origin/first-instruction/consumer/native/F8/F13 and release
qualification remain open. No provider, source factory, candidate, private
actual source/artifact, SDK, container, device, key, account, signing, registry
or approval activation is performed.

## Active archive dependency and fresh main design context

This design refresh selects independently reviewed owned-archive input head
d59270fdcfc88e98aa3234ecd5248c087c5b909c, including refreshed seam design
898138fff539dc7513a2704728b0c5a53acc5046, archive-budget PR #22301 head
b56e61ac2e405e66b55df7cee73d4bbdeef642f1 and actual main
884272449e7ba938e229595fec786b2a96ebfd25. Those selected archive/budget dependencies
remain unmerged; no local ancestry or temporary merge SHA establishes actual main
availability. Preserve the complete 187-line reviewed design
a1bf7737991369c305b58274e44b38d6e4733202 as the exact prefix, including original
normative requirements, mapping of retained assertions and historical observations.

All three own before-inputs match the prior reviewed archive dependency. Preserve
the exact original root changelog and candidate README modes/blobs; this increment
changes only three Markdown paths. Six original pin/policy/pinned-test/CAS/pin-
contract source facts remain exact against selected dependencies and actual main.
The reviewed archive gate intentionally remains the updated owned-input source,
and its complete latest contract retains the earlier original prefix. The entire
newer policy ledger stays byte-for-byte equal to the selected archive dependency,
including every upstream deletion/cap and absence of the migrated archive row.

An actual STATIC scan of the two retained legacy suites observes pinned PY2 ten
and artifact-pinned PY2 eight, matching their unchanged allowance records. These
are eighteen retained findings, NOT a clean scan or executed runtime evidence.
No legacy patched method, candidate input or private actual artifact is executed.
The already-reviewed archive's forty-five harmless fixtures/eighteen pure policy
contracts apply only to exact archive identities; this design does not rerun or
expand their coverage. Types, callbacks, fake snapshots and source IDs establish
neither native support, host ownership, cleanup completion nor permission.

Commit this complete spec before companion docs. Run complete documentation,
lessons/quirks, shards and whitespace checks, source/prefix preservation and
independent exact-head read-only review. No runtime test or semantic expected-red
is manufactured for this documentation-only increment. Preserve the named bundle,
all observed owned outputs and unchanged shared caches, then restore the borrowed
checkout. Active expected-head native CI/conflicts/verified actual merges and
#22314 next-slot delivery take priority; at most two main PRs. Actual dependencies
and fresh main integration/checks/review remain necessary before delivery.

Generated host-interface gaps, attenuation/sealing, trusted procfs/host/provider,
failed-close/exception-context/ABA/race, source/tool/origin/effects/consumer/native/
F8/F13 and release eligibility remain open. No new operation/backend/default,
SDK/device/candidate/private source/artifact/key/account/enrollment/signing/registry
or approval activation is introduced.


## Current-main ledger shrink and reviewed archive runtime context

This design-only refresh first normally merges actual main
d04f7ad647c5520313c39a793e76485891fd9e03 into reviewed owned-archive runtime
ce52cf67381fc82ba02f2f3405c8a2618a894ef7, then normally merges the reviewed
pinned design 67cb37de3f5fc60534de5203b33076633d42efcb. Preserve this entire
232-line reviewed contract as an exact byte prefix and both non-spec own
mode/blob identities. The selected archive runtime and preceding seam design
remain reviewed local shelves; their presence here does not make them main-
available or qualify a host/provider.

Preserve the unrelated actual-main vos-pool-any allowance removal and global
tracked-follow-up cap reduction from732to731. Against this latest main, the
whole ledger differs only by the owned-archive count-three record removal.
Keep pinned-input ten and artifact-pinned eight, every other row/cap and all
upstream deletions byte for byte. Do not restore the older runtime's full ledger.

All six original source/contract inputs and the owned-archive gate bytes remain
exact, including public/legacy signatures, metadata-first pinning and native
read/cleanup semantics. Retain the complete 277-line current archive contract.
Its forty-five fixture controls, eighteen pure policy contracts and scoped
coverage carry only through exact source/test/input identities. Do not rerun
runtime or coverage for this documentation-only refresh. Fresh static inventory
of the two unchanged legacy test sources still reports eighteen retained patch
findings; these methods are not executed, migrated or qualified by this design.

Fresh complete current documentation, whitespace and explicit source/mode/blob/
prefix/known-path preservation precede independent exact-head review and a named
verified private shelf. Keep at most two main PRs while #22331 and #22344 queue;
actual merges, failures and conflicts interrupt local work. Recheck independent
root-shard ranks at actual push time, preserve every owned output and all354
observed shared ignored entries, then restore the borrowed checkout clean.
No new operation API, backend/provider, native flags, public override, fallback,
parser, test or policy code is introduced. Manual generation, procfs/staging/
provider/failed-close/ABA/race/source/effects/origin/consumer/F8/F13/release gaps
remain open; fake branch sequences and metadata are not OS or approval evidence.


## Main delivery after owned archive input composition actually merges

This thin delivery starts from actual main cd324a80ab32496c1f97ad3e9e741d8792614bc5
and retains the entire270-line reviewed design above as historical context.
Archive input PR #22409 actually merged at
14cf8004cdb4578efedd4228a03b9cc4ef61ff15 with both required native gates
successful on its reviewed head. Its final and original thin delivery sources
are remotely archived with explicit fetched reachability; the clean owned
checkout was removed after complete output custody. Budget/design dependencies
are also already on main. Earlier open-dependency observations above remain
historical rather than being rewritten.

Preserve the full current335-line archive contract, archive gate/runtime/tests,
all six original source pins, every unrelated upstream mode/blob and the whole
latest policy ledger, including its tighter cap and upstream record removals.
This pinned lifecycle design introduces no API, runtime, test, declaration,
limit or allowance change. The original pinned-ten/artifact-eight sites remain
retained debt; those suites are not executed or declared migrated here.

Commit this context before copying the reviewed guide tail and independently
ranked root shard. Retain the complete current guide prefix, append only the
original reviewed design tail, and rename only the unpublished root filename
at the fresh main/open-own rank boundary while preserving content and mode.
Run current full docs, source/policy preservation and owned whitespace checks;
no new API red or runtime/coverage rerun is manufactured for three Markdown
changes. Renew independent exact-head review and a verified named bundle before
normal push, immediate PR attachment and protected squash auto-merge.

Current #22344 native CI/failures/conflicts/actual merges interrupt delivery;
maximum two own main PRs. Native/provider/procfs/failed-close/ABA/source/effects/
origin/consumer/F8/F13 and package qualification remain unavailable. No SDK/
source acquisition, Rust/LLVM/container/candidate/Q/private actual artifact/
device/key/account/enrollment/signing/registry operation belongs to this design.
