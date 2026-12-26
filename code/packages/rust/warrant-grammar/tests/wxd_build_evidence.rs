//! WX-D1 `replicate`/`to_bytes`, tested by *running* what the generator emits
//! (`tests/generated/wxd_build_evidence.rs`): the suites against an honest
//! subject, agreement with the ground evaluator, properties and the refusals.

use coding_adventures_warrant_grammar::codegen::{CodegenLimits, EvalValue, Evaluator};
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

    pub fn letters(n: i128) -> V {
        model_letters(V::Int(n))
    }
    pub fn pairs(n: i128) -> V {
        model_pairs(V::Int(n))
    }
    pub fn label_at_the_limit() -> V {
        model_label_at_the_limit()
    }
}

use harness::{F, V};

/// The ground evaluator's answer for `expr`, read against the same fixture.
fn ground(expr: &str) -> Option<EvalValue> {
    let src = format!(
        "{}  example probe:\n    {expr}\n",
        include_str!("fixtures/wxd_build.warrant").replace("\r\n", "\n")
    );
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_document(&layout, &doc, ParserLimits::default()).expect("parse");
    let Some(Declaration::Example(probe)) = file.declarations.last() else {
        panic!("the probe is last");
    };
    Evaluator::new(&file, CodegenLimits::default())
        .eval(&probe.body, &Default::default())
        .ok()
}

fn refused(f: impl FnOnce() -> V + std::panic::UnwindSafe) -> bool {
    std::panic::catch_unwind(f).is_err()
}

#[test]
fn generated_and_ground_models_agree() {
    for n in [-3i128, 0, 1, 2, 255, 16384, 65536] {
        let Some(EvalValue::Bytes(want)) = ground(&format!("letters({n})")) else {
            panic!("letters({n})");
        };
        assert_eq!(harness::letters(n), V::Bytes(want), "n = {n}");
    }
    let V::Bytes(label) = harness::label_at_the_limit() else {
        panic!("bytes");
    };
    assert_eq!(label, vec![b'A'; 16384]);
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

#[test]
fn the_budgets_refuse_where_the_ground_evaluator_refuses() {
    // The element cap.
    assert!(ground("letters(65537)").is_none());
    assert!(refused(|| harness::letters(65537)));
    assert!(refused(|| harness::letters(i128::MAX)));
    // The data budget: 65,536 bytes of payload fit 1,023 times, not 1,024.
    let big = V::Bytes(vec![0; 65536]);
    assert!(!refused({
        let big = big.clone();
        move || V::seq_replicate(&big, &V::Int(1023))
    }));
    assert!(refused(move || V::seq_replicate(&big, &V::Int(1024))));
    // Composite elements are charged their payload.
    assert!(!refused(|| harness::pairs(3)));
}

#[test]
fn to_bytes_refuses_anything_but_a_list_of_u8() {
    assert!(refused(|| V::seq_to_bytes(&V::List(vec![V::Int(65)]))));
    assert!(refused(|| V::seq_to_bytes(&V::Bytes(vec![65]))));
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
