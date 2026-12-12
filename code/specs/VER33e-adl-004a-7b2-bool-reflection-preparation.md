# VER33e — ADL-004a.7b.2 private Bool reflection preparation

**Status:** Bounded preparation specification only. This document specifies an ephemeral
proof-side check of the Bool comparator after the reviewed `.7b` definition and its immediate
equations. It does not add a signed layer, a local Claim, or release evidence.

**Depends on:** the reviewed `.7b` ABI and helper-spec contract in
[VER33 §5.2](VER33-warrant-algorithm-definition-language.md#52-the-adl-prelude-as-append-only-layers).
The original primary-spec revisions `1eb7b6a4b88f765d56cead0efe12346fd86f8eb9` and
`15d667f10a71e6ff141cc0fdfff625ee8e03233c` record that contract and its later
comparator-selection clarification. Code commit `59d5346e0765246101c93ebef1f1fe009ebd9d17`
identifies the frozen private producer used for the local preparation. These hashes preserve
contract and source provenance; they are not additional main-merge prerequisites for adopting
this specification. This preparation consumes the reviewed behavior; it does not revise `.7b`
or duplicate its Bool helper generator.

## 1. Canonical statement

Let `B7` denote the exact ordered seven-file base:

1. `prelude.pif`
2. `adl-core.pif`
3. `adl-nat.pif`
4. `adl-int.pif`
5. `adl-int-additive.pif`
6. `adl-int-multiplicative.pif`
7. `adl-order.pif`

The private preparation reuses the in-memory `.7b` producer's exact `Adl.Bool.beq` definition
and its two already checked constructor equations. The transient proof-side theorem is named
`AdlProof.Bool.beq_spec_both`; its declaration type is the following direct, closed target, with
default binders and no universe parameters:

```text
Π (a : Bool), Π (b : Bool),
  And
    (Eq.{1} Bool (Adl.Bool.beq a b) Bool.true → Eq.{1} Bool a b)
    (Eq.{1} Bool a b → Eq.{1} Bool (Adl.Bool.beq a b) Bool.true)
```

This target spells out the complete universal conjunction. It must not be weakened through an
opaque predicate, an applied shorthand, a one-direction lemma, or a target reconstructed from
the proof producer. `AdlProof.Bool.beq_spec_both` is an internal proof declaration only. The
eventual local Claim owns the canonical public name `Adl.Bool.beq_spec` and id
`adl.bool.beq_spec`; the proof-side name must leave both available.

## 2. Axiom-free proof shape

For the proof construction only, abbreviate
`E(a,b) := Eq.{1} Bool (Adl.Bool.beq a b) Bool.true`,
`D(a,b) := Eq.{1} Bool a b`, and
`P(a,b) := And (E(a,b) → D(a,b)) (D(a,b) → E(a,b))`. These are explanatory notation, not
constants, aliases, or declarations in either file.

Use the closed symmetry construction

```text
S(x, y, h) := Eq.rec.{0,1} Bool x
  (fun (z : Bool) (p : Eq.{1} Bool x z) => Eq.{1} Bool z x)
  (Eq.refl.{1} Bool x) y h
```

and nested `Bool.rec.{0}` with the constructor order `false`, then `true`. The outer motive is
`fun a => Π b : Bool, P(a,b)`; for each fixed left value `L`, the inner motive is
`fun b => P(L,b)`. The four leaves are:

| `a` | `b` | `E(a,b)` after reduction | `D(a,b)` after reduction | raw `And.intro` payloads: soundness, completeness |
|---|---|---|---|---|
| false | false | `Eq.{1} Bool Bool.true Bool.true` | `Eq.{1} Bool Bool.false Bool.false` | `fun h => Eq.refl Bool.false`; `fun h => Eq.refl Bool.true` |
| false | true | `Eq.{1} Bool Bool.false Bool.true` | `Eq.{1} Bool Bool.false Bool.true` | `fun h => h`; `fun h => h` |
| true | false | `Eq.{1} Bool Bool.false Bool.true` | `Eq.{1} Bool Bool.true Bool.false` | `S(false,true)`; `S(true,false)` |
| true | true | `Eq.{1} Bool Bool.true Bool.true` | `Eq.{1} Bool Bool.true Bool.true` | `fun h => h`; `fun h => h` |

At each leaf, construct the conjunction with raw `And.intro` applied to the two proposition
arguments `(E → D)` and `(D → E)`, followed by the two functions in the table. In particular,
the false/false leaf's reflexivity proofs are functions that ignore their equality arguments;
raw `Eq.refl` terms alone do not have the implication types.

`S(false,true)` and `S(true,false)` use only the input equality proof. This construction needs
no axiom, constructor-discrimination theorem, `False.rec`, Nat reflection theorem, or stable
support declaration. The local checker must establish the proof in the kernel, rather than
accepting this outline as evidence.

## 3. Exact transient file and independent type check

The in-memory Bool helper and the transient proof-side theorem are separate files in this local
check. The helper is the byte-for-byte output of the reviewed `.7b` producer (commit
`59d5346e0765246101c93ebef1f1fe009ebd9d17`); the reflection producer must reuse those generated
bytes through minimal test-only private visibility or an equivalent private handoff, not emit a
second definition of `Adl.Bool.beq`.

The proof-side file imports all seven `B7` digests followed by the ephemeral `.7b` helper digest,
in order. It declares only the transient theorem `AdlProof.Bool.beq_spec_both`. A separate,
independently constructed expected-type ProofSide check then imports all nine preceding physical
inputs in order: the seven `B7` files, the helper file, and the proof file. The expected type is
built in a separate writer directly from the displayed canonical target. The independent check
file declares a local value at that type using the imported `AdlProof.Bool.beq_spec_both` constant;
it must not call the production Bool or reflection type builder.

The check must compare the actual theorem's raw `ty` with that independently built type before
normalization: compute the canonical binding CTE for each type separately and require exact
equality. It must also inspect the raw declaration telescope and require exactly two `Default`
Bool binders, with no universe parameters. Do not normalize either type before this structural
and CTE comparison. Ordinary theorem-as-value kernel acceptance alone is insufficient because a
beta-equivalent target can hide a wrapper or applied shorthand.

The kernel check also verifies that the proof-side declaration is a theorem with exactly the
specified name, closed direct type, no transitive axioms, and full Pi target surface visibility
where printed declarations are available. No Claim, goal record, digest authority, or signing
material is needed for this local comparison. The reader must reject wrong B7 prefix lengths or
reordered B7 inputs and the proof-side files must import exactly their full preceding prefixes.

Required kernel-negative controls load the correct prefixes and reject each of these malformed
proofs with a type mismatch: (1) use identity for soundness in the `(true,false)` case, (2) use
`Eq.refl Bool.false` for completeness in the `(false,false)` case, and (3) change the independently
built target to `And (E → D) (E → D)`; the original proof must fail against that
duplicate-implication target.

## 4. Boundary with future support and signed evidence

The finite B8 core-support inventory and its all-or-nothing acceptance are governed separately
by the adopted manifest in [VER33 §5.2](VER33-warrant-algorithm-definition-language.md#52-the-adl-prelude-as-append-only-layers)
and [VER33i §4](VER33i-adl-004a-7g-core-support-manifest.md#4-complete-b8-acceptance). This reflection
preparation adds no member, definition, equation, or stable declaration to that inventory; the
proof theorem remains transient ProofSide material.

This preparation creates no Claim, goal record, proof fixture, certificate, pin, allow-list
entry, sign-off, signature, source-equivalence result, or G4 result. It does not establish G4
for a later model base. When the Bool comparator is used by an actual model, its eventual local
Claim must state `Adl.Bool.beq_spec` directly, be checked against an independently constructed
canonical target, and use the complete actual signed model base and its exact proof-side prefix.
The short `B7` preparation cannot discharge that later full-base obligation or complete
ADL-004a/G-M1.
