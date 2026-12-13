# VER35ci — Projected external MIR definition identities

#21318 follows current-source producer measurement #21317 under #21244/#21184/
#21161. MIR v1 already projects call/tail-call FnDef(crate,index) and unresolved
FnPtr, with unavailable functions/unprojected keys. Keep that schema unchanged.
This separate pure receiver adds only a complete structural external-definition
catalog. No native producer, effect policy, instance resolution or approval.

Pinned Rust commit0ef1bc386059596dada8fb65b50425aab2ea637a exposes
TyCtxt::def_path_hash(DefId), DefPathHash::stable_crate_id()/local_hash() and
Hash64::as_u64(). The two64-bit components are compiler structural hashes with
collision assumptions, not source/body/content/provenance authentication.
Research: compiler/rustc_middle/src/ty/context.rs,
compiler/rustc_span/src/def_id.rs and compiler/rustc_hashes/src/lib.rs. No
pretty/Debug paths, names or symbol-name allowlist enters this protocol.

`ver35_mir_callees.decode_callees(payload, *, profile)` accepts immutable bytes
and the existing fixed-fixture or installed-codec profile only. Canonical ASCII
compact sorted JSON plus one LF, <=512KiB/depth16/100000nodes through the shared
strict decoder. Independently re-encode/admit the complete nested MIR v1 object
with its original512KiB/depth12/node/function/block/statement/unknown constraints.
The outer context is exactly MIR v1's compiler/target/edition/mir_phase/opt/
panic/assurance states and crate_name, changing schema to
ver35-mir-external-definitions-v1 and scope to projected-nonlocal-fndef-identities;
exactly two extra fields: mir and definitions. Outer/nested selected crate and
fixed context must agree. Refuse alternate encoding, unknown fields/states,
non-bytes/subclasses, malformed JSON/types/duplicate keys/float/budget data.

Collect the distinct nonlocal FnDef(crate,index) pairs actually referenced by
projected call/tail-call blocks in the validated nested snapshot. definitions
has exactly one row per such pair, no local/missing/extra row, strictly ordered
lexicographically by pair, at most2048rows. Repeated occurrences of one callee
coalesce only in this catalog; every original block remains in nested MIR.
Each row has exactly crate (integer1..2^32-1), index (integer0..2^32-1),
definition_kind, stable_crate_id and local_path_hash. Hash fields are exact
16lowercase hex strings. Crate hash equals that nested external crate row.
In this new profile require unique nested stable crate IDs and unique local
path hashes for distinct definitions within each crate; cross-crate local-hash
reuse is allowed. These are explicit structural collision/consistency guards,
not cryptographic authentication and not a change to MIR v1 acceptance.

definition_kind is exactly function, associated_function or function_constructor,
describing the selected callable category. It establishes no ABI, safe/unsafe,
foreign-code, generics, trait selection, executable instance or effect property.
The native producer must later check pinned actual DefKind variants rather
than infer category from names. Extra source/Debug/path/approval metadata refuses.

Return frozen external-definition rows and projection with frozen nested MIR,
tuple rows and retained canonical bytes. describe() exposes only packet identity,
external definition/referenced-call counts, nested unresolved FnPtr/unavailable/
unprojected counts and fixed structural-only/metadata-and-source-unbound/
unauthenticated/generic-arguments-unprojected/instances-unresolved/semantics-
incomplete/capabilities-and-eligibility-unevaluated states. A fabricated valid
empty record gains no clean-pass or grant. No host backend/import/service/CLI.

Tests: both profiles, complete pair accounting and repeated occurrences,
kind/hash/order/type/extra/local/dangling/context/uniqueness/collision refusals,
cross-crate hash reuse, unknown preservation, empty invented data cannot approve,
canonical/schema/byte/depth/node/row ceilings, fixed error privacy and immutable
metadata, cold import/decode with denied host services. High meaningful coverage,
full VER35/registry/loading/Ruff/docs/lessons/changelog checks and independent
exact-head read-only review before warehouse push. Native/installed/tool/effect/
source binding follows separately, preserving64KiB source budget. No native or
package execution, new store/executor, registry/key/account/F13 qualification.
