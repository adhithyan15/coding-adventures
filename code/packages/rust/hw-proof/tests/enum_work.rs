//! The enumeration work budget (`limits::MAX_ENUM_WORK`), from a security review.
//!
//! `enum_bits` bounds the number of AIG input bits, not the time: 30 bits are 2^24 64-lane
//! words, and each word evaluates the whole AIG. So a block can be within `enum_bits` and
//! still cost hours to enumerate. The budget is words * (AND nodes + port bits + 1):
//!
//! ```text
//!   ripple adder   AIG input bits   words     work          enumerated?
//!   12-bit         25               2^19      ~ 10^8        yes
//!   14-bit         29               2^23      ~ 1.7 * 10^9  no: over 2^30, SAT path only
//! ```
//!
//! Over the budget, `prove` behaves exactly as above `enum_bits`: the SAT miter still runs (no
//! calibration by enumeration), and a claim that only enumeration can compare is refused
//! (`HW10`). Calling `enumerate` directly is refused too (`HW01`), the second line of defence.

mod common;
use common::*;
use hnl_aig::import;
use hw_proof::enumerate::enum_work;
use hw_proof::limits::{MAX_ENUM_BITS, MAX_ENUM_WORK};
use hw_proof::{Claim, Code, Limits};

fn adder_claim(spec: &AdderSpec) -> Claim<'_> {
    Claim::comb("gate/t/adder", "adder spec v1", spec)
}

#[test]
fn the_work_formula_counts_words_ands_and_port_bits() {
    let cut = import(&adder(4)).expect("imports");
    let n = cut.i.len() + cut.s.len();
    assert_eq!(n, 9);
    let port_bits: usize = cut
        .input_ports
        .iter()
        .chain(&cut.output_ports)
        .map(|p| p.bits.width())
        .sum();
    let want = (1u64 << 9).div_ceil(64) * (cut.aig.num_ands() as u64 + port_bits as u64 + 1);
    assert_eq!(enum_work(&cut), want);
}

#[test]
fn a_12_bit_adder_fits_the_budget_and_a_14_bit_one_does_not() {
    let small = import(&adder(12)).expect("imports");
    let big = import(&adder(14)).expect("imports");
    assert_eq!(small.i.len() + small.s.len(), 25);
    assert_eq!(big.i.len() + big.s.len(), 29);
    assert!(
        29 <= MAX_ENUM_BITS as usize,
        "within enum_bits: only the work budget refuses it"
    );
    assert!(enum_work(&small) <= MAX_ENUM_WORK, "{}", enum_work(&small));
    assert!(enum_work(&big) > MAX_ENUM_WORK, "{}", enum_work(&big));
}

#[test]
fn over_the_budget_prove_uses_the_sat_path_only() {
    let spec = AdderSpec { w: 14, bug: false };
    let r = prove(&adder_claim(&spec), &adder(14), &Limits::default()).expect("SAT proves it");
    assert!(r.calibration.is_none(), "not enumerated");
    assert_eq!(r.rows.len(), 1, "the miter row");
}

#[test]
fn within_the_budget_prove_still_enumerates() {
    let spec = AdderSpec { w: 12, bug: false };
    let r = prove(&adder_claim(&spec), &adder(12), &Limits::default()).expect("proves");
    assert_eq!(r.calibration.expect("enumerated").cases, 1 << 25);
}

#[test]
fn over_the_budget_a_claim_that_needs_enumeration_is_refused() {
    let spec = AdderSpec { w: 14, bug: false };
    let claim = adder_claim(&spec).with_native(adder_native(14));
    let err = prove(&claim, &adder(14), &Limits::default()).unwrap_err();
    assert_eq!(err.code(), Some(Code::Hw10));
    assert!(err.to_string().contains("enumeration work"), "{err}");
}

#[test]
fn enumerate_itself_refuses_over_the_budget() {
    let spec = AdderSpec { w: 14, bug: false };
    let cut = import(&adder(14)).expect("imports");
    let err = enumerate(&adder_claim(&spec), &cut, MAX_ENUM_BITS, None, None).unwrap_err();
    assert_eq!(err.code(), Some(Code::Hw01));
    assert!(err.to_string().contains("work limit"), "{err}");
}
