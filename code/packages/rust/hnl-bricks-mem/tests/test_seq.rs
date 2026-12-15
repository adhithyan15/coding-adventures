//! Sequential blocks (register, register file, counter, stack) against
//! per-lane reference models, >= 10,000 cycles x 64 lanes, compared every cycle.

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hnl_bricks_comb::*;
use hnl_bricks_mem::*;
use hnl_builder::{Bus, NetlistBuilder};

const CYCLES: usize = 10_000;

// ---------------------------------------------------------------- register

struct RegModel {
    q: u64,
}
impl Model for RegModel {
    fn outputs(&mut self, i: &[u64]) -> Vec<u64> {
        if i[2] == 1 {
            self.q = 0;
        }
        vec![self.q]
    }
    fn clock(&mut self, i: &[u64]) {
        if i[2] == 0 && i[1] == 1 {
            self.q = i[0];
        }
    }
}

fn reg_nl(f: Form, w: usize) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let d = b.input("d", w);
    let we = b.input("we", 1)[0];
    let clk = b.input("clk", 1)[0];
    let rst = b.input("rst", 1)[0];
    let q = match f {
        Form::Inline => register(&mut b, &d, we, clk, rst),
        Form::Module => register_inst(&mut b, "u_reg", &d, we, clk, rst),
    };
    b.output_bus("q", &q);
    b.finish().unwrap()
}

#[test]
fn register_matches_model() {
    for w in [1usize, 4, 13] {
        for f in FORMS {
            let nl = reg_nl(f, w);
            assert_valid(&nl);
            assert_eq!(cell_count(&nl), 2 * w);
            // `clk` is ticked by the harness, so it is not in the stimulus list.
            let ins = [si("d", w as u32, 0), si("we", 1, 0), si("rst", 1, 4)];
            seq_check(&nl, &ins, &["q"], CYCLES, w as u64, &|| RegModel { q: 0 });
        }
    }
}

// -------------------------------------------------------------- regfile

struct RfModel {
    regs: Vec<u64>,
    wp: usize,
    rp: usize,
    aw: u32,
}
impl RfModel {
    fn new(cfg: &RegFileCfg) -> Self {
        RfModel {
            regs: vec![0; cfg.regs],
            wp: cfg.write_ports,
            rp: cfg.read_ports,
            aw: clog2(cfg.regs) as u32,
        }
    }
}
// Inputs: rst, then per write port (we, waddr, wdata), then per read port raddr.
impl Model for RfModel {
    fn outputs(&mut self, i: &[u64]) -> Vec<u64> {
        if i[0] == 1 {
            self.regs.iter_mut().for_each(|r| *r = 0);
        }
        let base = 1 + 3 * self.wp;
        (0..self.rp)
            .map(|p| self.regs[(i[base + p] as usize).min(self.regs.len() - 1)])
            .collect()
    }
    fn clock(&mut self, i: &[u64]) {
        if i[0] == 1 {
            return;
        }
        let _ = self.aw;
        for p in 0..self.wp {
            let (we, addr, data) = (i[1 + 3 * p], i[2 + 3 * p] as usize, i[3 + 3 * p]);
            if we == 1 && addr < self.regs.len() {
                self.regs[addr] = data;
            }
        }
    }
}

fn rf_nl(f: Form, cfg: RegFileCfg) -> Netlist {
    let aw = clog2(cfg.regs);
    let mut b = NetlistBuilder::new("top");
    let clk = b.input("clk", 1)[0];
    let rst = b.input("rst", 1)[0];
    let writes: Vec<WritePort> = (0..cfg.write_ports)
        .map(|p| WritePort {
            we: b.input(&format!("we{p}"), 1)[0],
            addr: b.input(&format!("waddr{p}"), aw),
            data: b.input(&format!("wdata{p}"), cfg.width),
        })
        .collect();
    let reads: Vec<Bus> = (0..cfg.read_ports)
        .map(|p| b.input(&format!("raddr{p}"), aw))
        .collect();
    let outs = match f {
        Form::Inline => regfile(&mut b, cfg, clk, rst, &writes, &reads),
        Form::Module => regfile_inst(&mut b, "u_rf", cfg, clk, rst, &writes, &reads),
    };
    for (p, o) in outs.iter().enumerate() {
        b.output_bus(&format!("rdata{p}"), o);
    }
    b.finish().unwrap()
}

#[test]
fn regfile_matches_model() {
    let cfgs = [
        RegFileCfg {
            regs: 4,
            width: 4,
            read_ports: 1,
            write_ports: 1,
        },
        RegFileCfg {
            regs: 16,
            width: 4,
            read_ports: 2,
            write_ports: 1,
        },
        RegFileCfg {
            regs: 5,
            width: 3,
            read_ports: 2,
            write_ports: 2,
        },
        RegFileCfg {
            regs: 8,
            width: 8,
            read_ports: 1,
            write_ports: 2,
        },
    ];
    for cfg in cfgs {
        let aw = clog2(cfg.regs) as u32;
        let wn: Vec<(String, String, String)> = (0..cfg.write_ports)
            .map(|p| (format!("we{p}"), format!("waddr{p}"), format!("wdata{p}")))
            .collect();
        let rn: Vec<String> = (0..cfg.read_ports).map(|p| format!("raddr{p}")).collect();
        let outs: Vec<String> = (0..cfg.read_ports).map(|p| format!("rdata{p}")).collect();
        for f in FORMS {
            let nl = rf_nl(f, cfg);
            assert_valid(&nl);
            // Build stimulus list with 'static-free names via leak-free interning.
            let mut ins: Vec<SeqIn> = vec![si("rst", 1, 5)];
            for (we, wa, wd) in &wn {
                ins.push(si(leak(we), 1, 0));
                ins.push(si(leak(wa), aw, 0));
                ins.push(si(leak(wd), cfg.width as u32, 0));
            }
            for r in &rn {
                ins.push(si(leak(r), aw, 0));
            }
            let out_refs: Vec<&str> = outs.iter().map(String::as_str).collect();
            seq_check(&nl, &ins, &out_refs, CYCLES, cfg.regs as u64, &|| {
                RfModel::new(&cfg)
            });
        }
    }
}

/// Test-only: give a short-lived String a `'static` lifetime for `SeqIn`.
fn leak(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}

// -------------------------------------------------------------- counter

struct CtrModel {
    q: u64,
    w: u32,
}
// Inputs: load_val, load, en, rst.
impl Model for CtrModel {
    fn outputs(&mut self, i: &[u64]) -> Vec<u64> {
        if i[3] == 1 {
            self.q = 0;
        }
        let carry = u64::from(i[2] == 1 && self.q == mask(self.w));
        vec![self.q, carry]
    }
    fn clock(&mut self, i: &[u64]) {
        if i[3] == 1 {
            return;
        }
        if i[1] == 1 {
            self.q = i[0];
        } else if i[2] == 1 {
            self.q = (self.q + 1) & mask(self.w);
        }
    }
}

fn ctr_nl(f: Form, w: usize) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let lv = b.input("load_val", w);
    let load = b.input("load", 1)[0];
    let en = b.input("en", 1)[0];
    let clk = b.input("clk", 1)[0];
    let rst = b.input("rst", 1)[0];
    let (q, c) = match f {
        Form::Inline => up_counter(&mut b, &lv, load, en, clk, rst),
        Form::Module => up_counter_inst(&mut b, "u_ctr", &lv, load, en, clk, rst),
    };
    b.output_bus("q", &q);
    b.output_sig("carry", c);
    b.finish().unwrap()
}

#[test]
fn counter_matches_model() {
    for w in [1usize, 4, 12] {
        for f in FORMS {
            let nl = ctr_nl(f, w);
            assert_valid(&nl);
            assert_eq!(cell_count(&nl), 4 * w); // 2 (HA) + 1 (load mux) + 1 (DFF_R) per bit
            let ins = [
                si("load_val", w as u32, 0),
                si("load", 1, 3),
                si("en", 1, 0),
                si("rst", 1, 6),
            ];
            seq_check(&nl, &ins, &["q", "carry"], CYCLES, w as u64, &|| CtrModel {
                q: 0,
                w: w as u32,
            });
        }
    }
}

#[test]
fn counter_wraps_at_all_ones() {
    // Dense stimulus rarely reaches all-ones in a 12-bit counter, so a 2-bit
    // counter is also driven with en held high for long runs.
    let nl = ctr_nl(Form::Inline, 2);
    let ins = [
        si("load_val", 2, 0),
        si("load", 1, 6),
        si("en", 1, 0),
        si("rst", 1, 7),
    ];
    seq_check(&nl, &ins, &["q", "carry"], CYCLES, 99, &|| CtrModel {
        q: 0,
        w: 2,
    });
}

// ---------------------------------------------------------------- stack

struct StackModel {
    e: Vec<u64>,
    p: usize,
}
// Inputs: push, pop, din, rst.
impl Model for StackModel {
    fn outputs(&mut self, i: &[u64]) -> Vec<u64> {
        if i[3] == 1 {
            self.e.iter_mut().for_each(|x| *x = 0);
            self.p = 0;
        }
        vec![self.e[self.p], self.p as u64]
    }
    fn clock(&mut self, i: &[u64]) {
        if i[3] == 1 {
            return;
        }
        let d = self.e.len();
        if i[0] == 1 {
            self.p = (self.p + 1) % d;
            self.e[self.p] = i[2];
        } else if i[1] == 1 {
            self.p = (self.p + d - 1) % d;
        }
    }
}

fn stack_nl(f: Form, cfg: StackCfg) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let push = b.input("push", 1)[0];
    let pop = b.input("pop", 1)[0];
    let din = b.input("din", cfg.width);
    let clk = b.input("clk", 1)[0];
    let rst = b.input("rst", 1)[0];
    let o = match f {
        Form::Inline => stack(&mut b, cfg, push, pop, &din, clk, rst),
        Form::Module => stack_inst(&mut b, "u_stk", cfg, push, pop, &din, clk, rst),
    };
    b.output_bus("top", &o.top);
    b.output_bus("ptr", &o.ptr);
    b.finish().unwrap()
}

#[test]
fn stack_matches_model() {
    for (depth, width) in [(1usize, 4usize), (2, 3), (3, 4), (4, 4), (5, 2), (8, 4)] {
        for f in FORMS {
            let nl = stack_nl(f, StackCfg { depth, width });
            assert_valid(&nl);
            let ins = [
                si("push", 1, 0),
                si("pop", 1, 0),
                si("din", width as u32, 0),
                si("rst", 1, 6),
            ];
            seq_check(&nl, &ins, &["top", "ptr"], CYCLES, depth as u64, &|| {
                StackModel {
                    e: vec![0; depth],
                    p: 0,
                }
            });
        }
    }
}

#[test]
fn stack_depth3_is_the_4004_call_stack() {
    // Push 7, 8, 9 into depth 3: the third push wraps onto entry 0 (the pointer
    // returns to 0) and the stack still reads back 9, 8, 7.
    use hardware_vm::hnl::HnlSimulator;
    let nl = stack_nl(Form::Inline, StackCfg { depth: 3, width: 4 });
    let mut s = HnlSimulator::new(&nl).unwrap();
    for v in [7u64, 8, 9] {
        s.set_input("din", v).unwrap();
        s.set_input("push", 1).unwrap();
        s.tick("clk").unwrap();
        s.set_input("push", 0).unwrap();
        assert_eq!(s.read("top").unwrap(), v);
    }
    assert_eq!(s.read("ptr").unwrap(), 0);
    s.set_input("pop", 1).unwrap();
    for v in [8u64, 7] {
        s.tick("clk").unwrap();
        assert_eq!(s.read("top").unwrap(), v);
    }
}
