# Projected external MIR definition identities

`ver35_mir_callees.decode_callees(payload, profile=...)` is a host-free bounded
receiver for a separate external-definition catalog. It independently admits
the complete embedded MIR v1 snapshot and preserves that existing schema,
including function-pointer, unavailable-body and unprojected-key obligations.

The catalog contains exactly one ordered row per distinct projected nonlocal
FnDef(crate,index) pair. Repeated calls retain their original blocks and share
one catalog row. Typed callable categories and fixed-width crate/local hashes
are structural data only: no symbol names, pretty/Debug paths or effect policy.
Crate hashes match the nested table; unique crate identities and within-crate
definition hashes reject structural collisions in this separate profile.

Rust's64-bit stable crate/local definition hashes are not cryptographic source,
body, metadata or provenance authentication. A callable category establishes
no ABI, safe/unsafe, foreign-code, generic instance, trait/callback or effect
property. Future native production and independently rooted SDK/source/effect
summaries must bind these claims before policy decisions.

Frozen results retain nested MIR and canonical bytes. Descriptions expose
counts/identity plus unprojected generic arguments, unresolved instances,
unanalyzed statement effects, unestablished metadata/source/semantic binding,
unauthenticated origin and unevaluated capability/eligibility states. Empty
invented data never becomes an approval. No native producer, host backend,
CLI/store/executor, package execution, registry/key/account or F13 qualification
is added here.

[VER35eq](../specs/VER35eq-direct-external-callee-controls.md) uses original-byte
controls without lowered limits or cold-import/host/sys.modules substitution.
Both profiles admit a complete1024-pair catalog with1024 matching typed calls.
The literal2048-block nested MIR is admitted separately while its2048-pair
outer catalog exceeds512KiB and refuses. Repeated2048 pairs with distinct
literal structural labels reach later coverage/order refusal;2049 reaches
the count guard. These repeated lists are not complete valid catalogs or a
general maximum-population proof. Labels are inert data, not authenticated
hashes or a hash-function collision exercise. Real JSON transport/structure
controls and closed provider/callback-object checks preserve all unqualified
states; they do not establish compiler origin, host isolation or complete effects.
