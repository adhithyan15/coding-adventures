//! The `Concrete` and `Symbolic` differential legs deferred from slice 5 (VER04y 3.6, 14):
//! every aggregate model, lowered through [`DomainBackend`] into both of hw-proof's domains
//! and by the slice 5 blaster, agrees with the evaluator on every input (exhaustive up to 16
//! input bits, a seeded sample above).

use bit_blaster::aig::Aig;
use bit_blaster::bv::BitVec;
use coding_adventures_warrant_grammar::checker::{CheckedWarrantModule, Type};
use coding_adventures_warrant_grammar::codegen::{CodegenLimits, EvalValue, Evaluator};
use coding_adventures_warrant_grammar::parser::{Expression, QualifiedName, WarrantFile};
use hw_proof::{BvDomain, Concrete, Symbolic};
use std::collections::HashMap;
use warrant_bitblast::{blast_model, BlastLimits, LowerLimits};
use warrant_machine::domain::lower_in;
use warrant_machine::load::with_document;
use warrant_machine::value::{encode, flat, Records};

const DOC: &str = r#"warrant differential v1 profile machine
  record P(a: Bits<4>, b: Bool)
  record Q(p: P, t: (Bits<3>, Bool))
  record W(x: Bits<16>, y: Bits<9>, c: Bool)

  model m_eq(x: P, y: P) -> Bool = x == y
  model m_ne(x: P, y: P) -> Bool = x != y
  model m_if(c: Bool, x: P, y: P) -> P = if c then x else y
  model m_make(x: P) -> Q = Q(x, (extract<2,0>(x.a), x.b))
  model m_proj(q: Q) -> (Bits<3>, Bool) = q.t
  model m_field(q: Q) -> Bits<4> = q.p.a
  model m_set(x: P, v: Bits<4>) -> P = set<a>(x, v)
  model m_call(x: P, y: P) -> P = m_if(x == y, x, m_set(y, x.a))
  model m_tuple(a: Bits<3>, c: Bool) -> (Bool, Bits<3>) = (c, a + a)
  model m_arith(a: Bits<4>, b: Bits<4>) -> (Bits<4>, Bits<4>, Bool, Bool) = (a + b, a - b, a < b, a >= b)
  model m_shift(a: Bits<4>) -> (Bits<4>, Bits<4>, Bits<4>) = (shl(a, 1), shr(a, 2), sar(a, 1))
  model m_ext(a: Bits<4>) -> (Bits<8>, Bits<8>, Bits<2>, Bool) = (zext<8>(a), sext<8>(a), extract<2,1>(a), bit(a, 3))
  model m_xor(a: Bits<4>, b: Bits<4>) -> Bits<4> = bit_xor(a, b)
  model m_bool(p: Bool, q: Bool, a: Bits<4>) -> (Bool, Bool, Bits<8>) = (p and not q, p or q, concat(a, a))
  model m_wide(s: W) -> W = W(s.x + zext<16>(s.y), s.y, s.x < zext<16>(s.y))
"#;

const MODELS: [&str; 15] = [
    "m_eq", "m_ne", "m_if", "m_make", "m_proj", "m_field", "m_set", "m_call", "m_tuple", "m_arith",
    "m_shift", "m_ext", "m_bool", "m_wide", "m_xor",
];

fn records() -> Records {
    let bits = Type::Bits;
    let tuple = |v: Vec<Type>| Type::Tuple(v);
    [
        ("P", vec![("a", bits(4)), ("b", Type::Bool)]),
        (
            "Q",
            vec![
                ("p", Type::Adt("P".into())),
                ("t", tuple(vec![bits(3), Type::Bool])),
            ],
        ),
        (
            "W",
            vec![("x", bits(16)), ("y", bits(9)), ("c", Type::Bool)],
        ),
    ]
    .into_iter()
    .map(|(n, f)| {
        (
            n.to_string(),
            f.into_iter().map(|(n, t)| (n.to_string(), t)).collect(),
        )
    })
    .collect()
}

/// The leaf widths of a type, depth first in declaration order.
fn widths(records: &Records, ty: &Type, out: &mut Vec<u32>) {
    match ty {
        Type::Bool => out.push(1),
        Type::Bits(n) => out.push(*n),
        Type::Tuple(items) => items.iter().for_each(|t| widths(records, t, out)),
        Type::Adt(name) => records[name]
            .iter()
            .for_each(|(_, t)| widths(records, t, out)),
        other => panic!("not a hardware type: {other:?}"),
    }
}

fn evaluate<'a>(eval: &mut Evaluator<'a>, model: &'a str, args: &[EvalValue]) -> Vec<bool> {
    const NAMES: [&str; 3] = ["a0", "a1", "a2"];
    let reference = |n: &'a str, args| Expression::Reference {
        name: QualifiedName {
            segments: vec![n],
            span: (0, 0),
        },
        widths: Vec::new(),
        args,
        span: (0, 0),
    };
    let env: HashMap<&str, EvalValue> = NAMES.into_iter().zip(args.iter().cloned()).collect();
    let names = NAMES.into_iter().take(args.len());
    let call = reference(model, Some(names.map(|n| reference(n, None)).collect()));
    eval.reset_work();
    flat(&eval.eval(&call, &env).unwrap()).unwrap()
}

/// Read the value of `bits` (least significant first) out of one lane of a concrete value.
fn lane0(v: &[u64]) -> impl Iterator<Item = bool> + '_ {
    v.iter().map(|l| l & 1 == 1)
}

fn check(file: &WarrantFile<'_>, checked: &CheckedWarrantModule, model: &str) {
    let records = records();
    let params = &checked.models[model].params;
    let mut leaf = Vec::new();
    let mut per_param = Vec::new();
    for (_, ty) in params {
        let start = leaf.len();
        widths(&records, ty, &mut leaf);
        per_param.push(leaf[start..].iter().sum::<u32>() as usize);
    }
    let total: usize = per_param.iter().sum();
    let limits = LowerLimits::default();

    // Symbolic: one graph, variables in leaf order.
    let mut aig = Aig::new();
    let vars: Vec<BitVec> = leaf
        .iter()
        .map(|&w| BitVec::input(&mut aig, w as usize))
        .collect();
    let mut sym = Symbolic::new(aig, 1 << 20);
    let out_sym = lower_in(&mut sym, file, checked, model, &vars, limits).unwrap();
    assert!(sym.fault().is_none(), "{model}");
    // The blaster's own circuit.
    let blasted = blast_model(file, checked, model, BlastLimits::default()).unwrap();

    let mut eval = Evaluator::new_hardware(file, CodegenLimits::default());
    let name = checked.models.get_key_value(model).unwrap().0.as_str();
    let cases: u64 = if total <= 16 { 1 << total } else { 3000 };
    // xorshift64*, seeded: the sample is the same on every run.
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move || {
        seed ^= seed >> 12;
        seed ^= seed << 25;
        seed ^= seed >> 27;
        seed.wrapping_mul(0x2545_f491_4f6c_dd1d)
    };
    for case in 0..cases {
        let bits: Vec<bool> = if total <= 16 {
            (0..total).map(|i| (case >> i) & 1 == 1).collect()
        } else {
            (0..total).map(|_| next() >> 63 == 1).collect()
        };
        let mut rest = &bits[..];
        let args: Vec<EvalValue> = params
            .iter()
            .map(|(_, t)| encode(&records, t, &mut rest).unwrap())
            .collect();
        let want = evaluate(&mut eval, name, &args);

        let mut at = 0;
        let values: Vec<u32> = leaf
            .iter()
            .map(|&w| {
                let v = (0..w as usize).fold(0, |v, k| v | (u32::from(bits[at + k]) << k));
                at += w as usize;
                v
            })
            .collect();

        let mut conc = Concrete::new();
        let inputs: Vec<_> = leaf
            .iter()
            .zip(&values)
            .map(|(&w, &v)| conc.constant(w as usize, u128::from(v)))
            .collect();
        let out_conc = lower_in(&mut conc, file, checked, model, &inputs, limits).unwrap();
        assert!(conc.fault().is_none(), "{model}");
        let got: Vec<bool> = out_conc.iter().flat_map(|v| lane0(v)).collect();
        assert_eq!(got, want, "{model} Concrete, case {case}");

        let aig = sym.aig();
        let got: Vec<bool> = out_sym
            .iter()
            .flat_map(|v| v.bits.iter().map(|&e| aig.eval(e, &bits)))
            .collect();
        assert_eq!(got, want, "{model} Symbolic, case {case}");

        let got = blasted.evaluate(&values).unwrap();
        let mut outs = Vec::new();
        for (port, v) in blasted.outputs().iter().zip(got) {
            outs.extend((0..port.bits.width()).map(|k| (v >> k) & 1 == 1));
        }
        assert_eq!(outs, want, "{model} blaster, case {case}");
    }
}

#[test]
fn every_aggregate_model_agrees_in_both_domains_the_blaster_and_the_evaluator() {
    with_document(DOC.as_bytes(), |file, checked| {
        for model in MODELS {
            check(file, checked, model);
        }
    })
    .unwrap();
}
