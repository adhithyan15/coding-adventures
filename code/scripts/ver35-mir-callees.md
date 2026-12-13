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
