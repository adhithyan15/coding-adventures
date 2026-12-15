//! The README feedback example with the real incrementer brick: a 4-bit
//! counter whose next-state logic is `hnl_bricks_comb::incrementer`, closed
//! through pre-allocated flip-flop outputs.  This is the datapath-using form of
//! `hnl-builder`'s `feedback_via_preallocated_q` test (ING05 slice K2); that
//! test now writes the same ripple out of plain gates.

use hardware_vm::hnl::HnlSimulator;
use hnl_bricks_comb::incrementer;
use hnl_builder::NetlistBuilder;

#[test]
fn feedback_via_preallocated_q() {
    // 4-bit counter in ~10 lines.
    let mut b = NetlistBuilder::new("counter4");
    let clk = b.input("clk", 1)[0];
    let rst = b.input("rst", 1)[0];
    let q = b.wires("q", 4);
    let one = b.konst(true);
    let (d, _) = incrementer(&mut b, &q, one);
    b.dff_r_bus_into(&d, clk, rst, &q);
    b.output_bus("q", &q);
    let nl = b.finish().unwrap();
    assert!(nl.validate().ok());
    let mut s = HnlSimulator::new(&nl).unwrap();
    for i in 1..=20u64 {
        s.tick("clk").unwrap();
        assert_eq!(s.read("q").unwrap(), i % 16);
    }
    s.set_input("rst", 1).unwrap();
    assert_eq!(s.read("q").unwrap(), 0);
}
