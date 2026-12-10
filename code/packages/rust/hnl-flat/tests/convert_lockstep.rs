//! Spec 5.3: the conversions preserve behaviour, checked by lock-step
//! simulation of two independent implementations of the cycle semantics of
//! spec 1.5: this crate's `Machine`, and `hardware-vm`'s `HnlSimulator`.
//!
//! ```text
//!   nl --from_netlist--> flat                 (a)  sim(nl)  ==  Machine(flat)
//!   flat --to_netlist--> nl2                  (b)  sim(nl2) ==  Machine(flat)
//!   nl2 --from_netlist--> flat2               (c)  sim(nl2) ==  Machine(flat2)
//!                                             (d)  Machine(flat) == Machine(flat2)
//! ```
//!
//! (a) is "from_netlist preserves behaviour", (b) is `to_netlist ∘
//! from_netlist`, (c) and (d) are `from_netlist ∘ to_netlist`. Inputs are
//! random every cycle (reset-like ports are asserted one cycle in six), and
//! outputs are compared before and after every rising edge.
#![cfg(feature = "hnl")]

mod common;
mod hnl_common;

use gate_netlist_format::Netlist;
use hnl_common::*;
use hnl_flat::{from_netlist, to_netlist};

const CYCLES: usize = 1500;
const SEEDS: [u64; 3] = [1, 2, 3];

fn check_all_properties(name: &str, nl: &Netlist) {
    let flat = from_netlist(nl).unwrap_or_else(|e| panic!("{name}: {e}"));
    let nl2 = to_netlist(&flat).unwrap_or_else(|e| panic!("{name}: {e}"));
    let flat2 = from_netlist(&nl2).unwrap_or_else(|e| panic!("{name}: {e}"));
    for seed in SEEDS {
        lockstep(nl, &flat, seed, CYCLES); // (a)
        lockstep(&nl2, &flat, seed, CYCLES); // (b)
        lockstep(&nl2, &flat2, seed, CYCLES); // (c)
        machines_agree(&flat, &flat2, seed, CYCLES); // (d)
    }
}

#[test]
fn the_spec_counter() {
    check_all_properties("counter2", &spec_counter_hnl());
}

#[test]
fn a_four_bit_counter_with_load_and_enable() {
    check_all_properties("counter4", &designs::counter());
}

#[test]
fn a_hierarchy_with_several_instances_of_one_submodule() {
    let nl = designs::hierarchy();
    assert!(nl.modules.len() >= 3, "the design really is hierarchical");
    check_all_properties("hier", &nl);
}

#[test]
fn a_register_file() {
    check_all_properties("rf", &designs::register_file());
}

#[test]
fn constants_buf_chains_and_outputs_that_read_constants_and_inputs() {
    check_all_properties("consts", &designs::constants_and_bufs());
}

#[test]
fn flops_with_r_and_s_of_every_kind_including_derived_resets() {
    check_all_properties("rs", &rs_flops_hnl());
}

#[test]
fn a_clock_that_shares_an_input_port_with_data() {
    check_all_properties("bus_clk", &clock_in_a_bus_hnl());
}

#[test]
fn the_lockstep_harness_can_fail() {
    // A mutation the harness must notice: flip one cell kind in the value
    // and the simulators disagree. (Guards against a vacuous comparison.)
    let nl = designs::counter();
    let mut flat = from_netlist(&nl).unwrap();
    let j = flat
        .cells
        .iter()
        .position(|c| c.kind == hnl_flat::CellKind::Xor2)
        .expect("the counter has an XOR");
    flat.cells[j].kind = hnl_flat::CellKind::Xnor2;
    let r = std::panic::catch_unwind(|| lockstep(&nl, &flat, 1, 200));
    assert!(r.is_err(), "a changed circuit must be caught");
}
