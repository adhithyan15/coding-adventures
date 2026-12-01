# VER33j — ADL-004a.7b.3 Bool reflection proof and local Claim after B8

**Status:** Reviewed bounded specification only. It does not implement a proof/Claim producer,
change a PIF file, authorize a sign-off, or close G4.

**Depends on:** the reviewed Bool helper and equations (`VER33 §5.2`, `.7b`); the proof
construction in `VER33e-adl-004a-7b2-bool-reflection-preparation.md`; and the complete B8
manifest acceptance in `VER33i-adl-004a-7g-core-support-manifest.md`.

## 1. Exact prefix and file sequence

The proof consumes the actual complete B8 file, not the isolated `.7b.2` helper preparation.
The eight-file base is exactly:

1. `prelude.pif`
2. `adl-core.pif`
3. `adl-nat.pif`
4. `adl-int.pif`
5. `adl-int-additive.pif`
6. `adl-int-multiplicative.pif`
7. `adl-order.pif`
8. `adl-core-support.pif`

The B8 fixture is `sha256:47b5c487be3b71ab26ac8a02cebb008533b5dc5962f080900fa72e2bf4a7e436`.
With the VER32 §8.3 raw-digest fold, the exact eight-file local B8 base fold is
`08d9a8cc6fb746ac3fcb74e6ccd71ec3c77736edada489453c69af781083c7c4`. These are local
fixture test vectors, not a sign-off or role pin.

Append one unsigned `ProofSide` file declaring only
`AdlProof.Bool.beq_spec_both`. It imports all eight B8 digests, in order, including the
committed core-support fixture digest. The final local `Claim` file follows it, imports all
nine preceding digests, and declares exactly `Adl.Bool.beq_spec` plus its one goal record
`adl.bool.beq_spec`. The full local chain therefore contains ten physical files. There is no
separate B7 Bool helper file, pair file, or `.7b.2` proof file in this chain: B8 already owns
`Adl.Bool.beq` and both immediate equations. Keep the existing `.7b.2` short-prefix tests and
bytes unchanged.

Every proof and Claim file imports its complete preceding prefix in order (VER32 §3.7 E2).
The proof is `ProofSide`; the single final Claim file is `Claim` and the last role (VER32 §3.7
E7–E8). The local chain has one base, one proof file, and one Claim file. It creates no
allow-list, sign-off, certificate, or signature. Do not use an invented `.8` item suffix.

## 2. Canonical theorem and reused proof

The proof declaration and the public Claim have this direct, closed type, with default
binders and no universe parameters:

```text
Π (a : Bool), Π (b : Bool),
  And
    (Eq.{1} Bool (Adl.Bool.beq a b) Bool.true → Eq.{1} Bool a b)
    (Eq.{1} Bool a b → Eq.{1} Bool (Adl.Bool.beq a b) Bool.true)
```

The proof theorem is named `AdlProof.Bool.beq_spec_both`. Reuse the exact symmetry term,
nested `Bool.rec.{0}` proof shape, and four leaves from VER33e §2. Read `Adl.Bool.beq` and its
constructor equations from B8; do not emit a second definition or import an ephemeral helper
file. Keep the public target fully expanded: no predicate alias, weakened direction, applied
type abbreviation, or proof-derived target builder.

The final Claim theorem is named `Adl.Bool.beq_spec`, has the same direct type, and its body
is exactly the nullary constant `AdlProof.Bool.beq_spec_both`. The producer must check this raw
body shape; it is a producer contract, not a restriction on the generic kernel/checker, which
may accept any well-typed proof of the pinned goal. Its goal record names
`Adl.Bool.beq_spec` and carries the independently calculated goal digest. The checker, not the
Claim writer, recomputes that digest from the theorem's checked type (VER32 §3.6 and G4).

## 3. Independent type and goal binding

Build the expected theorem type in a separate writer directly from §2. Do not call either the
proof producer's or Claim producer's type builder. Run the expected-type `ProofSide` check as a
separate, ephemeral verification branch from the nine-file prefix consisting of B8 and the
proof file. Its check file imports all nine loaded files in order, then checks the imported
`AdlProof.Bool.beq_spec_both` constant at the independent expected type. This check file is not
part of the final ten-file chain, is not imported by the Claim file, and is not included in the
Claim's base or environment fold. Before normalization, compare the actual proof theorem's
binding CTE against this expected type's binding CTE.
Inspect the raw theorem telescope as well: exactly two `Default` Bool binders and no universe
parameters. As VER33i §4 requires for B8, raw PIF visibility is checked from file records, not
inferred from kernel-interned expressions.

For the public goal, independently construct the same direct formula, its display CTE, and its
binding CTE. The binding CTE and goal digest are pinned here:

```text
Pd(<"a">,C<"Bool">[],Pd(<"b">,C<"Bool">[],A(A(C<"And">[],Pd(<"eq_beq_true">,A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Bool","beq">[],v1),v0)),C<"Bool","true">[]),A(A(A(C<"Eq">[s(z)],C<"Bool">[]),v2),v1))),Pd(<"eq_left_right">,A(A(A(C<"Eq">[s(z)],C<"Bool">[]),v1),v0),A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Bool","beq">[],v2),v1)),C<"Bool","true">[])))))

P(C<"Bool">[],P(C<"Bool">[],A(A(C<"And">[],P(A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Bool","beq">[],v1),v0)),C<"Bool","true">[]),A(A(A(C<"Eq">[s(z)],C<"Bool">[]),v2),v1))),P(A(A(A(C<"Eq">[s(z)],C<"Bool">[]),v1),v0),A(A(A(C<"Eq">[s(z)],C<"Bool">[]),A(A(C<"Adl","Bool","beq">[],v2),v1)),C<"Bool","true">[])))))
goal digest: bac9958b2aa4dc407ca588df415b5b303348763e85d4a4be3e2f52f0d060ba2d
```

Use the independent display CTE as the single expected `goals.list` line for this local
singleton: `adl.bool.beq_spec <display-cte>`. Assert that `check_goals` accepts the Claim,
reports exactly this id and theorem, and returns the pinned digest. The singleton aggregate,
SHA-256 of `adl.bool.beq_spec <goal-digest> <B8-base-fold>\n`, is
`6e5f51583d6b2871f7fd68f0e47446c8d803bd3dcdfad1882b30ce54a6411727` (VER32 §3.9/PIF-020).
Assert this aggregate and the `Loaded.base_environment` value. Independently fold all ten
physical digests and compare the result with `Loaded.environment`; pin the deterministic proof
and Claim file digests and resulting full-chain fold as local test vectors when their producer
bytes are frozen. The base fold and singleton aggregate do not change when valid proof bytes
change; the full-chain fold does.

Both the proof theorem and Claim theorem must have empty transitive axiom footprints. The Claim
must have one goal record and no additional declarations or axioms. The actual B8 fixture is
loaded and checked before either file; byte-identical API/CLI regeneration and B8 acceptance
remain prerequisites from VER33i §4.

## 4. Required negative controls

1. A proof that imports the B7 files plus the old standalone `.7b` helper digest instead of
   the committed B8 digest is refused at the ordered import boundary. Also refuse a reordered
   B8 prefix and a Claim that omits the proof-file digest.
2. A kernel-valid weaker Claim containing only the soundness implication, with its own
   correctly recomputed digest and id `adl.bool.beq_spec`, must fail against the independent
   full expected goals list as `DisplayBindingMismatch`. First checking the weaker file with
   no expected list should confirm its recorded digest is correct; this distinguishes a
   weakened statement from a stale-hint failure.
3. Check that the producer emits the exact nullary-constant Claim body specified in §2. The
   generic checker is not required to reject another valid proof of the same pinned goal.
   Refuse a malformed proof body, a second local Claim file, or a goal record in the proof
   file. Preserve exact role and prefix diagnostics from the ordinary chain loader.
4. A longer model prefix is formed only by appending files after immutable B8 (for example,
   model declarations and then optional axioms); do not insert files into or rewrite B8.
   Attempting to reuse the B8-only proof or Claim after that append must fail the ordered import
   check. Regenerate both under the longer prefix; never treat a short-base fold, goal
   aggregate, or proof digest as evidence for it. Successful full-model checking belongs to a
   future consumer and is outside this slice.

## 5. Local scope and non-claims

This is a singleton local Bool Claim over the exact B8 helper base, following the existing
Nat/Int Claim contracts in VER33 §5.10 and their proof-side preparation. It is not the complete
Warrant model base. A later full-model proof/Claim must regenerate over the model's actual
ordered base, recheck the target with its independent expected-goals list, and account for all
actual goals; this local singleton check cannot substitute for that work.

No real allow-list entry, role pin, owner statement, sign-off, signature, source/evaluator
equivalence, G4 result, ADL-004a completion, or G-M1 result is created. Bool reflection itself
is not deferred to ADL-008a, but this local proof and Claim do not close G4 or make the full
model complete.
