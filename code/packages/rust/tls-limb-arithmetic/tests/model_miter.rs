//! Finite bit-vector model checks for F03a's one-limb equations.
//!
//! These tests compare a widened w+1-bit equation with a separately written
//! bit-serial recurrence. They exercise the SAT libraries directly and do not
//! parse, lower, call, or prove the public Rust candidate.

use bit_blaster::{
    aig::{Aig, Edge},
    bv::{self, BitVec},
    tseitin::Tseitin,
};
use cdcl_sat::{write_dimacs, Cnf, SolveResult, Solver};
use coding_adventures_sha256::Sha256Hasher;
use serde_json::Value;

const RECEIPTS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/model_proof_receipts.json"
));
const WIDTHS: [usize; 4] = [4, 8, 32, 64];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operation {
    Add,
    Sub,
}

impl Operation {
    fn name(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Sub => "sub",
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Mutation {
    ResultBitZero,
    OutputBitZero,
}

#[derive(Clone, Debug)]
struct Outputs {
    result: Vec<Edge>,
    output_bit: Edge,
}

struct Miter {
    aig: Aig,
    a: Vec<Edge>,
    b: Vec<Edge>,
    input_bit: Edge,
    reference: Outputs,
    serial: Outputs,
    observed: Outputs,
    difference: Edge,
}

fn extend_with_zero(bits: &BitVec, width: usize) -> BitVec {
    assert!(width >= bits.width());
    let mut extended = bits.bits.clone();
    extended.resize(width, Edge::FALSE);
    BitVec { bits: extended }
}

fn input_bit_vector(input: Edge, width: usize) -> BitVec {
    let mut bits = vec![Edge::FALSE; width];
    bits[0] = input;
    BitVec { bits }
}

fn widened_add(aig: &mut Aig, a: &BitVec, b: &BitVec, carry_in: Edge) -> Outputs {
    let width = a.width();
    let wide_width = width + 1;
    let a_wide = extend_with_zero(a, wide_width);
    let b_wide = extend_with_zero(b, wide_width);
    let carry_wide = input_bit_vector(carry_in, wide_width);
    let partial = bv::add(aig, &a_wide, &b_wide);
    let total = bv::add(aig, &partial, &carry_wide);
    Outputs {
        result: total.bits[..width].to_vec(),
        output_bit: total.bits[width],
    }
}

fn serial_add(aig: &mut Aig, a: &BitVec, b: &BitVec, carry_in: Edge) -> Outputs {
    let mut carry = carry_in;
    let mut result = Vec::with_capacity(a.width());
    for (&a_i, &b_i) in a.bits.iter().zip(&b.bits) {
        let propagate = aig.xor(a_i, b_i);
        result.push(aig.xor(propagate, carry));
        let generate = aig.and(a_i, b_i);
        let carried = aig.and(propagate, carry);
        carry = aig.or(generate, carried);
    }
    Outputs {
        result,
        output_bit: carry,
    }
}

fn widened_sub(aig: &mut Aig, a: &BitVec, b: &BitVec, borrow_in: Edge) -> Outputs {
    let width = a.width();
    let wide_width = width + 1;
    let a_wide = extend_with_zero(a, wide_width);
    let b_wide = extend_with_zero(b, wide_width);
    let borrow_wide = input_bit_vector(borrow_in, wide_width);
    let partial = bv::sub(aig, &a_wide, &b_wide);
    let difference = bv::sub(aig, &partial, &borrow_wide);
    Outputs {
        result: difference.bits[..width].to_vec(),
        // D lies in [-2^w, 2^w-1], so the signed w+1-bit sign bit is exactly
        // one iff the full mathematical difference is negative.
        output_bit: difference.bits[width],
    }
}

fn serial_sub(aig: &mut Aig, a: &BitVec, b: &BitVec, borrow_in: Edge) -> Outputs {
    let mut borrow = borrow_in;
    let mut result = Vec::with_capacity(a.width());
    for (&a_i, &b_i) in a.bits.iter().zip(&b.bits) {
        let propagate = aig.xor(a_i, b_i);
        result.push(aig.xor(propagate, borrow));
        let generate = aig.and(!a_i, b_i);
        let propagated_borrow = aig.and(!propagate, borrow);
        borrow = aig.or(generate, propagated_borrow);
    }
    Outputs {
        result,
        output_bit: borrow,
    }
}

fn differences(aig: &mut Aig, expected: &Outputs, observed: &Outputs) -> Edge {
    assert_eq!(expected.result.len(), observed.result.len());
    let mut unequal = expected
        .result
        .iter()
        .zip(&observed.result)
        .map(|(&left, &right)| aig.xor(left, right))
        .collect::<Vec<_>>();
    unequal.push(aig.xor(expected.output_bit, observed.output_bit));
    aig.or_all(&unequal)
}

fn build_miter(width: usize, operation: Operation, mutation: Option<Mutation>) -> Miter {
    assert!(WIDTHS.contains(&width));
    let mut aig = Aig::new();
    let a_bits = BitVec::input(&mut aig, width);
    let b_bits = BitVec::input(&mut aig, width);
    let input_bit = aig.input();
    assert_eq!(
        aig.num_inputs(),
        2 * width + 1,
        "model has exactly all a, b, and flag bits"
    );
    let reference = match operation {
        Operation::Add => widened_add(&mut aig, &a_bits, &b_bits, input_bit),
        Operation::Sub => widened_sub(&mut aig, &a_bits, &b_bits, input_bit),
    };
    let serial = match operation {
        Operation::Add => serial_add(&mut aig, &a_bits, &b_bits, input_bit),
        Operation::Sub => serial_sub(&mut aig, &a_bits, &b_bits, input_bit),
    };
    let mut observed = serial.clone();
    match mutation {
        Some(Mutation::ResultBitZero) => observed.result[0] = Edge::FALSE,
        Some(Mutation::OutputBitZero) => observed.output_bit = Edge::FALSE,
        None => {}
    }
    let difference = differences(&mut aig, &reference, &observed);
    Miter {
        aig,
        a: a_bits.bits,
        b: b_bits.bits,
        input_bit,
        reference,
        serial,
        observed,
        difference,
    }
}

fn hash(bytes: &[u8]) -> String {
    let mut hasher = Sha256Hasher::new();
    hasher.update(bytes);
    hasher.hex_digest()
}

fn encode_all_inputs(miter: &Miter, tseitin: &mut Tseitin, cnf: &mut Cnf) {
    // Include every unconstrained symbolic input in the exact receipt even if
    // simplification removes it from an output cone.
    for index in 0..miter.aig.num_inputs() {
        let edge = miter.aig.input_edge(index).expect("input index exists");
        tseitin.lit(&miter.aig, edge, cnf);
    }
}

#[derive(Debug, PartialEq, Eq)]
struct ProofReceipt {
    operation: String,
    width: usize,
    input_bits: usize,
    domain: String,
    solver: String,
    drat_check: String,
    cnf_vars: usize,
    cnf_clauses: usize,
    cnf_sha256: String,
    drat_sha256: String,
}

fn receipt_from_json(row: &Value) -> ProofReceipt {
    let number = |field: &str| {
        usize::try_from(
            row.get(field)
                .and_then(Value::as_u64)
                .unwrap_or_else(|| panic!("receipt.{field} is an unsigned integer")),
        )
        .unwrap_or_else(|_| panic!("receipt.{field} fits usize"))
    };
    let string = |field: &str| {
        row.get(field)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("receipt.{field} is a string"))
            .to_owned()
    };
    ProofReceipt {
        operation: string("operation"),
        width: number("width"),
        input_bits: number("input_bits"),
        domain: string("domain"),
        solver: string("solver"),
        drat_check: string("drat_check"),
        cnf_vars: number("cnf_vars"),
        cnf_clauses: number("cnf_clauses"),
        cnf_sha256: string("cnf_sha256"),
        drat_sha256: string("drat_sha256"),
    }
}

fn prove_miter(width: usize, operation: Operation) -> ProofReceipt {
    let miter = build_miter(width, operation, None);
    let mut cnf = Cnf::new(0);
    let mut tseitin = Tseitin::new();
    encode_all_inputs(&miter, &mut tseitin, &mut cnf);
    tseitin.assert_true(&miter.aig, miter.difference, &mut cnf);
    let dimacs = write_dimacs(&cnf);
    let cnf_sha256 = hash(dimacs.as_bytes());
    let mut solver = Solver::from_cnf_with_proof(&cnf);
    let answer = solver.solve();
    assert_eq!(
        answer,
        SolveResult::Unsat,
        "{}-bit {} miter has a counterexample",
        width,
        operation.name()
    );
    let drat = solver
        .proof()
        .expect("proof logging enabled")
        .to_drat_text();
    drat_check::check(&dimacs, &drat).expect("DRAT kernel accepts this exact CNF and proof");
    assert!(
        drat_check::check(&dimacs, "").is_err(),
        "an empty/truncated proof is rejected for this real miter CNF"
    );
    ProofReceipt {
        operation: operation.name().to_owned(),
        width,
        input_bits: 2 * width + 1,
        domain: format!("2^{}", 2 * width + 1),
        solver: "UNSAT".to_owned(),
        drat_check: "accepted".to_owned(),
        cnf_vars: cnf.num_vars,
        cnf_clauses: cnf.clauses.len(),
        cnf_sha256,
        drat_sha256: hash(drat.as_bytes()),
    }
}

fn bits_to_u128(aig: &Aig, bits: &[Edge], inputs: &[bool]) -> u128 {
    bits.iter()
        .enumerate()
        .fold(0u128, |value, (index, &edge)| {
            value | (u128::from(aig.eval(edge, inputs)) << index)
        })
}

fn decoded_inputs(miter: &Miter, tseitin: &Tseitin, model: &[bool]) -> Vec<bool> {
    (0..miter.aig.num_inputs())
        .map(|index| {
            tseitin
                .input_value(&miter.aig, index, model)
                .expect("all symbolic inputs were encoded into the solver")
        })
        .collect()
}

fn verify_mutant_witness(width: usize, operation: Operation, mutation: Mutation) {
    let miter = build_miter(width, operation, Some(mutation));
    let mut solver = Solver::new();
    let mut tseitin = Tseitin::new();
    for index in 0..miter.aig.num_inputs() {
        let edge = miter.aig.input_edge(index).expect("input index exists");
        tseitin.lit(&miter.aig, edge, &mut solver);
    }
    tseitin.assert_true(&miter.aig, miter.difference, &mut solver);
    assert_eq!(
        solver.solve(),
        SolveResult::Sat,
        "mutated miter has a witness"
    );
    let inputs = decoded_inputs(&miter, &tseitin, solver.model());
    let a = bits_to_u128(&miter.aig, &miter.a, &inputs);
    let b = bits_to_u128(&miter.aig, &miter.b, &inputs);
    let input_bit = u128::from(miter.aig.eval(miter.input_bit, &inputs));
    let radix = 1u128 << width;
    let mask = radix - 1;
    let (expected_result, expected_flag) = match operation {
        Operation::Add => {
            let total = a + b + input_bit;
            (total & mask, total >= radix)
        }
        Operation::Sub => {
            let subtrahend = b + input_bit;
            (
                a.wrapping_add(radix).wrapping_sub(subtrahend) & mask,
                a < subtrahend,
            )
        }
    };
    let actual_reference = bits_to_u128(&miter.aig, &miter.reference.result, &inputs);
    let actual_observed = bits_to_u128(&miter.aig, &miter.observed.result, &inputs);
    let reference_flag = miter.aig.eval(miter.reference.output_bit, &inputs);
    let observed_flag = miter.aig.eval(miter.observed.output_bit, &inputs);
    assert_eq!(
        actual_reference, expected_result,
        "widened model agrees with the independent integer oracle"
    );
    assert_eq!(
        reference_flag, expected_flag,
        "widened flag agrees with the independent integer oracle"
    );
    match mutation {
        Mutation::ResultBitZero => {
            assert_ne!(
                actual_observed, expected_result,
                "decoded SAT witness exposes the mutated result"
            );
            assert_eq!(observed_flag, expected_flag);
        }
        Mutation::OutputBitZero => {
            assert_eq!(actual_observed, expected_result);
            assert_ne!(
                observed_flag, expected_flag,
                "decoded SAT witness exposes the mutated output bit"
            );
        }
    }
    let actual_serial_result = bits_to_u128(&miter.aig, &miter.serial.result, &inputs);
    let actual_serial_flag = miter.aig.eval(miter.serial.output_bit, &inputs);
    assert_eq!(
        actual_serial_result, expected_result,
        "the unmutated serial recurrence agrees on this input"
    );
    assert_eq!(
        actual_serial_flag, expected_flag,
        "the unmutated serial flag agrees on this input"
    );
}

#[test]
fn widened_equations_match_serial_recurrences_and_kernel_check_receipts() {
    let mut observed = Vec::new();
    for width in WIDTHS {
        for operation in [Operation::Add, Operation::Sub] {
            let receipt = prove_miter(width, operation);
            eprintln!(
                "model-miter op={} width={} input_bits={} domain={} solver={} drat={} cnf_vars={} cnf_clauses={} cnf_sha256={} drat_sha256={}",
                receipt.operation,
                receipt.width,
                receipt.input_bits,
                receipt.domain,
                receipt.solver,
                receipt.drat_check,
                receipt.cnf_vars,
                receipt.cnf_clauses,
                receipt.cnf_sha256,
                receipt.drat_sha256,
            );
            observed.push(receipt);
        }
    }
    let pinned: Vec<ProofReceipt> = serde_json::from_str::<Value>(RECEIPTS)
        .expect("receipt fixture is valid JSON")["receipts"]
        .as_array()
        .expect("receipt fixture contains an ordered receipt array")
        .iter()
        .map(receipt_from_json)
        .collect();
    assert_eq!(
        observed, pinned,
        "model miter inputs, CNF and DRAT receipts are pinned"
    );
}

#[test]
fn result_and_flag_mutants_have_independently_validated_sat_witnesses() {
    for width in WIDTHS {
        for operation in [Operation::Add, Operation::Sub] {
            verify_mutant_witness(width, operation, Mutation::ResultBitZero);
            verify_mutant_witness(width, operation, Mutation::OutputBitZero);
        }
    }
}
