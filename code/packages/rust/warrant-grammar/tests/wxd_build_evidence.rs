//! WX-D1 `replicate`/`to_bytes`, tested by *running* what the generator emits
//! (`tests/generated/wxd_build_evidence.rs`): the suites against an honest
//! subject, agreement with the ground evaluator, properties and the refusals.
//!
//! The agreement is the security property (CWE-400/770): a harness must refuse
//! every evaluation the ground evaluator refuses, for the same reason, and
//! accept what it accepts, with the same value and the same work and data
//! charged.

use coding_adventures_test_bootstrap::pbt::{
    bounded_u64, check_property, gen_bounded_int, PbtOptions,
};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::Verdict;
use coding_adventures_warrant_grammar::codegen::{
    CodegenErrorKind, CodegenLimits, DiagnosticCode, EvalValue, Evaluator,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, Declaration, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

#[allow(dead_code, unused_variables, unused_parens, clippy::all)]
mod harness {
    pub mod wxd_subject {
        pub fn fill(n: u8) -> Vec<u8> {
            vec![b'A'; usize::from(n)]
        }
    }

    include!("generated/wxd_build_evidence.rs");

    /// A count as the harness evaluates a written literal: `-3` is a negation
    /// node over a literal node.
    fn int(mt: &Meter, x: i128) -> V {
        if x < 0 {
            mt.node(|| V::neg(&mt.node(|| V::Int(-x))))
        } else {
            mt.node(|| V::Int(x))
        }
    }

    /// Run the generated model `name` on integer literals, charged exactly as
    /// the generator emits a call `name(a, b, ...)`.
    pub fn run(mt: &Meter, name: &str, a: &[i128]) -> V {
        mt.node(|| {
            let v: Vec<V> = a.iter().map(|&x| int(mt, x)).collect();
            let mut v = v.into_iter();
            let mut n = || v.next().expect("an argument");
            match name {
                "letters" => model_letters(mt, n()),
                "label_at_the_limit" => model_label_at_the_limit(mt),
                "pairs" => model_pairs(mt, n()),
                "r1" => model_r1(mt, n()),
                "r2" => model_r2(mt, n(), n()),
                "r3" => model_r3(mt, n(), n(), n()),
                "bs" => model_bs(mt, n(), n()),
                "chain" => model_chain(mt, n(), n(), n(), n(), n(), n(), n()),
                "boxes" => model_boxes(mt, n(), n()),
                "trees" => model_trees(mt, n(), n()),
                "errors" => model_errors(mt, n()),
                "options" => model_options(mt, n(), n()),
                "fields" => model_fields(mt, n()),
                "reads" => model_reads(mt, n()),
                "hoard" => model_hoard(mt, n(), n(), n()),
                "spins" => model_spins(mt, n()),
                "fixed_at" => model_fixed_at(mt, n(), n()),
                "fixed_of" => model_fixed_of(mt, n(), n()),
                "leafy" => model_leafy(mt, n()),
                "hop1" => model_hop1(mt),
                "over1" => model_over1(mt),
                _ => panic!("no such model"),
            }
        })
    }
}

use harness::{Exhausted, Meter, ModelBudgetExhausted, F, V};

/// Why an evaluation was refused, in the ground evaluator's terms.
type Refusal = CodegenErrorKind;
/// A value with the work units and data bytes it cost.
type Outcome = Result<(V, (u64, u128)), Refusal>;

fn value(v: EvalValue) -> V {
    match v {
        EvalValue::Bytes(b) => V::Bytes(b),
        EvalValue::List(xs) => V::List(xs.into_iter().map(value).collect()),
        EvalValue::Tuple(xs) => V::Tup(xs.into_iter().map(value).collect()),
        EvalValue::U8(x) => V::Fixed(F::U8, i128::from(x)),
        EvalValue::Int(x) => V::Int(x),
        EvalValue::Nat(x) => V::Int(i128::from(x)),
        other => panic!("no model returns {other:?}"),
    }
}

/// `name(args)` as the ground evaluator answers it, read against the fixture.
fn ground(name: &str, args: &[i128]) -> Outcome {
    let call: Vec<String> = args.iter().map(i128::to_string).collect();
    let src = format!(
        "{}  example probe:\n    {name}({})\n",
        include_str!("fixtures/wxd_build.warrant").replace("\r\n", "\n"),
        call.join(", ")
    );
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_document(&layout, &doc, ParserLimits::default()).expect("parse");
    let Some(Declaration::Example(probe)) = file.declarations.last() else {
        panic!("the probe is last");
    };
    let mut evaluator = Evaluator::new(&file, CodegenLimits::default());
    match evaluator.eval(&probe.body, &Default::default()) {
        Ok(v) => Ok((
            value(v),
            (
                evaluator.work_used() as u64,
                u128::from(evaluator.data_used()),
            ),
        )),
        Err(e) => {
            assert_eq!(e.code, DiagnosticCode::W0703, "{name}{args:?}: {e:?}");
            Err(e.kind)
        }
    }
}

/// `name(args)` as the generated harness answers it, under one meter.
fn generated(name: &str, args: &[i128]) -> Outcome {
    let meter = Meter::new();
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        harness::run(&meter, name, args)
    })) {
        Ok(v) => Ok((v, meter.used())),
        Err(payload) => {
            let ModelBudgetExhausted(kind) = *payload
                .downcast::<ModelBudgetExhausted>()
                .unwrap_or_else(|_| panic!("{name}{args:?}: not a budget refusal"));
            Err(match kind {
                Exhausted::Work => CodegenErrorKind::WorkBudgetExceeded,
                Exhausted::Depth | Exhausted::ValueDepth => {
                    CodegenErrorKind::RecursionDepthExceeded
                }
                Exhausted::SequenceTooLong => CodegenErrorKind::SequenceTooLong,
                Exhausted::Data => CodegenErrorKind::DataBudgetExceeded,
                Exhausted::ReadCopy => {
                    CodegenErrorKind::EvaluationError("read-copy budget exceeded".into())
                }
            })
        }
    }
}

/// Same verdict, same refusal, same value, same charges.
fn agree(name: &str, args: &[i128]) -> Outcome {
    let want = ground(name, args);
    let got = generated(name, args);
    // Not `assert_eq!`: a failure must not print megabytes of values.
    assert!(
        got == want,
        "{name}{args:?}: ground {}, generated {}",
        short(&want),
        short(&got)
    );
    want
}

fn short(o: &Outcome) -> String {
    match o {
        Ok((_, used)) => format!("accepts (work, data) = {used:?}"),
        Err(kind) => format!("refuses: {kind:?}"),
    }
}

/// The largest `x` in `lo..=hi` whose call is accepted (acceptance is monotone
/// in `x`), with agreement checked at every probe, at `x` and at `x + 1`.
fn boundary(
    name: &str,
    args: impl Fn(i128) -> Vec<i128>,
    lo: i128,
    hi: i128,
) -> (i128, Outcome, Refusal) {
    let (mut lo, mut hi) = (lo, hi);
    assert!(agree(name, &args(lo)).is_ok(), "{name}: low end");
    assert!(agree(name, &args(hi)).is_err(), "{name}: high end");
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if agree(name, &args(mid)).is_ok() {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let at = agree(name, &args(lo));
    let over = agree(name, &args(hi)).expect_err("one over is refused");
    (lo, at, over)
}

#[test]
fn generated_and_ground_models_agree() {
    for n in [-3i128, 0, 1, 2, 255, 16384, 65536] {
        assert!(agree("letters", &[n]).is_ok(), "n = {n}");
    }
    let (label, _) = agree("label_at_the_limit", &[]).expect("within budget");
    assert!(label == V::Bytes(vec![b'A'; 16384]));
    agree("pairs", &[3]).expect("within budget");
}

/// The nestings the per-call checks admitted and the ground evaluator refused.
#[test]
fn a_nesting_ground_refuses_is_refused_by_the_generated_meter() {
    for (name, args) in [
        ("r2", &[65536, 31][..]),
        ("r2", &[65536, 1023]),
        ("bs", &[65536, 1023]),
        ("r3", &[65536, 31, 2]),
        ("r3", &[1000, 1000, 1000]),
    ] {
        assert!(agree(name, args).is_err(), "{name}{args:?}");
    }
    assert_eq!(
        agree("letters", &[65537]).map(|_| ()),
        Err(CodegenErrorKind::SequenceTooLong)
    );
    assert!(agree("letters", &[i128::from(u64::MAX)]).is_err());
}

#[test]
fn every_budget_agrees_at_the_boundary_and_one_over() {
    // Elements in one sequence: 65,536.
    let (n, _, why) = boundary("r1", |x| vec![x], 0, 70_000);
    assert_eq!((n, why), (65_536, CodegenErrorKind::SequenceTooLong));

    // Work: exactly 1,000,000 units is accepted, one more is not.
    let (_, at, why) = boundary("spins", |s| vec![s], 0, 65_536);
    assert_eq!(at.expect("accepted").1 .0, 1_000_000);
    assert_eq!(why, CodegenErrorKind::WorkBudgetExceeded);

    // Data: exactly 64 MiB.  `hoard` costs 33n + 2k(32 + n) + 35r + 128 bytes,
    // so pick n and r that reach the limit to the byte.
    let k = 495i128;
    let budget = i128::from(64 * 1024 * 1024);
    let (n, r) = (0..2000)
        .map(|d| 65_000 - d)
        .find_map(|n| {
            let rest = budget - 128 - 33 * n - 2 * k * (32 + n);
            (rest % 35 == 0 && (0..65_536).contains(&(rest / 35))).then_some((n, rest / 35))
        })
        .expect("a solution exists");
    let (_, used) = agree("hoard", &[n, k, r]).expect("exactly at the data budget");
    assert_eq!(used.1, 64 * 1024 * 1024);
    assert_eq!(
        agree("hoard", &[n, k, r + 1]).map(|_| ()),
        Err(CodegenErrorKind::DataBudgetExceeded)
    );

    // Copies made by reading a binder: the ground evaluator's host bound.
    let (_, _, why) = boundary("reads", |x| vec![x], 0, 65_536);
    assert_eq!(
        why,
        CodegenErrorKind::EvaluationError("read-copy budget exceeded".into())
    );

    // The copy `fixed<N>` makes of a matching operand, at the same bound.  The
    // boundary sits closer than one operand, so a harness that did not charge
    // that copy would accept one over.
    let (n, _, _) = boundary("fixed_at", |n| vec![n, 0], 0, 65_536);
    let (_, _, why) = boundary("fixed_at", |s| vec![n, s], 0, 8_192);
    assert_eq!(
        why,
        CodegenErrorKind::EvaluationError("read-copy budget exceeded".into())
    );

    // Leaves of one tuple.
    let (n, _, why) = boundary("leafy", |x| vec![x], 0, 65_536);
    assert_eq!((n, why), (65_533, CodegenErrorKind::WorkBudgetExceeded));
}

#[test]
fn depth_64_is_accepted_and_65_refused_through_calls_and_groups() {
    assert!(agree("hop1", &[]).is_ok());
    assert_eq!(
        agree("over1", &[]).map(|_| ()),
        Err(CodegenErrorKind::RecursionDepthExceeded)
    );
}

/// The shapes and the number of integer arguments of each.
const SHAPES: [(&str, usize); 13] = [
    ("fixed_of", 2),
    ("r2", 2),
    ("r3", 3),
    ("bs", 2),
    ("chain", 7),
    ("boxes", 2),
    ("trees", 2),
    ("errors", 1),
    ("options", 2),
    ("fields", 1),
    ("reads", 1),
    ("leafy", 1),
    ("letters", 1),
];

#[test]
fn random_nestings_agree() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (accepted, refused) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let gen = |rng: &mut SplitMix64| {
        let (name, arity) = SHAPES[bounded_u64(rng, SHAPES.len() as u64) as usize];
        let args: Vec<i128> = (0..arity)
            .map(|i| {
                // `chain`: odd positions are opcodes.
                if name == "chain" && i % 2 == 1 {
                    return gen_bounded_int(rng, 0, 8);
                }
                match bounded_u64(rng, 8) {
                    0 => gen_bounded_int(rng, -2, 2),
                    1 | 2 => gen_bounded_int(rng, 3, 40),
                    3 | 4 => gen_bounded_int(rng, 100, 1100),
                    5 => gen_bounded_int(rng, 16_000, 33_000),
                    6 => gen_bounded_int(rng, 65_530, 65_538),
                    _ => gen_bounded_int(rng, 3, 8),
                }
            })
            .collect();
        Ok((name, args))
    };
    let options = PbtOptions {
        num_tests: 800,
        ..PbtOptions::default()
    };
    let verdict = check_property(
        0x5eed,
        &options,
        gen,
        |(name, args): &(&str, Vec<i128>)| {
            match agree(name, args) {
                Ok(_) => accepted.fetch_add(1, Ordering::Relaxed),
                Err(_) => refused.fetch_add(1, Ordering::Relaxed),
            };
            true
        },
        |case, _| (case, 0),
    );
    assert!(matches!(verdict, Verdict::Pass), "{verdict:?}");
    // Both sides of the budgets were really drawn.
    let (a, r) = (accepted.into_inner(), refused.into_inner());
    assert!(a >= 100 && r >= 100, "accepted {a}, refused {r}");
}

#[test]
fn replicate_and_to_bytes_properties() {
    // Deterministic pseudo-random (element, count) pairs.
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    for _ in 0..200 {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let byte = (state >> 56) as u8;
        let n = ((state >> 20) % 600) as i128 - 50;
        let x = V::Fixed(F::U8, i128::from(byte));
        let count = n.max(0) as usize;
        let list = V::seq_replicate(&x, &V::Int(n));
        assert_eq!(list, V::List(vec![x; count]));
        assert_eq!(V::seq_to_bytes(&list), V::Bytes(vec![byte; count]));
    }
}

fn refused(f: impl FnOnce() -> V + std::panic::UnwindSafe) -> bool {
    std::panic::catch_unwind(f).is_err()
}

#[test]
fn to_bytes_refuses_anything_but_a_list_of_u8() {
    assert!(refused(|| V::seq_to_bytes(&V::List(vec![V::Int(65)]))));
    assert!(refused(|| V::seq_to_bytes(&V::Bytes(vec![65]))));
    // An out-of-range element is refused, never truncated (300 is not 44).
    for bad in [256i128, 300, -1] {
        let list = V::List(vec![V::Fixed(F::U8, bad)]);
        assert!(refused(move || V::seq_to_bytes(&list)), "{bad}");
    }
}

#[test]
fn the_honest_subject_passes_and_the_fault_is_caught() {
    use coding_adventures_test_bootstrap::run::Options;
    let suite = harness::build_suite(harness::Fault::None);
    let mut tap = Vec::new();
    let (_summary, outcomes) = suite
        .run_recorded(&Options::default(), &mut tap)
        .expect("run");
    assert!(outcomes.iter().any(|o| o.id.contains("/negctl/")));
    // A negative control passes when its injected fault is detected.
    for o in &outcomes {
        assert!(o.passed(), "failed: {}", o.id);
    }
}
