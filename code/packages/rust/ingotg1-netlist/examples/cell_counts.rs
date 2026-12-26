//! Prints the cell and flip-flop counts quoted in the README. It asserts nothing (the tests
//! do); run it with `cargo run -p ingotg1-netlist --example cell_counts`.

use hnl_builder::{NetlistBuilder, Sig};
use ingotg1_netlist::{
    build_top, decode, done_gate, done_next, front, lane, lane_alu, lane_mask, mask,
    mask_inputs_from, product_terms, DoneGate, LaneCfg, LaneCtl, LaneInputs, MaskInputs,
    MASK_INPUTS,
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

    // the lane ALU
    let mut b = NetlistBuilder::new("t");
    let op = b.input("op", 4);
    let a = b.input("a", 8);
    let x = b.input("b", 8);
    let o = lane_alu(&mut b, &op, &a, &x, None);
    b.output_bus("result", &o.result);
    b.output_sig("eq", o.eq);
    b.output_sig("lt", o.lt);
    b.output_sig("cond", o.cond);
    count("ig1_lane_alu (W=8)", &b.finish().expect("alu"));

    // one lane, every input a port (no decoder, no strobes)
    let cfg = LaneCfg::G1;
    let mut b = NetlistBuilder::new("t");
    let ir = b.input("ir", 8);
    let rd = b.input("rd", 2);
    let s: Vec<Sig> = (0..9).map(|k| b.input_bit(&format!("s{k}"))).collect();
    let (x, y, f, lid) = (
        b.input("x", 8),
        b.input("y", 8),
        b.input("f", 8),
        b.input("l", 8),
    );
    let (clk, rst) = (b.input_bit("clk"), b.input_bit("rst"));
    let o = lane(
        &mut b,
        &cfg,
        &LaneInputs {
            ir,
            ctl: LaneCtl {
                rd,
                h_unary: s[0],
                h_ldi: s[1],
                h_rds: s[2],
                we: s[3],
                out: s[4],
                cmp: s[5],
                mset: s[6],
                mnot: s[7],
            },
            gate: DoneGate {
                nstart: s[8],
                done_eff: s[8],
                go: s[8],
            },
            dload: s[8],
            x,
            y,
            f,
            lane_id: lid,
            clk,
            rst,
        },
        None,
    );
    b.output_sig("moff", o.moff);
    b.output_bus("c", &o.c);
    b.output_bus("d", &o.d);
    count("ig1_lane (W=8)", &b.finish().expect("lane"));

    let table: [bool; 256] = std::array::from_fn(|x| x < 0x60);
    println!(
        "(sanity) cubes for 'byte < 0x60': {:?}",
        product_terms(&table)
    );

    // the whole chip (slice G1-06): the shipped shape, the twin and the 4-bit test instance
    for (lanes, w) in [(4, 8), (2, 8), (4, 4)] {
        let nl = build_top(lanes, w).expect("top");
        let stats = nl.flatten().expect("flatten").stats();
        let mut kinds: Vec<String> = stats
            .cell_counts
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        kinds.sort();
        let flops: usize = stats
            .cell_counts
            .iter()
            .filter(|(k, _)| k.starts_with("DFF"))
            .map(|(_, v)| *v)
            .sum();
        println!(
            "top {lanes} lanes x {w} bits: {:>5} cells, {flops} flops   {}",
            stats.total_cells,
            kinds.join(" ")
        );
        // the blocks, each flattened on its own (one instance of each lane)
        let mut parts = Vec::new();
        let mut sum = 0;
        let mut each = |label: &str, module: &str, n: usize| {
            let mut m = nl.clone();
            m.top = module.to_string();
            let st = m.flatten().expect("flatten block").stats();
            let fl: usize = st
                .cell_counts
                .iter()
                .filter(|(k, _)| k.starts_with("DFF"))
                .map(|(_, v)| *v)
                .sum();
            sum += n * st.total_cells;
            parts.push(format!(
                "{label}: {n} x {} cells ({fl} flops)",
                st.total_cells
            ));
        };
        let find = |prefix: &str| {
            nl.modules
                .keys()
                .find(|k| k.starts_with(prefix))
                .cloned()
                .unwrap_or_default()
        };
        each("vga-timing", &find("vga_timing"), 1);
        each("ig1_lead", &find("ig1_lead"), 1);
        each("ig1_front", &find("ig1_front"), 1);
        each("ig1_lane", &find("ig1_lane_"), lanes);
        println!("    {}", parts.join("; "));
        println!(
            "    top-level glue (display mux, gating, 8 output flops, pin buffers, inversions): {} cells",
            stats.total_cells - sum
        );
    }
}
