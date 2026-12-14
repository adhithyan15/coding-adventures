# VER35co — Pure callee and resolved-import context correspondence

#21333 follows reviewed/preserved installed49-frame #21332. Its callee import
policy remains not-established: separate invocations cannot lend numeric IDs
or a clean import policy. This first slice adds pure combined data admission
only; native same-TyCtxt production and owning policy integration follow later.
Preserve existing callee/MIR/extern/inventory schemas, profiles and acceptance.

`ver35_callee_import_context.decode_context(payload)` takes immutable bytes
only, no profile/model/allowlist/source/command override or host service. Fixed
core context: outer schema ver35-callee-import-context-v1, scope
single-context-callee-import-data, profile core-alloc-v1, context_relation
single-compiler-context-data, capability_verdict/eligibility not-evaluated and
semantic_completeness not-established. Exactly two additional fields:
callees and extern_projection. Canonical ASCII compact sorted JSON plus one
LF, at most512KiB/depth18/100000nodes through the existing strict JSON reader.
No floats/duplicate keys/subclasses/extra fields/state upgrades or alternate
encoding. Both nested objects are independently canonicalized and admitted
through their unchanged receivers: callee installed-codec and extern
core-alloc-v1. Their fixed compiler/target/edition/crate/optimization/panic
contexts therefore agree without accepting caller-selected configurations.

Require exact canonical local-definition inventory bytes equal. Do not
accept an unexplained prefix/late-definition difference or silently omit it;
first investigate actual pinned query behavior before any future relaxation.
For every reported referenced external crate in the callee MIR table, require
its numeric index in this combined packet's extern table and exact64-bit
stable-crate identity equality. The extern table can contain additional loaded
but unreferenced crates, which must remain visible; absence of callee references
cannot erase known std or unresolved declarations. Do not compare external
function DefIndex with local declarations, infer names/ABI/instance/effects
from hashes or join any separately supplied compiler reports.

A valid packet is consistent structural data, not proof that its objects
came from one execution. Invented matching data, including empty data, cannot
authenticate source/SDK/metadata/compiler context, authorize a capability or
qualify a package. The later trusted producer/owner must actually use one
TyCtxt and bind exact source/tool/archive/native/output/lifecycle context.
The tag above is data, never a receipt.

Return a frozen context holding both frozen nested projections and canonical
bytes. Descriptions retain both original diagnostic descriptions, packet
identity, exact-inventory/compatible-reference-table data relation and loaded
unreferenced crate count; every original unresolved function/key/generic/
instance/statement/import/use obligation stays visible. Explicit origin not-
authenticated, source/metadata/same-execution/effect closure not-established,
capability/eligibility not-evaluated. No raw symbol/alias/source strings exposed.

Pure context admission does not itself apply an effect or import policy.
The existing closed import policy can independently inspect this combined
packet's own retained extern bytes; demonstrate loaded-unbound/benign-alias
std refusal and core/self aliases named std distinction without any purity
promotion. This does not authenticate crate names or SDK body effects.

Meaningful inert tests: independently valid equal/unequal local inventories,
missing/relabelled/mismatched referenced crate identities, extra unreferenced
loaded crates preserved, policy on this own nested extern snapshot, immutable
unknown/empty data, canonical/type/field/profile/budget/privacy and denied-host
cold import. High new-core coverage, full VER35/registry/Ruff/docs/lessons and
independent exact-head read-only review before warehouse push. No native mode,
compiler vector/source change, package execution, registry/key/account or F13
qualification. Next native production/SDK/statement/effect work stays separate.

## Independent pure-data delivery

Deliver the reviewed pure receiver and its four supporting test/docs/registry/
changelog files from7552be289ce016cb00d29fdcd9fe19f8f6e45d35 on current main,
after the existing callee and extern data receivers. Commit this complete
delivery contract before copying code. Preserve those original blob/mode bytes;
no native producer, installed owner, import-policy evaluator or compiler/source
change enters this PR. Re-run all main VER35 tests, focused coverage, registry/
Ruff/full Docs/lessons/diff checks and exact-head independent review. Keep
parent #21333 open for its separate native/installed and binding obligations.
No package/F13 or publishing qualification follows from consistent data.
