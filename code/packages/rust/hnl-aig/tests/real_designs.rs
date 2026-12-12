//! Real designs: every `ingot4-netlist` block, built as a stand-alone HNL
//! module (the module form, so hierarchy is flattened by `from_netlist`),
//! converted to HNLF, imported, and compared on all 64 lanes with both the
//! reference `Machine` and the HNL simulator, from loaded arbitrary states
//! (not only reset-reachable ones) with random inputs including reset.

mod common;
use common::*;
use gate_netlist_format::Netlist;
use hnl_builder::NetlistBuilder;
use hnl_flat::from_netlist;
use ingot4_netlist::*;

fn decoder() -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let op = b.input("op", 8);
    let phase = b.input_bit("phase");
    let d = decode_inst(&mut b, "u_dec", &op, phase);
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
    b.finish().expect("decoder builds")
}

fn jcn() -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let cond = b.input("cond", 4);
    let (z, cy, t) = (
        b.input_bit("acc_zero"),
        b.input_bit("cy"),
        b.input_bit("test"),
    );
    let taken = jcn_taken(&mut b, &cond, z, cy, t);
    b.output_sig("taken", taken);
    b.finish().expect("jcn builds")
}

fn acc() -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let d = b.input("d", 4);
    let acc_we = b.input_bit("acc_we");
    let cy_d = b.input_bit("cy_d");
    let cy_we = b.input_bit("cy_we");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let (acc, cy) = acc_cy_inst(&mut b, "u_acc", &d, acc_we, cy_d, cy_we, clk, rst);
    b.output_bus("acc", &acc);
    b.output_sig("cy", cy);
    b.finish().expect("acc builds")
}

fn regs() -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let w0 = RegWrite {
        we: b.input_bit("we0"),
        addr: b.input("waddr0", 4),
        data: b.input("wdata0", 4),
    };
    let w1 = RegWrite {
        we: b.input_bit("we1"),
        addr: b.input("waddr1", 4),
        data: b.input("wdata1", 4),
    };
    let raddr = b.input("raddr", 4);
    let r = regfile_inst(&mut b, "u_rf", clk, rst, &w0, &w1, &raddr);
    b.output_bus("rdata", &r);
    b.finish().expect("regfile builds")
}

fn pcb(w: usize) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let lv = b.input("load_val", w);
    let load = b.input_bit("load");
    let en = b.input_bit("en");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let o = pc_inst(&mut b, "u_pc", &lv, load, en, clk, rst);
    b.output_bus("q", &o.q);
    b.output_bus("next", &o.next);
    b.finish().expect("pc builds")
}

fn stack(w: usize) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let push = b.input_bit("push");
    let pop = b.input_bit("pop");
    let din = b.input("din", w);
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let o = return_stack_inst(&mut b, "u_stk", push, pop, &din, clk, rst);
    b.output_bus("top", &o.top);
    b.output_bus("ptr", &o.ptr);
    b.finish().expect("stack builds")
}

fn alu_block() -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let op = b.input("op", 4);
    let a = b.input("a", 4);
    let x = b.input("b", 4);
    let cy = b.input_bit("cy");
    let o = alu_inst(&mut b, "u_alu", &op, &a, &x, cy);
    b.output_bus("result", &o.result);
    b.output_sig("cy_out", o.cy_out);
    b.finish().expect("alu builds")
}

fn check(name: &str, nl: Netlist, cycles: usize) {
    let flat = from_netlist(&nl).unwrap_or_else(|e| panic!("{name}: from_netlist: {e}"));
    let cut = imp(&flat);
    let probs = probs_by_name(&flat, &cut);
    let mut rng = Rng::new(0xB10C_0000 ^ name.len() as u64 ^ (flat.cells.len() as u64) << 8);
    diff_machine(&flat, &cut, &mut rng, cycles, 64, &probs);
    diff_hnl(&nl, &flat, &cut, &mut rng, cycles * 4, &probs);
    println!(
        "block {name}: {} flops, {} cells -> {} AND nodes, {} inputs",
        flat.flops.len(),
        flat.cells.len(),
        cut.aig.num_ands(),
        cut.aig.num_inputs()
    );
}

#[test]
fn every_ingot4_block_agrees_with_both_engines() {
    check("decoder", decoder(), 100);
    check("jcn_taken", jcn(), 100);
    check("acc_cy", acc(), 400);
    check("regfile", regs(), 400);
    check("pc w=8", pcb(8), 400);
    check("pc w=12", pcb(12), 400);
    check("return_stack w=8", stack(8), 400);
    check("return_stack w=12", stack(12), 400);
    check("alu", alu_block(), 100);
    report("ingot4 blocks");
}

/// The combinational blocks over *every* input (spec 4.1: inputs up to
/// `MAX_ENUM_BITS` are enumerated, not sampled): the 4-bit ALU has 13 input
/// bits, the JCN test 7.
#[test]
fn small_combinational_blocks_over_every_input() {
    for (name, nl) in [("alu", alu_block()), ("jcn_taken", jcn())] {
        let flat = from_netlist(&nl).unwrap();
        let cut = imp(&flat);
        assert_eq!(cut.s.len(), 0);
        let n = cut.i.len();
        assert!(n <= 13, "{name}");
        let mut m = hnl_flat::Machine::new(&flat).unwrap();
        // 64 assignments per call.
        for base in (0..1u64 << n).step_by(64) {
            let words: Vec<u64> = (0..n)
                .map(|k| (0..64u64).fold(0, |w, l| w | (((base + l) >> k & 1) << l)))
                .collect();
            let step = cut.step64(&words, &[]).unwrap();
            for l in 0..64u64.min((1u64 << n) - base) {
                let u: Vec<bool> = (0..n).map(|k| (base + l) >> k & 1 == 1).collect();
                let want = m.outputs(&u).unwrap();
                let got: Vec<bool> = step.o.iter().map(|w| w >> l & 1 == 1).collect();
                assert_eq!(got, want, "{name} input {}", base + l);
            }
        }
        let _ = &mut m;
    }
}
