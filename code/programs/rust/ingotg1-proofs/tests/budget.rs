//! P7: the shader budget. B1 on the specification and on the chip's counter, B2, and the controls:
//! a group that wraps at 15 slots and a line counter that wraps early or late.

mod common;

use common::{blocks, rejected, replays};
use hw_proof::{prove, Claim};
use ingotg1_proofs::budget::{
    b1_holds, b2_holds, budget_cut, budget_native, h_next_model, BudgetSpec, BUDGET_ID, H_BITS,
};
use ingotg1_proofs::limits;
use ingotg1_proofs::sabotage::{top_flat_with, top_plan_netlist, NiFault, TopPlan};

#[test]
fn b1_and_b2_hold() {
    assert!(b1_holds());
    assert!(b2_holds());
    // 800 = 50 x 16, and an unreachable h goes to 0.
    assert_eq!(800, 50 * 16);
    assert_eq!(h_next_model(799), 0);
    assert_eq!(h_next_model(800), 0);
    assert_eq!(h_next_model(1023), 0);
    assert_eq!(h_next_model(14), 15);
}

#[test]
fn the_budget_cut_is_the_real_chips_counter_and_has_ten_free_bits() {
    let c = &blocks().budget;
    assert!(c.net.flops.is_empty());
    assert_eq!(c.net.input_bits(), H_BITS as u64);
    assert_eq!(c.net.outputs.len(), 4);
}

#[test]
fn the_budget_claim_passes_on_the_real_chip_with_both_rows() {
    let net = &blocks().budget.net;
    let spec = BudgetSpec::new(net).unwrap();
    let claim = Claim::comb(BUDGET_ID, "t", &spec).with_native(budget_native(&spec));
    let r = prove(&claim, net, &limits()).expect("passes");
    assert_eq!(
        r.rows.len(),
        2,
        "the miter and the full enumeration of 1024 h"
    );
    assert_eq!(r.calibration.map(|c| c.cases), Some(1 << H_BITS));
}

/// The spec's own control: the group wraps at 15 slots (nibble 14 is followed by nibble 0, and
/// the upper bits do not advance), so slot 15 comes early on the next group.
#[test]
fn a_group_that_wraps_at_15_is_rejected_and_replays() {
    let bad = top_flat_with(NiFault::GroupWrapsAt15).unwrap();
    let cut = budget_cut(&bad).unwrap();
    let spec = BudgetSpec::new(&cut.net).unwrap();
    let claim = Claim::comb(BUDGET_ID, "t", &spec).with_native(budget_native(&spec));
    let c = rejected(&claim, &cut.net);
    replays(&cut.net, &blocks().budget.net, &c);
}

/// A line counter that wraps at 798 or at 800 changes where the group boundary falls.
#[test]
fn a_line_counter_that_wraps_early_or_late_is_rejected_and_replays() {
    for back in [46usize, 49] {
        let mut plan = TopPlan::real();
        plan.brick.h.back = back;
        let bad = hnl_flat::from_netlist(&top_plan_netlist(&plan).unwrap()).unwrap();
        let cut = budget_cut(&bad).unwrap();
        let spec = BudgetSpec::new(&cut.net).unwrap();
        let claim = Claim::comb(BUDGET_ID, "t", &spec);
        let c = rejected(&claim, &cut.net);
        replays(&cut.net, &blocks().budget.net, &c);
    }
}

#[test]
fn a_chip_whose_rom_address_pins_are_not_the_counter_is_refused() {
    use ingotg1_proofs::cutnet::output_bits;
    let mut bad = blocks().top.clone();
    let uio = output_bits(&bad, "uio_out").unwrap();
    let port = bad
        .outputs
        .iter_mut()
        .find(|p| p.name == "uio_out")
        .unwrap();
    port.bits[0] = uio[1];
    let e = budget_cut(&bad).unwrap_err();
    assert!(e.contains("uio_out[3:0]"), "{e}");
}

/// The budget cut indexes `uio_out[4:0]`: a chip with a narrower `uio_out` is an error, not a panic.
#[test]
fn a_chip_with_a_narrow_uio_out_is_an_error_not_a_panic() {
    let mut bad = blocks().top.clone();
    for p in bad.outputs.iter_mut().filter(|p| p.name == "uio_out") {
        p.bits.truncate(4);
    }
    let e = budget_cut(&bad).unwrap_err();
    assert!(e.contains("uio_out has 4 bits"), "{e}");
}
