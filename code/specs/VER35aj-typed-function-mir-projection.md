# VER35aj — Typed function MIR projection data contract

Receiver prerequisite #21245 under #21244/#21184/#21161. This first slice
accepts structural data only. It implements no native producer, installed
projection, call graph, effect certification or release authorization.

## Pinned compiler research and future producer boundary

Rust1.100.0 commit0ef1bc386059596dada8fb65b50425aab2ea637a defines mir_keys as
real HIR body owners plus function constructors and synthetic coroutine bodies,
excluding global-assembly fake bodies. Earlier THIR/MIR query values can be
stolen. optimized_mir is the post-pass representation ready for codegen and
explicitly panics for ordinary constants; constructors take a separate path.
Do not query arbitrary definition indices or incomplete anonymous-constant
spans/bodies. Pinned sources: rustc_middle/src/queries.rs and
rustc_mir_transform/src/lib.rs at that exact commit.

The future producer selects only Fn/AssocFn definitions in mir_keys for
optimized_mir, under the existing fixed opt-level0/panic-abort configuration.
Every other MIR key remains an explicit unprojected obligation, and Fn/AssocFn
definitions without MIR keys remain unavailable obligations. This is a partial
function terminator projection, not all executable bodies or instances. The
future native producer must separately enumerate this actual key set, retain
same-invocation final definitions and refuse unsupported forms/budgets. This
receiver cannot establish that producer claims match compiler/source reality.

## Canonical root and nested inventory

Raw schema ver35-function-mir-projection-v1 is canonical ASCII sorted compact
JSON with exactly one final LF. Root keys are exactly the existing VER35ag
context keys except schema/scope, plus schema, scope, mir_phase, optimization,
panic, inventory, external_crates, bodies, unavailable_functions and
unprojected_mir_keys. Existing context values and externally selected profile
are unchanged. Fixed additions:

- scope local-function-and-associated-function-terminators;
- mir_phase optimized-mir, optimization opt-level-0, panic abort;
- capability_verdict/eligibility not-evaluated and semantic_completeness
  not-established, as in VER35ag.

inventory is the complete nested VER35ag record from the same claimed compiler
invocation, independently decoded with the caller-selected fixed-fixture or
installed-codec profile. Top-level and nested crate/compiler/target/edition
context must agree. Nesting does not authenticate either record or make local
indices stable across invocations. Fixed context strings are producer claims.

external_crates is a sorted list of objects with exactly index and
stable_crate_id. Index is1..2^32-1, unique; at most1024 entries.
stable_crate_id is exactly16 lowercase hex characters. Rust's64-bit stable
crate identifier is a compiler hash, not cryptographic provenance, content
identity or authorization. This table contains exactly the external crate
indices referenced by projected callee operands, with no extra/missing entry.

## Body coverage and bounded terminator records

bodies is sorted by unique owner. Each object has exactly owner and blocks;
owner is an inventory index of kind function or associated_function.
unavailable_functions is a sorted unique array of function/associated-function
indices. These sets are disjoint and together equal every such inventory row:
the receiver rejects even one silently omitted function. Empty sets are valid
for an inventory without functions and still establish no effects.
unprojected_mir_keys is a sorted unique list of other inventory indices,
disjoint from function/associated-function rows. It retains claimed unresolved
MIR owners; the receiver cannot prove actual mir_keys membership/completeness.
Never turn an empty unprojected list into a complete-code claim.

Every body has1..2048 ordered blocks. Across all bodies, at most2048 blocks
and65536 statement counts. Every block has exactly index, statement_count,
terminator, successors and callee. Index equals array position; counts are
exact integers0..65536, never booleans. Statement operations/rvalues/types are
not projected or interpreted. Successors preserve the compiler iterator's
order and duplicates, with0..256 exact integer targets inside the same body.
There are no branch predicates, cleanup labels or path/reachability proof.

Closed terminators and allowed successor counts:

| Tag | Successor count | Callee |
| --- | --- | --- |
| goto |1| null |
| switch-int |1..256| null |
| unwind-resume, unwind-terminate, return, unreachable |0| null |
| drop |1..3| null; drop/type/effects unresolved |
| call |0..2| required operand record |
| tail-call |0| required operand record |
| assert |1..2| null; panic/condition/effects unresolved |

Yield, CoroutineDrop, FalseEdge, FalseUnwind and InlineAsm are unsupported in
this first projection. The future producer must exhaustively match the pinned
terminator enum and refuse the whole profile on unsupported variants, not omit
blocks or replace them with return/function fallbacks. The receiver refuses
unknown/unsupported tags. A supported tag does not certify its effect safety.

Callee is either exactly {kind:function-pointer,instance:not-resolved}, or
exactly {kind:definition,crate,index,generic_arguments:not-projected,
instance:not-resolved}. Numeric crate/index fields are0..2^32-1. Crate0 is
local: index must refer to function, associated_function or a constructor with
form function in the nested inventory. Nonzero crate needs the external table;
the external index has no independently verified semantic meaning here.
A FnDef operand does not resolve generic substitutions, trait selection,
virtual dispatch, shims or executable instances. Function pointers remain
unresolved. Neither operand is labeled safe/direct/pure. Unknown callee keys,
states, types and noncallable local references refuse. Noncall terminators
must have null callee; do not smuggle extra operations through that field.

## Pure receiver and fixed diagnostic states

Reuse VER35ag inventory and the shared strict host-free JSON decoder, with
512KiB raw bytes, depth12 and100000 punctuation-node limits. Retain original
inventory4096-definition bound. Budget checks happen before accepting records;
require exact canonical bytes rather than repair. All integer fields reject
booleans/negative/overflow where prohibited. No extension fields, pretty/Debug
names, paths, raw arguments, spans or source statements are accepted.

decode_projection(bytes, profile=trusted_profile) returns frozen data and the
original canonical bytes. The module/import performs no path resolution or
host filesystem/process/network/clock/random/environment/backend acquisition.
Do not add a CLI/native producer/store profile in this slice. Descriptions
expose only structural counts/identity and fixed not-evaluated capability/
eligibility, not-established semantic/source binding and not-authenticated
producer origin. Even a fabricated well-formed empty record never gains a pass.

Acceptance: all supported terminators/operand forms, nested context and
function partition, local/external linkage, ordering/duplicate/dangling/block
targets, exact integer types, successor counts, omitted/extra/unsupported keys
and states, canonical/JSON/byte/depth/node/aggregate budgets, immutable retained
data and cold host-service-refusal core import/decode. Standard-library-only
tests, high branch coverage/lint/docs/lessons/registry and independent review.
Native production and installed capture follow separately. Complete statements,
types/instances/callback/dependency/foreign/assembly/drop/panic/allocation and
implicit effects, generated interfaces, observation/Warrant/evidence/policy/
artifact/source closure and owner approval remain unresolved. F13 unavailable;
no registry, hardware/key/account/enrollment operation.
