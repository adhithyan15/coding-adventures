//! Prints the cell and flip-flop counts quoted in the README. It asserts nothing (the tests
//! do); run it with `cargo run -p ingotg1-netlist --example cell_counts`.

use hnl_builder::{NetlistBuilder, Sig};
use ingotg1_netlist::{
    decode, done_gate, done_next, front, lane_mask, mask, mask_inputs_from, product_terms,
    MaskInputs, MASK_INPUTS,
};

fn count(name: &str, nl: &gate_netlist_format::Netlist) {
    let stats = nl.flatten().expect("flatten").stats();
    let mut kinds: Vec<String> = stats
        .cell_counts
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    kinds.sort();
    println!(
        "{name:<22} {:>4} cells   {}",
        stats.total_cells,
        kinds.join(" ")
    );
}

fn main() {
    // the whole mask unit (shared half + one lane)
    let mut b = NetlistBuilder::new("t");
    let s: [Sig; 10] = std::array::from_fn(|k| b.input_bit(MASK_INPUTS[k]));
    let o = mask(&mut b, &mask_inputs_from(&s), None);
    b.output_sig("o", o.lane.moff_next);
    b.output_sig("w", o.lane.wr_en);
    b.output_sig("u", o.lane.out_en);
    b.output_sig("d", o.done_next);
    b.output_sig("e", o.done_eff);
    b.output_sig("g", o.go);
    count("ig1_mask (whole)", &b.finish().expect("mask"));

    // the shared half alone
    let mut b = NetlistBuilder::new("t");
    let (done, start, end) = (
        b.input_bit("done"),
        b.input_bit("start"),
        b.input_bit("end"),
    );
    let g = done_gate(&mut b, done, start, None);
    let n = done_next(&mut b, &g, end, None);
    b.output_sig("g", g.go);
    b.output_sig("e", g.done_eff);
    b.output_sig("n", n);
    count("done_gate+done_next", &b.finish().expect("done"));

    // one lane alone
    let mut b = NetlistBuilder::new("t");
    let (done, start) = (b.input_bit("done"), b.input_bit("start"));
    let g = done_gate(&mut b, done, start, None);
    let i = MaskInputs {
        moff: b.input_bit("moff"),
        we: b.input_bit("we"),
        out: b.input_bit("out"),
        cmp: b.input_bit("cmp"),
        cond: b.input_bit("cond"),
        mset: b.input_bit("mset"),
        mnot: b.input_bit("mnot"),
    };
    let l = lane_mask(&mut b, &g, &i, None);
    b.output_sig("m", l.moff_next);
    b.output_sig("w", l.wr_en);
    b.output_sig("u", l.out_en);
    count("lane_mask (+gate)", &b.finish().expect("lane"));

    // the decoder
    let mut b = NetlistBuilder::new("t");
    let byte = b.input("byte", 8);
    let go = b.input_bit("go");
    let d = decode(&mut b, &byte, go);
    b.output_bus("rd", &d.rd);
    for (k, s) in d.singles().iter().enumerate() {
        b.output_sig(&format!("l{k}"), *s);
    }
    count("ig1_decoder", &b.finish().expect("decoder"));

    // the front end
    let mut b = NetlistBuilder::new("t");
    let rom = b.input("rom_data", 8);
    let (start, clk, rst) = (b.input_bit("start"), b.input_bit("clk"), b.input_bit("rst"));
    let f = front(&mut b, &rom, start, clk, rst);
    b.output_bus("ir", &f.ir);
    b.output_sig("done", f.done);
    b.output_bus("rd", &f.dec.rd);
    for (k, s) in f.dec.singles().iter().enumerate() {
        b.output_sig(&format!("l{k}"), *s);
    }
    count("ig1_front", &b.finish().expect("front"));

    let table: [bool; 256] = std::array::from_fn(|x| x < 0x60);
    println!(
        "(sanity) cubes for 'byte < 0x60': {:?}",
        product_terms(&table)
    );
}
