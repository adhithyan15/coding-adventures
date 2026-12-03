# VER33i — ADL-004a.7g proposed B8 core-support manifest

**Status:** Proposed finite-manifest specification for review. It does not revise VER33 §5.2,
authorize implementation, or emit an artifact. The previously reviewed helper ABI specifications
remain the source of truth for each member; this document proposes their single physical
materialization and its acceptance boundary.

## 1. Proposed complete companion

The proposed `adl-core-support.pif` is exactly one file appended after the immutable B7 prefix
and before the still-unpublished L4 list and L5 fixed families. Its imports are the seven B7
predecessor digests, in order. It is the eighth physical file in the chain (B8); it does not
replace, rewrite, or insert before a predecessor file.

B7 is exactly `[prelude.pif, adl-core.pif, adl-nat.pif, adl-int.pif,
adl-int-additive.pif, adl-int-multiplicative.pif, adl-order.pif]`. Their predecessor byte strings
and hashes stay unchanged. Any later chain using B8 appends it after this full prefix; shorter
previously signed prefixes remain as they are. `adl-core-support.pif` is not a role pin,
allow-list entry, signature, Claim, or authorization in this proposal.

The file has exactly 21 declarations in six interleaved groups: each definition is immediately
followed by that definition's universal immediate equation declarations, in the order below. No aliases, private
helper declarations, reflection theorem, or unrelated declaration may appear between or after
these groups.

| Order | Definition | Immediately following equation declarations |
|---|---|---|
| 1 | `Adl.Option.isSome` | `Adl.Option.isSome_none`, `Adl.Option.isSome_some` |
| 2 | `Adl.Bool.beq` | `Adl.Bool.beq_false_left`, `Adl.Bool.beq_true_left` |
| 3 | `Adl.foldRange` | `Adl.foldRange_zero`, `Adl.foldRange_succ` |
| 4 | `Adl.Option.beqBy` | `Adl.Option.beqBy_none_none`, `Adl.Option.beqBy_none_some`, `Adl.Option.beqBy_some_none`, `Adl.Option.beqBy_some_some` |
| 5 | `Adl.Result.beqBy` | `Adl.Result.beqBy_ok_ok`, `Adl.Result.beqBy_ok_err`, `Adl.Result.beqBy_err_ok`, `Adl.Result.beqBy_err_err` |
| 6 | `Adl.Prod.beqBy` | `Adl.Prod.beqBy_mk_mk` |

This inventory is six definitions plus fifteen theorems. Every equation is the immediate
constructor or defining equation in its helper's reviewed ABI specification. The groups do not
state or prove comparator reflection. In particular, `Adl.Bool.beq_spec` is a separate
proof-side obligation; its private-only preparation specification was reviewed in historical
revision `3f141994898a17fba12204fe9deaa7c6da7baa10`. Neither that specification nor an
implementation is included or made a prerequisite here. The three generic comparator groups
accept arbitrary callbacks
and do not imply equality reflection for `Option`, `Pif.Result`, or `Prod`. The transient theorem
`AdlProof.Bool.beq_spec_both` is described only by that separate proof-side specification. It is
not a B8 declaration. An eventual local Claim uses `Adl.Bool.beq_spec` with goal id
`adl.bool.beq_spec`; any proof-side bytes and evidence adopted with B8 must be regenerated and
rechecked against the full B8 base.

## 2. Normative member specifications

For each row, use the exact ABI, raw binder visibility and ordering, body, equation telescope,
universe levels, and constructor-argument order from its cited reviewed specification. This
manifest does not redefine those terms or allow a producer to infer a different ABI from kernel
definitional equality.

| Group | Normative specification and reviewed revision |
|---|---|
| `Option.isSome` | VER33 §5.2, ADL-004a.7a, final ABI/equation naming revision `530c13486b9dab6c29a7bd3eaf01a56f1ed7f318` |
| `Bool.beq` | VER33 §5.2, ADL-004a.7b, `1eb7b6a4b88f765d56cead0efe12346fd86f8eb9`, with comparator-selection clarification `15d667f10a71e6ff141cc0fdfff625ee8e03233c` |
| `foldRange` | VER33 §5.4 member contract; ADL-004a.7c, final preparation contract `276f77389ab3478d78b652f0ce71a64b23c93c63` |
| `Option.beqBy` | VER33f §1–3, ADL-004a.7d, final ABI/witness contract `9b2bc98f8acd59d10117da2b181c5c0b94803469` |
| `Result.beqBy` | VER33g, “Proposed ABI and definition” and “Transient declaration inventory”, ADL-004a.7e, final ABI contract `4957cf0b19898a5802ca0148c5c01efbdb214ece` |
| `Prod.beqBy` | VER33h §2–3, ADL-004a.7f, final ABI contract `84d64b4d731ce766173f199e0cba841541558223` |

The preparation obligations in those specifications remain in force for their corresponding
member: exact B7 prefix, independent full type checks, raw wire-binder checks, representative
ground reductions, kernel-refused forged equations, empty axiom footprints, and the standard
reviewed-file check. This combined-file proposal adds the cross-member checks in §4; it does not
replace a member's exact tests with a weaker combined smoke test.

## 3. Generator and fixture boundary

Only after all three implementation prerequisites in §5 receive explicit approval may the
implementation add one public `generate_core_support(prefix)` generator, following the
complete `generate_order(prefix)` convention. It accepts exactly the seven B7 byte slices and
returns one complete PIF text with their ordered SHA-256 imports. Wrong prefix arity is rejected
before hashing any supplied bytes; empty-prefix-file and import-limit errors retain the existing
`LayerInputError` behavior. The existing reader import limit is `MAX_LAYER_IMPORTS = 64`; do not
invent a different import cap or a second cap for this seven-file input.

The generator emits no partial helper file. It must reuse the reviewed helper body/equation
builders rather than independently reimplementing their terms. Where the private standalone
preparations remain useful, they should keep producing their existing transient B7 bytes from
those same internal builders. Factoring builders must not alter their reviewed types, wire binder
flags, private-output checks, or any B7 bytes. Reuse is a source-structure constraint, not a reason
to make internal builders public API.

Add one CLI mode, `--core-support`, taking exactly seven paths in B7 order. It follows
`--order`: argument-count refusal occurs before opening inputs; each path must be a regular file;
each input read uses the existing bounded read of 64 MiB per file (`MAX_PIF_INPUT_BYTES`),
including the read-time `limit + 1` check. Do not add or imply a new aggregate input limit or
generated-output limit. The mode writes the same deterministic bytes as the API.

The admitted implementation adds one committed fixture at
`code/specs/data/pif/adl-core-support.pif`. It is regenerated byte-for-byte by both the API and
CLI. The Go build-tool repository-input registry adds this exact path to the existing
`rust/adl-prelude` inputs; it does not use a glob. Tests must prove that this path selects
`rust/adl-prelude`, a lookalike suffix/prefix selects none, language filtering still applies, and
the registered fallback/hash input list contains the exact fixture path. Existing B7 input
routing remains intact, including the shared prelude consumer.

The public generator uses only dependencies required by the emitted writer/hash path. Kernel,
reader, printer, and footprint checks stay in dev/test dependencies; do not promote test-only
crates into production dependencies. Build metadata lists any direct source/test inputs using
the existing package-specific conventions. This specification does not authorize new transitive
dependencies.

## 4. Complete B8 acceptance

The combined fixture is read after B7 with exact ordered imports and must produce exactly the
21 names in §1, in exactly that declaration order, with each `Definition` immediately followed
by its specified `Theorem` kinds. The file declares no goals. Every declaration's full type is
independently constructed in a separate `ProofSide` expected-type file that imports exactly the
eight physical files B7 plus the generated companion, in order. The expected file binds each
imported constant at its literal full type, without calling the producer's type builders. For all
21 types, compare the canonical binding CTE bytes before any normalization or reduction, in
addition to kernel acceptance and type/kind checks. Inspect raw PIF records separately for every
definition/theorem telescope and every helper-specific callback, constructor, recursor motive,
and minor-premise binder visibility. Do not infer wire flags from the kernel's interned
expressions, whose binder metadata may be erased or retain an earlier representative.

Check the B8 applications' explicit type arguments and argument order from their raw expression
records. Separately check the native `Option`, `Pif.Result`, and `Prod` constructor signatures'
binder flags in the B7 records that own them; do not change native constructor metadata to make a
B8 application type-check.

Require deterministic API and CLI fixture regeneration, the standard `check_reviewed_file`
roundtrip, and empty transitive axiom footprints for all 21 declarations. Load the actual B8
fixture after the exact B7 chain; the separate expected-type file imports all eight loaded files,
not the seven-file B7 prefix alone. Test the exact declaration inventory in both the generator
output and reader report.

Retain each member's ground cases and forged-equation control from §2, and run the union through
the complete B8 environment. In particular, the combined checks must retain: the `foldRange`
0/1/2 accumulator/index-order discriminator; all four Bool equality inputs; the distinct
asymmetric and non-reflexive callback cases for `Option.beqBy`; both constructor orders and
different universe assignments for `Result.beqBy`; and the independent component callbacks and
universe-sensitive case for `Prod.beqBy`. A well-typed wrong immediate equation for each member
must be refused by the kernel when a candidate B8 file with the correct B7 imports and preceding
declarations is read. These are tests of definitions and equations, not claims that arbitrary
callbacks reflect equality.

For prefix boundaries, reject too-short and too-long B7 lists before hashing, reject each empty
entry through the existing error, and reject a valid-length but reordered B7 prefix at the
reader's ordered-import boundary. Existing B7 fixture bytes and digests must compare unchanged.
The output must satisfy the ordinary PIF reader and printer limits; do not claim a larger bound
than the current PIF implementation provides.

## 5. Explicit hold and non-claims

This manifest is a proposal for one finite core-support inventory. Implementation has three
independent prerequisites: (1) all six member implementation leaves and their required tests are
separately approved; (2) this manifest is approved; and (3) a separate reviewed amendment
enumerates and adopts the exact six-member inventory in both main VER33 §5.2 and the authoritative
backlog `VER-BACKLOG.d/warrant-adl.md`. This standalone proposal fulfills only the second
prerequisite. Approval of it and the six implementation leaves alone does not authorize code.
Until all three prerequisites are complete, no B8 generator, CLI mode, fixture, API, or source
lowering may be implemented. Approval does not itself publish or sign the file; materialization
must still pass all §4 acceptance checks as one complete unit.

The file is not inserted before or among its seven predecessor files; it does not retroactively
change any existing fixture, digest, pin, signature, or short-prefix result. It adds no role
allow-list entry or signed authorization. It provides no `beq_spec`, Bool reflection proof,
Option/Result/Prod reflection law, G4 evidence, source/evaluator equivalence, ADL-004a completion,
or ADL-008a completion. Any signed model adopting B8 must name the new full prefix and be
regenerated and authorized for that exact base under VER32 §3.7.
