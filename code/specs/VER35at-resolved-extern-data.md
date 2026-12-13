# VER35at — Resolved extern-crate declaration data

#21262 is a bounded pure receiver under #21256/#21184/#21161, using the admitted
definition inventory and JSON core. An alias is not a resolved crate identity.
This standalone delivery specifies the independent data contract; native
production/installed composition follows separately. Do not change the legacy
definition inventory schema or certify effects.

## Context and trust

New decode_extern_projection(payload, *, profile) takes immutable bytes and
one explicit trusted profile: fixed-fixture or core-alloc-v1. The former fixes
crate ver35_definition_fixture and nested VER35ag fixed-fixture inventory;
the latter fixes wasm_leb128 and nested installed-codec inventory. This is an
explicit new projection context, not a silent broadening of existing installed
capture APIs. Expected source/artifact/tool/policy binding belongs to future
application assembly, not this receiver. No host/CLI/provider/backend exists.

The pinned native APIs for future production are
tcx.extern_mod_stmt_cnum(LocalDefId), HIR ItemKind::ExternCrate's original name
and local Ident, tcx.crate_name(CrateNum) and stable_crate_id. Crate numbers
and64-bit stable IDs are invocation-local structural identities, not source
authentication or cryptographic artifact identity. HIR/resolver/native fixture
and installed composition work follows separately; no native code here.

## Canonical closed packet v1

ver35-resolved-extern-crates-v1 has exactly the VER35ag compiler/target/edition/
capability_verdict/eligibility/semantic_completeness fields, with new schema
and scope=resolved-local-extern-crate-declarations, plus
snapshot=after-analysis, optimization=opt-level-0, panic=abort, profile,
crate_name, inventory, external_crates and bindings. Compiler commit remains
0ef1bc386059596dada8fb65b50425aab2ea637a. All three assurance states stay
not-evaluated/not-evaluated/not-established, respectively.

inventory is the complete nested canonical VER35ag object. Reuse its bounded
receiver with the explicit mapped profile; preserve every supported kind and
parent/index/payload rule. Retain its frozen canonical result. Do not discard
non-extern definitions or unprojected use statements to manufacture closure.

external_crates is an array of at most1024 rows, strictly sorted by index.
Each has exactly index (type-exact integer1..2^32-1), name (ASCII identifier
up to128 characters) and stable_crate_id (lowercase16hex). Indices and stable
IDs are unique; equal names with distinct IDs are allowed. Names use exactly
[A-Za-z_][A-Za-z0-9_]{0,127}, allowing compiler names and underscore aliases;
this validates the wire representation, not the entire Rust identifier grammar.
Unicode or otherwise unrepresented names fail closed. Keep loaded table rows
even when no local extern declaration references them: their dependency scope
is not analyzed by this projection. Never infer the real name from an alias.

bindings is an array of at most4096 rows, strictly sorted by definition.
Every nested inventory extern_crate row occurs exactly once, and no other
definition kind can occur. Each binding has exactly definition, kind,
declared_name, alias and crate. Names follow the ASCII bound above. Kinds are:

- external: crate is a positive table index, declared_name is not self;
- local-self: declared_name is exactly self, crate is the exact integer0;
- unresolved: crate is null, declared_name is not self; preserve unknowns.

Alias need not equal declared_name or the resolved external name. The original
and alias are source/resolver claims, not verified AST bytes. Local alias std
may refer to self/core; a benign alias can resolve to actual std. Multiple
declarations may reference the same crate, including aliases/underscore, and
equal local aliases in distinct definition-parent scopes are not conflated.
Refuse missing, duplicate, reordered, non-extern, out-of-range, unknown-kind,
unknown-crate, cross-profile or malformed fields/types. Unresolved bindings
are explicit data, never silently dropped or relabelled external.

Reuse ver35_json preflight with512KiB/depth12/100000-node ceilings. Refuse
non-bytes/subclasses, empty/oversized/malformed/non-UTF8 JSON, duplicate keys,
float/nonfinite/oversized numeric encodings, unknown fields/context/version
and budget violations. Require exact json.dumps(sort_keys=True,
separators=(",",":"),ensure_ascii=True,allow_nan=False)+one LF at both outer
and nested interfaces. Fixed errors contain no producer/source/caller values.

## Result, controls and explicit limits

Return frozen ResolvedCrate, ExternBinding and ExternProjection, immutable
tuples/canonical bytes and the validated frozen inventory. describe() returns
only packet identity and counts: declarations, loaded external crates,
loaded-but-unbound crates, unresolved/local-self bindings, unprojected uses,
loaded_std_crate_count and resolved_std_binding_count. Compute std counts from
resolved table names, never aliases/declared names. Keep source_binding and
semantic/dependency completeness not-established, producer_origin
not-authenticated and capability/eligibility not-evaluated, including empty
invented records with zero unresolved/known std counts. Construction of data
objects cannot mint an authority token. No policy approval/clean-pass function
is introduced in this receiver.

Controls cover both contexts, genuine-looking std aliases and inverse aliases,
self/underscore/unresolved/unbound/implicit-like declarations, complete extern
coverage, equal-name/distinct-ID crates, exact bounds/types/graph/context/
canonicalization refusals, frozen data and no host acquisition. Standard-library
only tests, meaningful branch coverage, Ruff/docs/registry/changelog/lessons
and independent read-only review precede warehouse push/PR.

This does not prove actual HIR/source/module/use/cfg/import dependency closure,
analyze bodies/instances/dispatch/allocator/sink/native effects, measure native
producer coverage, authenticate output/evidence or authorize publication.
A future narrowly scoped known-std rejection must preserve unresolved states;
absence of a projected std import cannot certify pure computation. F13 stays
unavailable; no registry, hardware-key, enrollment or account action.
