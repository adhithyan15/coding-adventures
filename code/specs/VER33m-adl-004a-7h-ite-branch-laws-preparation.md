# VER33m — ADL-004a.7h polymorphic `ite` branch-law preparation

**Status:** Reviewed bounded test-only contract. The preparation is an ephemeral proof-side
check; it supplies no stable proof file, release evidence, or authorization.

**Depends on:** the current candidate B8 core-support prefix and its acceptance contract in
`VER33i-adl-004a-7g-core-support-manifest.md`; the definition of `Adl.ite` and explicit result
type mapping in VER33 §5.4; and the ProofSide, reader, and printer rules in VER32. This slice
proves only the two immediate branch laws of the already-defined `Adl.ite`.

## 1. Purpose and boundary

The current `adl-core.pif` defines universe-polymorphic `Adl.ite` but carries no branch-law
theorems. The checked definition reduces by `Bool.rec`; these two universal equations make its
false and true branch behavior explicit to the kernel. The preparation is an unsigned,
test-only ProofSide exercise against the exact B8 candidate. It does not add any source
lowering, prove the semantics of a Warrant model, or assert that other ADL obligations are
complete.

This preparation creates no committed PIF fixture, public generator API, CLI mode, release
allow-list entry, pin, Claim, goal record, sign-off, signature, G4 result, or ADL-004a / G-M1
completion. It does not waive the remaining core-helper inventory, universal reflection
Claims, package/source interpretation requirements, or ADL-003a prerequisites. A later local
implementation may proceed only after this spec is accepted; release or signed-base use still
requires its own complete authorization and validation.

## 2. Exact candidate base and proof-side file

The preparation reads these eight retained raw files in the listed order. These digests pin
the candidate inputs used by the test; they do not create a role allow-list or a signed base.

| Index | Role | File | SHA-256 |
|---:|---|---|---|
| 0 | `prelude` | `prelude.pif` | `f8df112e5288c86e813d3794b65d3d50554304379071471c2ad7e87c406264c2` |
| 1 | `adl` | `adl-core.pif` | `e8188bf0336ab191f1f6cdbe670aa471be55630760fd13d6625a928613b295dd` |
| 2 | `adl` | `adl-nat.pif` | `f7cdf84c6aade7723e66d017d7ed32efb7fd0481619b02d8a030aad8f8be8520` |
| 3 | `adl` | `adl-int.pif` | `683109a417d22ad78d2eb41244db44441d62128cff8c633df2cc304a68748fac` |
| 4 | `adl` | `adl-int-additive.pif` | `2c49e1c1387167ade71a6ec9a6cc86db38e42124f7ffb0d46da6ef2be52b36ee` |
| 5 | `adl` | `adl-int-multiplicative.pif` | `0b7f6af17d5289c4b7aacd1c129168268f89d67f60e81e7364efb997ed0c5ab0` |
| 6 | `adl` | `adl-order.pif` | `1e9dd8c75c5e600eb70fe29dbf9f22dcbf0444efee56db1c0feec2073abfd180` |
| 7 | `adl` | `adl-core-support.pif` | `47b5c487be3b71ab26ac8a02cebb008533b5dc5962f080900fa72e2bf4a7e436` |

The reader test supplies roles independently from hashes and verifies every import against
the complete ordered prefix. Reordering or changing an input is tested at the reader boundary:
the producer's hashing of caller-provided bytes is not proof that they are the expected B8
members. Preserve all eight raw byte strings. The candidate B8 base fold remains
`08d9a8cc6fb746ac3fcb74e6ccd71ec3c77736edada489453c69af781083c7c4` under the VER32 §8.3
raw-digest fold, with roles checked separately.

The private preparation emits one transient ProofSide file importing exactly the eight B8
digests, in order. The candidate test asserts this declaration inventory and order:

1. `AdlProof.ite_false`
2. `AdlProof.ite_true`

The file has no definitions, axioms, opaque declarations, or goal records. Both declarations
are theorems with one declared universe parameter `u`. The exact two-declaration inventory is
a conformance requirement for this candidate test, not a new restriction on the general
ProofSide reader. The emitted bytes are regenerated deterministically from the same B8 inputs
for the test; they are not committed as a stable artifact.

## 3. Exact theorem types and proofs

All binders are explicit/default and appear in this order: `alpha`, `t`, `e`. The theorem
universe parameter list is exactly `[u]`; the type binder is `alpha : Sort u`, and each value
binder has type `alpha`. There are no implicit binders, aliases, extra parameters, or other
universe parameters. `Eq` is instantiated at universe `u`.

```text
AdlProof.ite_false.{u} :
  ∀ (alpha : Sort u) (t : alpha) (e : alpha),
    Eq.{u} alpha (Adl.ite.{u} alpha Bool.false t e) e

AdlProof.ite_true.{u} :
  ∀ (alpha : Sort u) (t : alpha) (e : alpha),
    Eq.{u} alpha (Adl.ite.{u} alpha Bool.true t e) t
```

The corresponding raw decoded proof values are exactly three default lambdas, in order
`alpha`, `t`, `e`, with respective domains `Sort u`, `#0` (the bound `alpha`), and `#1`
(the bound `alpha`). Beneath those lambdas, the false theorem's target applies
`Adl.ite.{u}` to `#2`, `Bool.false`, `#1`, and `#0`; its value ends with the application of
`Eq.refl` at universe `[u]` to term arguments `#2` and `#0`. The true theorem's target applies
`Adl.ite.{u}` to `#2`, `Bool.true`, `#1`, and `#0`; its value ends with `Eq.refl` at `[u]` and
term arguments `#2` and `#1`. The raw type and proof records retain the exact universe name and
default binder flags; tests inspect these before kernel interning. These are definitional
reductions of the reviewed `Adl.ite` body; no classical axiom, helper theorem, branch premise,
or proof from the test harness may be used.

Tests capture each kernel-accepted law's binding CTE bytes in the nine-file environment before
inserting any expected-type alias. They then construct each complete expected theorem type
independently and compare its CTE with the saved actual bytes. A separate ephemeral ProofSide
check file imports all nine already-loaded files (B8 plus the transient laws file); each
expected reference to a polymorphic law instantiates its universe list as `[u]`, never `[]`.
That check file is a separate verification run, is not part of the nine-file proof chain or
its fold/replay inputs, and does not alter the B8 base fold.

## 4. Acceptance

The bounded implementation is accepted only when one test exercises the complete transient
file and all of the following pass together:

1. Confirm that the eight raw B8 inputs have the exact digests in §2 and that the test's role
   sequence is `prelude` followed by seven `adl` entries. Regenerate the candidate proof bytes
   deterministically; require eight ordered imports, exactly the two declarations in §2, no
   goals, and ProofSide reader acceptance against the full prefix.
2. Check the actual theorem declarations through the trusted PIF reader and independently
   decoded/printer path. Require the complete theorem inventory, one raw universe parameter
   `u`, the exact three default Π binders and corresponding default λ binders in order, and the
   complete independently built types in §3. Inspect raw PIF records for universe and binder
   metadata rather than relying only on interned kernel metadata, which may erase original
   binder visibility.
3. Run the independent expected-type file with all nine loaded-file imports. Require exact
   binding-CTE equality for both laws before aliases are introduced. Require empty transitive
   axiom footprints for both theorem declarations, no unexpected Claim or goal in the full
   chain, and a successful reviewed-file printer roundtrip of the transient ProofSide file.
4. Provide two well-formed PIF declarations with the required universal target types but
   deliberately ill-typed proof values: the false equation with reflexivity at `t` instead of
   `e`, and the true equation with reflexivity at `e` instead of `t`. Keep the valid B8
   environment unchanged. The kernel must reject each branch swap as a type mismatch for
   arbitrary `alpha`, `t`, and `e`; concrete Bool-only tests do not substitute for these
   polymorphic negatives.
5. Refuse malformed input arity before generating a file. For the order negative, preserve and
   load the retained B8 chain in its original valid order, ask the private producer to write a
   ProofSide file from a reordered caller-provided eight-file sequence, then attempt to read
   that proof at index 8 against the unchanged original B8 environment and expected imports.
   Require the reader's `ImportMismatch`; do not use a malformed or reordered base load, or
   producer success alone, as evidence of prefix validation.

The two universal equations establish only the branch behavior of this `ite` definition. They
are not a public source equivalence, an ADL model proof, or a claim that the Warrant algorithm
language is implemented. They create no signing authority and satisfy no other ADL-004a,
ADL-003a, G-M1, or G4 prerequisite.

## 5. Future scope

This bounded item may be implemented in memory after approval of this specification. Any later
stable PIF, generator, CLI, or signed-base change needs its own complete acceptance plan and
must preserve the exact B8 predecessor bytes. The present item does not decide whether these
laws belong in a future physical core-support file or in proof-side material in a later
verified chain; that placement remains subject to the adopted finite manifest and the complete
consumer protocol.
