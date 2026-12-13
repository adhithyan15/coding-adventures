# VER35ag — Typed local definition inventory data contract

Bounded receiver extraction: #21295; parent native-inventory program: #21236.

First bounded implementation slice of #21236 under VER35aa/#21161/#21184.
Define an independent receiver before the native compiler producer. This
receiver establishes canonical structure only, not that an untrusted producer
enumerated the actual source correctly, and never certifies package effects.

## Closed record and expected context

Raw inventory is canonical ASCII JSON, sorted object keys, compact separators
and exactly one final LF. Top-level keys are exactly capability_verdict,
compiler_commit, crate_name, definitions, edition, eligibility, schema, scope,
semantic_completeness and target. Fixed values:

- schema ver35-local-definitions-v1;
- scope compiler-local-definitions-after-analysis;
- capability_verdict and eligibility not-evaluated;
- semantic_completeness not-established;
- compiler_commit0ef1bc386059596dada8fb65b50425aab2ea637a;
- edition2021, target x86_64-unknown-linux-gnu.

The trusted caller must select an external expected profile: fixed-fixture
expects crate_name ver35_definition_fixture; installed-codec expects
wasm_leb128. Never derive expected context/profile from the record itself.
These compiler/context strings are producer claims, not authenticated binary
origins or cryptographic source identities. Source/archive/tool/driver/runtime/
invocation binding belongs to the future application assembler and verifier.

## Definitions and payload vocabulary

Definitions is an ordered array of1..4096 entries. Every entry has exactly
index, kind, parent and payload. Index is an exact integer equal to its array
position; booleans are not integers. Entry0 is module, parent null, payload{}.
Every other parent is an exact integer in0..index-1. This establishes a rooted
acyclic shape with no duplicate/dangling indices. It does not prove semantic
parent-kind relationships, actual source coverage or callable instances.

The supported Rust1.100 DefKind mapping is explicit:

| Rust variant | Record kind | Payload |
| --- | --- | --- |
| Mod | module | empty |
| Struct, Union, Enum, Variant, Trait | struct, union, enum, variant, trait | empty |
| TyAlias, ForeignTy, TraitAlias, AssocTy, TyParam | type_alias, foreign_type, trait_alias, associated_type, type_parameter | empty |
| Fn, Const, ConstParam | function, const, const_parameter | empty |
| Ctor | constructor | form:function/constant, owner:struct/variant |
| AssocFn, AssocConst | associated_function, associated_const | empty |
| ExternCrate, Use, ForeignMod | extern_crate, use, foreign_module | empty |
| AnonConst, OpaqueTy, Field, LifetimeParam | anonymous_const, opaque_type, field, lifetime_parameter | empty |
| GlobalAsm | global_asm | empty; effects unresolved |
| Impl | impl | trait_impl: exact boolean |
| Closure, SyntheticCoroutineBody | closure, synthetic_coroutine_body | empty |

Payload is an object with exactly the specified keys or empty. Payload strings
are only the closed vocabulary above. Static, Macro and TestBinderConstraints
are unsupported in this first data profile, including their variant payloads;
the future producer must refuse the whole profile rather than omit them or
emit an unknown/function fallback. A later supported-kind/payload expansion
requires a reviewed versioned policy change. The receiver likewise refuses
unknown kinds, keys, arbitrary extension data and qualification overrides.

Include non-callables and implicit standard-library imports. Local definition
indices identify only one compiler invocation/crate; they are not stable
cross-build or cryptographic identifiers. Pretty names/paths are deliberately
absent. No span/body query on incomplete anonymous constants is implied.
External definitions, monomorphized instances, call edges, dynamic dispatch,
callbacks, native/FFI/intrinsic/assembly and implicit drop/panic/allocation
effects remain unresolved regardless of inventory shape.

## Parsing, resource and interface boundary

Bound raw bytes512KiB, JSON depth8 and structural punctuation nodes65536.
Reuse the independently merged VER35ay shared host-free JSON decoder:
duplicate keys, floating/exponent/nonfinite values, malformed/invalid-UTF8 or
over-budget JSON refuse before schema acceptance. The shared decoder's
absolute ceilings are16MiB/32depth/100000nodes and integer token4300characters;
consumer limits must be explicit positive exact integers within those caps.
The integer cap makes the existing Python3.12 default conversion ceiling an
explicit invariant. This bounded extraction consumes that existing helper;
diagnostic-store consumer migration and static CAS02 profiles remain separate.

After strict field/type/context checks, require exact canonical bytes. Reject
alternate whitespace, key/number/string spellings, BOMs, extra lines/data and
noncanonical escapes. Do not repair/canonicalize hostile input and call it
accepted. All refusals use fixed text without raw input or local paths.

The reusable receiver accepts bytes plus the trusted profile and returns
frozen definitions/payload data and the exact canonical inventory bytes.
It performs no filesystem/process/network/environment/backend acquisition.
Core import likewise must not resolve host paths or assemble a backend. A
separate ver35_definitions_cli.py application module may read one bounded path through the existing
safe descriptor reader, then print only unqualified identity/count/kind-count
metadata. Descriptions are not a restorable digest-only store or authorization.
Keep even isolated-CLI path bootstrap and host-reader imports out of the
reusable ver35_definitions.py core module, rather than relying on conditional
execution to distinguish that authority.

Acceptance: complete closed-kind/payload fixtures; root/index/parent/context/
unknown/qualification/type/canonical/JSON/resource refusals; immutable retained
bytes; pure-core host-service refusal mocks; CLI privacy and exact profile;
existing shared JSON regressions; lint/docs/
lessons/coverage and mandatory independent review. No native producer or actual
installed inventory is introduced by this receiver slice. Future producer,
full effects/generated interfaces/independent runtime/Warrant/evidence/policy/
artifact and hardware approval remain required. F13 unavailable; no registry,
key/account/enrollment operation.
