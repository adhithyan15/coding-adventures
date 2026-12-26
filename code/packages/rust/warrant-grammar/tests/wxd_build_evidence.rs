//! WX-D1 `replicate`/`to_bytes`, tested by *running* what the generator emits
//! (`tests/generated/wxd_build_evidence.rs`): the suites against an honest
//! subject, agreement with the ground evaluator, properties and the refusals.

use coding_adventures_warrant_grammar::codegen::{
    CodegenLimits, DiagnosticCode, EvalValue, Evaluator,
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
fn ground(expr: &str) -> Result<EvalValue, DiagnosticCode> {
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
        .map_err(|e| e.code)
}

fn refused(f: impl FnOnce() -> V + std::panic::UnwindSafe) -> bool {
    std::panic::catch_unwind(f).is_err()
}

#[test]
fn generated_and_ground_models_agree() {
    for n in [-3i128, 0, 1, 2, 255, 16384, 65536] {
        let Ok(EvalValue::Bytes(want)) = ground(&format!("letters({n})")) else {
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
fn each_call_is_bounded_but_nesting_is_weaker_than_ground_until_s2b() {
    // The element cap: both refuse.
    assert_eq!(ground("letters(65537)"), Err(DiagnosticCode::W0703));
    assert!(refused(|| harness::letters(65537)));
    assert!(refused(|| harness::letters(i128::MAX)));
    // One call's data budget: 65,536 bytes of payload fit 1,023 times, not
    // 1,024.
    let big = V::Bytes(vec![0; 65536]);
    assert!(refused({
        let big = big.clone();
        move || V::seq_replicate(&big, &V::Int(1024))
    }));
    // THE KNOWN GAP (VER04k 4.13 item 9, slice S2b).  The ground evaluator
    // meters the whole evaluation, so what the inner value cost counts against
    // the outer call.  Generated code has no cumulative meter yet and checks
    // each call alone, so it admits both of these.  When S2b lands, these two
    // generated assertions must flip to `refused`.
    assert_eq!(
        ground("replicate(letters(65536), 1023)"),
        Err(DiagnosticCode::W0703)
    );
    assert!(!refused(move || V::seq_replicate(&big, &V::Int(1023))));
    assert_eq!(
        ground("replicate(replicate(7u8, 65536), 31)"),
        Err(DiagnosticCode::W0703)
    );
    assert!(!refused(|| {
        let inner = V::seq_replicate(&V::Fixed(F::U8, 7), &V::Int(65536));
        V::seq_replicate(&inner, &V::Int(31))
    }));
    // Composite elements are charged their payload.
    assert!(!refused(|| harness::pairs(3)));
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
