# VER35az — Closed core/alloc import snapshot refusal policy

#21270 adds an independent pure policy consumer after the data-only resolved
extern receiver. Zero std counts alone are not a capability or purity verdict.
This slice checks a finite declared/loaded crate snapshot, with all source,
dependency, body/effect, producer-origin and coverage assumptions left visible.

## Closed data input and decision

New ver35_core_import_policy.check_core_imports(payload) accepts exact immutable
canonical projection bytes only. Always call decode_extern_projection with the
fixed core-alloc-v1 context, which independently validates complete local extern
declaration coverage, the nested definition inventory, loaded crate table,
resolved references, unique stable IDs and resource bounds. Do not accept a
caller-built projection/dataclass, dictionary, profile or allowlist override.
Translate malformed/unsupported data into bounded fixed ImportPolicyError.

Inspect actual resolved crate-table names, never aliases or declaration text
as substitutes for loaded identities. Any loaded std crate refuses even when
unbound or aliased benignly. Any unresolved binding refuses. A loaded crate
whose name is outside the fixed core,alloc,compiler_builtins baseline refuses.
Duplicate loaded names refuse as ambiguous even if the underlying decoder's
data contract permits them. A declared std name also refuses: renaming its
resolved table entry in invented data cannot clear an explicit std declaration.
Self aliases and aliases named std for core/alloc are not themselves loaded
std identities; preserve this distinction. No host service, backend or CLI.

Success returns a frozen metadata-only ImportSnapshotCheck retaining the
projection identity and declaration/loaded/self/unprojected-use counts. The
fixed observation is known-import-obligations-satisfied-data-only, never pure,
safe, eligible or authenticated. Preserve producer_origin not-authenticated,
semantic/dependency/source-binding completeness not-established and capability/
eligibility not-evaluated. Empty invented snapshots may satisfy this finite
data predicate without establishing any broader result. Counts of unprojected
use declarations stay visible and do not silently become resolved call edges.
No raw declaration/alias/source text or decoded packets in descriptions.

The baseline crate-name set is a closed snapshot policy, not an attested crate
hash allowlist or statement about allocator/compiler-builtins effects. Exact
tool/sysroot/dependency/source/body/evidence/policy/owner closure is separate.
No mapping of compiler-local IDs across independent compiler invocations.

## Controls, actual data and later integration

Use inert canonical packets admitted by the full core projection decoder.
Test aliased std, loaded-unbound std, unresolved bindings, unreviewed loaded
names, duplicate names, declared-std/table drift, core aliased std, self aliased
std, normal core/alloc/compiler_builtins tables, wrong contexts, malformed and
oversized input, frozen descriptions, no host computation and empty invented
data. Do not generate an executable evasion payload. Check actual retained
installed core projection bytes separately; that is data inspection, not a new
authenticated receipt. Aim for full meaningful new-core branch coverage, Ruff,
registry/docs/changelog and independent read-only review before push.

Later application integration must re-admit exact retained raw streams and
bind the policy to the existing fixed compiler/native/source/tool/image and
cleanup premises, versioning strengthened output. Do not silently upgrade old
data-only captures. That integration and actual locked fixture runs are outside
this first pure slice. F13 remains unavailable; no package qualification or
registry/key/enrollment/account action. Parent #21256/#21158.
