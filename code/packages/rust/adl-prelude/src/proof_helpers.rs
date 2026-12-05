//! In-memory proof-side preparation for the ADL Nat base.
//!
//! These helpers import caller-owned exact prefix bytes and prove preparation statements only.
//! They add no goal record, signed meaning, fixture, or authorization decision.

use coding_adventures_sha256::sha256_hex;
use pif_writer::{Expr, Level, Writer};

use crate::Generator;

/// The reader permits at most 64 imports in a single PIF file (VER32 §3.7).
pub const MAX_PROOF_IMPORTS: usize = 64;

/// Invalid caller-supplied prefix for an in-memory proof-side helper file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProofLayerError {
    /// A proof-side file cannot start the chain.
    MissingBasePrefix,
    /// A prefix member has no bytes to identify.
    EmptyPrefixFile { index: usize },
    /// The caller supplied more imports than the reader accepts.
    TooManyImports { count: usize, maximum: usize },
}

/// Build a proof-side writer only after checking prefix shape in legacy precedence order.
pub(super) fn proof_writer(
    base_prefix: &[&[u8]],
    profile: &str,
) -> Result<Writer, ProofLayerError> {
    if base_prefix.is_empty() {
        return Err(ProofLayerError::MissingBasePrefix);
    }
    if base_prefix.len() > MAX_PROOF_IMPORTS {
        return Err(ProofLayerError::TooManyImports {
            count: base_prefix.len(),
            maximum: MAX_PROOF_IMPORTS,
        });
    }
    for (index, file) in base_prefix.iter().enumerate() {
        if file.is_empty() {
            return Err(ProofLayerError::EmptyPrefixFile { index });
        }
    }

    let mut writer = Writer::new("native", profile).expect("valid proof-side producer profile");
    for file in base_prefix {
        let digest = sha256_hex(file);
        writer
            .import(&digest)
            .expect("SHA-256 always has the canonical lowercase PIF spelling");
    }
    Ok(writer)
}

/// Generate the proof-only preparation theorems against exact ordered base bytes.
///
/// The caller supplies every preceding file, first to last. This function only
/// writes their digests into the new proof-side file; it does not sign or
/// allow-list the result. The bounded, non-empty input checks prevent a missing
/// or oversized caller prefix from becoming a panic or an invalid PIF file.
pub fn generate_proof_helpers(base_prefix: &[&[u8]]) -> Result<String, ProofLayerError> {
    let writer = proof_writer(base_prefix, "adl-proof-helpers 0.1")?;
    let mut g = Generator { writer };
    false_ne_true(&mut g);
    succ_congr(&mut g);
    nat_beq_self(&mut g);
    Ok(g.writer.to_text())
}

/// Prove `Eq Bool Bool.false Bool.true -> False` by equality transport.
fn false_ne_true(g: &mut Generator) {
    let bool_type = g.constant("Bool", &[]);
    let false_value = g.constant("Bool.false", &[]);
    let true_value = g.constant("Bool.true", &[]);
    let true_type = g.constant("True", &[]);
    let true_intro = g.constant("True.intro", &[]);
    let false_type = g.constant("False", &[]);
    let eq_false_true = equality(g, bool_type, false_value, true_value);
    let prop = g.writer.sort(Level::ZERO);

    // The family is `P(y) = Bool.rec (fun _ => Prop) True False y`.
    // Eq.rec also receives its equality-proof binder, which this family ignores.
    let family = {
        let bool_motive = g.lam("bool", bool_type, prop);
        let bool_level = g.writer.level_succ(Level::ZERO);
        let bool_rec = g.constant("Bool.rec", &[bool_level]);
        let y_for_family = g.var(1);
        let family_at_y = g.app(
            bool_rec,
            &[bool_motive, true_type, false_type, y_for_family],
        );
        let eq_type = {
            let y = g.var(0);
            equality(g, bool_type, false_value, y)
        };
        let family_at_y = g.lam("eq_to_y", eq_type, family_at_y);
        g.lam("y", bool_type, family_at_y)
    };
    let eq_level = g.writer.level_succ(Level::ZERO);
    let eq_rec = g.constant("Eq.rec", &[Level::ZERO, eq_level]);
    let proof_argument = g.var(0);
    let proof = g.app(
        eq_rec,
        &[
            bool_type,
            false_value,
            family,
            true_intro,
            true_value,
            proof_argument,
        ],
    );
    let proof = g.lam("false_eq_true", eq_false_true, proof);
    let theorem_type = g.pi("false_eq_true", eq_false_true, false_type);
    let name = g.name("AdlProof.false_ne_true");
    g.writer
        .theorem(name, &[], theorem_type, proof)
        .expect("Eq.rec transports True.intro to a proof of False");
}

/// Prove successor congruence by transporting equality along the endpoint.
fn succ_congr(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let eq_level = g.writer.level_succ(Level::ZERO);
    let eq_rec = g.constant("Eq.rec", &[Level::ZERO, eq_level]);
    let refl = g.constant("Eq.refl", &[eq_level]);
    let eq_ab = {
        let left = g.var(1);
        let right = g.var(0);
        equality(g, nat, left, right)
    };
    let goal = {
        // The proof body is under left, right and their equality proof.
        let left_argument = g.var(2);
        let right_argument = g.var(1);
        let left = g.app(succ, &[left_argument]);
        let right = g.app(succ, &[right_argument]);
        equality(g, nat, left, right)
    };
    let h_type = eq_ab;
    let body_type = g.pi("eq_left_right", h_type, goal);
    let right_type = g.pi("right", nat, body_type);
    let ty = g.pi("left", nat, right_type);

    let motive = {
        // At the inner equality proof binder, target is index 1 and left is 4.
        let left_argument = g.var(4);
        let target_argument = g.var(1);
        let left_at_target = g.app(succ, &[left_argument]);
        let target = g.app(succ, &[target_argument]);
        let family_value = equality(g, nat, left_at_target, target);
        let proof_type = {
            // Before its proof binder, target is 0 and left is 3.
            let left = g.var(3);
            let target = g.var(0);
            equality(g, nat, left, target)
        };
        let family_value = g.lam("eq_left_target", proof_type, family_value);
        g.lam("target", nat, family_value)
    };
    let base_argument = g.var(2);
    let base_left = g.app(succ, &[base_argument]);
    let base_case = g.app(refl, &[nat, base_left]);
    let target = g.var(1);
    let hypothesis = g.var(0);
    let left_endpoint = g.var(2);
    let body = g.app(
        eq_rec,
        &[nat, left_endpoint, motive, base_case, target, hypothesis],
    );
    let body = g.lam("eq_left_right", h_type, body);
    let body = g.lam("right", nat, body);
    let proof = g.lam("left", nat, body);
    let name = g.name("AdlProof.succ_congr");
    g.writer
        .theorem(name, &[], ty, proof)
        .expect("Eq.rec transports successor equality to the right endpoint");
}

/// Prove self-comparison by Nat induction, using the successor equation definitionally.
fn nat_beq_self(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let bool_type = g.constant("Bool", &[]);
    let true_value = g.constant("Bool.true", &[]);
    let beq = g.constant("Adl.Nat.beq", &[]);
    let eq_level = g.writer.level_succ(Level::ZERO);
    let refl = g.constant("Eq.refl", &[eq_level]);
    let motive = {
        let current = g.var(0);
        let compared = g.app(beq, &[current, current]);
        let statement = equality(g, bool_type, compared, true_value);
        g.lam("current", nat, statement)
    };
    let base = g.app(refl, &[bool_type, true_value]);
    let step = {
        let predecessor = g.var(0);
        let compared = g.app(beq, &[predecessor, predecessor]);
        let ih_type = equality(g, bool_type, compared, true_value);
        let hypothesis = g.var(0);
        let hypothesis = g.lam("ih", ih_type, hypothesis);
        g.lam("predecessor", nat, hypothesis)
    };
    let recursor = g.constant("Nat.rec", &[Level::ZERO]);
    let index = g.var(0);
    let induction = g.app(recursor, &[motive, base, step, index]);
    let proof = g.lam("n", nat, induction);
    let statement = {
        let n = g.var(0);
        let compared = g.app(beq, &[n, n]);
        let equality = equality(g, bool_type, compared, true_value);
        g.pi("n", nat, equality)
    };
    let name = g.name("AdlProof.nat_beq_self");
    g.writer
        .theorem(name, &[], statement, proof)
        .expect("Nat.rec proves self-comparison from the successor equation");
}

pub(super) fn equality(g: &mut Generator, ty: Expr, left: Expr, right: Expr) -> Expr {
    let level = g.writer.level_succ(Level::ZERO);
    let eq = g.constant("Eq", &[level]);
    g.app(eq, &[ty, left, right])
}
