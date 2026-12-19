//! Property tests with deterministic seeded generators: random widths, depths
//! and shapes must always give netlists that validate, have the documented
//! cell counts and behave identically inline, hierarchical and flattened.
//! (No property engine in this workspace is applicable to a pure-Rust crate
//! without extra dependencies, so seeds are explicit and failures reproduce
//! from the printed parameters.)

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hnl_bricks_comb::*;
use hnl_bricks_mem::*;
use hnl_builder::{Bus, NetlistBuilder};

const TRIALS: u64 = 40;

fn check_forms(
    build: &dyn Fn(Form) -> Netlist,
    ins: &[(&str, u32)],
    outs: &[&str],
    clocked: bool,
    seed: u64,
    ctx: &str,
) {
    let inline = build(Form::Inline);
    let module = build(Form::Module);
    for nl in [&inline, &module] {
        let r = nl.validate();
        assert!(r.ok(), "{ctx}: {:?}", r.errors);
    }
    let flat = module.flatten().unwrap();
    assert!(flat.validate().ok(), "{ctx}");
    assert_eq!(
        flat.stats().total_cells,
        inline.stats().total_cells,
        "{ctx}: cell count"
    );
    equiv_check(&inline, &module, ins, outs, clocked, 120, seed);
    equiv_check(&inline, &flat, ins, outs, clocked, 120, seed ^ 5);
}

#[test]
fn prop_adder_subtractor() {
    let mut r = Rng::new(1);
    for t in 0..TRIALS {
        let w = 1 + r.below(24) as usize;
        let ctx = format!("trial {t} w={w}");
        let add = |f: Form| {
            let mut b = NetlistBuilder::new("top");
            let a = b.input("a", w);
            let x = b.input("b", w);
            let c = b.input("cin", 1)[0];
            let (s, co) = match f {
                Form::Inline => ripple_adder(&mut b, &a, &x, c),
                Form::Module => ripple_adder_inst(&mut b, "u", &a, &x, c),
            };
            b.output_bus("sum", &s);
            b.output_sig("cout", co);
            b.finish().unwrap()
        };
        assert_eq!(cell_count(&add(Form::Inline)), 5 * w, "{ctx}");
        let ins = [("a", w as u32), ("b", w as u32), ("cin", 1)];
        check_forms(&add, &ins, &["sum", "cout"], false, t, &ctx);
        let sub = |f: Form| {
            let mut b = NetlistBuilder::new("top");
            let a = b.input("a", w);
            let x = b.input("b", w);
            let c = b.input("bin", 1)[0];
            let (s, bo) = match f {
                Form::Inline => subtractor(&mut b, &a, &x, c),
                Form::Module => subtractor_inst(&mut b, "u", &a, &x, c),
            };
            b.output_bus("diff", &s);
            b.output_sig("bout", bo);
            b.finish().unwrap()
        };
        assert_eq!(cell_count(&sub(Form::Inline)), 6 * w + 2, "{ctx}");
        let ins = [("a", w as u32), ("b", w as u32), ("bin", 1)];
        check_forms(&sub, &ins, &["diff", "bout"], false, t, &ctx);
    }
}

#[test]
fn prop_mux_and_decoder() {
    let mut r = Rng::new(2);
    for t in 0..TRIALS {
        let n = 1 + r.below(20) as usize;
        let w = 1 + r.below(6) as usize;
        let k = clog2(n);
        let ctx = format!("trial {t} n={n} w={w}");
        let mux = |f: Form| {
            let mut b = NetlistBuilder::new("top");
            let ins: Vec<Bus> = (0..n).map(|i| b.input(&format!("d{i}"), w)).collect();
            let sel = if k > 0 { b.input("sel", k) } else { Vec::new() };
            let y = match f {
                Form::Inline => mux_tree(&mut b, &ins, &sel),
                Form::Module => mux_tree_inst(&mut b, "u", &ins, &sel),
            };
            b.output_bus("y", &y);
            b.finish().unwrap()
        };
        let names: Vec<String> = (0..n).map(|i| format!("d{i}")).collect();
        let mut ins: Vec<(&str, u32)> = names.iter().map(|s| (s.as_str(), w as u32)).collect();
        if k > 0 {
            ins.push(("sel", k as u32));
        }
        check_forms(&mux, &ins, &["y"], false, t, &ctx);
        let want = if n == 1 { w } else { (n - 1) * w };
        assert_eq!(cell_count(&mux(Form::Inline)), want, "{ctx}");

        let bits = 1 + r.below(5) as usize;
        let dec = |f: Form| {
            let mut b = NetlistBuilder::new("top");
            let sel = b.input("sel", bits);
            let en = b.input("en", 1)[0];
            let y = match f {
                Form::Inline => decoder(&mut b, &sel, Some(en)),
                Form::Module => decoder_inst(&mut b, "u", &sel, Some(en)),
            };
            b.output_bus("y", &y);
            b.finish().unwrap()
        };
        check_forms(
            &dec,
            &[("sel", bits as u32), ("en", 1)],
            &["y"],
            false,
            t,
            &format!("trial {t} bits={bits}"),
        );
    }
}

#[test]
fn prop_counter_register_stack_regfile() {
    let mut r = Rng::new(3);
    for t in 0..TRIALS {
        let w = 1 + r.below(10) as usize;
        let depth = 1 + r.below(9) as usize;
        let regs = 2 + r.below(11) as usize;
        let (rp, wp) = (1 + r.below(2) as usize, 1 + r.below(2) as usize);
        let ctx = format!("trial {t} w={w} depth={depth} regs={regs} rp={rp} wp={wp}");

        let ctr = |f: Form| {
            let mut b = NetlistBuilder::new("top");
            let lv = b.input("load_val", w);
            let load = b.input("load", 1)[0];
            let en = b.input("en", 1)[0];
            let clk = b.input("clk", 1)[0];
            let rst = b.input("rst", 1)[0];
            let (q, c) = match f {
                Form::Inline => up_counter(&mut b, &lv, load, en, clk, rst),
                Form::Module => up_counter_inst(&mut b, "u", &lv, load, en, clk, rst),
            };
            b.output_bus("q", &q);
            b.output_sig("carry", c);
            b.finish().unwrap()
        };
        assert_eq!(cell_count(&ctr(Form::Inline)), 4 * w, "{ctx}");
        let ins = [("load_val", w as u32), ("load", 1), ("en", 1), ("rst", 1)];
        check_forms(&ctr, &ins, &["q", "carry"], true, t, &ctx);

        let cfg = StackCfg { depth, width: w };
        let stk = |f: Form| {
            let mut b = NetlistBuilder::new("top");
            let push = b.input("push", 1)[0];
            let pop = b.input("pop", 1)[0];
            let din = b.input("din", w);
            let clk = b.input("clk", 1)[0];
            let rst = b.input("rst", 1)[0];
            let o = match f {
                Form::Inline => stack(&mut b, cfg, push, pop, &din, clk, rst),
                Form::Module => stack_inst(&mut b, "u", cfg, push, pop, &din, clk, rst),
            };
            b.output_bus("top", &o.top);
            b.output_bus("ptr", &o.ptr);
            b.finish().unwrap()
        };
        let ins = [("push", 1), ("pop", 1), ("din", w as u32), ("rst", 1)];
        check_forms(&stk, &ins, &["top", "ptr"], true, t, &ctx);

        let rcfg = RegFileCfg {
            regs,
            width: w,
            read_ports: rp,
            write_ports: wp,
        };
        let aw = clog2(regs);
        let rf = |f: Form| {
            let mut b = NetlistBuilder::new("top");
            let clk = b.input("clk", 1)[0];
            let rst = b.input("rst", 1)[0];
            let writes: Vec<WritePort> = (0..wp)
                .map(|p| WritePort {
                    we: b.input(&format!("we{p}"), 1)[0],
                    addr: b.input(&format!("waddr{p}"), aw),
                    data: b.input(&format!("wdata{p}"), w),
                })
                .collect();
            let reads: Vec<Bus> = (0..rp).map(|p| b.input(&format!("raddr{p}"), aw)).collect();
            let outs = match f {
                Form::Inline => regfile(&mut b, rcfg, clk, rst, &writes, &reads),
                Form::Module => regfile_inst(&mut b, "u", rcfg, clk, rst, &writes, &reads),
            };
            for (p, o) in outs.iter().enumerate() {
                b.output_bus(&format!("rdata{p}"), o);
            }
            b.finish().unwrap()
        };
        let mut names: Vec<(String, u32)> = vec![("rst".into(), 1)];
        for p in 0..wp {
            names.push((format!("we{p}"), 1));
            names.push((format!("waddr{p}"), aw as u32));
            names.push((format!("wdata{p}"), w as u32));
        }
        for p in 0..rp {
            names.push((format!("raddr{p}"), aw as u32));
        }
        let ins: Vec<(&str, u32)> = names.iter().map(|(n, w)| (n.as_str(), *w)).collect();
        let onames: Vec<String> = (0..rp).map(|p| format!("rdata{p}")).collect();
        let outs: Vec<&str> = onames.iter().map(String::as_str).collect();
        check_forms(&rf, &ins, &outs, true, t, &ctx);
    }
}
