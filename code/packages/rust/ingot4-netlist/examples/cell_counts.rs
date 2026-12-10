//! Prints the per-block cell and flip-flop counts quoted in the README
//! (flattened, so hierarchy is expanded):
//! `cargo run -p ingot4-netlist --example cell_counts`.

use hnl_builder::NetlistBuilder;
use ingot4_netlist::*;

fn count(name: &str, build: impl FnOnce(&mut NetlistBuilder)) {
    let mut b = NetlistBuilder::new("top");
    build(&mut b);
    let nl = b.finish().expect("build");
    let flat = nl.flatten().expect("flatten");
    let stats = flat.stats();
    let flops: usize = stats
        .cell_counts
        .iter()
        .filter(|(k, _)| k.starts_with("DFF"))
        .map(|(_, v)| *v)
        .sum();
    println!(
        "{name:<28} {:>5} cells {:>4} flops",
        stats.total_cells, flops
    );
}

fn main() {
    count("alu", |b| {
        let op = b.input("op", 4);
        let a = b.input("a", 4);
        let x = b.input("b", 4);
        let cy = b.input_bit("cy");
        let o = alu(b, &op, &a, &x, cy);
        b.output_bus("result", &o.result);
        b.output_sig("cy_out", o.cy_out);
    });
    count("acc_cy", |b| {
        let d = b.input("d", 4);
        let (we, cd, cwe) = (b.input_bit("we"), b.input_bit("cd"), b.input_bit("cwe"));
        let (clk, rst) = (b.input_bit("clk"), b.input_bit("rst"));
        let (acc, cy) = acc_cy(b, &d, we, cd, cwe, clk, rst);
        b.output_bus("acc", &acc);
        b.output_sig("cy", cy);
    });
    count("regfile 16x4 (1R2W)", |b| {
        let (clk, rst) = (b.input_bit("clk"), b.input_bit("rst"));
        let w0 = RegWrite {
            we: b.input_bit("we0"),
            addr: b.input("wa0", 4),
            data: b.input("wd0", 4),
        };
        let w1 = RegWrite {
            we: b.input_bit("we1"),
            addr: b.input("wa1", 4),
            data: b.input("wd1", 4),
        };
        let ra = b.input("ra", 4);
        let r = regfile(b, clk, rst, &w0, &w1, &ra);
        b.output_bus("r", &r);
    });
    for w in [8usize, 12] {
        count(&format!("pc w={w}"), |b| {
            let lv = b.input("lv", w);
            let (load, en) = (b.input_bit("load"), b.input_bit("en"));
            let (clk, rst) = (b.input_bit("clk"), b.input_bit("rst"));
            let o = pc(b, &lv, load, en, clk, rst);
            b.output_bus("q", &o.q);
            b.output_bus("next", &o.next);
        });
    }
    for w in [8usize, 12] {
        count(&format!("return stack d3 w={w}"), |b| {
            let (push, pop) = (b.input_bit("push"), b.input_bit("pop"));
            let din = b.input("din", w);
            let (clk, rst) = (b.input_bit("clk"), b.input_bit("rst"));
            let o = return_stack(b, push, pop, &din, clk, rst);
            b.output_bus("top", &o.top);
        });
    }
    count("decoder", |b| {
        let op = b.input("op", 8);
        let phase = b.input_bit("phase");
        let d = decode(b, &op, phase);
        b.output_bus("alu_op", &d.alu_op);
        for (n, s) in [
            ("b_imm", d.b_imm),
            ("acc_we", d.acc_we),
            ("cy_we", d.cy_we),
            ("xch_we", d.xch_we),
            ("fim_we", d.fim_we),
            ("push", d.push),
            ("ret", d.ret),
            ("jump", d.jump),
            ("jcn", d.jcn),
            ("halt", d.halt),
            ("next_phase", d.next_phase),
        ] {
            b.output_sig(n, s);
        }
    });
    count("jcn_taken", |b| {
        let cond = b.input("cond", 4);
        let (z, cy, t) = (b.input_bit("z"), b.input_bit("cy"), b.input_bit("t"));
        let o = jcn_taken(b, &cond, z, cy, t);
        b.output_sig("taken", o);
    });
}
