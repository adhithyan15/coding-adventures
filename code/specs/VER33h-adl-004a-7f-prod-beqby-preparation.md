# VER33h — ADL-004a.7f private `Prod.beqBy` preparation

**Status:** Proposal, spec only. This defines one bounded private preparation and does not
admit a signed layer or claim that the helper has been implemented or checked.

**Parent:** [VER33](VER33-warrant-algorithm-definition-language.md), §§5.2, 5.4, 5.10 and
the §5.2 future core-support companion. The initial physical prefix is the exact B7 sequence
`[prelude, adl-core, adl-nat, adl-int, adl-int-additive, adl-int-multiplicative, adl-order]`.
The PIF declarations and ordered-import rules are defined by [VER32](VER32-proof-interchange-format.md).

## 1. Scope

Before any product-comparison file is emitted, a bounded test-only producer may construct
`Adl.Prod.beqBy` in memory against exactly B7. This helper compares two native `Prod` values
using two caller-supplied Boolean comparators. The comparators are arbitrary inputs; this
preparation neither assumes nor proves that either comparator reflects equality. In
particular, it does not state unconditional reflection for `beqBy`.

This is a private preparation only: no committed PIF fixture, stable generator API, CLI mode,
layer membership, authorization pin, allow-list entry, signature, or Claim is created. The
proposed six-member core-support companion remains unapproved; this document does not approve
its membership or publish a companion. Product reflection laws remain deferred to ADL-008a,
and concrete G4 remains open.

## 2. Definition and ABI

Use exactly two universe parameters `[u, v]`, in that order. The exact surface type is:

```text
Adl.Prod.beqBy.{u,v} :
  {A : Type u} → {B : Type v} →
  (ca : A → A → Bool) → (cb : B → B → Bool) →
  (left : Prod.{u,v} A B) → (right : Prod.{u,v} A B) → Bool
```

`A` and `B` are implicit binders in that order; `ca`, `cb`, `left`, and `right` are explicit
binders in that order. The body uses `Prod.rec.{1,u,v}` and `Pif.and`. Bind both product
operands before entering either recursor, then destructure the left pair and the right pair
with nested recursors. The leaf applies `ca` to the left pair's first component and the right
pair's first component, and `cb` to their second components, in that order:

```text
fun left right =>
  @Prod.rec.{1,u,v} A B (fun _ : Prod.{u,v} A B => Bool)
    (fun a b =>
      @Prod.rec.{1,u,v} A B (fun _ : Prod.{u,v} A B => Bool)
        (fun a' b' => Pif.and (ca a a') (cb b b')) right)
    left
```

These are the raw recursor applications: both are `@Prod.rec.{1,u,v} A B motive minor
major`. The theorem's left and right constructors are the raw terms
`@Prod.mk.{u,v} A B a b` and `@Prod.mk.{u,v} A B a' b'`. Its defined-function occurrence
is `@Adl.Prod.beqBy.{u,v} A B ca cb left right`; the proof term is
`@Eq.refl.{1} Bool (Pif.and (ca a a') (cb b b'))`. Keep these explicit type arguments in the
emitted terms even where surface notation or elaboration could infer them.

The preparation states exactly one theorem, `Adl.Prod.beqBy_mk_mk`, with universe parameters
`[u, v]` and a universal `Eq.{1} Bool` equation. Its implicit binders are
`{A : Type u}` and `{B : Type v}`; its explicit binders are `ca`, `cb`, `a : A`, `b : B`,
`a' : A`, and `b' : B`, in that order. Its proposition is:

```text
Eq Bool
  (Adl.Prod.beqBy ca cb
    (Prod.mk.{u,v} A B a b) (Prod.mk.{u,v} A B a' b'))
  (Pif.and (ca a a') (cb b b'))
```

The theorem proof is `Eq.refl` after reducing both product recursors. Expected statement
construction must independently reproduce the full type and raw binder order/visibility; do
not derive the expected statement by asking the producer for its type.

## 3. Acceptance checks

Tests load the exact seven B7 files in order, check the private producer's imports against all
seven digests, and separately type-check the independently built theorem statement in a
ProofSide file that imports the seven loaded files plus the producer. Require the exact ordered
declaration inventory (one definition and one theorem), an empty transitive axiom footprint,
and reviewed-file printer roundtrip. Independently check the imported definition at its full
function type and the imported theorem at its full universal equation type. Inspect the emitted
PIF records for the two universe parameters `[u, v]` and the ordered Pi/Lam visibility flags:
implicit `A`, implicit `B`, then explicit `ca`, `cb`, `left`, `right`; and, for the theorem,
implicit `A`, implicit `B`, then explicit `ca`, `cb`, `a`, `b`, `a'`, `b'`. Environment
interning alone does not preserve this raw metadata. Preserve all seven B7 fixture bytes. Reject
missing, extra, or reordered B7 inputs.

Use distinct asymmetric Bool comparators `ca x y = x && !y` and `cb x y = !x && y`. For left
pair `(true, false)` and right pair `(false, true)`, both comparisons are true. Include separate
controls `(false, false)` versus `(true, true)`, where only `ca` is false, and `(true, false)`
versus `(false, false)`, where only `cb` is false; each result must be false. Also instantiate
distinct universes `u=1, v=0`, with `A=Type 0`, `B=Bool`, both `A` payloads equal to the type
`Bool`, `ca` constant true, and `cb x y = x && !y` on `true,false`; this result is true. The
kernel must reject a well-typed forged universal equation with an incorrect result for a chosen
pair.

These checks establish only the defining equation for arbitrary supplied comparators. Any
conditional reflection statement, its hypotheses, and its proof remain separate ADL-008a work;
the immediate equation does not close ADL-004a, G4, or G-M1.
