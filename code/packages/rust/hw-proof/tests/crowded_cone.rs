//! # A crowded cone must not crowd out the flop edits
//!
//! A reset obligation on `DFF_R` flops has one kind of control that can work: an edit to a flop
//! (or to the whole reset network). A cell edit in the `D` logic cannot change the verdict,
//! because with `rst = 1` the reset pin overrides `D`. The candidate list is capped at
//! `max_candidates` (256) and lists the cell edits first, so on a design whose cone holds many
//! cells, the flop edits used to be cut off the end. The run then failed with `HW06` ("no
//! control"), although the design was fine. The real case was Ingot-4's 16 x 4 register file:
//! 64 flops behind hundreds of cells.
//!
//! ```text
//!   before:  [ cell edits ............................. | flop edits ]  truncate(256)
//!                                                     ^ cut here: no flop edit survives
//!   after:   [ cell edits (256 - f) .......... | flop edits (f) ]       every flop edit kept
//! ```
//!
//! The design below is the smallest thing with the same shape: `N` `DFF_R` flops, each fed by
//! two cells, so the cone holds about `5 * 2 * N` cell edits, well over 256.

mod common;
use common::*;
use hnl_builder::NetlistBuilder;
use hnl_flat::FlatNetlist;
use hw_proof::mutate::{catalogue_in, catalogue_in_reserving, cone_of_flops};
use hw_proof::{Claim, Limits, Mutation};

/// The number of flops: enough that the cell edits alone exceed 256.
const N: usize = 40;

/// `N` `DFF_R` flops in a ring: `q_i' = (x_i XOR q_(i-1)) AND en`, all reset to 0 by `rst`.
/// Ports: `clk`, `rst`, `en`, `x[N]`; output `q[N]`.
fn crowded() -> FlatNetlist {
    let mut b = NetlistBuilder::new("crowded");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let en = b.input_bit("en");
    let x = b.input("x", N);
    let q: Vec<_> = (0..N).map(|i| b.wire(&format!("q{i}"))).collect();
    for i in 0..N {
        let prev = q[(i + N - 1) % N];
        let t = b.xor(x[i], prev);
        let d = b.and(t, en);
        b.dff_r_into(d, clk, rst, q[i]);
    }
    for (i, s) in q.iter().enumerate() {
        b.output_sig(&format!("q{i}"), *s);
    }
    flat(b.finish().expect("crowded builds"))
}

#[test]
fn the_flop_edits_keep_their_slots_when_the_cell_edits_alone_fill_the_cap() {
    let net = crowded();
    let all = vec![true; net.flops.len()];
    let (cells, flops) = cone_of_flops(&net, &all);
    // The cell edits by themselves are over the cap: this is the crowded case.
    let unlimited = catalogue_in(&net, &cells, &flops, usize::MAX);
    let cell_edits = unlimited
        .iter()
        .filter(|m| !matches!(m, Mutation::FlopSibling { .. }))
        .count();
    assert!(
        cell_edits > 256,
        "only {cell_edits} cell edits: not crowded"
    );

    let capped = catalogue_in_reserving(&net, &cells, &flops, 256);
    assert_eq!(capped.len(), 256);
    let flop_edits: Vec<usize> = capped
        .iter()
        .filter_map(|m| match m {
            Mutation::FlopSibling { flop } => Some(*flop),
            _ => None,
        })
        .collect();
    assert_eq!(
        flop_edits,
        (0..N).collect::<Vec<_>>(),
        "every flop edit is offered, in flop order"
    );
    // Still the fixed order: all the cell edits, then the flop edits, and the cell edits are
    // a prefix of the unlimited list.
    assert_eq!(&capped[..256 - N], &unlimited[..256 - N]);
    assert!(capped[256 - N..]
        .iter()
        .all(|m| matches!(m, Mutation::FlopSibling { .. })));
}

#[test]
fn the_reservation_is_at_most_half_so_the_cell_edits_keep_the_other_half() {
    let net = crowded();
    let all = vec![true; net.flops.len()];
    let (cells, flops) = cone_of_flops(&net, &all);
    // 40 flops, a cap of 10: 5 slots for flop edits, 5 for cell edits.
    let capped = catalogue_in_reserving(&net, &cells, &flops, 10);
    let n_flop = capped
        .iter()
        .filter(|m| matches!(m, Mutation::FlopSibling { .. }))
        .count();
    assert_eq!((capped.len(), n_flop), (10, 5));
    assert!(capped[..5]
        .iter()
        .all(|m| !matches!(m, Mutation::FlopSibling { .. })));
    // An odd cap rounds the reservation down: the cell edits get the larger half.
    let capped = catalogue_in_reserving(&net, &cells, &flops, 7);
    assert_eq!(capped.len(), 7);
    assert_eq!(
        capped
            .iter()
            .filter(|m| matches!(m, Mutation::FlopSibling { .. }))
            .count(),
        3
    );
    assert!(catalogue_in_reserving(&net, &cells, &flops, 0).is_empty());
    assert!(catalogue_in_reserving(&net, &cells, &flops, 1)
        .iter()
        .all(|m| !matches!(m, Mutation::FlopSibling { .. })));
}

#[test]
fn the_plain_order_is_kept_for_step_obligations() {
    // `catalogue_in` (comb, step and invariant-step obligations) reserves nothing: on a crowded
    // cone the cap is all cell edits, as before.
    let net = crowded();
    let all = vec![true; net.flops.len()];
    let (cells, flops) = cone_of_flops(&net, &all);
    let plain = catalogue_in(&net, &cells, &flops, 256);
    assert_eq!(plain.len(), 256);
    assert!(plain
        .iter()
        .all(|m| !matches!(m, Mutation::FlopSibling { .. })));
    // A list strictly under the cap is the same with or without the reservation.
    let unlimited = catalogue_in(&net, &cells, &flops, usize::MAX);
    let m = unlimited.len() + 1;
    assert_eq!(catalogue_in_reserving(&net, &cells, &flops, m), unlimited);
}

#[test]
fn a_reset_claim_on_a_crowded_cone_finds_its_control() {
    let net = crowded();
    let rst = RstInput;
    let init = vec![false; net.flops.len()];
    let claim = Claim::reset("gate/t/crowded/reset", "crowded reset", &rst, &init);
    // Before the reserved slots this was HW06: none of the 256 candidates was a flop edit.
    let r = prove(&claim, &net, &Limits::default()).expect("the reset claim holds");
    assert_eq!(r.rows.len(), 1);
    let ev = &r.uncommitted.rows[0];
    let line = r.rows[0].render().unwrap();
    assert!(
        ev.control.contains("FlopSibling") || ev.control.contains("reset"),
        "the control is a flop or reset-network edit: {} / {line}",
        ev.control
    );
    // Every cell edit before it stayed UNSAT: they cannot break a reset that overrides D.
    assert!(ev.survivors.iter().all(|s| !s.contains("FlopSibling")));
}
