//! The evaluator of VER04y slice 4: `set<f>`, aggregate equality, `run_machine`.
//!
//! The main witness is the accumulator machine of VER04y 4.4, checked over **every**
//! state and input (`acc` 4 bits, `cy` 1, `add` 1, `b` 4: 2^10) against ordinary Rust
//! arithmetic.  The rest is differential (the machine entry against an ordinary model
//! call; `set` against positional construction), and hostile: malformed traces,
//! absurd lengths and broken documents must come back as diagnostics.

use std::collections::HashMap;

use coding_adventures_warrant_grammar::checker::MachineLimits;
use coding_adventures_warrant_grammar::codegen::{
    run_hardware_examples, CodegenError, CodegenErrorKind, CodegenLimits, DiagnosticCode,
    EvalValue, Evaluator,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_hardware_document, Declaration, Expression, ParserLimits, Profile, QualifiedName,
    WarrantFile,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

fn with_file<T>(src: &str, f: impl for<'x> FnOnce(&'x WarrantFile<'x>) -> T) -> T {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_hardware_document(&layout, &doc, ParserLimits::default())
        .unwrap_or_else(|e| panic!("parse: {e}\n{src}"));
    f(&file)
}

fn limits() -> CodegenLimits {
    CodegenLimits::default()
}

fn bits(width: u32, value: u32) -> EvalValue {
    EvalValue::Bits { width, value }
}

fn rec(ty: &str, fields: Vec<EvalValue>) -> EvalValue {
    EvalValue::Con {
        ty: ty.to_string(),
        index: 0,
        ctor: ty.to_string(),
        record: true,
        fields,
    }
}

fn acc(a: u32, cy: bool) -> EvalValue {
    rec("AccState", vec![bits(4, a), EvalValue::Bool(cy)])
}

fn inp(add: bool, b: u32) -> EvalValue {
    rec("AccIn", vec![EvalValue::Bool(add), bits(4, b)])
}

/// The document of VER04y 4.4, byte for byte as the fixture corpus has it.
fn accumulator() -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../../specs/fixtures/warrant-profile-machine-v1/pos-machine-accumulator.warrant",
        ),
    )
    .expect("fixture")
}

/// What the step must do, written in ordinary Rust: `{CY, ACC} <- ACC + b + CY`.
fn model_step(a: u32, cy: bool, add: bool, b: u32) -> (u32, bool) {
    if add {
        let sum = a + b + u32::from(cy);
        (sum & 15, sum >= 16)
    } else {
        (a, cy)
    }
}

/// Call a model through an ordinary `name(a0, a1)` expression: the path that existed
/// before `run_machine`.
fn call_expr<'a>(
    ev: &mut Evaluator<'a>,
    model: &'a str,
    args: &[EvalValue],
) -> Result<EvalValue, CodegenError> {
    const NAMES: [&str; 2] = ["a0", "a1"];
    let reference = |n: &'a str, args: Option<Vec<Expression<'a>>>| Expression::Reference {
        name: QualifiedName {
            segments: vec![n],
            span: (0, 0),
        },
        widths: Vec::new(),
        args,
        span: (0, 0),
    };
    let refs = NAMES[..args.len()]
        .iter()
        .map(|n| reference(n, None))
        .collect();
    let env: HashMap<&'a str, EvalValue> =
        NAMES.iter().copied().zip(args.iter().cloned()).collect();
    ev.reset_work();
    ev.eval(&reference(model, Some(refs)), &env)
}

fn message(e: &CodegenError) -> String {
    format!("{:?}", e.kind)
}

// ── 1. the accumulator machine ──────────────────────────────────────────────

#[test]
fn every_state_and_input_of_the_accumulator_steps_as_the_arithmetic_says() {
    with_file(&accumulator(), |file| {
        let mut ev = Evaluator::new_hardware(file, limits());
        let mut cases = 0;
        for a in 0..16 {
            for cy in [false, true] {
                for add in [false, true] {
                    for b in 0..16 {
                        let out = ev
                            .run_machine("AccCarry", &acc(a, cy), &[inp(add, b)])
                            .unwrap();
                        let (a2, cy2) = model_step(a, cy, add, b);
                        assert_eq!(out, [acc(a2, cy2)], "{a} {cy} {add} {b}");
                        cases += 1;
                    }
                }
            }
        }
        assert_eq!(cases, 1 << 10);
    });
}

#[test]
fn a_hand_computed_trace_is_followed_state_by_state() {
    with_file(&accumulator(), |file| {
        let mut ev = Evaluator::new_hardware(file, limits());
        // 0 + 9 = 9;  9 + 8 = 17 = 1_0001;  hold;  1 + 15 + 1 = 17;  1 + 0 + 1 = 2.
        let trace = [
            inp(true, 9),
            inp(true, 8),
            inp(false, 7),
            inp(true, 15),
            inp(true, 0),
        ];
        let out = ev.run_machine("AccCarry", &acc(0, false), &trace).unwrap();
        assert_eq!(
            out,
            [
                acc(9, false),
                acc(1, true),
                acc(1, true),
                acc(1, true),
                acc(2, false)
            ]
        );
        // The walk of VER04y 4.4: (9, 1) + 8 is (2, 1).
        let walk = ev
            .run_machine("AccCarry", &acc(9, true), &[inp(true, 8)])
            .unwrap();
        assert_eq!(walk, [acc(2, true)]);
    });
}

#[test]
fn a_trace_is_the_step_applied_once_per_input_and_an_empty_trace_is_no_step() {
    with_file(&accumulator(), |file| {
        let mut ev = Evaluator::new_hardware(file, limits());
        let trace: Vec<EvalValue> = (0..100).map(|i| inp(i % 3 != 0, i % 16)).collect();
        let whole = ev.run_machine("AccCarry", &acc(3, true), &trace).unwrap();
        assert_eq!(whole.len(), trace.len());
        let mut current = acc(3, true);
        for (i, input) in trace.iter().enumerate() {
            let one = ev
                .run_machine("AccCarry", &current, std::slice::from_ref(input))
                .unwrap();
            current = one[0].clone();
            assert_eq!(current, whole[i], "step {i}");
        }
        assert!(ev
            .run_machine("AccCarry", &acc(3, true), &[])
            .unwrap()
            .is_empty());
    });
}

#[test]
fn init_is_a_predicate_a_caller_asks_about_and_run_machine_does_not_require_it() {
    with_file(&accumulator(), |file| {
        let mut ev = Evaluator::new_hardware(file, limits());
        for a in 0..16 {
            for cy in [false, true] {
                assert_eq!(
                    ev.machine_init_holds("AccCarry", &acc(a, cy)).unwrap(),
                    a == 0 && !cy
                );
            }
        }
        assert!(ev.run_machine("AccCarry", &acc(5, true), &[]).is_ok());
    });
}

#[test]
fn a_tuple_state_with_nested_aggregates_runs_and_set_updates_it() {
    let src = "warrant t v1 profile machine
  record Acc(acc: Bits<4>, cy: Bool)
  record In(b: Bits<4>)
  model S = (Acc, Bool)
  model st(s: (Acc, Bool), e: In) -> (Acc, Bool) = (set<1>(set<0>(s, set<acc>(s.0, s.0.acc + e.b)), not s.1))
  model init(s: (Acc, Bool)) -> Bool = s == (Acc(bits<4>(0), false), false)
  machine M:
    state  S
    inputs In
    init   init
    step   st
";
    with_file(src, |file| {
        let mut ev = Evaluator::new_hardware(file, limits());
        let s = |a, f| {
            EvalValue::Tuple(vec![
                rec("Acc", vec![bits(4, a), EvalValue::Bool(false)]),
                EvalValue::Bool(f),
            ])
        };
        let e = |b| rec("In", vec![bits(4, b)]);
        assert!(ev.machine_init_holds("M", &s(0, false)).unwrap());
        let out = ev.run_machine("M", &s(0, false), &[e(7), e(12)]).unwrap();
        assert_eq!(out, [s(7, true), s(3, false)]);
        let err = ev
            .run_machine("M", &EvalValue::Tuple(vec![s(0, false)]), &[])
            .unwrap_err();
        assert!(message(&err).contains("state"), "{err}");
    });
}

// ── 2. differential against the ordinary evaluation path ────────────────────

#[test]
fn a_step_costs_and_returns_what_the_ordinary_model_call_does() {
    let text = accumulator();
    // The same models with the machine block cut off, under `profile hardware`.
    let cut = text[..text.find("  machine AccCarry:").expect("machine block")]
        .replace("profile machine", "profile hardware");
    with_file(&text, |machine| {
        with_file(&cut, |plain| {
            let mut a = Evaluator::new_hardware(machine, limits());
            let mut b = Evaluator::new_hardware(plain, limits());
            for n in 0..1024u32 {
                let (s, e) = (acc(n & 15, n & 16 != 0), inp(n & 32 != 0, n >> 6));
                let ran = a
                    .run_machine("AccCarry", &s, std::slice::from_ref(&e))
                    .unwrap();
                let validate = a.work_used();
                let called = call_expr(&mut b, "acc_step", &[s.clone(), e.clone()]).unwrap();
                assert_eq!(ran[0], called, "case {n}");
                // `run_machine` adds only the walk over the caller's values
                // (3 nodes of state, 3 of input) to what the call itself costs.
                assert_eq!(validate, b.work_used() + 6, "case {n}");
                assert_eq!(a.data_used(), b.data_used(), "case {n}");
                // The same expression in the machine document is the same too.
                let same = call_expr(&mut a, "acc_step", &[s, e]).unwrap();
                assert_eq!((same, a.work_used()), (called, b.work_used()), "case {n}");
            }
        });
    });
}

#[test]
fn set_equals_positional_construction_on_every_value() {
    let src = "warrant t v1 profile hardware
  record R(a: Bits<4>, c: Bool)
  model by_set(r: R, v: Bits<4>) -> R = set<a>(r, v)
  model by_con(r: R, v: Bits<4>) -> R = R(v, r.c)
  model flag(r: R, v: Bool) -> R = set<c>(r, v)
  model flag_con(r: R, v: Bool) -> R = R(r.a, v)
  model both(r: R, v: Bits<4>) -> R = set<c>(set<a>(r, v), true)
  model pair(t: (Bits<4>, Bool), v: Bool) -> (Bits<4>, Bool) = set<1>(t, v)
  model pair_con(t: (Bits<4>, Bool), v: Bool) -> (Bits<4>, Bool) = (t.0, v)
  model eq(a: R, b: R) -> Bool = a == b
  model ne(a: R, b: R) -> Bool = a != b
";
    with_file(src, |file| {
        let mut ev = Evaluator::new_hardware(file, limits());
        let r = |a, c| rec("R", vec![bits(4, a), EvalValue::Bool(c)]);
        for a in 0..16 {
            for c in [false, true] {
                for v in 0..16 {
                    let args = [r(a, c), bits(4, v)];
                    let set = call_expr(&mut ev, "by_set", &args).unwrap();
                    let (w, d) = (ev.work_used(), ev.data_used());
                    let con = call_expr(&mut ev, "by_con", &args).unwrap();
                    assert_eq!(set, con);
                    assert_eq!(set, r(v, c));
                    // `set` pays the data meter as building the record does.
                    assert_eq!(d, ev.data_used());
                    assert!(w > 0 && d > 0);
                    assert_eq!(call_expr(&mut ev, "both", &args).unwrap(), r(v, true));
                }
                for v in [false, true] {
                    let args = [r(a, c), EvalValue::Bool(v)];
                    assert_eq!(
                        call_expr(&mut ev, "flag", &args).unwrap(),
                        call_expr(&mut ev, "flag_con", &args).unwrap()
                    );
                    let t = EvalValue::Tuple(vec![bits(4, a), EvalValue::Bool(c)]);
                    let args = [t, EvalValue::Bool(v)];
                    assert_eq!(
                        call_expr(&mut ev, "pair", &args).unwrap(),
                        call_expr(&mut ev, "pair_con", &args).unwrap()
                    );
                }
                // Structural equality is the conjunction of the leaf equalities.
                for a2 in 0..16 {
                    for c2 in [false, true] {
                        let want = EvalValue::Bool(a == a2 && c == c2);
                        let args = [r(a, c), r(a2, c2)];
                        assert_eq!(call_expr(&mut ev, "eq", &args).unwrap(), want);
                        assert_ne!(call_expr(&mut ev, "ne", &args).unwrap(), want);
                    }
                }
            }
        }
    });
}

// ── 3. `set` on documents nothing has checked ───────────────────────────────

#[test]
fn a_bad_set_is_refused_with_w0702_not_a_panic() {
    let header = "warrant t v1 profile hardware
  record R(a: Bits<4>, c: Bool)
  record Q(a: Bits<4>)
  variant V = C1(x: Bool) | C2
";
    let bodies = [
        "set<nope>(R(bits<4>(1), true), bits<4>(2))",
        "set<0>(R(bits<4>(1), true), bits<4>(2))",
        "set<a>((bits<4>(1), true), bits<4>(2))",
        "set<2>((bits<4>(1), true), true)",
        "set<a>(bits<4>(1), bits<4>(2))",
        "set<a>(true, true)",
        "set<x>(C1(true), false)",
        "set<a>(R(bits<4>(1), true), bits<5>(2))",
        "set<a>(R(bits<4>(1), true), true)",
        "set<c>(R(bits<4>(1), true), bits<1>(1))",
        "set<0>((Q(bits<4>(1)), true), R(bits<4>(1), true))",
        "set<0>(((bits<4>(1), true), true), (bits<4>(1), true, true))",
        "set<0>(((bits<4>(1), true), true), (bits<5>(1), true))",
        "set<a>(R(bits<4>(1), true))",
        "set(R(bits<4>(1), true), bits<4>(2))",
        "set<a, c>(R(bits<4>(1), true), bits<4>(2))",
    ];
    for body in bodies {
        let src = format!("{header}  example e:\n    {body} == true\n");
        let e = with_file(&src, |f| run_hardware_examples(f, limits())).expect_err(body);
        assert_eq!(e.code, DiagnosticCode::W0702, "{body}: {e}");
        assert!(message(&e).contains("set"), "{body}: {e}");
    }
}

#[test]
fn set_replaces_fields_of_the_other_types_a_hardware_record_may_hold() {
    // VER04w 4.3 lets a hardware record hold more than bits.
    let src = "warrant t v1 profile hardware
  record R(n: Nat, w: U64)
  model f(r: R, n: Nat) -> R = set<n>(r, n)
  model g(r: R, w: U64) -> R = set<w>(r, w)
";
    with_file(src, |file| {
        let mut ev = Evaluator::new_hardware(file, limits());
        let r = |n, w| rec("R", vec![EvalValue::Nat(n), EvalValue::U64(w)]);
        let out = call_expr(&mut ev, "f", &[r(1, 2), EvalValue::Nat(3)]).unwrap();
        assert_eq!(out, r(3, 2));
        let out = call_expr(&mut ev, "g", &[r(1, 2), EvalValue::U64(4)]).unwrap();
        assert_eq!(out, r(1, 4));
    });
}

#[test]
fn too_many_machines_keep_the_checkers_budget_code() {
    let mut src = accumulator();
    for i in 0..65 {
        src.push_str(&format!(
            "  machine M{i}:\n    state AccState\n    inputs AccIn\n    init acc_init\n    step acc_step\n"
        ));
    }
    with_file(&src, |file| {
        let mut ev = Evaluator::new_hardware(file, limits());
        let e = ev.run_machine("AccCarry", &acc(0, false), &[]).unwrap_err();
        assert_eq!(e.code, DiagnosticCode::W0602, "{e}");
    });
}

#[test]
fn set_is_an_ordinary_model_name_outside_the_hardware_profiles() {
    let src = "warrant t v1
  model set(a: Bool, b: Bool) -> Bool = b
  model f(a: Bool) -> Bool = set(a, not a)
";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let file = parse_hardware_document(&layout, &doc, ParserLimits::default()).unwrap();
    assert_eq!(file.profile, Profile::Pure);
    let mut ev = Evaluator::new(&file, limits());
    let out = call_expr(&mut ev, "f", &[EvalValue::Bool(false)]).unwrap();
    assert_eq!(out, EvalValue::Bool(true));
    // And such a document has no machine to run.
    let e = ev
        .run_machine("M", &EvalValue::Bool(true), &[])
        .unwrap_err();
    assert!(message(&e).contains("no machine"), "{e}");
}

#[test]
fn set_in_a_machine_document_runs_as_an_example() {
    let src = "warrant t v1 profile machine
  record R(a: Bits<4>, c: Bool)
  example yes:
    set<a>(R(bits<4>(1), true), bits<4>(2)) == R(bits<4>(2), true)
  example no:
    set<c>(R(bits<4>(1), true), false) == R(bits<4>(1), true)
";
    let out = with_file(src, |f| run_hardware_examples(f, limits())).unwrap();
    assert_eq!(out, [("yes".to_string(), true), ("no".to_string(), false)]);
}

// ── 4. hostile traces, names, budgets and documents ─────────────────────────

#[test]
fn a_malformed_state_or_input_is_refused_before_any_step() {
    with_file(&accumulator(), |file| {
        let mut ev = Evaluator::new_hardware(file, limits());
        let mut deep = EvalValue::Bool(true);
        for _ in 0..2_000 {
            deep = EvalValue::Tuple(vec![deep]);
        }
        let with = |i: usize, v: EvalValue| {
            let EvalValue::Con { mut fields, .. } = acc(1, true) else {
                unreachable!()
            };
            fields[i] = v;
            rec("AccState", fields)
        };
        let bad_states = [
            EvalValue::Bool(true),
            deep.clone(),
            inp(true, 1),
            rec("AccState", vec![bits(4, 1)]),
            rec(
                "AccState",
                vec![bits(4, 1), EvalValue::Bool(true), EvalValue::Bool(true)],
            ),
            with(0, bits(5, 1)),
            with(0, bits(4, 16)),
            with(0, bits(4, u32::MAX)),
            with(0, EvalValue::Nat(1)),
            with(1, bits(1, 1)),
            with(0, deep.clone()),
            EvalValue::Con {
                ty: "AccState".into(),
                index: 1,
                ctor: "AccState".into(),
                record: true,
                fields: vec![bits(4, 1), EvalValue::Bool(true)],
            },
            EvalValue::Con {
                ty: "AccState".into(),
                index: 0,
                ctor: "Other".into(),
                record: true,
                fields: vec![bits(4, 1), EvalValue::Bool(true)],
            },
            EvalValue::Con {
                ty: "AccState".into(),
                index: 0,
                ctor: "AccState".into(),
                record: false,
                fields: vec![bits(4, 1), EvalValue::Bool(true)],
            },
        ];
        for (i, bad) in bad_states.iter().enumerate() {
            for e in [
                ev.run_machine("AccCarry", bad, &[inp(true, 1)])
                    .unwrap_err(),
                ev.machine_init_holds("AccCarry", bad).unwrap_err(),
            ] {
                assert_eq!(e.code, DiagnosticCode::W0702, "state {i}: {e}");
                assert!(message(&e).contains("state"), "state {i}: {e}");
                // A diagnostic is bounded, whatever the value was.
                assert!(e.to_string().len() < 300, "state {i}: {e}");
            }
        }
        // A bad input anywhere in the trace refuses the whole trace, naming it.
        let trace = [inp(true, 1), inp(true, 2), acc(1, true)];
        let e = ev
            .run_machine("AccCarry", &acc(0, false), &trace)
            .unwrap_err();
        assert!(message(&e).contains("inputs[2]"), "{e}");
    });
}

#[test]
fn an_unknown_machine_is_refused_with_a_bounded_message() {
    with_file(&accumulator(), |file| {
        let mut ev = Evaluator::new_hardware(file, limits());
        for name in ["nope", "acc_step", &"é".repeat(1 << 20)] {
            let e = ev.run_machine(name, &acc(0, false), &[]).unwrap_err();
            assert_eq!(e.code, DiagnosticCode::W0702);
            assert!(message(&e).contains("no machine"), "{e}");
            assert!(e.to_string().len() < 600, "{}", e.to_string().len());
        }
    });
}

#[test]
fn work_depth_and_trace_length_are_bounded_by_the_limits() {
    with_file(&accumulator(), |file| {
        let run = |l: CodegenLimits, n: usize| {
            let mut ev = Evaluator::new_hardware(file, l);
            let trace = vec![inp(true, 1); n];
            ev.run_machine("AccCarry", &acc(0, false), &trace)
                .map(|s| (s.len(), ev.work_used()))
        };
        let (_, one) = run(limits(), 1).unwrap();
        let (_, ten) = run(limits(), 10).unwrap();
        // One budget for the whole run: ten steps cost more than one.
        assert!(ten > 5 * one, "{one} {ten}");
        let tight = |max_work| CodegenLimits {
            max_work,
            ..limits()
        };
        assert_eq!(run(tight(ten), 10).unwrap().0, 10);
        for l in [tight(ten - 1), tight(0), tight(9)] {
            let e = run(l, 10).unwrap_err();
            assert_eq!(e.code, DiagnosticCode::W0703, "{e}");
            assert_eq!(e.kind, CodegenErrorKind::WorkBudgetExceeded);
        }
        // A trace longer than the whole work budget is refused before any walk.
        let e = run(tight(100), 101).unwrap_err();
        assert_eq!(e.kind, CodegenErrorKind::WorkBudgetExceeded);
        // At the default budget a long trace runs out, it does not run on.
        let e = run(limits(), 200_000).unwrap_err();
        assert_eq!(e.code, DiagnosticCode::W0703, "{e}");
        for max_depth in 0..6 {
            let e = run(
                CodegenLimits {
                    max_depth,
                    ..limits()
                },
                1,
            )
            .unwrap_err();
            assert_eq!(e.kind, CodegenErrorKind::RecursionDepthExceeded);
        }
        // The evaluator is still usable after a refused run.
        let mut ev = Evaluator::new_hardware(file, limits());
        assert!(ev
            .run_machine("AccCarry", &acc(0, false), &vec![inp(true, 1); 200_000])
            .is_err());
        assert!(ev
            .run_machine("AccCarry", &acc(0, false), &[inp(true, 1)])
            .is_ok());
    });
}

#[test]
fn the_returned_states_are_bounded_even_when_the_work_budget_is_raised() {
    // A 32-flag state held by a one-node step: cheap in work, about 3 KB a state.
    let fields: Vec<String> = (0..32).map(|i| format!("f{i}: Bool")).collect();
    let src = format!(
        "warrant t v1 profile machine
  record S({})
  record In(b: Bool)
  model st(s: S, e: In) -> S = s
  model init(s: S) -> Bool = true
  machine M:
    state  S
    inputs In
    init   init
    step   st
",
        fields.join(", ")
    );
    with_file(&src, |file| {
        let roomy = CodegenLimits {
            max_work: 100_000_000,
            ..limits()
        };
        let mut ev = Evaluator::new_hardware(file, roomy);
        let state = rec("S", vec![EvalValue::Bool(false); 32]);
        let input = rec("In", vec![EvalValue::Bool(true)]);
        let ok = ev
            .run_machine("M", &state, &vec![input.clone(); 10_000])
            .unwrap();
        assert_eq!(ok.len(), 10_000);
        let e = ev
            .run_machine("M", &state, &vec![input; 40_000])
            .unwrap_err();
        assert_eq!(e.code, DiagnosticCode::W0703, "{e}");
        assert!(message(&e).contains("read-copy"), "{e}");
    });
}

#[test]
fn a_document_whose_machine_does_not_check_is_never_run_or_evaluated() {
    let broken = [
        (
            accumulator().replace("step   acc_step", "step   acc_init"),
            DiagnosticCode::W0815,
        ),
        (
            accumulator().replace("state  AccState", "state  Nat"),
            DiagnosticCode::W0817,
        ),
        (
            // A type error in a model is found by the same check.
            accumulator().replace("else s)", "else e)"),
            DiagnosticCode::W0702,
        ),
    ];
    for (src, code) in &broken {
        with_file(src, |file| {
            let mut ev = Evaluator::new_hardware(file, limits());
            for _ in 0..2 {
                let e = ev.run_machine("AccCarry", &acc(0, false), &[]).unwrap_err();
                assert_eq!(e.code, *code, "{e}");
                assert!(matches!(e.kind, CodegenErrorKind::MachineNotChecked(_)));
                let e = call_expr(&mut ev, "acc_init", &[acc(0, false)]).unwrap_err();
                assert_eq!(e.code, *code, "{e}");
                let e = ev
                    .machine_init_holds("AccCarry", &acc(0, false))
                    .unwrap_err();
                assert_eq!(e.code, *code, "{e}");
            }
            let e = run_hardware_examples(file, limits()).unwrap_err();
            assert_eq!(e.code, *code, "{e}");
        });
    }
}

#[test]
fn the_lane_gate_and_the_profile_rule_come_before_the_machine() {
    with_file(&accumulator(), |file| {
        // The ordinary evaluator is not the hardware lane.
        let mut ev = Evaluator::new(file, limits());
        let e = ev.run_machine("AccCarry", &acc(0, false), &[]).unwrap_err();
        assert_eq!(e.code, DiagnosticCode::W0809, "{e}");
        let e = ev
            .machine_init_holds("AccCarry", &acc(0, false))
            .unwrap_err();
        assert_eq!(e.code, DiagnosticCode::W0809, "{e}");
        // A hand-built relabelling leaves a `machine` out of its profile: W0814.
        let mut hw = file.clone();
        hw.profile = Profile::Hardware;
        let mut ev = Evaluator::new_hardware(&hw, limits());
        let e = ev.run_machine("AccCarry", &acc(0, false), &[]).unwrap_err();
        assert_eq!(e.code, DiagnosticCode::W0814, "{e}");
    });
}

#[test]
fn a_hand_built_machine_document_without_its_models_is_refused() {
    with_file(&accumulator(), |file| {
        let mut bare = file.clone();
        bare.declarations
            .retain(|d| !matches!(d, Declaration::Model(_)));
        let mut ev = Evaluator::new_hardware(&bare, limits());
        let e = ev.run_machine("AccCarry", &acc(0, false), &[]).unwrap_err();
        assert!(
            matches!(e.kind, CodegenErrorKind::MachineNotChecked(_)),
            "{e}"
        );
    });
}

/// VER04y 9: a document checked under raised limits is run under the same ones. `steps 8` is
/// above the default of 4, so the plain evaluator refuses the whole document.
#[test]
fn a_raised_machine_limit_reaches_the_evaluator() {
    let mut src = String::from(
        "warrant p v1 profile machine\n  record C(n: Bits<4>)\n  record E(m: Bits<4>)\n  model step(s: C, e: E) -> C = s\n  model init(s: C) -> Bool = true\n  model wire(s: C) -> C = C(s.n)\n  machine A:\n    state C\n    inputs E\n    init init\n    step step\n  machine B:\n    state C\n    inputs E\n    init init\n    step step\n",
    );
    let mut rows = String::new();
    for k in 1..=8 {
        let ins: Vec<String> = (1..=k).map(|j| format!("i{j}: E")).collect();
        let ins = ins.join(", ");
        src.push_str(&format!("  model ext{k}({ins}) -> E = i{k}\n"));
        src.push_str(&format!("  model done{k}(a: C, {ins}) -> Bool = true\n"));
        rows.push_str(&format!("    ext {k} ext{k}\n    done {k} done{k}\n"));
    }
    src.push_str("  refines c:\n    impl A\n    spec B\n    abs wire\n    steps 8\n");
    src.push_str(&rows);
    let state = rec("C", vec![bits(4, 3)]);
    with_file(&src, |file| {
        let mut plain = Evaluator::new_hardware(file, limits());
        let e = plain.run_machine("A", &state, &[]).unwrap_err();
        assert!(message(&e).contains("outside 1..=4"), "{e:?}");
        let raised = MachineLimits {
            max_steps: 8,
            ..MachineLimits::default()
        };
        let mut ev = Evaluator::new_hardware(file, limits()).with_machine_limits(raised);
        let trace = vec![rec("E", vec![bits(4, 1)]); 2];
        let out = ev.run_machine("A", &state, &trace).expect("admitted");
        assert_eq!(out, vec![state.clone(), state.clone()]);
    });
}
