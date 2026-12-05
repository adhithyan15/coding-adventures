//! Nat equality reflection direction proofs over an exact caller-owned prefix.
//!
//! This producer emits only the two unsigned `ProofSide` theorem declarations. It does not
//! pair them into a public Claim or establish a G4/signature result.

use pif_writer::{Expr, Level};

use crate::proof_helpers::{equality, proof_writer};
use crate::{Generator, ProofLayerError};

/// Generate proof-side soundness and completeness theorems for `Adl.Nat.beq`.
///
/// `base_prefix` is every caller-owned exact file in chain order. The local
/// producer test uses the short prelude/core/Nat/helper prefix; an E7 consumer
/// must regenerate against its complete signed base.
pub fn generate_nat_beq_reflection_helpers(
    base_prefix: &[&[u8]],
) -> Result<String, ProofLayerError> {
    let writer = proof_writer(base_prefix, "adl-nat-beq-reflection 0.1")?;
    let mut g = Generator { writer };
    nat_beq_sound(&mut g);
    nat_beq_complete(&mut g);
    Ok(g.writer.to_text())
}

/// Prove `beq a b = true -> a = b` by outer induction and inner cases.
fn nat_beq_sound(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let bool_type = g.constant("Bool", &[]);
    let zero = g.constant("Nat.zero", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let true_value = g.constant("Bool.true", &[]);
    let beq = g.constant("Adl.Nat.beq", &[]);
    let rec = g.constant("Nat.rec", &[Level::ZERO]);
    let refl_level = g.writer.level_succ(Level::ZERO);
    let refl = g.constant("Eq.refl", &[refl_level]);

    // Q is the closed relation `beq a b = true -> a = b`. It lets the
    // recursor cases refer to the same proposition without open-term aliases.
    let q = {
        let compared = apply_vars(g, beq, &[1, 0]);
        let premise = equality(g, bool_type, compared, true_value);
        let conclusion = equality_vars(g, nat, 2, 1);
        let relation = g.pi("relation_h", premise, conclusion);
        let right = g.lam("relation_right", nat, relation);
        g.lam("relation_left", nat, right)
    };

    // M := fun left => forall right, Q left right.
    let motive = {
        let relation = apply_vars(g, q, &[1, 0]);
        let for_right = g.pi("right", nat, relation);
        g.lam("left", nat, for_right)
    };

    // `bad left right` turns the impossible false=true hypothesis into any
    // equality by False.rec. Its endpoints are #3 and #2 under False.rec's
    // motive binder.
    let bad = {
        let false_type = g.constant("False", &[]);
        let false_ne_true = g.constant("AdlProof.false_ne_true", &[]);
        let false_rec = g.constant("False.rec", &[Level::ZERO]);
        let false_value = g.constant("Bool.false", &[]);
        let false_eq_true = equality(g, bool_type, false_value, true_value);
        let target = equality_vars(g, nat, 3, 2);
        let false_motive = g.lam("absurd", false_type, target);
        let false_proof = g.var(0);
        let contradiction = g.app(false_ne_true, &[false_proof]);
        let eliminate = g.app(false_rec, &[false_motive, contradiction]);
        let under_hypothesis = g.lam("false_eq_true", false_eq_true, eliminate);
        let right = g.lam("right", nat, under_hypothesis);
        g.lam("left", nat, right)
    };

    // `zeroRow : M zero`. The partial inner Nat.rec returns the full function
    // over the right endpoint, so no outer major premise is captured by a case.
    let zero_row = {
        let right_motive = {
            let right = g.var(0);
            let relation = g.app(q, &[zero, right]);
            g.lam("right", nat, relation)
        };
        let zero_case = {
            let premise = equality(g, bool_type, true_value, true_value);
            let proof = g.app(refl, &[nat, zero]);
            g.lam("beq_true", premise, proof)
        };
        let succ_case = {
            // Under [pred, ih], pred is #1. `bad` accepts this mixed case
            // because `beq 0 (succ pred)` reduces definitionally to false.
            let pred = g.var(1);
            let right = g.app(succ, &[pred]);
            let proof = g.app(bad, &[zero, right]);
            let ih_pred = g.var(0);
            let ih_type = g.app(q, &[zero, ih_pred]);
            let under_ih = g.lam("right_ih", ih_type, proof);
            g.lam("right_pred", nat, under_ih)
        };
        g.app(rec, &[right_motive, zero_case, succ_case])
    };

    // `succRow : forall a, M a -> M (succ a)`. The inner successor case
    // reduces beq on both successors to the outer induction hypothesis.
    let succ_row = {
        let right_motive = {
            // Under [a, outerIH, right], a is #2 and right is #0.
            let a = g.var(2);
            let left = g.app(succ, &[a]);
            let right = g.var(0);
            let relation = g.app(q, &[left, right]);
            g.lam("right", nat, relation)
        };
        let zero_case = {
            // Under [a, outerIH], a is #1.
            let a = g.var(1);
            let left = g.app(succ, &[a]);
            g.app(bad, &[left, zero])
        };
        let succ_case = {
            let succ_congr = g.constant("AdlProof.succ_congr", &[]);
            let inner_ih_type = {
                // Under [a, outerIH, pred], a is #2 and pred is #0.
                let a = g.var(2);
                let left = g.app(succ, &[a]);
                let pred = g.var(0);
                g.app(q, &[left, pred])
            };
            let proof = {
                // Under [a, outerIH, pred, innerIH, beqTrue], the indices are
                // a=#4, outerIH=#3, pred=#2 and beqTrue=#0.
                let outer_ih = g.var(3);
                let pred = g.var(2);
                let beq_true = g.var(0);
                let predecessor_equality = g.app(outer_ih, &[pred, beq_true]);
                let left_predecessor = g.var(4);
                g.app(succ_congr, &[left_predecessor, pred, predecessor_equality])
            };
            let hypothesis_type = {
                // Under [a, outerIH, pred, innerIH], a=#3 and pred=#1.
                let compared = apply_vars(g, beq, &[3, 1]);
                equality(g, bool_type, compared, true_value)
            };
            let with_hypothesis = g.lam("beq_true", hypothesis_type, proof);
            let with_inner_ih = g.lam("right_ih", inner_ih_type, with_hypothesis);
            g.lam("right_pred", nat, with_inner_ih)
        };
        let outer_ih_type = apply_vars(g, motive, &[0]);
        let inner_rec = g.app(rec, &[right_motive, zero_case, succ_case]);
        let with_outer_ih = g.lam("outer_ih", outer_ih_type, inner_rec);
        g.lam("left_pred", nat, with_outer_ih)
    };

    // Partial outer recursion returns `forall left, M left` directly.
    let proof = g.app(rec, &[motive, zero_row, succ_row]);
    let statement = {
        let relation = apply_vars(g, q, &[1, 0]);
        let for_right = g.pi("right", nat, relation);
        g.pi("left", nat, for_right)
    };
    let name = g.name("AdlProof.Nat.beq_sound");
    g.writer
        .theorem(name, &[], statement, proof)
        .expect("outer Nat induction and inner cases prove beq soundness");
}

/// Prove `a = b -> beq a b = true` by equality transport from self-comparison.
fn nat_beq_complete(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let bool_type = g.constant("Bool", &[]);
    let beq = g.constant("Adl.Nat.beq", &[]);
    let true_value = g.constant("Bool.true", &[]);
    let self_comparison = g.constant("AdlProof.nat_beq_self", &[]);
    let nat_level = g.writer.level_succ(Level::ZERO);
    let eq_rec = g.constant("Eq.rec", &[Level::ZERO, nat_level]);

    let proof = {
        // In the theorem body, left=#2, right=#1 and the equality is #0.
        let left = g.var(2);
        let right = g.var(1);
        let equality_proof = g.var(0);
        let motive = {
            // Eq.rec's family receives an endpoint and its equality proof.
            // Under those binders, left is #4 and endpoint is #1.
            let endpoint = g.var(1);
            let equality_type = equality_vars(g, nat, 3, 0);
            let left = g.var(4);
            let compared = g.app(beq, &[left, endpoint]);
            let result = equality(g, bool_type, compared, true_value);
            let result = g.lam("eq_to_endpoint", equality_type, result);
            g.lam("endpoint", nat, result)
        };
        let base = g.app(self_comparison, &[left]);
        g.app(eq_rec, &[nat, left, motive, base, right, equality_proof])
    };
    let equality_type = equality_vars(g, nat, 1, 0);
    let proof = g.lam("eq_left_right", equality_type, proof);
    let proof = g.lam("right", nat, proof);
    let proof = g.lam("left", nat, proof);
    let statement = {
        let premise = equality_vars(g, nat, 1, 0);
        let compared = apply_vars(g, beq, &[2, 1]);
        let conclusion = equality(g, bool_type, compared, true_value);
        let under_equality = g.pi("eq_left_right", premise, conclusion);
        let for_right = g.pi("right", nat, under_equality);
        g.pi("left", nat, for_right)
    };
    let name = g.name("AdlProof.Nat.beq_complete");
    g.writer
        .theorem(name, &[], statement, proof)
        .expect("Eq.rec transports self-comparison to every equal endpoint");
}

fn apply_vars(g: &mut Generator, function: Expr, indices: &[u32]) -> Expr {
    let arguments = indices
        .iter()
        .map(|index| g.var(*index))
        .collect::<Vec<_>>();
    g.app(function, &arguments)
}

fn equality_vars(g: &mut Generator, ty: Expr, left: u32, right: u32) -> Expr {
    let left = g.var(left);
    let right = g.var(right);
    equality(g, ty, left, right)
}
