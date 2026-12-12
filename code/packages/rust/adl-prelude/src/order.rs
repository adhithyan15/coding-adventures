//! Generate the complete post-L3 Nat/Int order companion over the exact B6 prefix.

use super::*;

const EXPECTED_PREFIX_FILES: usize = 6;

pub(super) fn generate(base_prefix: &[&[u8]]) -> Result<String, LayerInputError> {
    // Complete shape validation precedes arity validation and every hash.
    validate_prefix_shape(base_prefix)?;
    if base_prefix.len() != EXPECTED_PREFIX_FILES {
        return Err(LayerInputError::WrongOrderPrefixLength {
            count: base_prefix.len(),
            expected: EXPECTED_PREFIX_FILES,
        });
    }
    let writer = writer_with_validated_prefix(base_prefix, "adl-order 0.1");
    let mut g = Generator { writer };
    write_nat(&mut g);
    int_le(&mut g);
    int_le_equations(&mut g);
    int_lt(&mut g);
    int_lt_equations(&mut g);
    Ok(g.writer.to_text())
}

pub(super) fn write_nat(g: &mut Generator) {
    nat_ble(g);
    nat_ble_equations(g);
    nat_blt(g);
    nat_blt_equations(g);
}

fn equality(g: &mut Generator, carrier: Expr, left: Expr, right: Expr) -> Expr {
    let level = g.writer.level_succ(Level::ZERO);
    let eq = g.constant("Eq", &[level]);
    g.app(eq, &[carrier, left, right])
}

fn nat_ble(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let bool_type = g.constant("Bool", &[]);
    let true_value = g.constant("Bool.true", &[]);
    let false_value = g.constant("Bool.false", &[]);
    let rec_level = g.writer.level_succ(Level::ZERO);
    let rec = g.constant("Nat.rec", std::slice::from_ref(&rec_level));

    let right_type = g.pi("right", nat, bool_type);
    let outer_motive = g.lam("left_index", nat, right_type);
    let zero_row = g.lam("right", nat, true_value);

    // At a positive left operand, recurse through the right operand. Its
    // successor branch uses the outer induction hypothesis at that predecessor.
    let inner_motive = g.lam("right_index", nat, bool_type);
    let right_predecessor = g.var(1);
    let outer_ih = g.var(2);
    let result = g.app(outer_ih, &[right_predecessor]);
    let inner_successor = g.lam("right_ih", bool_type, result);
    let inner_successor = g.lam("right_predecessor", nat, inner_successor);
    let inner_row = g.app(rec, &[inner_motive, false_value, inner_successor]);

    let outer_ih_type = g.pi("right", nat, bool_type);
    let successor_row = g.lam("left_ih", outer_ih_type, inner_row);
    let successor_row = g.lam("left_predecessor", nat, successor_row);

    let value = g.app(rec, &[outer_motive, zero_row, successor_row]);
    let right_type = g.pi("right", nat, bool_type);
    let ty = g.pi("left", nat, right_type);
    let definition = g.name("Adl.Nat.ble");
    g.writer
        .definition(definition, &[], ty, value, Hint::Regular(1))
        .unwrap();
}

fn nat_blt(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let ble = g.constant("Adl.Nat.ble", &[]);
    let bool_type = g.constant("Bool", &[]);
    let left = g.var(1);
    let right = g.var(0);
    let next_left = g.app(succ, &[left]);
    let value = g.app(ble, &[next_left, right]);
    let value = g.lam("right", nat, value);
    let value = g.lam("left", nat, value);
    let right_type = g.pi("right", nat, bool_type);
    let ty = g.pi("left", nat, right_type);
    let definition = g.name("Adl.Nat.blt");
    g.writer
        .definition(definition, &[], ty, value, Hint::Regular(1))
        .unwrap();
}

fn nat_ble_equations(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let bool_type = g.constant("Bool", &[]);
    let zero = g.constant("Nat.zero", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let true_value = g.constant("Bool.true", &[]);
    let false_value = g.constant("Bool.false", &[]);
    let ble = g.constant("Adl.Nat.ble", &[]);
    let eq_level = g.writer.level_succ(Level::ZERO);
    let refl = g.constant("Eq.refl", std::slice::from_ref(&eq_level));

    let right = g.var(0);
    let lhs = g.app(ble, &[zero, right]);
    let body = equality(g, bool_type, lhs, true_value);
    let ty = g.pi("right", nat, body);
    let proof = g.app(refl, &[bool_type, true_value]);
    let proof = g.lam("right", nat, proof);
    theorem(g, "Adl.Nat.ble_zero", ty, proof);

    let left = g.var(0);
    let next_left = g.app(succ, &[left]);
    let lhs = g.app(ble, &[next_left, zero]);
    let body = equality(g, bool_type, lhs, false_value);
    let ty = g.pi("left", nat, body);
    let proof = g.app(refl, &[bool_type, false_value]);
    let proof = g.lam("left", nat, proof);
    theorem(g, "Adl.Nat.ble_succ_zero", ty, proof);

    let left = g.var(1);
    let right = g.var(0);
    let next_left = g.app(succ, &[left]);
    let next_right = g.app(succ, &[right]);
    let lhs = g.app(ble, &[next_left, next_right]);
    let rhs = g.app(ble, &[left, right]);
    let body = equality(g, bool_type, lhs, rhs);
    let with_right = g.pi("right", nat, body);
    let ty = g.pi("left", nat, with_right);
    let proof = g.app(refl, &[bool_type, rhs]);
    let proof = g.lam("right", nat, proof);
    let proof = g.lam("left", nat, proof);
    theorem(g, "Adl.Nat.ble_succ_succ", ty, proof);
}

fn nat_blt_equations(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let bool_type = g.constant("Bool", &[]);
    let zero = g.constant("Nat.zero", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let false_value = g.constant("Bool.false", &[]);
    let ble = g.constant("Adl.Nat.ble", &[]);
    let blt = g.constant("Adl.Nat.blt", &[]);
    let eq_level = g.writer.level_succ(Level::ZERO);
    let refl = g.constant("Eq.refl", std::slice::from_ref(&eq_level));

    // Keep the open two-variable definition equation as a theorem. It pins the
    // intended definitional reduction even if a different extensionally equal
    // implementation would satisfy only the closed constructor equations.
    let left = g.var(1);
    let right = g.var(0);
    let lhs = g.app(blt, &[left, right]);
    let next_left = g.app(succ, &[left]);
    let rhs = g.app(ble, &[next_left, right]);
    let body = equality(g, bool_type, lhs, rhs);
    let with_right = g.pi("right", nat, body);
    let ty = g.pi("left", nat, with_right);
    let proof = g.app(refl, &[bool_type, rhs]);
    let proof = g.lam("right", nat, proof);
    let proof = g.lam("left", nat, proof);
    theorem(g, "Adl.Nat.blt_eq_ble_succ", ty, proof);

    let left = g.var(0);
    let lhs = g.app(blt, &[left, zero]);
    let body = equality(g, bool_type, lhs, false_value);
    let ty = g.pi("left", nat, body);
    let proof = g.app(refl, &[bool_type, false_value]);
    let proof = g.lam("left", nat, proof);
    theorem(g, "Adl.Nat.blt_zero", ty, proof);

    let left = g.var(1);
    let right = g.var(0);
    let next_right = g.app(succ, &[right]);
    let lhs = g.app(blt, &[left, next_right]);
    let rhs = g.app(ble, &[left, right]);
    let body = equality(g, bool_type, lhs, rhs);
    let with_right = g.pi("right", nat, body);
    let ty = g.pi("left", nat, with_right);
    let proof = g.app(refl, &[bool_type, rhs]);
    let proof = g.lam("right", nat, proof);
    let proof = g.lam("left", nat, proof);
    theorem(g, "Adl.Nat.blt_succ", ty, proof);
}

fn int_le(g: &mut Generator) {
    int_compare(g, "Adl.Int.le", "Adl.Nat.ble");
}

fn int_lt(g: &mut Generator) {
    int_compare(g, "Adl.Int.lt", "Adl.Nat.blt");
}

/// Define an Int comparison by its four constructor cases. Neg/neg reverses
/// the magnitude arguments because both integers are below zero.
fn int_compare(g: &mut Generator, definition_name: &str, nat_comparison: &str) {
    let nat = g.constant("Nat", &[]);
    let int = g.constant("Int", &[]);
    let bool_type = g.constant("Bool", &[]);
    let true_value = g.constant("Bool.true", &[]);
    let false_value = g.constant("Bool.false", &[]);
    let comparison = g.constant(nat_comparison, &[]);
    let rec_level = g.writer.level_succ(Level::ZERO);
    let rec = g.constant("Int.rec", std::slice::from_ref(&rec_level));
    let inner_motive = g.lam("right_integer", int, bool_type);

    let positive_row = {
        let left = g.var(1);
        let right = g.var(0);
        let result = g.app(comparison, &[left, right]);
        let right_positive = g.lam("right_positive", nat, result);
        let right_negative = g.lam("right_negative", nat, false_value);
        let row = g.app(rec, &[inner_motive, right_positive, right_negative]);
        g.lam("left_positive", nat, row)
    };

    let negative_row = {
        let right_positive = g.lam("right_positive", nat, true_value);

        let left = g.var(1);
        let right = g.var(0);
        let result = g.app(comparison, &[right, left]);
        let right_negative = g.lam("right_negative", nat, result);
        let row = g.app(rec, &[inner_motive, right_positive, right_negative]);
        g.lam("left_negative", nat, row)
    };

    let right_type = g.pi("right", int, bool_type);
    let motive = g.lam("left_integer", int, right_type);
    let value = g.app(rec, &[motive, positive_row, negative_row]);
    let ty = g.pi("left", int, right_type);
    let definition = g.name(definition_name);
    g.writer
        .definition(definition, &[], ty, value, Hint::Regular(1))
        .unwrap();
}

fn int_le_equations(g: &mut Generator) {
    int_compare_equations(
        g,
        "Adl.Int.le",
        "Adl.Nat.ble",
        "Adl.Int.le_ofNat_ofNat",
        "Adl.Int.le_ofNat_negSucc",
        "Adl.Int.le_negSucc_ofNat",
        "Adl.Int.le_negSucc_negSucc",
    );
}

fn int_lt_equations(g: &mut Generator) {
    int_compare_equations(
        g,
        "Adl.Int.lt",
        "Adl.Nat.blt",
        "Adl.Int.lt_ofNat_ofNat",
        "Adl.Int.lt_ofNat_negSucc",
        "Adl.Int.lt_negSucc_ofNat",
        "Adl.Int.lt_negSucc_negSucc",
    );
}

fn int_compare_equations(
    g: &mut Generator,
    int_comparison: &str,
    nat_comparison: &str,
    positive_positive_name: &str,
    positive_negative_name: &str,
    negative_positive_name: &str,
    negative_negative_name: &str,
) {
    let nat = g.constant("Nat", &[]);
    let bool_type = g.constant("Bool", &[]);
    let of_nat = g.constant("Int.ofNat", &[]);
    let neg_succ = g.constant("Int.negSucc", &[]);
    let comparison = g.constant(int_comparison, &[]);
    let nat_comparison = g.constant(nat_comparison, &[]);
    let true_value = g.constant("Bool.true", &[]);
    let false_value = g.constant("Bool.false", &[]);
    let eq_level = g.writer.level_succ(Level::ZERO);
    let refl = g.constant("Eq.refl", std::slice::from_ref(&eq_level));

    let left = g.var(1);
    let right = g.var(0);
    let left_positive = g.app(of_nat, &[left]);
    let right_positive = g.app(of_nat, &[right]);
    let lhs = g.app(comparison, &[left_positive, right_positive]);
    let rhs = g.app(nat_comparison, &[left, right]);
    int_bool_equation(g, nat, bool_type, positive_positive_name, lhs, rhs, refl);

    let left = g.var(1);
    let right = g.var(0);
    let left_positive = g.app(of_nat, &[left]);
    let right_negative = g.app(neg_succ, &[right]);
    let lhs = g.app(comparison, &[left_positive, right_negative]);
    int_bool_equation(
        g,
        nat,
        bool_type,
        positive_negative_name,
        lhs,
        false_value,
        refl,
    );

    let left = g.var(1);
    let right = g.var(0);
    let left_negative = g.app(neg_succ, &[left]);
    let right_positive = g.app(of_nat, &[right]);
    let lhs = g.app(comparison, &[left_negative, right_positive]);
    int_bool_equation(
        g,
        nat,
        bool_type,
        negative_positive_name,
        lhs,
        true_value,
        refl,
    );

    let left = g.var(1);
    let right = g.var(0);
    let left_negative = g.app(neg_succ, &[left]);
    let right_negative = g.app(neg_succ, &[right]);
    let lhs = g.app(comparison, &[left_negative, right_negative]);
    let rhs = g.app(nat_comparison, &[right, left]);
    int_bool_equation(g, nat, bool_type, negative_negative_name, lhs, rhs, refl);
}

fn int_bool_equation(
    g: &mut Generator,
    nat: Expr,
    bool_type: Expr,
    theorem_name: &str,
    lhs: Expr,
    rhs: Expr,
    refl: Expr,
) {
    let body = equality(g, bool_type, lhs, rhs);
    let with_right = g.pi("right", nat, body);
    let ty = g.pi("left", nat, with_right);
    let proof = g.app(refl, &[bool_type, rhs]);
    let proof = g.lam("right", nat, proof);
    let proof = g.lam("left", nat, proof);
    theorem(g, theorem_name, ty, proof);
}
