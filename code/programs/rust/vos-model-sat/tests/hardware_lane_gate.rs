//! VER04w section 9.3: `vos-model-sat` reads Warrant source through the ordinary entry
//! points of `warrant-grammar` (`oracle.rs`: `parse_document`, `check_warrant`,
//! `Evaluator::new`), so it refuses a `profile hardware` document with the lane
//! diagnostic W0809, reported as its existing load error.  Its wildcard
//! `_ => EvalValue::U8(bits as u8)` in `binder_value` is reachable only for a document
//! the gate has already let through, which a hardware document never is.
//!
//! The fixture is the one shared document every lane test uses
//! (`code/specs/fixtures/warrant-profile-hardware-v1/lane-refusal.warrant`).

use vos_model_sat::oracle::{claims_of, run_document, with_file};

const LANE_REFUSAL: &str =
    include_str!("../../../../specs/fixtures/warrant-profile-hardware-v1/lane-refusal.warrant");

const W0809: &str = "W0809 unsupported in this lane: this document uses the `hardware` profile, \
                     which only the Rust lane implements (lane: rust-parse)";

#[test]
fn with_file_refuses_a_hardware_document() {
    let e = with_file(LANE_REFUSAL, |_| ()).unwrap_err();
    assert_eq!(e, W0809);
}

#[test]
fn run_document_and_claims_of_refuse_it_too() {
    assert_eq!(run_document(LANE_REFUSAL, &[], &[]).unwrap_err(), W0809);
    assert_eq!(claims_of(LANE_REFUSAL).unwrap_err(), W0809);
}

#[test]
fn the_same_text_without_the_profile_is_untouched() {
    let src = LANE_REFUSAL.replace(" profile hardware", "");
    assert!(with_file(&src, |_| ()).is_ok());
}
