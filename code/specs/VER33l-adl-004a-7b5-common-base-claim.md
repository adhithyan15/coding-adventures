# VER33l — ADL-004a.7b.5 common-base Nat/Int/Bool reflection Claim

**Status:** Reviewed bounded contract; no implementation, signed evidence, or release decision.

**Depends on:** the exact B8 core-support candidate and acceptance in VER33i, the individual
Nat/Int Claim conventions in VER33 §5.10 and the Bool proof/Claim contracts in VER33j, and the
candidate B8 role replay in VER33k. This spec composes the three reflection goals over one
common base. It does not discharge the full Warrant model or G4.

## 1. Purpose and immutable B8 base

The existing Nat, Int, and Bool APIs/tests exercise separate chains. Their Claim files cannot
be concatenated: E8 permits one final Claim file in a chain, and a Claim file is last. This
slice defines one ordered candidate chain that regenerates all required proof-side material
and has one final Claim file containing all three public reflection declarations and goal
records. It reuses the established proof terms and exact goal meanings; it does not combine or
import the three earlier local Claim files.

The signed-base candidate is the exact eight-file private B8 snapshot below. Digests cover raw
PIF bytes, including line endings, at the repository-relative paths under `code/specs/data/pif/`;
they do not state that these files are available on `main`. Do not reread another tree or
substitute a shorter fixture.

| Index | Role | Member | SHA-256 |
|---:|---|---|---|
| 0 | `prelude` | `prelude.pif` | `f8df112e5288c86e813d3794b65d3d50554304379071471c2ad7e87c406264c2` |
| 1 | `adl` | `adl-core.pif` | `e8188bf0336ab191f1f6cdbe670aa471be55630760fd13d6625a928613b295dd` |
| 2 | `adl` | `adl-nat.pif` | `f7cdf84c6aade7723e66d017d7ed32efb7fd0481619b02d8a030aad8f8be8520` |
| 3 | `adl` | `adl-int.pif` | `683109a417d22ad78d2eb41244db44441d62128cff8c633df2cc304a68748fac` |
| 4 | `adl` | `adl-int-additive.pif` | `2c49e1c1387167ade71a6ec9a6cc86db38e42124f7ffb0d46da6ef2be52b36ee` |
| 5 | `adl` | `adl-int-multiplicative.pif` | `0b7f6af17d5289c4b7aacd1c129168268f89d67f60e81e7364efb997ed0c5ab0` |
| 6 | `adl` | `adl-order.pif` | `1e9dd8c75c5e600eb70fe29dbf9f22dcbf0444efee56db1c0feec2073abfd180` |
| 7 | `adl` | `adl-core-support.pif` | `47b5c487be3b71ab26ac8a02cebb008533b5dc5962f080900fa72e2bf4a7e436` |

The VER32 §8.3 environment fold is a raw-digest fold. Let
`H0 = SHA-256(ASCII("pif-env-1\n"))`. For each physical file digest `Di` in E8 order,
`Hi = SHA-256(raw32(H(i-1)) || raw32(Di))`. Roles are validated separately and are not bytes
in this fold. Applying that recurrence to the eight exact files gives base fold
`08d9a8cc6fb746ac3fcb74e6ccd71ec3c77736edada489453c69af781083c7c4`. These values describe
the current candidate fixture, not an accepted or signed base. All later base files append
after B8. A proof, Claim, or rules file is never inserted into or treated as part of B8.

## 2. One ordered chain

Every generated file imports every earlier physical file digest, in physical order, as
required by VER32 §3.7 E2. All proof-side material is regenerated against the actual complete
prefix; none of the shorter B4/B7/B8 helper or Claim fixtures may be imported in this chain.

| Chain indices | Role | Candidate member name | Contents | Exact imported prefix |
|---:|---|---|---|---:|
| 0–7 | `prelude`, then seven `adl` | Members listed in §1 | Immutable raw bytes listed in §1 | — |
| 8 | `proof` | `adl-proof-helpers.pif` | Shared helpers: `AdlProof.false_ne_true`, `AdlProof.succ_congr`, and `AdlProof.nat_beq_self` | 8 B8 digests |
| 9 | `proof` | `adl-nat-beq-reflection.pif` | Nat soundness/completeness: `AdlProof.Nat.beq_sound` and `.beq_complete` | 9 prior digests |
| 10 | `proof` | `adl-int-beq-reflection.pif` | Int constructor congruence, self-comparison, soundness, and completeness helpers | 10 prior digests |
| 11 | `proof` | `adl-nat-beq-spec-pair.pif` | Nat pair `AdlProof.Nat.beq_spec_both` | 11 prior digests |
| 12 | `proof` | `adl-int-beq-spec-pair.pif` | Int pair `AdlProof.Int.beq_spec_both` | 12 prior digests |
| 13 | `proof` | `adl-bool-beq-spec-pair.pif` | Bool pair `AdlProof.Bool.beq_spec_both` | 13 prior digests |
| 14 | `claim` | `adl-beq-spec-claims.pif` | The single final Claim file with the three declarations and three goal records in §3 | 14 prior digests |

Thus the candidate chain has 15 physical files, with role order `prelude, adl × 7, proof ×
6, claim`. Each helper/pair file has no goal records or axioms. Its declarations must be
kernel-checked with empty transitive axiom footprints. The final Claim file is the only Claim
role and the only file carrying goal records.

The helper order preserves the actual dependencies: Nat directions use the shared Nat
self-comparison helper; Int directions use those Nat directions and the shared contradiction
helper. The Nat and Int pair proofs use their respective checked direction constants. The Bool
pair is the closed nested `Bool.rec`/`Eq.rec` proof from VER33e; it does not use a helper or
direction constant from the preceding proof files. Its common-chain version must nevertheless
use a fresh writer and import all 13 preceding files. Reuse the reviewed internal Bool proof
builder without changing the existing singleton API's eight-file arity. These extra prefix
imports do not change any target proposition. All proof files are unsigned ProofSide material
containing only the specified proof declarations, with no definitions, axioms, or goal records.

## 3. Three direct public propositions

The one Claim file declares exactly these direct theorems (default binders, no universe
parameters) and goal IDs. The target must not be abbreviated by a proof-defined alias or depend
on a proof declaration. Claim declarations and goal records are emitted in ASCII claim-ID
order: Bool, Int, Nat.

```text
Adl.Bool.beq_spec : ∀ (a b : Bool),
  And (Eq.{1} Bool (Adl.Bool.beq a b) Bool.true → Eq.{1} Bool a b)
      (Eq.{1} Bool a b → Eq.{1} Bool (Adl.Bool.beq a b) Bool.true)
goal id: adl.bool.beq_spec

Adl.Int.beq_spec : ∀ (a b : Int),
  And (Eq.{1} Bool (Adl.Int.beq a b) Bool.true → Eq.{1} Int a b)
      (Eq.{1} Int a b → Eq.{1} Bool (Adl.Int.beq a b) Bool.true)
goal id: adl.int.beq_spec

Adl.Nat.beq_spec : ∀ (a b : Nat),
  And (Eq.{1} Bool (Adl.Nat.beq a b) Bool.true → Eq.{1} Nat a b)
      (Eq.{1} Nat a b → Eq.{1} Bool (Adl.Nat.beq a b) Bool.true)
goal id: adl.nat.beq_spec
```

The producer writes each Claim body as the nullary constant for the matching pair in §2:
`AdlProof.Bool.beq_spec_both`, `AdlProof.Int.beq_spec_both`, or
`AdlProof.Nat.beq_spec_both`. This is the producer's exact body convention. The generic
kernel/checker is not constrained to that one term: any body that type-checks at the exact
independently pinned goal remains valid. The Claim file imports the three pair declarations;
it contains exactly these three theorem declarations and three goal records, with no definition
or axiom, and does not declare or import any of the old standalone Claim files.

## 4. Independent statement bindings and aggregate

The following binding CTEs and goal digests are invariant under the proof prefix because each
goal type mentions only the B8 definitions. Build all three expected types independently from
the literal propositions in §3, then compare their binding CTE bytes and goal digests against
the loaded Claim declarations. Do not derive an expected type from a producer term, loaded
Claim declaration, or proof alias.

| Goal ID | Direct theorem | Binding CTE | Goal digest |
|---|---|---|---|
| `adl.bool.beq_spec` | `Adl.Bool.beq_spec` | `P(C<"Bool">[],P(C<"Bool">[],A(A(C<"And">[],P(A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Bool","beq">[],v1),v0)),C<"Bool","true">[]),A(A(A(C<"Eq">[s(z)],C<"Bool">[]),v2),v1))),P(A(A(A(C<"Eq">[s(z)],C<"Bool">[]),v1),v0),A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Bool","beq">[],v2),v1)),C<"Bool","true">[])))))` | `bac9958b2aa4dc407ca588df415b5b303348763e85d4a4be3e2f52f0d060ba2d` |
| `adl.int.beq_spec` | `Adl.Int.beq_spec` | `P(C<"Int">[],P(C<"Int">[],A(A(C<"And">[],P(A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Int","beq">[],v1),v0)),C<"Bool","true">[]),A(A(A(C<"Eq">[s(z)],C<"Int">[]),v2),v1))),P(A(A(A(C<"Eq">[s(z)],C<"Int">[]),v1),v0),A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Int","beq">[],v2),v1)),C<"Bool","true">[])))))` | `ce13844e0d20219d5e9228a5a91a7cdca153e599d36632061c7c53b0fed9af1c` |
| `adl.nat.beq_spec` | `Adl.Nat.beq_spec` | `P(C<"Nat">[],P(C<"Nat">[],A(A(C<"And">[],P(A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Nat","beq">[],v1),v0)),C<"Bool","true">[]),A(A(A(C<"Eq">[s(z)],C<"Nat">[]),v2),v1))),P(A(A(A(C<"Eq">[s(z)],C<"Nat">[]),v1),v0),A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Nat","beq">[],v2),v1)),C<"Bool","true">[])))))` | `5b777dd02a496489da252861356897e569a5403738b3a0ba750d319a031ae2de` |

The independent full goals list contains exactly three lines in ASCII claim-ID order. The
literal display CTEs below are a chosen readable presentation derived from the direct
propositions; they are not a byte-for-byte expectation for `display_cte_from_store`, whose
identifier spelling can reflect first-interned legacy names. Parse the literal list, erase its
parsed expressions, and check that each denotes the corresponding direct proposition in §3.
The binding CTE table above independently pins the raw theorem types. The chosen display
strings are:

```text
adl.bool.beq_spec Pd(<"a">,C<"Bool">[],Pd(<"b">,C<"Bool">[],A(A(C<"And">[],Pd(<"eq_beq_true">,A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Bool","beq">[],v1),v0)),C<"Bool","true">[]),A(A(A(C<"Eq">[s(z)],C<"Bool">[]),v2),v1))),Pd(<"eq_left_right">,A(A(A(C<"Eq">[s(z)],C<"Bool">[]),v1),v0),A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Bool","beq">[],v2),v1)),C<"Bool","true">[])))))
adl.int.beq_spec Pd(<"a">,C<"Int">[],Pd(<"b">,C<"Int">[],A(A(C<"And">[],Pd(<"eq_beq_true">,A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Int","beq">[],v1),v0)),C<"Bool","true">[]),A(A(A(C<"Eq">[s(z)],C<"Int">[]),v2),v1))),Pd(<"eq_left_right">,A(A(A(C<"Eq">[s(z)],C<"Int">[]),v1),v0),A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Int","beq">[],v2),v1)),C<"Bool","true">[])))))
adl.nat.beq_spec Pd(<"a">,C<"Nat">[],Pd(<"b">,C<"Nat">[],A(A(C<"And">[],Pd(<"eq_beq_true">,A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Nat","beq">[],v1),v0)),C<"Bool","true">[]),A(A(A(C<"Eq">[s(z)],C<"Nat">[]),v2),v1))),Pd(<"eq_left_right">,A(A(A(C<"Eq">[s(z)],C<"Nat">[]),v1),v0),A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Nat","beq">[],v2),v1)),C<"Bool","true">[])))))
```

The required full goals list contains exactly these three claim IDs and independently chosen
display expressions, in ASCII claim-ID order. Its three digests above are the individual goal
digests. No record may be omitted, added, weakened, or substituted by a proof-defined alias.
With the B8 base fold in §1, the independently computed single-goal aggregates are Bool
`6e5f51583d6b2871f7fd68f0e47446c8d803bd3dcdfad1882b30ce54a6411727`, Int
`de251de6e8d4b7e0956dc0a1f83632d5def8faa8c933addae395e8a2b5fe9188`, and Nat
`4478e0e691d30226a741fb7e8e3a2d7b0082df58346270492f6c794d4a6ef898`. The aggregate over
all three goals is
`2247cd8cbeadb9dfee9788cae878efe4c6e58b0cafa169c19de60618352a4c83`. For each aggregate,
hash the ASCII row `<claim-id> <goal-digest-hex> <base-fold-hex>\n`; concatenate rows sorted
by claim ID, then SHA-256. This aggregate binds the three-goal set to B8; it does not bind
proof bytes or authorize a release.

The base fold is fixed above. The full 15-file environment fold depends on the regenerated
ProofSide and Claim bytes and therefore has no frozen candidate value yet. Before the
implementation is accepted, independently recompute and record that exact fold from the 15
actual ordered role/digest entries under VER32 §8.3 and pin it as a test known-answer value.
The Claim and proof producers' imports, the independent expected-goals construction, and the
fold calculation must all use the same retained byte snapshot.

## 5. Replay and adversarial acceptance

1. Regenerate the six proof files over the exact prefixes in §2. Independently type-check each
   pair theorem against its direct proposition, check raw theorem bodies and declaration kinds,
   and require empty transitive axiom footprints for all proof helpers, all three pairs, and all
   three final Claim declarations.
2. Load the exact ordered 15-file candidate with the ordinary chain reader. Require the
   eight-file base fold, full-chain role sequence, every exact ordered import prefix, three
   Claim declarations, three goal records, and one final Claim role. Verify the base is exactly
   B8 and the suffix is entirely unsigned ProofSide then one Claim.
3. Independently construct the three expected theorem types from §3 and compare each actual
   Claim binding-CTE byte string and checked goal digest to §4. Independently parse the literal
   display list in §4, erase its three expressions, and run `check_goals` against the loaded
   chain. Separately assert the producer's exact `(claim id, theorem name)` inventory and the
   resulting `CheckedGoal` mapping: `(adl.bool.beq_spec, Adl.Bool.beq_spec)`,
   `(adl.int.beq_spec, Adl.Int.beq_spec)`, `(adl.nat.beq_spec, Adl.Nat.beq_spec)`. Compare
   the three checked goal IDs/types/digests and their aggregate to the §4 expectations. Do not
   require a string match against `display_cte_from_store`; its names may be selected from
   first-interned legacy identifiers. The expected-type builder/list is separate from producer
   code and loaded-Claim-derived aliases.
4. Verify the final 15-file environment fold from the retained bytes and pinned role sequence.
   Verify each PIF through the normal kernel reader; printer roundtrip checks apply to each
   generated file as required by the existing ProofSide/Claim contracts.
5. Require deterministic regenerated proof and Claim bytes for the same exact ordered input
   snapshot. Do not add them to the eight B8 files or mutate any prior PIF fixture.

Required refusals:

1. Reusing the shorter B4/B7 proof preparations or the old standalone B8 Bool proof/Claim
   must fail at the ordered import/role boundary. An old shorter-prefix Nat/Int singleton
   Claim likewise fails its stale imports. Omitting or reordering any prior proof file in a
   later proof or Claim imports must fail `ImportMismatch` at that exact reader position.
2. Appending a Model after B8 (and before the proof suffix) makes the first old B8-based helper
   stale. The short-prefix helper/pair/Claim files must fail import checking; do not insert the
   Model into B8 or call a stale fold, proof, or aggregate valid for the longer base.
3. A kernel-valid weakened target with its own correct goal digest must load and pass digest
   checking without an expected-goals list, then be refused against the independent full
   three-goal list. Also require the producer to emit the exact `(claim id, theorem name)`
   mapping above. A changed claim ID or target type, missing goal, extra goal, stale digest
   hint, malformed proof, or ProofSide goal record must fail at its corresponding reader or
   expected-goal boundary. In particular, a fresh valid single-goal Claim generated over the
   exact 14-file prefix must load, then fail against the three-goal expected list with
   `ListedGoalMissing`; this isolates the missing-goal case from stale imports. A test-only
   consistent rename of a local theorem together with its goal-record reference, retaining
   the same ID and target type, may pass generic `check_goals`; do not invent a generic checker
   rejection for theorem-name changes. The producer's exact-name inventory check owns that
   convention. Each negative must exercise its intended boundary, not merely fail because an
   unrelated import is wrong.
4. A second Claim file is rejected by E8/reader role rules. ProofSide files may not carry the
   final goals, and the one final Claim file may not import any earlier Claim role. Do not
   extend allow-list semantics or create a test sign-off to satisfy these checks.

## 6. Scope and publication boundary

This is one local multi-goal Claim over the exact B8 candidate. It is not a complete Warrant
model or a proof that every model goal is present. A consumer with a longer signed base must
regenerate every proof and the one Claim against that full ordered prefix, build an independent
full expected-goals list, and recompute both base/full folds and the aggregate. Shorter-prefix
evidence cannot be extended or reused.

This document is spec-only: it does not implement or admit a stable PIF fixture, CLI mode,
production allow-list, role pin, rules execution, owner statement, sign-off, signature, G4
result, ADL-004a completion, or G-M1 result. After this spec is accepted, the dependent local implementation may proceed under the existing
user roadmap against the accepted private B8 candidate. Publishing a replay/source implementation
requires the exact B8 prefix on `main` and fresh checks, in addition to approved parent layers and
later full acceptance. The current APIs' shorter-prefix limitations
are not waived: implementation must reuse the established proof terms while emitting new
files over each exact longer prefix. In particular, the current Bool pair producer accepts
only the eight-file B8 prefix; the common-chain Bool pair must nevertheless be regenerated
with its 13-file prefix by reusing the internal builder with a fresh writer. Do not pass a
shorter file in place of a complete prefix, alter old fixtures to fit the chain, or weaken
import checking. Preserve every prior PIF byte and keep this candidate separate from a
full-model proof path. No CI/PR state change is required to complete spec review.
