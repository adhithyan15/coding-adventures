//! VER04w slice 4: the evaluator of `Bits<N>`.
//!
//! What is held here, and against what:
//!
//! 1. **Every worked value of VER04w 5.1** is an `example` of the fixture
//!    `pos-worked-values.warrant`; the evaluator runs the document and every example
//!    must be true.  The nibble ALU document of 3.1, in `code/specs/hardware/`, runs
//!    the same way, and so does every `pos-*` fixture that has examples.
//! 2. **Exhaustive agreement with a `u128` reference** at `N = 1..=4` for every
//!    operator: the models are source text, through the real parser and the hardware
//!    checker, and the reference is a plain closure written from the table of 5.1
//!    (not from `src/bits.rs`).  The sweep counts its cases and asserts the count, so
//!    an empty loop cannot pass.
//! 3. **Controls**: the same sweep, run against deliberately wrong references (the
//!    traps of 5.2: a masked shift count, a logical `sar`, a swapped `concat`, ...),
//!    must find a disagreement for each; a sweep that could not fail would prove
//!    nothing.  A `Bits` example that is false is reported false.
//! 4. **Budgets** (W0703), the size bound of `EvalValue`, and the defensive paths of a
//!    hand-built tree (W0702, never a panic).
//!
//! Status words: *tested* and *exhaustive at N = 1..=4*; nothing here is a proof.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use coding_adventures_warrant_grammar::checker::check_hardware;
use coding_adventures_warrant_grammar::codegen::{
    run_hardware_examples, CodegenError, CodegenLimits, DiagnosticCode, EvalValue, Evaluator,
};
use coding_adventures_warrant_grammar::fixed::FixedTy;
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_hardware_document, Declaration, ParserLimits, WarrantFile,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

// ── Plumbing ────────────────────────────────────────────────────────────────

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("repository root")
        .to_path_buf()
}

fn fixture_dir() -> PathBuf {
    repo_root().join("code/specs/fixtures/warrant-profile-hardware-v1")
}

/// Parse (hardware entry) and, if `checked`, run the hardware checker; hand the file
/// to `f`.  Parse-only is how a hand-built, ill-typed tree reaches the evaluator.
fn with_file<R>(src: &str, checked: bool, f: impl for<'a> FnOnce(&'a WarrantFile<'a>) -> R) -> R {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_hardware_document(&layout, &doc, ParserLimits::default())
        .unwrap_or_else(|e| panic!("parse: {e}\n{src}"));
    if checked {
        check_hardware(&file).unwrap_or_else(|e| panic!("check: {e}\n{src}"));
    }
    f(&file)
}

fn hw(lines: &[&str]) -> String {
    let mut s = String::from("warrant t v1 profile hardware\n");
    for l in lines {
        s.push_str("  ");
        s.push_str(l);
        s.push('\n');
    }
    s
}

fn run_examples(src: &str) -> Vec<(String, bool)> {
    with_file(src, true, |file| {
        run_hardware_examples(file, CodegenLimits::default())
            .unwrap_or_else(|e| panic!("run: {e}\n{src}"))
    })
}

fn bits(width: u32, value: u32) -> EvalValue {
    EvalValue::Bits { width, value }
}

/// Call the model `name` of `file` on `args` (its body, in an environment that binds
/// the parameters), with a fresh work budget.
fn call<'a>(
    ev: &mut Evaluator<'a>,
    file: &'a WarrantFile<'a>,
    name: &str,
    args: &[EvalValue],
) -> Result<EvalValue, CodegenError> {
    let model = file
        .declarations
        .iter()
        .find_map(|d| match d {
            Declaration::Model(m) if m.name == name => Some(m),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no model {name}"));
    let env: HashMap<&str, EvalValue> = model
        .params
        .iter()
        .map(|p| p.name)
        .zip(args.iter().cloned())
        .collect();
    ev.reset_work();
    ev.eval(model.body.as_ref().expect("model body"), &env)
}

fn code_of(src: &str, name: &str, args: &[EvalValue]) -> DiagnosticCode {
    with_file(src, false, |file| {
        let mut ev = Evaluator::new_hardware(file, CodegenLimits::default());
        call(&mut ev, file, name, args)
            .expect_err("expected an evaluation error")
            .code
    })
}

fn is_w0702(c: DiagnosticCode) -> bool {
    matches!(c, DiagnosticCode::W0702)
}

// ── 1. The worked values and the documents that run ─────────────────────────

/// The names of the examples of `pos-worked-values.warrant`, one per worked value of
/// 5.1.  The list is the specification's table, so a deleted example fails the count.
const WORKED: usize = 47;

#[test]
fn every_worked_value_of_5_1_is_an_example_and_every_example_holds() {
    let src = std::fs::read_to_string(fixture_dir().join("pos-worked-values.warrant")).unwrap();
    let results = run_examples(&src);
    assert_eq!(
        results.len(),
        WORKED,
        "the fixture lost or gained an example"
    );
    let failed: Vec<&str> = results
        .iter()
        .filter(|(_, ok)| !ok)
        .map(|(n, _)| n.as_str())
        .collect();
    assert!(failed.is_empty(), "false examples: {failed:?}");
    // The four trap values of 5.2 are among them.
    for name in [
        "shl_u32_trap",
        "shl_u64_max",
        "bit_u64_max",
        "sar_width_one_1",
    ] {
        assert!(results.iter().any(|(n, _)| n == name), "{name}");
    }
}

#[test]
fn a_false_example_is_reported_false_not_skipped() {
    // Control: the harness is capable of saying "false".  9 + 8 wraps to 1, not 17,
    // and not 0.
    let results = run_examples(&hw(&[
        "example wraps:",
        "  bits<4>(9) + bits<4>(8) == bits<4>(1)",
        "example no_wrap:",
        "  bits<4>(9) + bits<4>(8) == bits<4>(0)",
        "example wrong_width:",
        "  zext<5>(bits<4>(9)) == zext<5>(bits<4>(8))",
    ]));
    assert_eq!(
        results,
        vec![
            ("wraps".to_string(), true),
            ("no_wrap".to_string(), false),
            ("wrong_width".to_string(), false)
        ]
    );
}

#[test]
fn every_positive_fixture_with_examples_runs_and_holds() {
    let mut ran = 0;
    let mut files: Vec<_> = std::fs::read_dir(fixture_dir())
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "warrant"))
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("pos-"))
        })
        .collect();
    files.sort();
    for path in files {
        let src = std::fs::read_to_string(&path).unwrap();
        let results = run_examples(&src);
        for (name, ok) in &results {
            assert!(ok, "{}: example {name} is false", path.display());
        }
        ran += results.len();
    }
    assert!(ran > WORKED, "only {ran} examples ran");
}

fn nibble_alu_text() -> String {
    std::fs::read_to_string(repo_root().join("code/specs/hardware/nibble-alu.warrant"))
        .expect("code/specs/hardware/nibble-alu.warrant")
}

#[test]
fn the_nibble_alu_document_is_the_fixture_and_runs() {
    let fixture = std::fs::read_to_string(fixture_dir().join("pos-nibble-alu.warrant")).unwrap();
    let body = fixture.split_once('\n').expect("expect line").1;
    assert_eq!(
        nibble_alu_text(),
        body,
        "hardware/nibble-alu.warrant drifted"
    );
    assert_eq!(
        run_examples(&nibble_alu_text()),
        vec![("add_r3".to_string(), true)]
    );
}

#[test]
fn the_nibble_alu_agrees_with_integer_arithmetic_on_all_512_inputs() {
    // 4 + 4 + 1 input bits: exhaustive.  The reference is integer addition.
    let src = nibble_alu_text();
    with_file(&src, true, |file| {
        let mut ev = Evaluator::new_hardware(file, CodegenLimits::default());
        let mut cases = 0u32;
        for a in 0u32..16 {
            for b in 0u32..16 {
                for cin in [false, true] {
                    let sum = a + b + u32::from(cin);
                    let args = [bits(4, a), bits(4, b), EvalValue::Bool(cin)];
                    assert_eq!(
                        call(&mut ev, file, "sum_of", &args).unwrap(),
                        bits(4, sum % 16),
                        "{a}+{b}+{cin}"
                    );
                    assert_eq!(
                        call(&mut ev, file, "carry_of", &args).unwrap(),
                        EvalValue::Bool(sum >= 16),
                        "{a}+{b}+{cin}"
                    );
                    assert_eq!(
                        call(&mut ev, file, "add_c", &args).unwrap(),
                        bits(5, sum),
                        "{a}+{b}+{cin}"
                    );
                    cases += 1;
                }
            }
        }
        assert_eq!(cases, 512);
    });
}

// ── 2. The u128 reference sweep, N = 1 ..= 4 ────────────────────────────────

/// A deliberately wrong reference, to show that the sweep can fail (section 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mutant {
    None,
    /// `a + b` without the wrap.
    AddNoWrap,
    /// `shl(a, n)` with the count taken modulo `N` (5.2 trap 1).
    ShlCountMasked,
    /// `sar` as a logical shift.
    SarLogical,
    /// `sext` as `zext`.
    SextAsZext,
    /// `concat(a, b)` with the halves swapped (5.2 trap 3).
    ConcatSwapped,
    /// `a < b` as `a <= b`.
    LtAsLe,
    /// `bit(a, i)` with the index taken modulo `N`.
    BitIndexMasked,
    /// `to_bits` as truncation toward zero instead of Euclidean.
    ToBitsTruncating,
    /// `extract` reading the field one bit too high (`lo + 1`).
    ExtractOffByOne,
}

const MUTANTS: [Mutant; 9] = [
    Mutant::AddNoWrap,
    Mutant::ShlCountMasked,
    Mutant::SarLogical,
    Mutant::SextAsZext,
    Mutant::ConcatSwapped,
    Mutant::LtAsLe,
    Mutant::BitIndexMasked,
    Mutant::ToBitsTruncating,
    Mutant::ExtractOffByOne,
];

/// `sgn(v)`: the two's-complement reading of an `n`-bit `v` (5.1).
fn sgn(v: u128, n: u32) -> i128 {
    if (v >> (n - 1)) & 1 == 1 {
        v as i128 - (1i128 << n)
    } else {
        v as i128
    }
}

/// The shift counts of 13.1, deduplicated at width `n`.
fn counts(n: u32) -> Vec<u64> {
    let mut c: Vec<u64> = [
        0,
        1,
        u64::from(n) - 1,
        u64::from(n),
        u64::from(n) + 1,
        2 * u64::from(n),
        15,
        16,
        17,
        32,
        4_294_967_296,
        18_446_744_073_709_551_615,
    ]
    .to_vec();
    c.sort_unstable();
    c.dedup();
    c
}

/// The model document for width `n`: one model per operator row (and per static
/// argument), all as source text.
fn sweep_source(n: u32) -> String {
    let t = format!("Bits<{n}>");
    let mut lines: Vec<String> = Vec::new();
    for (name, op) in [
        ("add", "a + b"),
        ("sub", "a - b"),
        ("and", "bit_and(a, b)"),
        ("or", "bit_or(a, b)"),
        ("xor", "bit_xor(a, b)"),
    ] {
        lines.push(format!("model m_{name}(a: {t}, b: {t}) -> {t} = {op}"));
    }
    for (name, op) in [
        ("eq", "=="),
        ("ne", "!="),
        ("lt", "<"),
        ("le", "<="),
        ("gt", ">"),
        ("ge", ">="),
    ] {
        lines.push(format!("model m_{name}(a: {t}, b: {t}) -> Bool = a {op} b"));
    }
    lines.push(format!("model m_not(a: {t}) -> {t} = bit_not(a)"));
    lines.push(format!(
        "model m_ite(c: Bool, a: {t}, b: {t}) -> {t} = if c then a else b"
    ));
    lines.push(format!("model m_tonat(a: {t}) -> Nat = to_nat(a)"));
    // `bits<N>(k)` for every k in 0..2^N, in decimal and (for k >= 10) hexadecimal.
    for k in 0..(1u32 << n) {
        lines.push(format!("model m_lit_{k}() -> {t} = bits<{n}>({k})"));
        lines.push(format!("model m_lith_{k}() -> {t} = bits<{n}>(0x{k:x})"));
    }
    for k in counts(n) {
        for op in ["shl", "shr", "sar"] {
            lines.push(format!("model m_{op}_{k}(a: {t}) -> {t} = {op}(a, {k})"));
        }
    }
    for i in (0..=u64::from(n) + 1)
        .chain([15, 16, 4_294_967_296, 18_446_744_073_709_551_615])
        .collect::<std::collections::BTreeSet<u64>>()
    {
        lines.push(format!("model m_bit_{i}(a: {t}) -> Bool = bit(a, {i})"));
    }
    for hi in 0..n {
        for lo in 0..=hi {
            lines.push(format!(
                "model m_ex_{hi}_{lo}(a: {t}) -> Bits<{}> = extract<{hi},{lo}>(a)",
                hi - lo + 1
            ));
        }
    }
    for b in 1..=4u32 {
        lines.push(format!(
            "model m_cat_{b}(a: {t}, b: Bits<{b}>) -> Bits<{}> = concat(a, b)",
            n + b
        ));
    }
    for m in n..=16 {
        lines.push(format!(
            "model m_zx_{m}(a: {t}) -> Bits<{m}> = zext<{m}>(a)"
        ));
        lines.push(format!(
            "model m_sx_{m}(a: {t}) -> Bits<{m}> = sext<{m}>(a)"
        ));
    }
    lines.push(format!("model m_tb_int(x: Int) -> {t} = to_bits<{n}>(x)"));
    lines.push(format!("model m_tb_nat(x: Nat) -> {t} = to_bits<{n}>(x)"));
    lines.push(format!("model m_tb_u8(x: U8) -> {t} = to_bits<{n}>(x)"));
    lines.push(format!("model m_tb_i8(x: I8) -> {t} = to_bits<{n}>(x)"));
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    hw(&refs)
}

/// Run the whole sweep at width `n` against the reference (possibly mutated).
/// Returns `(cases, mismatches)`.
fn sweep(n: u32, mutant: Mutant) -> (u64, u64) {
    let src = sweep_source(n);
    with_file(&src, true, |file| {
        let mut ev = Evaluator::new_hardware(file, CodegenLimits::default());
        let (mut cases, mut bad) = (0u64, 0u64);
        let modulus = 1u128 << n;
        let all: Vec<u128> = (0..modulus).collect();
        let mut check = |model: &str, args: &[EvalValue], want: EvalValue| {
            cases += 1;
            let got = call(&mut ev, file, model, args).unwrap_or_else(|e| panic!("{model}: {e}"));
            if got != want {
                bad += 1;
                // The un-mutated sweep must be silent; say what disagreed.
                assert!(
                    mutant != Mutant::None,
                    "{model}{args:?}: got {got:?}, want {want:?}"
                );
            }
        };
        let bv = |v: u128| bits(n, v as u32);
        let bool_v = EvalValue::Bool;

        for &a in &all {
            for &b in &all {
                let args = [bv(a), bv(b)];
                // `AddNoWrap` keeps the width and drops only the reduction, so it
                // differs from the model exactly when the sum overflows `2^N`.
                let add = if mutant == Mutant::AddNoWrap {
                    a + b
                } else {
                    (a + b) % modulus
                };
                check("m_add", &args, bits(n, add as u32));
                let sub = (a as i128 - b as i128).rem_euclid(modulus as i128) as u128;
                check("m_sub", &args, bv(sub));
                check("m_and", &args, bv(a & b));
                check("m_or", &args, bv(a | b));
                check("m_xor", &args, bv(a ^ b));
                check("m_eq", &args, bool_v(a == b));
                check("m_ne", &args, bool_v(a != b));
                let lt = if mutant == Mutant::LtAsLe {
                    a <= b
                } else {
                    a < b
                };
                check("m_lt", &args, bool_v(lt));
                check("m_le", &args, bool_v(a <= b));
                check("m_gt", &args, bool_v(a > b));
                check("m_ge", &args, bool_v(a >= b));
                for c in [false, true] {
                    let want = if c { a } else { b };
                    check("m_ite", &[bool_v(c), bv(a), bv(b)], bv(want));
                }
                // concat(a, b) with b of B = 1..=4 bits: only the low B bits of `b`.
                for width_b in 1..=4u32 {
                    let b_val = b % (1u128 << width_b);
                    let (hi, lo, lo_w) = if mutant == Mutant::ConcatSwapped {
                        (b_val, a, n)
                    } else {
                        (a, b_val, width_b)
                    };
                    let want = hi * (1u128 << lo_w) + lo;
                    check(
                        &format!("m_cat_{width_b}"),
                        &[bv(a), bits(width_b, b_val as u32)],
                        bits(n + width_b, want as u32),
                    );
                }
            }
        }
        for k in 0..modulus {
            check(&format!("m_lit_{k}"), &[], bv(k));
            check(&format!("m_lith_{k}"), &[], bv(k));
        }
        for &a in &all {
            check("m_not", &[bv(a)], bv(modulus - 1 - a));
            check("m_tonat", &[bv(a)], EvalValue::Nat(a as u64));
            for k in counts(n) {
                let kk = if mutant == Mutant::ShlCountMasked {
                    k % u64::from(n)
                } else {
                    k
                };
                let shl = if kk >= u64::from(n) {
                    0
                } else {
                    (a * (1u128 << kk)) % modulus
                };
                check(&format!("m_shl_{k}"), &[bv(a)], bv(shl));
                let shr = if k >= u64::from(n) {
                    0
                } else {
                    a / (1u128 << k)
                };
                check(&format!("m_shr_{k}"), &[bv(a)], bv(shr));
                let m = k.min(u64::from(n) - 1) as u32;
                let sar = if mutant == Mutant::SarLogical {
                    shr
                } else {
                    (sgn(a, n).div_euclid(1i128 << m)).rem_euclid(modulus as i128) as u128
                };
                check(&format!("m_sar_{k}"), &[bv(a)], bv(sar));
            }
            let idx: std::collections::BTreeSet<u64> = (0..=u64::from(n) + 1)
                .chain([15, 16, 4_294_967_296, 18_446_744_073_709_551_615])
                .collect();
            for i in idx {
                let ii = if mutant == Mutant::BitIndexMasked {
                    i % u64::from(n)
                } else {
                    i
                };
                let bit = ii < u64::from(n) && (a >> ii) & 1 == 1;
                check(&format!("m_bit_{i}"), &[bv(a)], bool_v(bit));
            }
            for hi in 0..n {
                for lo in 0..=hi {
                    // The off-by-one: the field starts one bit too high.
                    let start = lo + u32::from(mutant == Mutant::ExtractOffByOne);
                    let want = (a >> start) % (1u128 << (hi - lo + 1));
                    check(
                        &format!("m_ex_{hi}_{lo}"),
                        &[bv(a)],
                        bits(hi - lo + 1, want as u32),
                    );
                }
            }
            for m in n..=16 {
                check(&format!("m_zx_{m}"), &[bv(a)], bits(m, a as u32));
                let sx = if mutant == Mutant::SextAsZext {
                    a as i128
                } else {
                    sgn(a, n)
                }
                .rem_euclid(1i128 << m) as u32;
                check(&format!("m_sx_{m}"), &[bv(a)], bits(m, sx));
            }
        }
        // to_bits: Euclidean modulo 2^N, from Int, Nat, U8 and I8.
        let to_bits = |x: i128| {
            if mutant == Mutant::ToBitsTruncating {
                (x % modulus as i128).unsigned_abs() as u32
            } else {
                x.rem_euclid(modulus as i128) as u32
            }
        };
        let ints: Vec<i128> = (-70..=70)
            .chain([
                i128::from(i64::MIN),
                i128::from(i64::MAX),
                i128::from(u64::MAX),
            ])
            .collect();
        for x in ints {
            check("m_tb_int", &[EvalValue::Int(x)], bv(u128::from(to_bits(x))));
        }
        for x in [0u64, 1, 15, 16, 17, 255, 65_535, u64::MAX] {
            check(
                "m_tb_nat",
                &[EvalValue::Nat(x)],
                bv(u128::from(to_bits(i128::from(x)))),
            );
        }
        for x in 0..=255u8 {
            check(
                "m_tb_u8",
                &[EvalValue::U8(x)],
                bv(u128::from(to_bits(i128::from(x)))),
            );
        }
        for x in -128..=127i128 {
            check(
                "m_tb_i8",
                &[EvalValue::from_fixed(FixedTy::I8, x)],
                bv(u128::from(to_bits(x))),
            );
        }
        (cases, bad)
    })
}

#[test]
fn every_operator_agrees_with_the_u128_reference_at_widths_1_to_4() {
    let mut total = 0;
    for n in 1..=4u32 {
        let (cases, bad) = sweep(n, Mutant::None);
        assert_eq!(bad, 0, "N = {n}");
        // The case count is a function of N alone (no vacuous loop): count it again
        // from the shape of the sweep.
        let v = 1u64 << n; // values of Bits<N>
        let c = counts(n).len() as u64;
        let bit_indices = {
            let s: std::collections::BTreeSet<u64> = (0..=u64::from(n) + 1)
                .chain([15, 16, 4_294_967_296, 18_446_744_073_709_551_615])
                .collect();
            s.len() as u64
        };
        let fields = u64::from(n * (n + 1) / 2);
        let extends = u64::from(16 - n + 1);
        let pairs = v * v * (11 + 2 + 4);
        let singles = v * (2 + 3 * c + bit_indices + fields + 2 * extends);
        let to_bits_cases = 141 + 3 + 8 + 256 + 256;
        let literals = 2 * v;
        assert_eq!(cases, pairs + singles + to_bits_cases + literals, "N = {n}");
        total += cases;
    }
    assert!(total > 10_000, "only {total} cases");
}

#[test]
fn every_mutant_reference_is_caught_by_the_sweep() {
    for mutant in MUTANTS {
        // Killed at **every** width 1..=4, except where the mutant is equivalent by
        // construction: `ToBitsTruncating` at N = 1, where truncating toward zero and
        // taking the absolute value gives the same bit as the Euclidean modulus
        // (-1 % 2 = -1 -> 1, and -2^k % 2 = 0 either way).
        for n in 1..=4u32 {
            let equivalent = mutant == Mutant::ToBitsTruncating && n == 1;
            let killed = sweep(n, mutant).1 > 0;
            assert_eq!(killed, !equivalent, "{mutant:?} at N = {n}");
        }
    }
}

// ── 3. Budgets and sizes ────────────────────────────────────────────────────

#[test]
fn the_work_budget_returns_w0703() {
    let src = hw(&[
        "model f(a: Bits<4>) -> Bits<4> = a + a + a + a + a + a + a + a",
        "example e:",
        "  f(bits<4>(1)) == bits<4>(8)",
    ]);
    with_file(&src, true, |file| {
        // Plenty of work: it holds.
        let ok = run_hardware_examples(file, CodegenLimits::default()).unwrap();
        assert_eq!(ok, vec![("e".to_string(), true)]);
        // Too little: W0703, not a wrong answer.
        let tight = CodegenLimits {
            max_work: 10,
            ..CodegenLimits::default()
        };
        let e = run_hardware_examples(file, tight).expect_err("budget");
        assert_eq!(e.code, DiagnosticCode::W0703);
    });
}

#[test]
fn the_depth_budget_returns_w0703() {
    // A chain of models, each calling the one before: depth grows with the chain.
    let mut lines = vec!["model m0(a: Bits<4>) -> Bits<4> = a".to_string()];
    for i in 1..70 {
        lines.push(format!("model m{i}(a: Bits<4>) -> Bits<4> = m{}(a)", i - 1));
    }
    lines.push("example deep:".to_string());
    lines.push("  m69(bits<4>(1)) == bits<4>(1)".to_string());
    lines.push("example shallow:".to_string());
    lines.push("  m3(bits<4>(1)) == bits<4>(1)".to_string());
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let src = hw(&refs);
    // Parse only: the checker has its own depth walk (W0602), which is not the thing
    // under test; this is the evaluator's `CodegenLimits::max_depth` of 64.
    with_file(&src, false, |file| {
        let e = run_hardware_examples(file, CodegenLimits::default()).expect_err("depth 64");
        assert_eq!(e.code, DiagnosticCode::W0703);
        // The default limit is 64: a chain of 3 is far inside it, so the same
        // evaluator accepts the shallow example.
        let mut ev = Evaluator::new_hardware(file, CodegenLimits::default());
        assert_eq!(
            call(&mut ev, file, "m3", &[bits(4, 1)]).unwrap(),
            bits(4, 1)
        );
    });
}

#[test]
fn eval_value_still_fits_the_read_copy_node() {
    // The const assertion in `codegen.rs` is the real guard (it fails the build);
    // this says the same thing where a reader looks for it.
    assert!(std::mem::size_of::<EvalValue>() <= 96);
}

// ── 4. Hand-built trees: every shape error is W0702, never a panic ──────────

#[test]
fn an_ill_typed_tree_is_reported_not_trapped() {
    let b4 = bits(4, 9);
    let b5 = bits(5, 9);
    let big = bits(4, 99); // not canonical: 99 >= 2^4
    let zero_width = bits(0, 0);
    let wide = bits(17, 0);
    for (decl, args) in [
        // widths that differ
        (
            "model f(a: Bits<4>, b: Bits<4>) -> Bits<4> = a + b",
            vec![b4.clone(), b5.clone()],
        ),
        (
            "model f(a: Bits<4>, b: Bits<4>) -> Bits<4> = a - b",
            vec![b4.clone(), b5.clone()],
        ),
        (
            "model f(a: Bits<4>, b: Bits<4>) -> Bool = a < b",
            vec![b4.clone(), b5.clone()],
        ),
        (
            "model f(a: Bits<4>, b: Bits<4>) -> Bits<4> = bit_and(a, b)",
            vec![b4.clone(), b5.clone()],
        ),
        // a Bits against an Int
        (
            "model f(a: Bits<4>, b: Bits<4>) -> Bits<4> = a + b",
            vec![b4.clone(), EvalValue::Int(1)],
        ),
        (
            "model f(a: Bits<4>, b: Bits<4>) -> Bool = a >= b",
            vec![EvalValue::Int(1), b4.clone()],
        ),
        // not canonical, zero width, over the cap
        (
            "model f(a: Bits<4>, b: Bits<4>) -> Bits<4> = a + b",
            vec![big.clone(), b4.clone()],
        ),
        (
            "model f(a: Bits<4>, b: Bits<4>) -> Bool = a < b",
            vec![b4.clone(), big.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<4> = bit_not(a)",
            vec![big.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<4> = bit_not(a)",
            vec![zero_width.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<4> = bit_not(a)",
            vec![wide.clone()],
        ),
        // multiplication, excluded from the profile
        (
            "model f(a: Bits<4>, b: Bits<4>) -> Bits<4> = a * b",
            vec![b4.clone(), b4.clone()],
        ),
        // a count that is not a count
        (
            "model f(a: Bits<4>, n: Int) -> Bits<4> = shl(a, n)",
            vec![b4.clone(), EvalValue::Int(-1)],
        ),
        (
            "model f(a: Bits<4>, n: Bits<4>) -> Bits<4> = shl(a, n)",
            vec![b4.clone(), b4.clone()],
        ),
        (
            "model f(a: Bits<4>, n: Bits<4>) -> Bool = bit(a, n)",
            vec![b4.clone(), b4.clone()],
        ),
        // a hardware form with no static argument at all
        (
            "model f(a: Bits<4>) -> Bits<2> = extract(a)",
            vec![b4.clone()],
        ),
        ("model f(a: Bits<4>) -> Bits<8> = zext(a)", vec![b4.clone()]),
        ("model f(a: Bits<4>) -> Bits<4> = bits(1)", vec![b4.clone()]),
        (
            "model f(a: Bits<4>) -> Bits<4> = to_bits(1)",
            vec![b4.clone()],
        ),
        // a static argument on an overloaded name is refused, not ignored
        (
            "model f(a: Bits<4>) -> Bits<4> = shl<8>(a, 1)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<4> = bit_not<8>(a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Nat = to_nat<8>(a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bool = bit<8>(a, 1)",
            vec![b4.clone()],
        ),
        // `==` and `!=` check the shape of their operands like every other operator
        (
            "model f(a: Bits<4>, b: Bits<4>) -> Bool = a == b",
            vec![b4.clone(), EvalValue::Int(9)],
        ),
        (
            "model f(a: Bits<4>, b: Bits<4>) -> Bool = a != b",
            vec![big.clone(), big.clone()],
        ),
        (
            "model f(a: Bits<4>, b: Bits<4>) -> Bool = a != b",
            vec![zero_width.clone(), zero_width.clone()],
        ),
        (
            "model f(a: Bits<4>, b: Bits<4>) -> Bool = a == b",
            vec![b4.clone(), b5.clone()],
        ),
        // wrong arity
        ("model f(a: Bits<4>) -> Bool = bit(a)", vec![b4.clone()]),
        ("model f(a: Bits<4>) -> Bits<4> = shl(a)", vec![b4.clone()]),
        (
            "model f(a: Bits<4>) -> Bits<4> = bit_not(a, a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Nat = to_nat(a, a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<4> = bit_and(a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<8> = concat(a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<8> = zext<8>(a, a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<2> = extract<1,0>(a, a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<4> = bits<4>(1, 2)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<4> = to_bits<4>(1, 2)",
            vec![b4.clone()],
        ),
        // concat too wide, or of a non-Bits
        (
            "model f(a: Bits<9>, b: Bits<8>) -> Bits<16> = concat(a, b)",
            vec![bits(9, 1), bits(8, 1)],
        ),
        (
            "model f(a: Bits<4>, b: Bits<4>) -> Bits<8> = concat(a, b)",
            vec![b4.clone(), EvalValue::Int(1)],
        ),
        // extract and extend bounds
        (
            "model f(a: Bits<4>) -> Bits<2> = extract<5,4>(a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<2> = extract<1,3>(a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<2> = extract<16,0>(a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<2> = extract<1, 0>(a)",
            vec![EvalValue::Int(1)],
        ),
        (
            "model f(a: Bits<4>) -> Bits<2> = zext<2>(a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<2> = sext<17>(a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<2> = zext<0>(a)",
            vec![b4.clone()],
        ),
        // literal out of range, width out of range, argument of the wrong type
        (
            "model f(a: Bits<4>) -> Bits<4> = bits<4>(16)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<4> = bits<17>(1)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<4> = bits<0>(0)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<4> = bits<4>(true)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<4> = to_bits<17>(1)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<4> = to_bits<4>(true)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<4> = to_bits<4>(a)",
            vec![b4.clone()],
        ),
        // `to_nat` and `bit` of a non-canonical value
        ("model f(a: Bits<4>) -> Nat = to_nat(a)", vec![big.clone()]),
        ("model f(a: Bits<4>) -> Bool = bit(a, 0)", vec![big.clone()]),
        // a Bits where a Bool or a collection is expected
        ("model f(a: Bits<4>) -> Bool = not a", vec![b4.clone()]),
        ("model f(a: Bits<4>) -> Bool = a and true", vec![b4.clone()]),
        (
            "model f(a: Bits<4>) -> Bits<4> = if a then a else a",
            vec![b4.clone()],
        ),
        ("model f(a: Bits<4>) -> Int = -a", vec![b4.clone()]),
        ("model f(a: Bits<4>) -> Nat = len(a)", vec![b4.clone()]),
        ("model f(a: Bits<4>) -> Nat = len(a)", vec![b4.clone()]),
        (
            "model f(a: Bits<4>) -> Option<Bits<4>> = at(a, 0)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Option<Bits<4>> = fixed<4>(a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bytes = to_bytes(a)",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bytes = to_bytes([a])",
            vec![b4.clone()],
        ),
        (
            "model f(a: Bits<4>) -> Bits<4> = concat(a, [a])",
            vec![b4.clone()],
        ),
        ("model f(a: Bits<4>) -> Bits<4> = Err(a)", vec![b4.clone()]),
    ] {
        let src = hw(&[decl]);
        let c = code_of(&src, "f", &args);
        assert!(is_w0702(c), "{decl} on {args:?}");
    }
}

#[test]
fn the_examples_runner_refuses_a_body_that_is_not_a_bool() {
    let src = hw(&["example e:", "  bits<4>(1)"]);
    with_file(&src, false, |file| {
        let e = run_hardware_examples(file, CodegenLimits::default()).expect_err("not a Bool");
        assert_eq!(e.code, DiagnosticCode::W0702);
    });
}

#[test]
fn a_bits_value_is_a_value_like_any_other() {
    // Equality includes the width.
    let src = hw(&[
        "model eq(a: Bits<4>, b: Bits<5>) -> Bool = a == b",
        "model ne(a: Bits<4>, b: Bits<5>) -> Bool = a != b",
        "model pair(a: Bits<4>) -> (Bits<4>, Bits<4>) = (a, a)",
        "model list(a: Bits<4>) -> List<Bits<4>> = [a, a, a]",
        "model opt(a: Bits<4>) -> Option<Bits<4>> = Some(a)",
        "model same(a: Bits<4>) -> Bool = Some(a) == Some(a)",
        "model opt_eq(a: Bits<4>, b: Bits<5>) -> Bool = Some(a) == Some(b)",
        "model pass(a: Bits<4>) -> Nat = match a with x -> to_nat(x)",
        "model wild(a: Bits<4>) -> Nat = match a with _ -> 7",
    ]);
    with_file(&src, false, |file| {
        let mut ev = Evaluator::new_hardware(file, CodegenLimits::default());
        let (a4, a5) = (bits(4, 9), bits(5, 9));
        // At top level `==` checks its operands' shape (W0702 for two widths); the
        // same pair inside an aggregate reaches `values_equal`, where the width is
        // part of the value, so they are simply different.
        for m in ["eq", "ne"] {
            let e = call(&mut ev, file, m, &[a4.clone(), a5.clone()]).expect_err(m);
            assert!(is_w0702(e.code), "{m}");
        }
        assert_eq!(
            call(&mut ev, file, "eq", &[a4.clone(), a4.clone()]).unwrap(),
            EvalValue::Bool(true)
        );
        assert_eq!(
            call(&mut ev, file, "ne", &[a4.clone(), bits(4, 3)]).unwrap(),
            EvalValue::Bool(true)
        );
        assert_eq!(
            call(&mut ev, file, "opt_eq", &[a4.clone(), a5.clone()]).unwrap(),
            EvalValue::Bool(false)
        );
        // Aggregates hold them, and the aggregate meters see one leaf each.
        let pair = call(&mut ev, file, "pair", std::slice::from_ref(&a4)).unwrap();
        assert_eq!(pair, EvalValue::Tuple(vec![a4.clone(), a4.clone()]));
        let list = call(&mut ev, file, "list", std::slice::from_ref(&a4)).unwrap();
        assert_eq!(
            list,
            EvalValue::List(vec![a4.clone(), a4.clone(), a4.clone()])
        );
        assert_eq!(
            call(&mut ev, file, "opt", std::slice::from_ref(&a4)).unwrap(),
            EvalValue::Option(Some(Box::new(a4.clone())))
        );
        assert_eq!(
            call(&mut ev, file, "same", std::slice::from_ref(&a4)).unwrap(),
            EvalValue::Bool(true)
        );
        // `match` on a Bits: a binder or `_` only.
        assert_eq!(
            call(&mut ev, file, "pass", std::slice::from_ref(&a4)).unwrap(),
            EvalValue::Nat(9)
        );
        assert_eq!(
            call(&mut ev, file, "wild", std::slice::from_ref(&a4)).unwrap(),
            EvalValue::Int(7)
        );
    });
}

#[test]
fn the_value_helpers_see_bits_as_a_scalar_with_no_integer_view() {
    let v = bits(4, 9);
    // No implicit integer, byte or Bool view (VER04w 3.5): `to_nat` is the only way.
    assert_eq!(v.as_bool(), None);
    assert_eq!(v.as_bytes(), None);
    assert_eq!(v.as_u64(), None);
    assert_eq!(v.as_i128(), None);
    assert_eq!(v.as_fixed(), None);
    // A scalar: not a container, one leaf's worth of encoding.
    assert_eq!(v.container_depth(), 0);
    assert_eq!(v.encode_tfv(), "I9");
    assert_eq!(v.encode_portable(), "I9");
    assert_eq!(v.encode_checked().unwrap(), "I9");
    let nested = EvalValue::Tuple(vec![v.clone(), v.clone()]);
    assert_eq!(nested.encode_portable(), "L2 I9 I9");
    assert_eq!(nested.container_depth(), 1);
}

#[test]
fn the_ordinary_entries_still_refuse_a_hardware_document() {
    // The gate of slice 2 is unchanged by the new variant: `Evaluator::new` still
    // returns W0809 before it evaluates anything.
    let src = hw(&["model f(a: Bits<4>) -> Bits<4> = a"]);
    with_file(&src, true, |file| {
        let mut ev = Evaluator::new(file, CodegenLimits::default());
        let e = call(&mut ev, file, "f", &[bits(4, 1)]).expect_err("gate");
        assert_eq!(e.code, DiagnosticCode::W0809);
    });
}

#[test]
fn a_count_beyond_u64_saturates_and_a_literal_beyond_u64_is_refused() {
    // VER04w 4.2, no narrowing before the range check: a count held in an `i128`
    // that does not fit a `u64` means "at least N" (one answer for every such
    // count), never its low 64 bits.  `2^64` would wrap to 0, `2^64 + 1` to 1.
    let two64 = 1i128 << 64;
    let src = hw(&[
        "model l(a: Bits<4>, n: Int) -> Bits<4> = shl(a, n)",
        "model r(a: Bits<4>, n: Int) -> Bits<4> = shr(a, n)",
        "model s(a: Bits<4>, n: Int) -> Bits<4> = sar(a, n)",
        "model b(a: Bits<4>, n: Int) -> Bool = bit(a, n)",
        "model k(n: Int) -> Bits<4> = bits<4>(n)",
    ]);
    with_file(&src, false, |file| {
        let mut ev = Evaluator::new_hardware(file, CodegenLimits::default());
        let nine = bits(4, 9);
        for n in [two64, two64 + 1, two64 + 4, i128::MAX] {
            let int = EvalValue::Int(n);
            let args = [nine.clone(), int];
            assert_eq!(
                call(&mut ev, file, "l", &args).unwrap(),
                bits(4, 0),
                "shl {n}"
            );
            assert_eq!(
                call(&mut ev, file, "r", &args).unwrap(),
                bits(4, 0),
                "shr {n}"
            );
            assert_eq!(
                call(&mut ev, file, "s", &args).unwrap(),
                bits(4, 15),
                "sar {n}"
            );
            assert_eq!(
                call(&mut ev, file, "b", &args).unwrap(),
                EvalValue::Bool(false),
                "bit {n}"
            );
            // `bits<4>(k)` with such a `k` is out of range, not `k mod 2^64`.
            let e = call(&mut ev, file, "k", &[EvalValue::Int(n.saturating_add(3))]);
            assert!(e.is_err_and(|e| is_w0702(e.code)), "bits<4>({n})");
        }
        // The largest exact count is still exact, and a negative one is refused.
        let max = EvalValue::Int(i128::from(u64::MAX));
        assert_eq!(
            call(&mut ev, file, "l", &[nine.clone(), max]).unwrap(),
            bits(4, 0)
        );
        let neg = call(&mut ev, file, "l", &[nine, EvalValue::Int(-1)]);
        assert!(neg.is_err_and(|e| is_w0702(e.code)));
    });
    // The source form: `18446744073709551615 + 4` is the `Int` 2^64 + 3, not 3.
    let src = hw(&["model f(a: Bits<4>) -> Bits<4> = bits<4>(18446744073709551615 + 4)"]);
    assert!(is_w0702(code_of(&src, "f", &[bits(4, 1)])));
}

#[test]
fn a_bits_literal_out_of_range_is_refused_by_the_checker_at_every_width() {
    for n in 1..=4u32 {
        for k in [1u64 << n, (1 << n) + 1, u64::MAX] {
            let src = hw(&[&format!("model f() -> Bits<{n}> = bits<{n}>({k})")]);
            let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
            let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
            let file =
                parse_hardware_document(&layout, &doc, ParserLimits::default()).expect("parse");
            let e = check_hardware(&file).expect_err("literal out of range");
            assert_eq!(e.code.to_string(), "W0301", "bits<{n}>({k})");
        }
    }
}
