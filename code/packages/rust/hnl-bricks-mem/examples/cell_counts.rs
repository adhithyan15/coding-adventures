//! Prints the cell counts quoted in the README (flattened, so hierarchy is
//! expanded): `cargo run -p hnl-builder --example cell_counts`.

use hnl_bricks_comb::*;
use hnl_bricks_mem::*;
use hnl_builder::{Bus, NetlistBuilder};

fn count(name: &str, build: impl FnOnce(&mut NetlistBuilder)) {
    let mut b = NetlistBuilder::new("top");
    build(&mut b);
    let nl = b.finish().expect("build");
    let flat = nl.flatten().expect("flatten");
    println!("{name:<40} {:>6}", flat.stats().total_cells);
}

fn main() {
    for w in [4usize, 8, 16] {
        count(&format!("ripple_adder w={w}"), |b| {
            let a = b.input("a", w);
            let x = b.input("b", w);
            let c = b.input_bit("cin");
            let (s, co) = ripple_adder(b, &a, &x, c);
            b.output_bus("s", &s);
            b.output_sig("co", co);
        });
    }
    count("subtractor w=8", |b| {
        let a = b.input("a", 8);
        let x = b.input("b", 8);
        let c = b.input_bit("bin");
        let (d, bo) = subtractor(b, &a, &x, c);
        b.output_bus("d", &d);
        b.output_sig("bo", bo);
    });
    count("incrementer w=8", |b| {
        let a = b.input("a", 8);
        let c = b.input_bit("cin");
        let (s, co) = incrementer(b, &a, c);
        b.output_bus("s", &s);
        b.output_sig("co", co);
    });
    count("equal w=8", |b| {
        let a = b.input("a", 8);
        let x = b.input("b", 8);
        let e = equal(b, &a, &x);
        b.output_sig("e", e);
    });
    for (n, w) in [(8usize, 4usize), (16, 8)] {
        count(&format!("mux_tree n={n} w={w}"), |b| {
            let ins: Vec<Bus> = (0..n).map(|i| b.input(&format!("d{i}"), w)).collect();
            let sel = b.input("sel", clog2(n));
            let y = mux_tree(b, &ins, &sel);
            b.output_bus("y", &y);
        });
    }
    for bits in [2usize, 3, 4] {
        count(&format!("decoder bits={bits} (with enable)"), |b| {
            let s = b.input("s", bits);
            let e = b.input_bit("en");
            let y = decoder(b, &s, Some(e));
            b.output_bus("y", &y);
        });
    }
    count("register w=4", |b| {
        let d = b.input("d", 4);
        let (we, clk, rst) = (b.input_bit("we"), b.input_bit("clk"), b.input_bit("rst"));
        let q = register(b, &d, we, clk, rst);
        b.output_bus("q", &q);
    });
    for (regs, w, rp, wp) in [
        (8usize, 4usize, 1usize, 1usize),
        (16, 4, 2, 1),
        (16, 8, 2, 1),
    ] {
        let cfg = RegFileCfg {
            regs,
            width: w,
            read_ports: rp,
            write_ports: wp,
        };
        count(&format!("regfile {regs}x{w} r{rp} w{wp}"), |b| {
            let aw = clog2(regs);
            let (clk, rst) = (b.input_bit("clk"), b.input_bit("rst"));
            let writes: Vec<WritePort> = (0..wp)
                .map(|p| WritePort {
                    we: b.input_bit(&format!("we{p}")),
                    addr: b.input(&format!("wa{p}"), aw),
                    data: b.input(&format!("wd{p}"), w),
                })
                .collect();
            let reads: Vec<Bus> = (0..rp).map(|p| b.input(&format!("ra{p}"), aw)).collect();
            for (p, o) in regfile(b, cfg, clk, rst, &writes, &reads)
                .iter()
                .enumerate()
            {
                b.output_bus(&format!("rd{p}"), o);
            }
        });
    }
    for w in [4usize, 12] {
        count(&format!("up_counter w={w}"), |b| {
            let lv = b.input("lv", w);
            let (l, e, clk, rst) = (
                b.input_bit("load"),
                b.input_bit("en"),
                b.input_bit("clk"),
                b.input_bit("rst"),
            );
            let (q, c) = up_counter(b, &lv, l, e, clk, rst);
            b.output_bus("q", &q);
            b.output_sig("c", c);
        });
    }
    for (depth, w) in [(3usize, 12usize), (4, 4), (8, 8)] {
        count(&format!("stack depth={depth} w={w}"), |b| {
            let (p, q, clk, rst) = (
                b.input_bit("push"),
                b.input_bit("pop"),
                b.input_bit("clk"),
                b.input_bit("rst"),
            );
            let d = b.input("d", w);
            let o = stack(b, StackCfg { depth, width: w }, p, q, &d, clk, rst);
            b.output_bus("top", &o.top);
            b.output_bus("ptr", &o.ptr);
        });
    }
}
