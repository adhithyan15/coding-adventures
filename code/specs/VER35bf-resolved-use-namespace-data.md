# VER35bf — Bounded resolved local use namespace data

#21283 continues #21256 after installed source/import/parser binding. Pinned
Rust1.100 HIR has ItemKind::Use(UseTree), Node::NestedUseTree and Single(Ident),
Glob, Nested use kinds. UsePath.res is PerNS<Option<Res>>. This independent pure
receiver precedes native production; no textual path/alias inference or claim
that use prefixes alone establish module/dependency/body/effect closure.

## Closed same-snapshot data context

New ver35_use_projection.decode_use_projection(payload, *, profile) accepts
exact immutable canonical ASCII JSON <=512KiB, depth16/100000 structural units
through ver35_json. Closed fixed-fixture/core-alloc-v1 contexts use the existing
extern receiver's compiler/crate/profile/target/edition/optimization/panic/
after-analysis/unqualified fields, replacing schema with
ver35-resolved-local-uses-v1 and scope with resolved-local-use-prefixes.
Only additional fields extern_projection and uses are accepted. The nested
complete extern projection must independently decode under the same profile;
it supplies the complete local inventory and loaded crate table from one
purported compiler snapshot. No caller-built DTO, profile override or host
backend. This nesting is data correspondence, not authenticated execution.

uses is an ordered array <=1024 records, covering every nested inventory kind
use exactly once. Definition indices are strictly increasing unique exact
integers referring only to use rows. Each record has exactly definition,kind,
alias,namespaces. kind is single,glob,nested. Single requires a checked ASCII
identifier alias <=128 characters (including underscore); other kinds require
explicit null. Alias spelling never selects target crate or definition.

## Three independent namespace slots

namespaces is an exact object with type,value,macro slots. Every slot has
exactly kind,crate,definition,target_kind:

| kind | crate | definition | target_kind |
| --- | --- | --- | --- |
| absent | null | null | null |
| unknown | null | null | null |
| local | integer0 | valid nested local definition index | exact inventory kind |
| external | loaded positive crate index | unsigned32-bit definition index | closed pinned kind tag |

An absent Option<Res> is distinct from an unknown/non-definition Res. Unknown
slots stay visible, never absent or approved. Native mapping is separate.
Local targets cross-check inventory kind and bounds; external targets reference
the nested crate table, not names or aliases. Closed external kind tags are
ver35_definitions.KINDS plus static,macro,test_binder_constraints, covering the
pinned exhaustive DefKind match. Constructor/impl/static/macro kind details
are not projected; this is not a type or effects proof. Reject future tags,
booleans/floats as counters, bad namespaces/types/references and unmodeled fields
with bounded fixed text, no producer value echo. Do not join IDs across frames.

Single/glob prefixes require at least one non-absent namespace; a non-definition
resolution must be explicitly unknown. Nested containers may have absent slots.
Every individual nested use definition is still accounted for by inventory
coverage; tree parent/child edges are not projected here. Glob prefix resolution
does not enumerate imported members or close reexport/visibility/macro effects.
Native fixtures must verify these premises; amend the committed contract first
if pinned observations require a different represented shape.

## Frozen partial output and controls

Return frozen resolution/use/projection records retaining the immutable nested
projection and canonical bytes. describe emits only identity, profile, row and
namespace counts (including unknown,glob,nested counts) and fixed limitations:
producer_origin not-authenticated; source_binding/dependency_completeness/
semantic_completeness not-established; use_tree_edges/target_kind_details/
callable_effects not-projected; glob_members not-expanded; capability_verdict/
eligibility not-evaluated. Never preserve alias/source/path strings in metadata
descriptions. Empty invented complete snapshots can decode without any actual
compiler or authority. No checker in this slice approves imports or effects.

Use inert canonical packets for distinct type/value/macro targets, local kind/
crate/index integrity, external identities, alias-versus-target, nested/glob/
unknown preservation, complete inventory coverage, empty invented data, exact
contexts/shapes/types/numeric/string/reference/canonical/resource refusals,
frozen results and no-host computation. Meaningful coverage, Ruff, registry/
docs/changelog/lessons and independent read-only review before push. No
executable evasion payload. Native fixed/installed producers and actual source/
stream/tool/loader/policy binding follow separately, preserving old packets.

All compiled module/use/cfg/dependency/body/allocator/effect/native-coverage/
evidence/policy/owner/origin closure gaps stay open. F13 unavailable; no package
qualification or registry/key/enrollment/account action. Parent #21158/#21161/
#21184.

## Independent delivery

Deliver the exact reviewed pure receiver, fixture suite, registry, README and
root changelog from dd47ee205874febd8ffab80869584e3a2c0d5302 on current main.
Original specification9cca501b62 preceded that implementation. Commit this
complete delivery contract before copying any code. No native/capture/installed
owner or capability policy is part of this slice. Preserve source/SDK/cfg/
module/callable/effect/origin/eligibility unknowns; keep the parent issue open
until its native/installed obligations land. Run all available VER35 tests,
focused coverage, Ruff/registry/full DocShards/lessons/diffcheck and independent
exact-head security review before opening an automatically merging PR.
