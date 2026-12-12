//! Private builders for the complete Int additive PIF layer.

use super::*;

/// Emit the complete additive file from the four prefix bytes already validated by the API.
pub(super) fn generate(base: [&[u8]; 4]) -> String {
    let writer = writer_with_validated_prefix(&base, "adl-int-additive 0.1");
    let mut g = Generator { writer };
    sub_nat_nat(&mut g);
    sub_nat_nat_equations(&mut g);
    int_neg(&mut g);
    int_neg_equations(&mut g);
    int_add(&mut g);
    int_add_equations(&mut g);
    int_sub(&mut g);
    int_sub_equation(&mut g);
    g.writer.to_text()
}

/// Emit the complete multiplicative file over the exact five validated B5 bytes.
pub(super) fn generate_multiplicative(base: [&[u8]; 5]) -> String {
    let writer = writer_with_validated_prefix(&base, "adl-int-multiplicative 0.1");
    let mut g = Generator { writer };
    nat_mul(&mut g);
    nat_mul_equations(&mut g);
    int_mul(&mut g);
    int_mul_equations(&mut g);
    g.writer.to_text()
}

fn nat_mul(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let zero = g.constant("Nat.zero", &[]);
    let add = g.constant("Pif.Nat.add", &[]);
    let rec_level = g.writer.level_succ(Level::ZERO);
    let rec = g.constant("Nat.rec", std::slice::from_ref(&rec_level));

    let motive = g.lam("right_index", nat, nat);
    let zero_case = zero;
    let ih = g.var(0);
    let fixed_left = g.var(3);
    let successor_value = g.app(add, &[ih, fixed_left]);
    let successor_case = g.lam("right_ih", nat, successor_value);
    let successor_case = g.lam("right_predecessor", nat, successor_case);
    let recursive = g.app(rec, &[motive, zero_case, successor_case]);
    let right = g.var(0);
    let recursive = g.app(recursive, &[right]);
    let recursive = g.lam("right", nat, recursive);
    let value = g.lam("left", nat, recursive);
    let right_type = g.pi("right", nat, nat);
    let ty = g.pi("left", nat, right_type);
    let definition = g.name("Adl.Nat.mul");
    g.writer
        .definition(definition, &[], ty, value, Hint::Regular(1))
        .expect("Nat.mul is structurally recursive over its second operand");
}

fn nat_mul_equations(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let zero = g.constant("Nat.zero", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let mul = g.constant("Adl.Nat.mul", &[]);
    let add = g.constant("Pif.Nat.add", &[]);
    let eq_level = g.writer.level_succ(Level::ZERO);
    let refl = g.constant("Eq.refl", std::slice::from_ref(&eq_level));

    let m = g.var(0);
    let lhs = g.app(mul, &[m, zero]);
    let body = equality(g, nat, lhs, zero);
    let ty = g.pi("left", nat, body);
    let proof = g.app(refl, &[nat, zero]);
    let proof = g.lam("left", nat, proof);
    theorem(g, "Adl.Nat.mul_zero", ty, proof);

    let m = g.var(1);
    let n = g.var(0);
    let next = g.app(succ, &[n]);
    let lhs = g.app(mul, &[m, next]);
    let previous = g.app(mul, &[m, n]);
    let rhs = g.app(add, &[previous, m]);
    let body = equality(g, nat, lhs, rhs);
    let with_n = g.pi("right_predecessor", nat, body);
    let ty = g.pi("left", nat, with_n);
    let proof = g.app(refl, &[nat, rhs]);
    let proof = g.lam("right_predecessor", nat, proof);
    let proof = g.lam("left", nat, proof);
    theorem(g, "Adl.Nat.mul_succ", ty, proof);
}

fn int_mul(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let int = g.constant("Int", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let of_nat = g.constant("Int.ofNat", &[]);
    let nat_mul = g.constant("Adl.Nat.mul", &[]);
    let neg = g.constant("Adl.Int.neg", &[]);
    let rec_level = g.writer.level_succ(Level::ZERO);
    let rec = g.constant("Int.rec", std::slice::from_ref(&rec_level));
    let inner_motive = g.lam("right_integer", int, int);

    let positive_row = {
        let left = g.var(1);
        let right = g.var(0);
        let product = g.app(nat_mul, &[left, right]);
        let value = g.app(of_nat, &[product]);
        let positive = g.lam("right_positive", nat, value);

        let left = g.var(1);
        let right = g.var(0);
        let right_magnitude = g.app(succ, &[right]);
        let product = g.app(nat_mul, &[left, right_magnitude]);
        let positive_magnitude = g.app(of_nat, &[product]);
        let negative_value = g.app(neg, &[positive_magnitude]);
        let negative = g.lam("right_negative", nat, negative_value);

        let row = g.app(rec, &[inner_motive, positive, negative]);
        g.lam("left_positive", nat, row)
    };

    let negative_row = {
        let left = g.var(1);
        let right = g.var(0);
        let left_magnitude = g.app(succ, &[left]);
        let product = g.app(nat_mul, &[left_magnitude, right]);
        let positive_magnitude = g.app(of_nat, &[product]);
        let negative_value = g.app(neg, &[positive_magnitude]);
        let positive = g.lam("right_positive", nat, negative_value);

        let left = g.var(1);
        let right = g.var(0);
        let left_magnitude = g.app(succ, &[left]);
        let right_magnitude = g.app(succ, &[right]);
        let product = g.app(nat_mul, &[left_magnitude, right_magnitude]);
        let value = g.app(of_nat, &[product]);
        let negative = g.lam("right_negative", nat, value);

        let row = g.app(rec, &[inner_motive, positive, negative]);
        g.lam("left_negative", nat, row)
    };

    let right_type = g.pi("right", int, int);
    let motive = g.lam("left_integer", int, right_type);
    let value = g.app(rec, &[motive, positive_row, negative_row]);
    let ty = g.pi("left", int, right_type);
    let definition = g.name("Adl.Int.mul");
    g.writer
        .definition(definition, &[], ty, value, Hint::Regular(1))
        .expect("Int.mul is structurally recursive over Int");
}

fn int_mul_equations(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let int = g.constant("Int", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let of_nat = g.constant("Int.ofNat", &[]);
    let neg_succ = g.constant("Int.negSucc", &[]);
    let nat_mul = g.constant("Adl.Nat.mul", &[]);
    let mul = g.constant("Adl.Int.mul", &[]);
    let neg = g.constant("Adl.Int.neg", &[]);
    let eq_level = g.writer.level_succ(Level::ZERO);
    let refl = g.constant("Eq.refl", std::slice::from_ref(&eq_level));

    let left = g.var(1);
    let right = g.var(0);
    let left_positive = g.app(of_nat, &[left]);
    let right_positive = g.app(of_nat, &[right]);
    let lhs = g.app(mul, &[left_positive, right_positive]);
    let nat_product = g.app(nat_mul, &[left, right]);
    let rhs = g.app(of_nat, &[nat_product]);
    int_mul_equation(g, nat, int, "Adl.Int.mul_ofNat_ofNat", lhs, rhs, refl);

    let left = g.var(1);
    let right = g.var(0);
    let left_positive = g.app(of_nat, &[left]);
    let right_negative = g.app(neg_succ, &[right]);
    let lhs = g.app(mul, &[left_positive, right_negative]);
    let next_right = g.app(succ, &[right]);
    let product = g.app(nat_mul, &[left, next_right]);
    let magnitude = g.app(of_nat, &[product]);
    let rhs = g.app(neg, &[magnitude]);
    int_mul_equation(g, nat, int, "Adl.Int.mul_ofNat_negSucc", lhs, rhs, refl);

    let left = g.var(1);
    let right = g.var(0);
    let left_negative = g.app(neg_succ, &[left]);
    let right_positive = g.app(of_nat, &[right]);
    let lhs = g.app(mul, &[left_negative, right_positive]);
    let next_left = g.app(succ, &[left]);
    let product = g.app(nat_mul, &[next_left, right]);
    let magnitude = g.app(of_nat, &[product]);
    let rhs = g.app(neg, &[magnitude]);
    int_mul_equation(g, nat, int, "Adl.Int.mul_negSucc_ofNat", lhs, rhs, refl);

    let left = g.var(1);
    let right = g.var(0);
    let left_negative = g.app(neg_succ, &[left]);
    let right_negative = g.app(neg_succ, &[right]);
    let lhs = g.app(mul, &[left_negative, right_negative]);
    let next_left = g.app(succ, &[left]);
    let next_right = g.app(succ, &[right]);
    let product = g.app(nat_mul, &[next_left, next_right]);
    let rhs = g.app(of_nat, &[product]);
    int_mul_equation(g, nat, int, "Adl.Int.mul_negSucc_negSucc", lhs, rhs, refl);
}

fn int_mul_equation(
    g: &mut Generator,
    nat: Expr,
    int: Expr,
    name: &str,
    lhs: Expr,
    rhs: Expr,
    refl: Expr,
) {
    let body = equality(g, int, lhs, rhs);
    let with_right = g.pi("right", nat, body);
    let ty = g.pi("left", nat, with_right);
    let proof = g.app(refl, &[int, rhs]);
    let proof = g.lam("right", nat, proof);
    let proof = g.lam("left", nat, proof);
    theorem(g, name, ty, proof);
}

/// Compute signed natural difference by structural recursion on its first Nat.
fn sub_nat_nat(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let int = g.constant("Int", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let zero = g.constant("Nat.zero", &[]);
    let of_nat = g.constant("Int.ofNat", &[]);
    let neg_succ = g.constant("Int.negSucc", &[]);
    let rec_level = g.writer.level_succ(Level::ZERO);
    let rec = g.constant("Nat.rec", std::slice::from_ref(&rec_level));

    // The inner constant-Int recursion has one unused induction value in its
    // successor branch; retaining that binder is required by Nat.rec's shape.
    let inner_motive = g.lam("inner_zero", nat, int);
    let zero_case = g.app(of_nat, &[zero]);
    let predecessor = g.var(1);
    let successor_case = g.app(neg_succ, &[predecessor]);
    let successor_case = g.lam("inner_ih", int, successor_case);
    let successor_case = g.lam("inner_predecessor", nat, successor_case);
    let zero_row = g.app(rec, &[inner_motive, zero_case, successor_case]);

    // For a positive left input, the outer induction hypothesis computes the
    // result for the left predecessor and the current right input.
    let successor_row = {
        let m = g.var(1);
        let next_m = g.app(succ, &[m]);
        let zero_case = g.app(of_nat, &[next_m]);
        let predecessor = g.var(1);
        let ih = g.var(2);
        let succ_value = g.app(ih, &[predecessor]);
        let succ_case = g.lam("inner_ih", int, succ_value);
        let succ_case = g.lam("inner_predecessor", nat, succ_case);
        let motive = g.lam("inner_zero", nat, int);
        let inner = g.app(rec, &[motive, zero_case, succ_case]);
        let ih_type = g.pi("right", nat, int);
        let with_ih = g.lam("outer_ih", ih_type, inner);
        g.lam("outer_predecessor", nat, with_ih)
    };

    let motive = {
        let right_type = g.pi("right", nat, int);
        g.lam("left", nat, right_type)
    };
    let value = g.app(rec, &[motive, zero_row, successor_row]);
    let right_type = g.pi("right", nat, int);
    let ty = g.pi("left", nat, right_type);
    let definition = g.name("Adl.Int.subNatNat");
    g.writer
        .definition(definition, &[], ty, value, Hint::Regular(1))
        .expect("subNatNat is structurally recursive over Nat");
}

/// State the four universal constructor equations for signed natural difference.
fn sub_nat_nat_equations(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let int = g.constant("Int", &[]);
    let zero = g.constant("Nat.zero", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let of_nat = g.constant("Int.ofNat", &[]);
    let neg_succ = g.constant("Int.negSucc", &[]);
    let difference = g.constant("Adl.Int.subNatNat", &[]);
    let eq_level = g.writer.level_succ(Level::ZERO);
    let refl = g.constant("Eq.refl", std::slice::from_ref(&eq_level));

    let left = g.app(difference, &[zero, zero]);
    let right = g.app(of_nat, &[zero]);
    let ty = equality(g, int, left, right);
    let proof = g.app(refl, &[int, right]);
    theorem(g, "Adl.Int.subNatNat_zero_zero", ty, proof);

    let predecessor = g.var(0);
    let next = g.app(succ, &[predecessor]);
    let left = g.app(difference, &[zero, next]);
    let right = g.app(neg_succ, &[predecessor]);
    let body = equality(g, int, left, right);
    let ty = g.pi("right_predecessor", nat, body);
    let proof = g.app(refl, &[int, right]);
    let proof = g.lam("right_predecessor", nat, proof);
    theorem(g, "Adl.Int.subNatNat_zero_succ", ty, proof);

    let predecessor = g.var(0);
    let next = g.app(succ, &[predecessor]);
    let left = g.app(difference, &[next, zero]);
    let right = g.app(of_nat, &[next]);
    let body = equality(g, int, left, right);
    let ty = g.pi("left_predecessor", nat, body);
    let proof = g.app(refl, &[int, right]);
    let proof = g.lam("left_predecessor", nat, proof);
    theorem(g, "Adl.Int.subNatNat_succ_zero", ty, proof);

    let left_predecessor = g.var(1);
    let right_predecessor = g.var(0);
    let next_left = g.app(succ, &[left_predecessor]);
    let next_right = g.app(succ, &[right_predecessor]);
    let left = g.app(difference, &[next_left, next_right]);
    let right = g.app(difference, &[left_predecessor, right_predecessor]);
    let body = equality(g, int, left, right);
    let with_right = g.pi("right_predecessor", nat, body);
    let ty = g.pi("left_predecessor", nat, with_right);
    let proof = g.app(refl, &[int, right]);
    let proof = g.lam("right_predecessor", nat, proof);
    let proof = g.lam("left_predecessor", nat, proof);
    theorem(g, "Adl.Int.subNatNat_succ_succ", ty, proof);
}

/// Negate both Int constructors, using Nat recursion for the positive payload.
fn int_neg(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let int = g.constant("Int", &[]);
    let zero = g.constant("Nat.zero", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let of_nat = g.constant("Int.ofNat", &[]);
    let neg_succ = g.constant("Int.negSucc", &[]);
    let rec_level = g.writer.level_succ(Level::ZERO);
    let nat_rec = g.constant("Nat.rec", std::slice::from_ref(&rec_level));
    let int_rec = g.constant("Int.rec", std::slice::from_ref(&rec_level));

    let positive_case = {
        let predecessor = g.var(1);
        let negative = g.app(neg_succ, &[predecessor]);
        let successor = g.lam("unused_ih", int, negative);
        let successor = g.lam("positive_predecessor", nat, successor);
        let zero_value = g.app(of_nat, &[zero]);
        let motive = g.lam("positive_zero", nat, int);
        g.app(nat_rec, &[motive, zero_value, successor])
    };
    let negative_case = {
        let predecessor = g.var(0);
        let next = g.app(succ, &[predecessor]);
        let positive = g.app(of_nat, &[next]);
        g.lam("negative_predecessor", nat, positive)
    };
    let motive = g.lam("integer", int, int);
    let major = g.var(0);
    let value = g.app(int_rec, &[motive, positive_case, negative_case, major]);
    let value = g.lam("integer", int, value);
    let ty = g.pi("integer", int, int);
    let definition = g.name("Adl.Int.neg");
    g.writer
        .definition(definition, &[], ty, value, Hint::Regular(1))
        .expect("neg is structurally recursive over Int and Nat");
}

/// State the three universal constructor equations for Int negation.
fn int_neg_equations(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let int = g.constant("Int", &[]);
    let zero = g.constant("Nat.zero", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let of_nat = g.constant("Int.ofNat", &[]);
    let neg_succ = g.constant("Int.negSucc", &[]);
    let neg = g.constant("Adl.Int.neg", &[]);
    let eq_level = g.writer.level_succ(Level::ZERO);
    let refl = g.constant("Eq.refl", std::slice::from_ref(&eq_level));

    let positive_zero = g.app(of_nat, &[zero]);
    let left = g.app(neg, &[positive_zero]);
    let ty = equality(g, int, left, positive_zero);
    let proof = g.app(refl, &[int, positive_zero]);
    theorem(g, "Adl.Int.neg_ofNat_zero", ty, proof);

    let predecessor = g.var(0);
    let next = g.app(succ, &[predecessor]);
    let positive = g.app(of_nat, &[next]);
    let left = g.app(neg, &[positive]);
    let right = g.app(neg_succ, &[predecessor]);
    let body = equality(g, int, left, right);
    let ty = g.pi("predecessor", nat, body);
    let proof = g.app(refl, &[int, right]);
    let proof = g.lam("predecessor", nat, proof);
    theorem(g, "Adl.Int.neg_ofNat_succ", ty, proof);

    let predecessor = g.var(0);
    let negative = g.app(neg_succ, &[predecessor]);
    let next = g.app(succ, &[predecessor]);
    let right = g.app(of_nat, &[next]);
    let left = g.app(neg, &[negative]);
    let body = equality(g, int, left, right);
    let ty = g.pi("predecessor", nat, body);
    let proof = g.app(refl, &[int, right]);
    let proof = g.lam("predecessor", nat, proof);
    theorem(g, "Adl.Int.neg_negSucc", ty, proof);
}

/// Define Int addition by nested recursion over both signed constructor tags.
fn int_add(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let int = g.constant("Int", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let of_nat = g.constant("Int.ofNat", &[]);
    let neg_succ = g.constant("Int.negSucc", &[]);
    let nat_add = g.constant("Pif.Nat.add", &[]);
    let difference = g.constant("Adl.Int.subNatNat", &[]);
    let rec_level = g.writer.level_succ(Level::ZERO);
    let int_rec = g.constant("Int.rec", std::slice::from_ref(&rec_level));
    let inner_motive = g.lam("right_integer", int, int);

    // Positive plus positive delegates to Nat.add. Positive plus negative is
    // a signed difference against one more than the negative magnitude.
    let positive_row = {
        let m = g.var(1);
        let n = g.var(0);
        let sum = g.app(nat_add, &[m, n]);
        let value = g.app(of_nat, &[sum]);
        let positive = g.lam("right_nat", nat, value);

        let m = g.var(1);
        let n = g.var(0);
        let magnitude = g.app(succ, &[n]);
        let value = g.app(difference, &[m, magnitude]);
        let negative = g.lam("right_negative", nat, value);

        let row = g.app(int_rec, &[inner_motive, positive, negative]);
        g.lam("left_positive", nat, row)
    };

    // Negative plus positive reverses the difference operands. Two negative
    // constructors add their magnitudes, then advance for the sign offset.
    let negative_row = {
        let n = g.var(0);
        let m = g.var(1);
        let magnitude = g.app(succ, &[m]);
        let value = g.app(difference, &[n, magnitude]);
        let positive = g.lam("right_positive", nat, value);

        let m = g.var(1);
        let n = g.var(0);
        let sum = g.app(nat_add, &[m, n]);
        let next = g.app(succ, &[sum]);
        let value = g.app(neg_succ, &[next]);
        let negative = g.lam("right_negative", nat, value);

        let row = g.app(int_rec, &[inner_motive, positive, negative]);
        g.lam("left_negative", nat, row)
    };

    let outer_motive = {
        let result_for_right = g.pi("right", int, int);
        g.lam("left_integer", int, result_for_right)
    };
    // Keep the outer recursor partial; its result is Int -> Int -> Int.
    let value = g.app(int_rec, &[outer_motive, positive_row, negative_row]);
    let right_type = g.pi("right", int, int);
    let ty = g.pi("left", int, right_type);
    let definition = g.name("Adl.Int.add");
    g.writer
        .definition(definition, &[], ty, value, Hint::Regular(1))
        .expect("Int.add is structurally recursive over Int");
}

/// State the four universal signed constructor equations for Int addition.
fn int_add_equations(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let int = g.constant("Int", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let of_nat = g.constant("Int.ofNat", &[]);
    let neg_succ = g.constant("Int.negSucc", &[]);
    let nat_add = g.constant("Pif.Nat.add", &[]);
    let difference = g.constant("Adl.Int.subNatNat", &[]);
    let add = g.constant("Adl.Int.add", &[]);
    let eq_level = g.writer.level_succ(Level::ZERO);
    let refl = g.constant("Eq.refl", std::slice::from_ref(&eq_level));

    let left_nat = g.var(1);
    let right_nat = g.var(0);
    let left_positive = g.app(of_nat, &[left_nat]);
    let right_positive = g.app(of_nat, &[right_nat]);
    let lhs = g.app(add, &[left_positive, right_positive]);
    let nat_sum = g.app(nat_add, &[left_nat, right_nat]);
    let rhs = g.app(of_nat, &[nat_sum]);
    let body = equality(g, int, lhs, rhs);
    let with_right = g.pi("right_nat", nat, body);
    let ty = g.pi("left_nat", nat, with_right);
    let proof = g.app(refl, &[int, rhs]);
    let proof = g.lam("right_nat", nat, proof);
    let proof = g.lam("left_nat", nat, proof);
    theorem(g, "Adl.Int.add_ofNat_ofNat", ty, proof);

    let left_nat = g.var(1);
    let right_nat = g.var(0);
    let left_positive = g.app(of_nat, &[left_nat]);
    let right_negative = g.app(neg_succ, &[right_nat]);
    let lhs = g.app(add, &[left_positive, right_negative]);
    let magnitude = g.app(succ, &[right_nat]);
    let rhs = g.app(difference, &[left_nat, magnitude]);
    let body = equality(g, int, lhs, rhs);
    let with_right = g.pi("right_negative", nat, body);
    let ty = g.pi("left_positive", nat, with_right);
    let proof = g.app(refl, &[int, rhs]);
    let proof = g.lam("right_negative", nat, proof);
    let proof = g.lam("left_positive", nat, proof);
    theorem(g, "Adl.Int.add_ofNat_negSucc", ty, proof);

    let left_nat = g.var(1);
    let right_nat = g.var(0);
    let left_negative = g.app(neg_succ, &[left_nat]);
    let right_positive = g.app(of_nat, &[right_nat]);
    let lhs = g.app(add, &[left_negative, right_positive]);
    let magnitude = g.app(succ, &[left_nat]);
    let rhs = g.app(difference, &[right_nat, magnitude]);
    let body = equality(g, int, lhs, rhs);
    let with_right = g.pi("right_positive", nat, body);
    let ty = g.pi("left_negative", nat, with_right);
    let proof = g.app(refl, &[int, rhs]);
    let proof = g.lam("right_positive", nat, proof);
    let proof = g.lam("left_negative", nat, proof);
    theorem(g, "Adl.Int.add_negSucc_ofNat", ty, proof);

    let left_nat = g.var(1);
    let right_nat = g.var(0);
    let left_negative = g.app(neg_succ, &[left_nat]);
    let right_negative = g.app(neg_succ, &[right_nat]);
    let lhs = g.app(add, &[left_negative, right_negative]);
    let nat_sum = g.app(nat_add, &[left_nat, right_nat]);
    let magnitude = g.app(succ, &[nat_sum]);
    let rhs = g.app(neg_succ, &[magnitude]);
    let body = equality(g, int, lhs, rhs);
    let with_right = g.pi("right_negative", nat, body);
    let ty = g.pi("left_negative", nat, with_right);
    let proof = g.app(refl, &[int, rhs]);
    let proof = g.lam("right_negative", nat, proof);
    let proof = g.lam("left_negative", nat, proof);
    theorem(g, "Adl.Int.add_negSucc_negSucc", ty, proof);
}

/// Define subtraction by adding the negation of its right operand.
fn int_sub(g: &mut Generator) {
    let int = g.constant("Int", &[]);
    let add = g.constant("Adl.Int.add", &[]);
    let neg = g.constant("Adl.Int.neg", &[]);
    let x = g.var(1);
    let y = g.var(0);
    let negative_y = g.app(neg, &[y]);
    let value = g.app(add, &[x, negative_y]);
    let value = g.lam("right", int, value);
    let value = g.lam("left", int, value);
    let right_type = g.pi("right", int, int);
    let ty = g.pi("left", int, right_type);
    let definition = g.name("Adl.Int.sub");
    g.writer
        .definition(definition, &[], ty, value, Hint::Regular(1))
        .expect("Int.sub is a nonrecursive definition over existing helpers");
}

/// State the universal definitional equation for subtraction.
fn int_sub_equation(g: &mut Generator) {
    let int = g.constant("Int", &[]);
    let add = g.constant("Adl.Int.add", &[]);
    let neg = g.constant("Adl.Int.neg", &[]);
    let sub = g.constant("Adl.Int.sub", &[]);
    let eq_level = g.writer.level_succ(Level::ZERO);
    let refl = g.constant("Eq.refl", std::slice::from_ref(&eq_level));
    let left = g.var(1);
    let right = g.var(0);
    let lhs = g.app(sub, &[left, right]);
    let negated_right = g.app(neg, &[right]);
    let rhs = g.app(add, &[left, negated_right]);
    let body = equality(g, int, lhs, rhs);
    let with_right = g.pi("right", int, body);
    let ty = g.pi("left", int, with_right);
    let proof = g.app(refl, &[int, rhs]);
    let proof = g.lam("right", int, proof);
    let proof = g.lam("left", int, proof);
    theorem(g, "Adl.Int.sub_eq_add_neg", ty, proof);
}

fn equality(g: &mut Generator, carrier: Expr, left: Expr, right: Expr) -> Expr {
    let level = g.writer.level_succ(Level::ZERO);
    let eq = g.constant("Eq", std::slice::from_ref(&level));
    g.app(eq, &[carrier, left, right])
}

fn theorem(g: &mut Generator, dotted: &str, ty: Expr, proof: Expr) {
    let name = g.name(dotted);
    g.writer
        .theorem(name, &[], ty, proof)
        .expect("the arithmetic constructor equation is definitionally true");
}

#[cfg(test)]
mod tests {
    use super::*;
    use lean_kernel::pif::{read, FileClass, GateInputs, PifError};
    use lean_kernel::{DeclKind, KernelError, Name};
    use pif_check::chain::{load_chain, LoadOptions};
    use pif_check::control::{ChainEntry, Role};
    use pif_check::footprint::footprint;
    use pif_check::printcheck::check_reviewed_file;
    use pif_check::resolver::{MemSource, Resolver};

    const PRELUDE: &[u8] = include_bytes!("../../../../specs/data/pif/prelude.pif");
    const ADL_CORE: &[u8] = include_bytes!("../../../../specs/data/pif/adl-core.pif");
    const ADL_NAT: &[u8] = include_bytes!("../../../../specs/data/pif/adl-nat.pif");
    const ADL_INT: &[u8] = include_bytes!("../../../../specs/data/pif/adl-int.pif");
    const ACCEPTED_ADDITIVE_SHA256: &str =
        "2c49e1c1387167ade71a6ec9a6cc86db38e42124f7ffb0d46da6ef2be52b36ee";

    fn base() -> [&'static [u8]; 4] {
        [PRELUDE, ADL_CORE, ADL_NAT, ADL_INT]
    }

    fn base_digests() -> Vec<String> {
        base().iter().map(|bytes| sha256_hex(bytes)).collect()
    }

    fn candidate() -> String {
        generate_int_additive(&base()).expect("the exact B4 prefix is accepted")
    }

    fn name(dotted: &str) -> Name {
        Name::from_dotted(dotted)
    }

    fn load_candidate(bytes: &[u8]) -> pif_check::chain::Loaded {
        let mut source = MemSource::default();
        for member in base().into_iter().chain(std::iter::once(bytes)) {
            source.add(member);
        }
        let entries = [
            ChainEntry {
                role: Role::Prelude,
                digest: pif_check::Digest::of(PRELUDE),
            },
            ChainEntry {
                role: Role::Adl,
                digest: pif_check::Digest::of(ADL_CORE),
            },
            ChainEntry {
                role: Role::Adl,
                digest: pif_check::Digest::of(ADL_NAT),
            },
            ChainEntry {
                role: Role::Adl,
                digest: pif_check::Digest::of(ADL_INT),
            },
            ChainEntry {
                role: Role::Adl,
                digest: pif_check::Digest::of(bytes),
            },
        ];
        load_chain(&Resolver::new(&source), &entries, &LoadOptions::default())
            .expect("the ordinary reader and kernel accept the complete additive candidate")
    }

    fn load_base() -> pif_check::chain::Loaded {
        let mut source = MemSource::default();
        for member in base() {
            source.add(member);
        }
        let entries = [
            ChainEntry {
                role: Role::Prelude,
                digest: pif_check::Digest::of(PRELUDE),
            },
            ChainEntry {
                role: Role::Adl,
                digest: pif_check::Digest::of(ADL_CORE),
            },
            ChainEntry {
                role: Role::Adl,
                digest: pif_check::Digest::of(ADL_NAT),
            },
            ChainEntry {
                role: Role::Adl,
                digest: pif_check::Digest::of(ADL_INT),
            },
        ];
        load_chain(&Resolver::new(&source), &entries, &LoadOptions::default())
            .expect("the actual four-file B4 prefix loads in order")
    }

    fn constant(writer: &mut Writer, dotted: &str) -> Expr {
        let name = writer.name(dotted).unwrap();
        writer.constant(name, &[])
    }

    fn pi(writer: &mut Writer, binder: &str, ty: Expr, body: Expr) -> Expr {
        let name = writer.name(binder).unwrap();
        writer.pi(BinderInfo::Default, name, ty, body)
    }

    fn lam(writer: &mut Writer, binder: &str, ty: Expr, body: Expr) -> Expr {
        let name = writer.name(binder).unwrap();
        writer.lam(BinderInfo::Default, name, ty, body)
    }

    fn eq(writer: &mut Writer, carrier: Expr, left: Expr, right: Expr) -> Expr {
        let level = writer.level_succ(Level::ZERO);
        let eq = writer.name("Eq").unwrap();
        let eq = writer.constant(eq, &[level]);
        writer.app_many(eq, &[carrier, left, right])
    }

    fn successor(writer: &mut Writer, value: Expr) -> Expr {
        let succ = constant(writer, "Nat.succ");
        writer.app(succ, value)
    }

    fn expected_types(writer: &mut Writer) -> Vec<(&'static str, Expr)> {
        let nat = constant(writer, "Nat");
        let int = constant(writer, "Int");
        let zero = constant(writer, "Nat.zero");
        let succ = constant(writer, "Nat.succ");
        let of_nat = constant(writer, "Int.ofNat");
        let neg_succ = constant(writer, "Int.negSucc");
        let difference = constant(writer, "Adl.Int.subNatNat");
        let neg = constant(writer, "Adl.Int.neg");
        let add = constant(writer, "Adl.Int.add");
        let sub = constant(writer, "Adl.Int.sub");
        let nat_add = constant(writer, "Pif.Nat.add");

        let right = pi(writer, "right", nat, int);
        let d_type = pi(writer, "left", nat, right);
        let neg_type = pi(writer, "integer", int, int);
        let mut expected = vec![("Adl.Int.subNatNat", d_type), ("Adl.Int.neg", neg_type)];

        let p0 = writer.app(of_nat, zero);
        let d00 = writer.app_many(difference, &[zero, zero]);
        expected.push(("Adl.Int.subNatNat_zero_zero", eq(writer, int, d00, p0)));

        let n = writer.var(0);
        let sn = writer.app(succ, n);
        let d0s = writer.app_many(difference, &[zero, sn]);
        let nn = writer.app(neg_succ, n);
        let body = eq(writer, int, d0s, nn);
        expected.push(("Adl.Int.subNatNat_zero_succ", pi(writer, "n", nat, body)));

        let m = writer.var(0);
        let sm = writer.app(succ, m);
        let ds0 = writer.app_many(difference, &[sm, zero]);
        let psm = writer.app(of_nat, sm);
        let body = eq(writer, int, ds0, psm);
        expected.push(("Adl.Int.subNatNat_succ_zero", pi(writer, "m", nat, body)));

        let m = writer.var(1);
        let n = writer.var(0);
        let sm = writer.app(succ, m);
        let sn = writer.app(succ, n);
        let dss = writer.app_many(difference, &[sm, sn]);
        let dmn = writer.app_many(difference, &[m, n]);
        let body = eq(writer, int, dss, dmn);
        let body = pi(writer, "n", nat, body);
        expected.push(("Adl.Int.subNatNat_succ_succ", pi(writer, "m", nat, body)));

        let p0 = writer.app(of_nat, zero);
        let neg_p0 = writer.app(neg, p0);
        expected.push(("Adl.Int.neg_ofNat_zero", eq(writer, int, neg_p0, p0)));

        let n = writer.var(0);
        let sn = writer.app(succ, n);
        let psn = writer.app(of_nat, sn);
        let neg_psn = writer.app(neg, psn);
        let nn = writer.app(neg_succ, n);
        let body = eq(writer, int, neg_psn, nn);
        expected.push(("Adl.Int.neg_ofNat_succ", pi(writer, "n", nat, body)));

        let n = writer.var(0);
        let nn = writer.app(neg_succ, n);
        let neg_nn = writer.app(neg, nn);
        let sn = writer.app(succ, n);
        let psn = writer.app(of_nat, sn);
        let body = eq(writer, int, neg_nn, psn);
        expected.push(("Adl.Int.neg_negSucc", pi(writer, "n", nat, body)));

        let add_right = pi(writer, "right", int, int);
        expected.push(("Adl.Int.add", pi(writer, "left", int, add_right)));

        let m = writer.var(1);
        let n = writer.var(0);
        let left = writer.app(of_nat, m);
        let right = writer.app(of_nat, n);
        let lhs = writer.app_many(add, &[left, right]);
        let sum = writer.app_many(nat_add, &[m, n]);
        let rhs = writer.app(of_nat, sum);
        let body = eq(writer, int, lhs, rhs);
        let body = pi(writer, "n", nat, body);
        expected.push(("Adl.Int.add_ofNat_ofNat", pi(writer, "m", nat, body)));

        let m = writer.var(1);
        let n = writer.var(0);
        let left = writer.app(of_nat, m);
        let right = writer.app(neg_succ, n);
        let lhs = writer.app_many(add, &[left, right]);
        let next_n = writer.app(succ, n);
        let rhs = writer.app_many(difference, &[m, next_n]);
        let body = eq(writer, int, lhs, rhs);
        let body = pi(writer, "n", nat, body);
        expected.push(("Adl.Int.add_ofNat_negSucc", pi(writer, "m", nat, body)));

        let m = writer.var(1);
        let n = writer.var(0);
        let left = writer.app(neg_succ, m);
        let right = writer.app(of_nat, n);
        let lhs = writer.app_many(add, &[left, right]);
        let next_m = writer.app(succ, m);
        let rhs = writer.app_many(difference, &[n, next_m]);
        let body = eq(writer, int, lhs, rhs);
        let body = pi(writer, "n", nat, body);
        expected.push(("Adl.Int.add_negSucc_ofNat", pi(writer, "m", nat, body)));

        let m = writer.var(1);
        let n = writer.var(0);
        let left = writer.app(neg_succ, m);
        let right = writer.app(neg_succ, n);
        let lhs = writer.app_many(add, &[left, right]);
        let sum = writer.app_many(nat_add, &[m, n]);
        let next_sum = writer.app(succ, sum);
        let rhs = writer.app(neg_succ, next_sum);
        let body = eq(writer, int, lhs, rhs);
        let body = pi(writer, "n", nat, body);
        expected.push(("Adl.Int.add_negSucc_negSucc", pi(writer, "m", nat, body)));

        let sub_right = pi(writer, "right", int, int);
        expected.push(("Adl.Int.sub", pi(writer, "left", int, sub_right)));

        let x = writer.var(1);
        let y = writer.var(0);
        let lhs = writer.app_many(sub, &[x, y]);
        let negative_y = writer.app(neg, y);
        let rhs = writer.app_many(add, &[x, negative_y]);
        let body = eq(writer, int, lhs, rhs);
        let body = pi(writer, "y", int, body);
        expected.push(("Adl.Int.sub_eq_add_neg", pi(writer, "x", int, body)));

        expected
    }

    fn proof_side_with_expected_types(candidate: &[u8]) -> String {
        let mut writer = Writer::new("native", "adl-int-additive-expected-types 0.1")
            .unwrap()
            .ascii_names_only();
        let digests = base_digests();
        let candidate_digest = sha256_hex(candidate);
        for digest in digests.iter().chain(std::iter::once(&candidate_digest)) {
            writer.import(digest).unwrap();
        }
        let expected = expected_types(&mut writer);
        assert_eq!(
            expected.len(),
            16,
            "probe covers every candidate declaration"
        );
        let mut expected_names: Vec<_> = expected.iter().map(|(source, _)| *source).collect();
        expected_names.sort_unstable();
        expected_names.dedup();
        assert_eq!(expected_names.len(), 16, "probe names are unique");
        for (source, ty) in expected {
            let actual = constant(&mut writer, source);
            let check = writer
                .name(&format!("Checks.{}", source.rsplit('.').next().unwrap()))
                .unwrap();
            let (statement, proof) = if matches!(
                source,
                "Adl.Int.subNatNat" | "Adl.Int.neg" | "Adl.Int.add" | "Adl.Int.sub"
            ) {
                let statement = eq(&mut writer, ty, actual, actual);
                let refl_level = writer.level_succ(Level::ZERO);
                let refl = writer.name("Eq.refl").unwrap();
                let refl = writer.constant(refl, &[refl_level]);
                let proof = writer.app_many(refl, &[ty, actual]);
                (statement, proof)
            } else {
                (ty, actual)
            };
            writer.theorem(check, &[], statement, proof).unwrap();
        }
        writer.to_text()
    }

    fn read_type_probe(
        candidate: &[u8],
        probe: &[u8],
    ) -> Result<lean_kernel::pif::ReadReport, PifError> {
        let loaded = load_candidate(candidate);
        let expected_imports = base_digests()
            .into_iter()
            .chain(std::iter::once(sha256_hex(candidate)))
            .collect();
        read(
            loaded.env,
            probe,
            &GateInputs {
                class: FileClass::ProofSide,
                expected_imports,
                ..GateInputs::default()
            },
        )
    }

    #[test]
    fn complete_candidate_has_exact_b4_imports_inventory_kinds_printer_and_footprints() {
        let generated = candidate();
        assert_eq!(generated, candidate(), "generation is deterministic");
        assert_eq!(sha256_hex(generated.as_bytes()), ACCEPTED_ADDITIVE_SHA256);
        let imports: Vec<_> = generated
            .lines()
            .filter(|line| line.starts_with("import "))
            .collect();
        assert_eq!(
            imports,
            base_digests()
                .iter()
                .map(|digest| format!("import sha256:{digest}"))
                .collect::<Vec<_>>()
        );

        let loaded = load_candidate(generated.as_bytes());
        let candidate_file = loaded.files.last().unwrap();
        let expected_names = [
            "Adl.Int.subNatNat",
            "Adl.Int.subNatNat_zero_zero",
            "Adl.Int.subNatNat_zero_succ",
            "Adl.Int.subNatNat_succ_zero",
            "Adl.Int.subNatNat_succ_succ",
            "Adl.Int.neg",
            "Adl.Int.neg_ofNat_zero",
            "Adl.Int.neg_ofNat_succ",
            "Adl.Int.neg_negSucc",
            "Adl.Int.add",
            "Adl.Int.add_ofNat_ofNat",
            "Adl.Int.add_ofNat_negSucc",
            "Adl.Int.add_negSucc_ofNat",
            "Adl.Int.add_negSucc_negSucc",
            "Adl.Int.sub",
            "Adl.Int.sub_eq_add_neg",
        ];
        assert_eq!(
            candidate_file
                .decls
                .iter()
                .map(|declaration| declaration.name.to_string())
                .collect::<Vec<_>>(),
            expected_names.map(str::to_owned)
        );
        assert!(candidate_file.goals.is_empty());
        for definition in [
            "Adl.Int.subNatNat",
            "Adl.Int.neg",
            "Adl.Int.add",
            "Adl.Int.sub",
        ] {
            assert!(matches!(
                loaded.env.get(&name(definition)).unwrap().kind,
                DeclKind::Definition { .. }
            ));
        }
        for theorem in [
            "Adl.Int.subNatNat_zero_zero",
            "Adl.Int.subNatNat_zero_succ",
            "Adl.Int.subNatNat_succ_zero",
            "Adl.Int.subNatNat_succ_succ",
            "Adl.Int.neg_ofNat_zero",
            "Adl.Int.neg_ofNat_succ",
            "Adl.Int.neg_negSucc",
            "Adl.Int.add_ofNat_ofNat",
            "Adl.Int.add_ofNat_negSucc",
            "Adl.Int.add_negSucc_ofNat",
            "Adl.Int.add_negSucc_negSucc",
            "Adl.Int.sub_eq_add_neg",
        ] {
            assert!(matches!(
                loaded.env.get(&name(theorem)).unwrap().kind,
                DeclKind::Theorem { .. }
            ));
        }
        for declaration in expected_names {
            assert!(footprint(&loaded, &name(declaration)).unwrap().is_empty());
        }
        check_reviewed_file(generated.as_bytes(), &loaded.env, &candidate_file.decls)
            .expect("the complete additive candidate passes the reviewed-file printer");
    }

    #[test]
    fn all_twelve_equations_and_four_definition_signatures_match_independent_types() {
        let generated = candidate();
        let probe = proof_side_with_expected_types(generated.as_bytes());
        let checked = read_type_probe(generated.as_bytes(), probe.as_bytes())
            .expect("all twelve equations and four signatures match independently built types");
        assert_eq!(checked.decls.len(), 16, "all sixteen type probes were read");
        assert_eq!(
            checked
                .decls
                .iter()
                .map(|declaration| declaration.name.to_string())
                .collect::<Vec<_>>(),
            [
                "Checks.subNatNat",
                "Checks.neg",
                "Checks.subNatNat_zero_zero",
                "Checks.subNatNat_zero_succ",
                "Checks.subNatNat_succ_zero",
                "Checks.subNatNat_succ_succ",
                "Checks.neg_ofNat_zero",
                "Checks.neg_ofNat_succ",
                "Checks.neg_negSucc",
                "Checks.add",
                "Checks.add_ofNat_ofNat",
                "Checks.add_ofNat_negSucc",
                "Checks.add_negSucc_ofNat",
                "Checks.add_negSucc_negSucc",
                "Checks.sub",
                "Checks.sub_eq_add_neg",
            ]
            .map(str::to_owned)
        );
    }

    #[test]
    fn all_signed_additive_ground_cases_reduce_by_reflexivity() {
        let generated = candidate();
        let loaded = load_candidate(generated.as_bytes());
        let mut writer = Writer::new("native", "adl-int-d-neg-ground-checks 0.1").unwrap();
        let imports = base_digests()
            .into_iter()
            .chain(std::iter::once(sha256_hex(generated.as_bytes())))
            .collect::<Vec<_>>();
        for digest in &imports {
            writer.import(digest).unwrap();
        }
        let int = constant(&mut writer, "Int");
        let zero = constant(&mut writer, "Nat.zero");
        let of_nat = constant(&mut writer, "Int.ofNat");
        let neg_succ = constant(&mut writer, "Int.negSucc");
        let difference = constant(&mut writer, "Adl.Int.subNatNat");
        let neg = constant(&mut writer, "Adl.Int.neg");
        let add = constant(&mut writer, "Adl.Int.add");
        let sub = constant(&mut writer, "Adl.Int.sub");
        let one = successor(&mut writer, zero);
        let two = successor(&mut writer, one);
        let three = successor(&mut writer, two);
        let p0 = writer.app(of_nat, zero);
        let p1 = writer.app(of_nat, one);
        let p2 = writer.app(of_nat, two);
        let p3 = writer.app(of_nat, three);
        let n0 = writer.app(neg_succ, zero);
        let n1 = writer.app(neg_succ, one);
        let n2 = writer.app(neg_succ, two);
        let d00 = writer.app_many(difference, &[zero, zero]);
        let d12 = writer.app_many(difference, &[one, two]);
        let neg_p0 = writer.app(neg, p0);
        let add_pp = writer.app_many(add, &[p1, p2]);
        let add_pn = writer.app_many(add, &[p1, n1]);
        let add_np = writer.app_many(add, &[n0, p1]);
        let add_nn = writer.app_many(add, &[n0, n1]);
        let sub_1_2 = writer.app_many(sub, &[p1, p2]);
        let eq_level = writer.level_succ(Level::ZERO);
        let refl = writer.name("Eq.refl").unwrap();
        let refl = writer.constant(refl, &[eq_level]);
        for (label, left, right) in [
            ("d_zero_zero", d00, p0),
            ("d_one_two", d12, n0),
            ("neg_positive_zero", neg_p0, p0),
            ("add_positive_positive", add_pp, p3),
            ("add_positive_negative", add_pn, n0),
            ("add_negative_positive", add_np, p0),
            ("add_negative_negative", add_nn, n2),
            ("subtract_one_two", sub_1_2, n0),
        ] {
            let ty = eq(&mut writer, int, left, right);
            let proof = writer.app_many(refl, &[int, right]);
            let theorem = writer.name(&format!("Checks.{label}")).unwrap();
            writer.theorem(theorem, &[], ty, proof).unwrap();
        }
        read(
            loaded.env,
            writer.to_text().as_bytes(),
            &GateInputs {
                class: FileClass::ProofSide,
                expected_imports: imports,
                ..GateInputs::default()
            },
        )
        .expect("the D, neg, four add-sign and sub ground cases reduce definitionally");
    }

    #[test]
    fn kernel_rejects_a_well_formed_forged_d_equation_as_type_mismatch() {
        let generated = candidate();
        let mut writer = Writer::new("native", "adl-int-d-neg-forged-equation 0.1")
            .unwrap()
            .ascii_names_only();
        for digest in base_digests()
            .into_iter()
            .chain(std::iter::once(sha256_hex(generated.as_bytes())))
        {
            writer.import(&digest).unwrap();
        }
        let nat = constant(&mut writer, "Nat");
        let int = constant(&mut writer, "Int");
        let zero = constant(&mut writer, "Nat.zero");
        let succ = constant(&mut writer, "Nat.succ");
        let of_nat = constant(&mut writer, "Int.ofNat");
        let difference = constant(&mut writer, "Adl.Int.subNatNat");
        let n = writer.var(0);
        let sn = writer.app(succ, n);
        let lhs = writer.app_many(difference, &[zero, sn]);
        let wrong_rhs = writer.app(of_nat, zero);
        let ty = eq(&mut writer, int, lhs, wrong_rhs);
        let ty = pi(&mut writer, "n", nat, ty);
        let refl = writer.name("Eq.refl").unwrap();
        let refl_level = writer.level_succ(Level::ZERO);
        let refl = writer.constant(refl, &[refl_level]);
        let proof = writer.app_many(refl, &[int, wrong_rhs]);
        let proof = lam(&mut writer, "n", nat, proof);
        let theorem = writer.name("Checks.forged_d_zero_succ").unwrap();
        writer.theorem(theorem, &[], ty, proof).unwrap();

        assert!(matches!(
            read_type_probe(generated.as_bytes(), writer.to_text().as_bytes()),
            Err(PifError::Kernel(KernelError::TypeMismatch { .. }))
        ));
    }

    #[test]
    fn kernel_rejects_a_well_formed_forged_add_equation_as_type_mismatch() {
        let generated = candidate();
        let mut writer = Writer::new("native", "adl-int-additive-forged-add 0.1")
            .unwrap()
            .ascii_names_only();
        for digest in base_digests()
            .into_iter()
            .chain(std::iter::once(sha256_hex(generated.as_bytes())))
        {
            writer.import(&digest).unwrap();
        }
        let nat = constant(&mut writer, "Nat");
        let int = constant(&mut writer, "Int");
        let zero = constant(&mut writer, "Nat.zero");
        let of_nat = constant(&mut writer, "Int.ofNat");
        let add = constant(&mut writer, "Adl.Int.add");
        let p0 = writer.app(of_nat, zero);
        let m = writer.var(1);
        let n = writer.var(0);
        let left = writer.app(of_nat, m);
        let right = writer.app(of_nat, n);
        let lhs = writer.app_many(add, &[left, right]);
        let body = eq(&mut writer, int, lhs, p0);
        let body = pi(&mut writer, "n", nat, body);
        let ty = pi(&mut writer, "m", nat, body);
        let refl = writer.name("Eq.refl").unwrap();
        let refl_level = writer.level_succ(Level::ZERO);
        let refl = writer.constant(refl, &[refl_level]);
        let proof = writer.app_many(refl, &[int, p0]);
        let proof = lam(&mut writer, "n", nat, proof);
        let proof = lam(&mut writer, "m", nat, proof);
        let theorem = writer.name("Checks.forged_add_pp").unwrap();
        writer.theorem(theorem, &[], ty, proof).unwrap();

        assert!(matches!(
            read_type_probe(generated.as_bytes(), writer.to_text().as_bytes()),
            Err(PifError::Kernel(KernelError::TypeMismatch { .. }))
        ));
    }

    #[test]
    fn additive_prefix_validation_preserves_error_precedence_and_order() {
        assert_eq!(
            generate_int_additive(&[]),
            Err(LayerInputError::MissingBasePrefix)
        );

        let too_many: Vec<Vec<u8>> = (0..=MAX_LAYER_IMPORTS)
            .map(|index| {
                if index == 0 {
                    Vec::new()
                } else {
                    vec![index as u8]
                }
            })
            .collect();
        let too_many_refs: Vec<&[u8]> = too_many.iter().map(Vec::as_slice).collect();
        assert_eq!(
            generate_int_additive(&too_many_refs),
            Err(LayerInputError::TooManyImports {
                count: MAX_LAYER_IMPORTS + 1,
                maximum: MAX_LAYER_IMPORTS,
            })
        );

        assert_eq!(
            generate_int_additive(&[b"a", b"", b"c"]),
            Err(LayerInputError::EmptyPrefixFile { index: 1 })
        );
        assert_eq!(
            generate_int_additive(&[b"a", b"", b"c", b"d"]),
            Err(LayerInputError::EmptyPrefixFile { index: 1 })
        );
        assert_eq!(
            generate_int_additive(&[b"a", b"b", b"", b"d", b"e"]),
            Err(LayerInputError::EmptyPrefixFile { index: 2 })
        );
        for count in [3, 5] {
            let files: Vec<Vec<u8>> = (0..count).map(|index| vec![index as u8 + 1]).collect();
            let refs: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
            assert_eq!(
                generate_int_additive(&refs),
                Err(LayerInputError::WrongArithmeticPrefixLength { count, expected: 4 })
            );
        }

        let opaque = [
            b"opaque-0".as_slice(),
            b"opaque-1",
            b"opaque-2",
            b"opaque-3",
        ];
        let output = generate_int_additive(&opaque).unwrap();
        let imports: Vec<_> = output
            .lines()
            .filter(|line| line.starts_with("import "))
            .collect();
        assert_eq!(
            imports,
            opaque
                .iter()
                .map(|member| format!("import sha256:{}", sha256_hex(member)))
                .collect::<Vec<_>>()
        );

        let mut reordered = base();
        reordered.swap(1, 2);
        let reordered_refs = reordered;
        let wrong_order = generate_int_additive(&reordered_refs).unwrap();
        let b4 = load_base();
        assert!(matches!(
            read(
                b4.env,
                wrong_order.as_bytes(),
                &GateInputs {
                    class: FileClass::Reviewed,
                    expected_imports: base_digests(),
                    ..GateInputs::default()
                }
            ),
            Err(PifError::ImportMismatch)
        ));
    }
}

#[cfg(test)]
mod multiplicative_tests;
