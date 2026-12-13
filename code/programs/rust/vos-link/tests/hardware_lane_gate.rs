//! VER04w section 9.3: `vos-link` reads Warrant source through the ordinary entry
//! points of `warrant-grammar` (`parse_document`, `check_warrant`, `Evaluator::new`)
//! and so must refuse a `profile hardware` document, with the lane diagnostic W0809,
//! as one of its existing load errors.  The hardware profile has one reader, the
//! explicit `_hardware` entries, and this tool is not among them.
//!
//! The fixture is the one shared document every lane test uses
//! (`code/specs/fixtures/warrant-profile-hardware-v1/lane-refusal.warrant`).

use vos_link::contract_check::{run_lemma, Run};

const LANE_REFUSAL: &str =
    include_str!("../../../../specs/fixtures/warrant-profile-hardware-v1/lane-refusal.warrant");

const W0809: &str = "W0809 unsupported in this lane: this document uses the `hardware` profile, \
                     which only the Rust lane implements (lane: rust-parse)";

#[test]
fn a_hardware_document_is_a_load_error_not_a_lemma_run() {
    // `run_lemma` is the one place the tool turns a document into an evaluation; its
    // existing "the document does not parse" error is where the refusal surfaces.
    let Run::Broke(message) = run_lemma(LANE_REFUSAL, "any_lemma") else {
        panic!("a hardware document must not run");
    };
    assert_eq!(message, format!("the document does not parse: {W0809}"));
}

#[test]
fn the_refusal_does_not_depend_on_the_body() {
    // The gate reads the header, so a broken or hostile body gets the same answer.
    let src = "warrant m v1 profile hardware\n  claim c:\n    forall (\n";
    let Run::Broke(message) = run_lemma(src, "c") else {
        panic!("refused");
    };
    assert!(message.contains(W0809), "{message}");
}

#[test]
fn the_same_text_without_the_profile_is_untouched() {
    // Control: dropping the clause gives an ordinary, runnable document, so the refusal
    // above is the profile's doing and not the boilerplate's.
    let src = "warrant m v1\n  claim c:\n    forall a: Bool. a == a\n";
    assert!(matches!(run_lemma(src, "c"), Run::Done(_)));
}
