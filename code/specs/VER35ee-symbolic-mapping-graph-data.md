# VER35ee — Bounded symbolic graph structure is not counter evaluation

Work item #22012 under #22011/#21303/#21161/#21158. Existing exact-head PR
babysitting and main-publication priority come first. Commit this fixed
contract before implementation; prepare a reviewed local shelf while CI waits.

## Original-byte structural profile and operator targets

Add `ver35_mapping_graphs.validate_mapping_graphs(payload)`, accepting only
original immutable ELF bytes. Re-admit unchanged region data and all earlier
profiles, index spaces, populations and byte bounds. No DTO, parser/backend,
evaluator, source/counter provider, version or limit option. Preserve every raw
function context independently, including repeated NameRefs/opaque hashes.

Pinned LLVM0a5579eb649d3634a9c30ac873300cc2944fa070 Reader.cpp191–219 sets the
operator of the REFERENCED expression from the term's add/subtract tag.
Definitions contain only two operands: their own operator is learned from
uses, not from the first operand's tag. Writer.cpp69–118 minimizes definitions
from IN-MEMORY region Count/FalseCount fields. The serializers for some kinds
omit one or both fields; minimization alone does not prove that every emitted
definition's operator is observable from serialized counter terms. This named
strict profile SEPARATELY requires one consistent observed operator for EVERY definition,
all definitions reachable from region counter terms and an acyclic dependency
graph. Refuse conflicting/missing operators, unreachable definitions or cycles;
never invent the native preallocation's default subtract operator. This is a
stronger admission requirement, not an established invariant of all writer
outputs. A retained-data refusal stays an explicit compatibility/qualification
unknown until its exact raw/selected-record and producer context is reconciled.

Collect operator observations from all definition operands and all serialized
region counter terms. Root reachability only in region expression references;
definition references alone are not roots. Validate reachability iteratively,
then produce dependency-before-user order with bounded Kahn processing. Keep
duplicate operand edges correctly accounted for. No recursive traversal,
path enumeration, arithmetic, counter values or expression evaluation.

Store reported direct-counter IDs by actual term population in a sparse owned
collection. Their unsigned30 value may be2^30-1: NEVER allocate maxID+1 entries.
Preserve first-occurrence order without inferring a physical counter universe,
live extent or profile binding. No new limits are needed: previous16384 total
expressions/regions/virtual entries and per-function bounds constrain nodes,
edges and observed terms. Work/storage grows linearly in these populations.

## Explicit narrow expansion structure without propagation

Reader.cpp440–467 expects at most one expansion targeting a virtual file and
later derives its counter from that target's first region. Validate a separate
narrow graph with unique incoming expansion target, nonempty target subarray
and no virtual-file cycles. Keep each edge's raw region index/source virtual
ID/target virtual ID and produce dependency-first virtual-file order. Do not
propagate counters, select a target counter or iterate a fixed point.

Use virtual positions, not raw filename indices or normalized labels. Distinct
virtual files may name the same raw filename; do not collapse them into a false
cycle. Earlier corrected raw filename indices/CWD refusal remain unchanged.
Unreferenced empty virtual files are still reported data; an expansion cannot
derive a first-region counter from an empty target. This is an explicit narrow
structural profile, not universal acceptance of every native reader input.

## Immutable bounded output and meaningful controls

Return frozen original region view plus per-raw-function graph records with
consistent operator tuple, bounded operand dependency lists, dependency-first
expression order, sparse reported counter IDs, expansion edges and dependency-
first virtual-file order. Tuples retain duplicate contexts without copying
candidate occurrence lists or enumerating paths. Fresh descriptions identify
original bytes and graph fields/indices without plaintext reported names.
Errors use fixed text without caller words, IDs, labels, paths or digests.

Independent literal controls must pin operator TARGET semantics, forward and
duplicate dependencies, conflicting/absent operators, unreachable definitions,
self/multi-node cycles,4096-deep expression chains without recursion-limit
changes,256-virtual-file expansion chains, duplicate/empty expansion targets,
self/multi-file cycles, repeated raw filename labels and sparse maximum counter
IDs. Keep raw-function contexts independent when NameRefs repeat. Exercise
actual combined existing4096-record/expression/virtual/region maxima and bounded
description cardinality. Closed APIs, immutable/private/fresh views and direct
CI-S16 controls only; no imported-state/limit/evaluator hooks.

Run meaningful focused coverage, full related tests, registry contract/runner
tests and the new registered command, Ruff, full docs/lessons/diff and exact-
head independent security review before verified shelving. Retained actual
inspection stays private/bounded data only; no native parser/program. Return
the borrowed warehouse after shelving. Actual prerequisite main merges plus
fresh integration/checks/review precede a main PR.

Structural agreement is not evaluation, live evidence or authentication.
Expression arithmetic/actual values, counter/profile extents, expansion counter
propagation, MCDC graph/bitmap semantics, dummy/semantic function selection,
actual source byte/character spans, independently complete code universes,
source/native/SDK/tool/evidence binding, origin, complete effects, capability
verdict and eligibility remain unestablished or unevaluated. No executor/store/
provider adoption, registry/key/account/enrollment/F13 or qualification.

## Main delivery after actual region prerequisite

Deliver the reviewed strict symbolic graph DATA slice on actual main
3166f7812deae57ea29e539cd02a8673f219e8f0 after #22085 reached main at its
expected reviewed head and both native named gates passed. This delivery
copies only the eight own original paths (seven nonspec blobs unchanged),
retains this entire normative prefix exactly, and records one delivery lesson.
Do not push the private ancestor stack or add source/pump/SDK work to this PR.
Sixteen recursively discovered local production/test AST prerequisites match
original44cb893de47b6c09af3dec21f855b5f561226a02 and current main byte/mode exact.

Commit this specification before the original tests/registry, observe the
actual missing-module failure, then import the exact approved implementation,
README, changelog and two workflow/semantics lessons. Run focused meaningful
coverage, related pure/legacy controls, registry contracts/relevant command,
Ruff, scoped policy, docs/lessons, preservation proof and independent exact-head
security review. Required native GitHub gates and actual expected-head merge
remain authoritative; pending is no pass. Archive original/final heads and
remove only the clean owned delivery checkout after actual merge proof.

No private actual native data is inspected or rerun in this delivery. The
historical strict retained-data operator refusal remains an explicit unresolved
compatibility result, not a successful graph/source/effect/native composition.
This strict optional structural profile does not establish a semantic function
or instruction universe, arithmetic/counter/profile/expansion/MCDC semantics,
source/tool/artifact/origin/effects/SDK or capability/release qualification.
No native Rust/SDK/candidate execution, registry/key/signing/enrollment/F13,
policy/allowance/BUILD/CI activation or executor/store adoption.

Main delivery observations: actual missing-module failure preceded original
implementation import. Thirteen focused controls pass with99/99statements and
48/48branch edges covered (100%);314related pure controls32modules pass0skips.
Seventeen registry contracts pass;44entries are structurally admitted and only
the new graph command executed. New source/test pair policy0; Ruff, docs/3014
lessons and whitespace pass. Seven original nonspec blobs, complete normative
spec prefix and16recursive prerequisite blobs/modes remain exact. Independent
exact-head review and actual protected PR/gates/merge are still required.
