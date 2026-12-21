# Resolved extern-crate declaration data

`ver35_extern_projection.decode_extern_projection(payload, profile=...)` is a
pure bounded receiver. It preserves a validated complete legacy definition
inventory and accounts for every extern_crate declaration exactly once as
external, local-self or unresolved. It keeps source-declared and local alias
names separately from the resolved crate number/name/stable ID.

Trusted callers explicitly select fixed-fixture or core-alloc-v1. The latter
maps its nested inventory to the existing installed-codec schema; no legacy
API or native capture is silently broadened. Packet/compiler/invocation
fields, counts/types/indices/names/identities and canonical JSON are closed.
Stable crate IDs are64-bit structural identifiers, not cryptographic source
or artifact identities. Loaded-but-unbound crates and unprojected use
statements remain visible. Unsupported names or representations refuse.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_extern_projection.py

Frozen results retain immutable tuples, canonical bytes and the validated
inventory. Metadata summaries count actual resolved std bindings from table
names, not aliases. A harmless-looking alias that resolves to std remains std;
an alias named std can refer to self/core instead. Loaded std rows are counted
even when no local extern declaration refers to them. Unresolved declarations
are never discarded. Matching invented empty data still returns only
not-authenticated/not-established/not-evaluated assurance states.

This receiver implements no native HIR/resolver producer, source binding,
module/use/cfg/dependency/body/instance/dispatch/allocator/sink analysis,
known-std approval policy, build receipt or publication authorization. It
acquires no filesystem/process/network/provider/backend. A future rejection
rule may reject known std imports but cannot certify purity from absence in
this projection. Full native and installed evidence/coverage/policy/owner
closure remains under #21262/#21256/#21161. F13 stays unavailable. See
[VER35at](../specs/VER35at-resolved-extern-data.md).

[VER35ek](../specs/VER35ek-direct-extern-import-controls.md) uses original-byte
fixtures without imported host or limit replacement. Complete3000-binding
vectors are admitted in both profiles. The4096-definition bound includes the
module root; a literal4095-binding vector independently admits that inventory
but exceeds the outer512KiB cap. This is not a general maximum-population proof.
Repeated4096-entry lists reach later declaration-coverage refusal;4097 reaches
the count guard. Those repeated lists are not complete valid contexts. Closed
APIs and callback-object refusal are separate from host-isolation evidence.
