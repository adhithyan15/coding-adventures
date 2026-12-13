# VER35bi — Bounded resolver local module data

#21289 continues #21256 after the actual installed use composition. Pinned
TyCtxt::module_children_local reads resolutions().module_children and defaults
missing entries to empty; instead preserve direct table presence explicitly.
ResolverGlobalCtxt also has ambig_module_children. ModChild retains ident,
Res, Visibility<ModId> and reexport_chain; private imports are represented.
Reexport is Single(DefId), Glob(DefId), ExternCrate(DefId), MacroUse or
MacroExport. Compiler documentation warns that reconstructed macro bindings
are not entirely precise. Neither these tables nor glob_map's symbol set
establish namespace, source, dependency or effects closure.

## Pure closed same-snapshot receiver

Add ver35_module_projection.decode_module_projection(payload, *, profile).
Only immutable canonical ASCII JSON <=512KiB, depth16/100000 structural units
and the existing explicit fixed-fixture/core-alloc-v1 contexts are accepted.
Use VER35bf context fields with schema ver35-resolver-local-modules-v1 and
scope local-resolver-module-children; the only additional fields are
use_projection and modules. Independently decode the full nested use snapshot
under the same profile. All local and loaded crate IDs derive from that nested
snapshot only. No caller DTO, host backend or authenticated receipt interface.

modules is an ordered list <=256, covering every nested inventory module row
exactly once by strictly increasing unique definition indices. Each module
record has exactly definition,children_present,ambiguities_present,children,
ambiguities. Presence fields are exact booleans; a false flag requires its
corresponding list empty. Missing tables remain visible and unqualified.

Each child has exactly name,namespace,resolution,visibility,reexports. name is
an ASCII identifier <=128, including underscore. namespace is type,value,macro
or unknown. resolution has the VER35bf exact kind/crate/definition/target_kind
fields but supports only local,external,unknown (no absent child). Local kind/
index/crate and external known crate/u32-index/closed-kind checks remain the
same. A present non-definition Res remains unknown with null target fields;
its namespace may be known or unknown. For known targets, namespace must match
the pinned exhaustive DefKind::ns mapping: type for module/struct/union/enum/
variant/trait/type_alias/foreign_type/trait_alias/associated_type/type_parameter;
value for function/const/const_parameter/static/constructor/associated_function/
associated_const; macro for macro; unknown for other closed non-namespaced
kinds. Unknown identity never becomes absent or authorized.

visibility is exactly {kind,module}: public requires null; restricted requires
an exact {crate,definition} module reference. Crate0 must refer to a nested
local module; a positive crate must exist in the loaded table and have a u32
definition. This is visibility data, not a grant or verified external content.

reexports is a list <=16 preserving chain order. Each has exactly kind,target.
single/glob require a known local/external resolution target whose target_kind
is use; extern-crate requires extern_crate. Target uses the same four fields
and reference checking; no alias/name inference. macro-use/macro-export require
explicit null, preserving their lack of DefId as a distinct representation
gap. No additional macro origin information is implied.

Each normal children list is sorted strictly by each whole canonical binding
encoding (duplicate encodings refuse). ambiguities is a canonical-byte sorted
unique list of exact {main,second} child pairs with distinct encodings; retain
both roles, never choose one as resolved. <=1024 total child records including
both sides of all ambiguities and <=128 total ambiguous pairs. Future native
production must independently enforce these budgets and canonical ordering;
if hygiene erasure creates indistinguishable records it must refuse rather
than silently deduplicate. Ident hygiene/precise macro reconstruction, glob
members, stripped cfg, use-tree edges and callable effects are not projected.

## Frozen partial output and controls

Return frozen nested projections/module/binding/visibility/reexport/ambiguity
records and original canonical bytes. describe emits only profile, identity,
module/binding/ambiguity/unknown-resolution/unknown-namespace/reexport/missing-
table counts and fixed limitations; never names or compiler source strings.
Retain the nested use snapshot's unknown count separately so this view cannot
silently clear an inherited unknown prefix.
Producer origin unauthenticated; source/dependency/semantic completeness not
established; table coverage data-only; identity hygiene, glob members, stripped
cfg and effects not projected; capability/eligibility not evaluated. Empty or
invented consistent data can decode without a compiler and grants no authority.

Use inert packets for both profiles, local/external namespace and reference
integrity, private visibility and reexport identity, unknown/missing tables,
ambiguity roles, complete module coverage, frozen results, no host access,
exact schema/context/types/canonical encoding and global budgets. Meaningful
coverage, full VER35/registry controls, Ruff/docs/lessons/changelog and required
independent read-only security review before push. Native fixtures/installed
production and measured native coverage follow separately; do not imply them.
No executable evasion payload, package qualification, registry, hardware-key,
account or enrollment operation. F13 unavailable. Parent #21158/#21161/#21184/
#21286. Existing unknown prefixes and all original trust assumptions remain.

## Standalone delivery

This main-based slice delivers the pure byte receiver after #21358 only.
Native fixtures, installed views and measured native producer coverage remain
separate warehouse work under #21289; none is supplied or qualified by this PR.
The five implementation/documentation/registry/changelog files retain their
reviewed0b176ba51f bytes. No executor, host provider, package, workflow, gate,
F13 or publication behavior changes. Consistent invented data grants no authority.
