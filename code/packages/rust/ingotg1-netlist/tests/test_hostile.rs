//! Hostile use: wrong widths and exhausted budgets are recorded as the builder's sticky error
//! and returned by `finish()`; nothing panics.

use hnl_builder::{Limits, NetlistBuilder};
use ingotg1_netlist::{decode, decoder_module, front, front_module, mask_module};

#[test]
fn a_seven_bit_byte_is_an_error_not_a_panic() {
    let mut b = NetlistBuilder::new("t");
    let byte = b.input("byte", 7);
    let go = b.input_bit("go");
    let d = decode(&mut b, &byte, go);
    assert!(d.rd.is_empty());
    assert!(b.finish().is_err());
}

#[test]
fn a_nine_bit_rom_bus_is_an_error_not_a_panic() {
    let mut b = NetlistBuilder::new("t");
    let rom = b.input("rom_data", 9);
    let (start, clk, rst) = (b.input_bit("start"), b.input_bit("clk"), b.input_bit("rst"));
    let f = front(&mut b, &rom, start, clk, rst);
    assert!(f.ir.is_empty());
    assert!(b.finish().is_err());
}

#[test]
fn a_tiny_cell_budget_is_an_error_not_a_panic() {
    for max_cells in [0usize, 1, 5, 20, 38] {
        let limits = Limits {
            max_cells,
            ..Limits::default()
        };
        let mut b = NetlistBuilder::with_limits("t", limits);
        let byte = b.input("byte", 8);
        let go = b.input_bit("go");
        let d = decode(&mut b, &byte, go);
        b.output_bus("rd", &d.rd);
        assert!(b.finish().is_err(), "budget {max_cells}");
    }
}

#[test]
fn the_decoder_budget_boundary_is_exact() {
    // No output ports are declared, so no port buffers are charged: the decoder alone needs
    // exactly DECODER_CELLS, and the builder accepts that and refuses one fewer.
    use ingotg1_netlist::DECODER_CELLS;
    for (max_cells, ok) in [
        (DECODER_CELLS + 1, true),
        (DECODER_CELLS, true),
        (DECODER_CELLS - 1, false),
    ] {
        let limits = Limits {
            max_cells,
            ..Limits::default()
        };
        let mut b = NetlistBuilder::with_limits("t", limits);
        let byte = b.input("byte", 8);
        let go = b.input_bit("go");
        let _ = decode(&mut b, &byte, go);
        assert_eq!(b.is_ok(), ok, "max_cells {max_cells}: {:?}", b.error());
    }
}

#[test]
fn defining_a_module_twice_reuses_it() {
    let mut b = NetlistBuilder::new("t");
    assert_eq!(mask_module(&mut b), mask_module(&mut b));
    assert_eq!(decoder_module(&mut b), decoder_module(&mut b));
    assert_eq!(front_module(&mut b), front_module(&mut b));
}
