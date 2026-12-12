//! Block builders, reference models and checkers shared by the test binaries
//! (functional tests, sabotage controls and the integration test).
#![allow(dead_code)]

use super::*;
use gate_netlist_format::Netlist;
use hnl_builder::NetlistBuilder;
use ingot4_netlist::{
    acc_cy, acc_cy_inst, alu, alu_inst, alu_op, decode, decode_inst, pc, pc_inst, regfile,
    regfile_inst, return_stack, return_stack_inst, RegWrite,
};
use intel4004_gatelevel::decoder::decode as oracle_decode;
use intel4004_gatelevel::pc::ProgramCounter;
use intel4004_gatelevel::registers::{Accumulator, CarryFlag, RegisterFile};
use intel4004_gatelevel::stack::HardwareStack;

pub const CYCLES: usize = 10_000;

/// The expected control lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Exp {
    pub alu_op: u8,
    pub b_imm: bool,
    pub acc_we: bool,
    pub cy_we: bool,
    pub xch_we: bool,
    pub fim_we: bool,
    pub push: bool,
    pub ret: bool,
    pub jump: bool,
    pub jcn: bool,
    pub halt: bool,
    pub next_phase: bool,
}

/// Why a byte decodes as it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// One of the 21 v1 opcodes (mnemonic).
    Opcode(&'static str),
    /// Implemented by the oracle but outside the v1 subset: PF46 says NOP.
    OutOfSubset,
    /// Rejected by the oracle (`UnknownOpcode`): PF46 says NOP.
    OracleRejects,
}

/// Classify a byte using the oracle's decoder flags, narrowed to the subset.
pub fn classify(byte: u8) -> Class {
    let d = oracle_decode(byte, None);
    if matches!(byte, 0x02..=0x0F | 0xFE | 0xFF) {
        return Class::OracleRejects;
    }
    if d.is_nop == 1 {
        return Class::Opcode("NOP");
    }
    if d.is_hlt == 1 {
        return Class::Opcode("HLT");
    }
    if d.is_ldm == 1 {
        return Class::Opcode("LDM");
    }
    if d.is_ld == 1 {
        return Class::Opcode("LD");
    }
    if d.is_xch == 1 {
        return Class::Opcode("XCH");
    }
    if d.is_add == 1 {
        return Class::Opcode("ADD");
    }
    if d.is_sub == 1 {
        return Class::Opcode("SUB");
    }
    if d.is_bbl == 1 {
        return Class::Opcode("BBL");
    }
    if d.is_jun == 1 {
        return Class::Opcode("JUN");
    }
    if d.is_jms == 1 {
        return Class::Opcode("JMS");
    }
    if d.is_jcn == 1 {
        return Class::Opcode("JCN");
    }
    if d.is_fim == 1 {
        return Class::Opcode("FIM");
    }
    if d.is_accum == 1 {
        return match d.lower {
            0 => Class::Opcode("CLB"),
            1 => Class::Opcode("CLC"),
            2 => Class::Opcode("IAC"),
            3 => Class::Opcode("CMC"),
            4 => Class::Opcode("CMA"),
            5 => Class::Opcode("RAL"),
            6 => Class::Opcode("RAR"),
            7 => Class::Opcode("TCC"),
            9 => Class::Opcode("TCS"),
            _ => Class::OutOfSubset, // DAC STC DAA KBP DCL
        };
    }
    Class::OutOfSubset // INC ISZ SRC FIN JIN and the E_ I/O page
}

/// The control lines PF46 section 4 prescribes.
pub fn expected(byte: u8, phase: bool) -> Exp {
    let mut e = Exp::default();
    let Class::Opcode(name) = classify(byte) else {
        return e; // everything else: NOP
    };
    let (alu, acc, cy) = match name {
        "LDM" | "LD" => (alu_op::PASS_B, true, false),
        "XCH" => (alu_op::PASS_B, true, false),
        "BBL" => (alu_op::PASS_B, true, false),
        "ADD" => (alu_op::ADD, true, true),
        "SUB" => (alu_op::SUB, true, true),
        "IAC" => (alu_op::IAC, true, true),
        "CMA" => (alu_op::CMA, true, false),
        "CLC" => (alu_op::CLC, false, true),
        "CMC" => (alu_op::CMC, false, true),
        "TCC" => (alu_op::TCC, true, true),
        "CLB" => (alu_op::CLB, true, true),
        "RAL" => (alu_op::RAL, true, true),
        "RAR" => (alu_op::RAR, true, true),
        "TCS" => (alu_op::TCS, true, true),
        _ => (alu_op::HOLD, false, false),
    };
    let two_byte = matches!(name, "JCN" | "FIM" | "JUN" | "JMS");
    if two_byte {
        if phase {
            e.jcn = name == "JCN";
            e.fim_we = name == "FIM";
            e.jump = matches!(name, "JUN" | "JMS");
            e.push = name == "JMS";
        } else {
            e.next_phase = true;
        }
    } else if !phase {
        e.alu_op = alu;
        e.acc_we = acc;
        e.cy_we = cy;
        e.b_imm = matches!(name, "LDM" | "BBL");
        e.xch_we = name == "XCH";
        e.ret = name == "BBL";
        e.halt = name == "HLT";
    }
    e
}

const OUTS: [(&str, u32); 12] = [
    ("alu_op", 4),
    ("b_imm", 1),
    ("acc_we", 1),
    ("cy_we", 1),
    ("xch_we", 1),
    ("fim_we", 1),
    ("push", 1),
    ("ret", 1),
    ("jump", 1),
    ("jcn", 1),
    ("halt", 1),
    ("next_phase", 1),
];

fn pack(e: &Exp) -> Vec<u64> {
    vec![
        u64::from(e.alu_op),
        u64::from(e.b_imm),
        u64::from(e.acc_we),
        u64::from(e.cy_we),
        u64::from(e.xch_we),
        u64::from(e.fim_we),
        u64::from(e.push),
        u64::from(e.ret),
        u64::from(e.jump),
        u64::from(e.jcn),
        u64::from(e.halt),
        u64::from(e.next_phase),
    ]
}

pub fn decoder_nl(f: Form) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let op = b.input("op", 8);
    let phase = b.input_bit("phase");
    let d = match f {
        Form::Inline => decode(&mut b, &op, phase),
        Form::Module => decode_inst(&mut b, "u_dec", &op, phase),
    };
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
    b.finish().expect("build")
}

pub fn decoder_check(nl: &Netlist) -> Result<(), String> {
    comb_check(
        nl,
        &[("op", 8), ("phase", 1)],
        &OUTS,
        Vectors::Exhaustive,
        &|v| pack(&expected(v[0] as u8, v[1] == 1)),
    )
}

// ---------------------------------------------------------------- acc + cy

struct AccModel {
    acc: Accumulator,
    cy: CarryFlag,
}
impl AccModel {
    fn new() -> Self {
        AccModel {
            acc: Accumulator::new(),
            cy: CarryFlag::new(),
        }
    }
}
// inputs: d, acc_we, cy_d, cy_we, rst
impl Model for AccModel {
    fn outputs(&mut self, i: &[u64]) -> Vec<u64> {
        if i[4] == 1 {
            self.acc.reset();
            self.cy.reset();
        }
        vec![u64::from(self.acc.read()), u64::from(self.cy.read())]
    }
    fn clock(&mut self, i: &[u64]) {
        if i[4] == 1 {
            return;
        }
        if i[1] == 1 {
            self.acc.write(i[0] as u8);
        }
        if i[3] == 1 {
            self.cy.write(i[2] == 1);
        }
    }
}

pub fn acc_nl(f: Form) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let d = b.input("d", 4);
    let acc_we = b.input_bit("acc_we");
    let cy_d = b.input_bit("cy_d");
    let cy_we = b.input_bit("cy_we");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let (acc, cy) = match f {
        Form::Inline => acc_cy(&mut b, &d, acc_we, cy_d, cy_we, clk, rst),
        Form::Module => acc_cy_inst(&mut b, "u_acc", &d, acc_we, cy_d, cy_we, clk, rst),
    };
    b.output_bus("acc", &acc);
    b.output_sig("cy", cy);
    b.finish().expect("build")
}

pub fn acc_check(nl: &Netlist, cycles: usize) -> Result<(), String> {
    let ins = [
        si("d", 4, 0),
        si("acc_we", 1, 0),
        si("cy_d", 1, 0),
        si("cy_we", 1, 0),
        si("rst", 1, 4),
    ];
    seq_check(nl, &ins, &["acc", "cy"], cycles, 11, &AccModel::new)
}

// ------------------------------------------------------------- register file

struct RfModel {
    rf: RegisterFile,
}
// inputs: we0, waddr0, wdata0, we1, waddr1, wdata1, raddr, rst
impl Model for RfModel {
    fn outputs(&mut self, i: &[u64]) -> Vec<u64> {
        if i[7] == 1 {
            self.rf.reset();
        }
        vec![u64::from(self.rf.read(i[6] as usize))]
    }
    fn clock(&mut self, i: &[u64]) {
        if i[7] == 1 {
            return;
        }
        if i[0] == 1 {
            self.rf.write(i[1] as usize, i[2] as u8);
        }
        if i[3] == 1 {
            self.rf.write(i[4] as usize, i[5] as u8); // port 1 wins a tie
        }
    }
}

pub fn rf_nl(f: Form) -> Netlist {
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
    let r = match f {
        Form::Inline => regfile(&mut b, clk, rst, &w0, &w1, &raddr),
        Form::Module => regfile_inst(&mut b, "u_rf", clk, rst, &w0, &w1, &raddr),
    };
    b.output_bus("rdata", &r);
    b.finish().expect("build")
}

pub fn rf_check(nl: &Netlist, cycles: usize) -> Result<(), String> {
    let ins = [
        si("we0", 1, 0),
        si("waddr0", 4, 0),
        si("wdata0", 4, 0),
        si("we1", 1, 1),
        si("waddr1", 4, 0),
        si("wdata1", 4, 0),
        si("raddr", 4, 0),
        si("rst", 1, 6),
    ];
    seq_check(nl, &ins, &["rdata"], cycles, 12, &|| RfModel {
        rf: RegisterFile::new(),
    })
}

// ----------------------------------------------------------------------- PC

struct PcModel {
    pc: ProgramCounter,
    mask: u16,
}
// inputs: load_val, load, en, rst
impl Model for PcModel {
    fn outputs(&mut self, i: &[u64]) -> Vec<u64> {
        if i[3] == 1 {
            self.pc.reset();
        }
        let q = u64::from(self.pc.read());
        // `next` = pc + en (wrapping at the PC width): the JMS return address.
        vec![q, (q + i[2]) & u64::from(self.mask)]
    }
    fn clock(&mut self, i: &[u64]) {
        if i[3] == 1 {
            return;
        }
        if i[1] == 1 {
            // The oracle PC is fixed at 12 bits; narrower widths mask.
            self.pc.load(i[0] as u16 & self.mask);
        } else if i[2] == 1 {
            self.pc.increment();
            let v = self.pc.read() & self.mask;
            self.pc.load(v);
        }
    }
}

pub fn pc_nl(f: Form, w: usize) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let lv = b.input("load_val", w);
    let load = b.input_bit("load");
    let en = b.input_bit("en");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let o = match f {
        Form::Inline => pc(&mut b, &lv, load, en, clk, rst),
        Form::Module => pc_inst(&mut b, "u_pc", &lv, load, en, clk, rst),
    };
    b.output_bus("q", &o.q);
    b.output_bus("next", &o.next);
    b.finish().expect("build")
}

pub fn pc_check(nl: &Netlist, w: u32, load_sparse: u32, cycles: usize) -> Result<(), String> {
    let ins = [
        si("load_val", w, 0),
        si("load", 1, load_sparse),
        si("en", 1, 0),
        si("rst", 1, 7),
    ];
    let mask = ((1u32 << w) - 1) as u16;
    seq_check(nl, &ins, &["q", "next"], cycles, 13 + u64::from(w), &|| {
        PcModel {
            pc: ProgramCounter::new(),
            mask,
        }
    })
}

// -------------------------------------------------------------------- stack

struct StackModel {
    st: HardwareStack,
    mask: u16,
}
impl StackModel {
    /// The value the next `pop` would return (and therefore `top`).
    fn top(&self) -> u64 {
        u64::from(self.st.read_levels()[(self.st.depth() + 2) % 3])
    }
}
// inputs: push, pop, din, rst
impl Model for StackModel {
    fn outputs(&mut self, i: &[u64]) -> Vec<u64> {
        if i[3] == 1 {
            self.st.reset();
        }
        vec![self.top(), self.st.depth() as u64]
    }
    fn clock(&mut self, i: &[u64]) {
        if i[3] == 1 {
            return;
        }
        if i[0] == 1 {
            self.st.push(i[2] as u16 & self.mask); // push beats pop
        } else if i[1] == 1 {
            let top = self.top();
            assert_eq!(u64::from(self.st.pop()), top, "oracle pop == oracle top");
        }
    }
}

pub fn stack_nl(f: Form, w: usize) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let push = b.input_bit("push");
    let pop = b.input_bit("pop");
    let din = b.input("din", w);
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let o = match f {
        Form::Inline => return_stack(&mut b, push, pop, &din, clk, rst),
        Form::Module => return_stack_inst(&mut b, "u_stk", push, pop, &din, clk, rst),
    };
    b.output_bus("top", &o.top);
    b.output_bus("ptr", &o.ptr);
    b.finish().expect("build")
}

pub fn stack_check(nl: &Netlist, w: u32, pop_sparse: u32, cycles: usize) -> Result<(), String> {
    let ins = [
        si("push", 1, 0),
        si("pop", 1, pop_sparse),
        si("din", w, 0),
        si("rst", 1, 7),
    ];
    let mask = ((1u32 << w) - 1) as u16;
    seq_check(
        nl,
        &ins,
        &["top", "ptr"],
        cycles,
        21 + u64::from(w),
        &|| StackModel {
            st: HardwareStack::new(),
            mask,
        },
    )
}

// ---------------------------------------------------------------------- ALU

/// A standalone ALU netlist (ports `op a b cy` -> `result cy_out`).
pub fn alu_nl(f: Form) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let op = b.input("op", 4);
    let a = b.input("a", 4);
    let x = b.input("b", 4);
    let cy = b.input_bit("cy");
    let o = match f {
        Form::Inline => alu(&mut b, &op, &a, &x, cy),
        Form::Module => alu_inst(&mut b, "u_alu", &op, &a, &x, cy),
    };
    b.output_bus("result", &o.result);
    b.output_sig("cy_out", o.cy_out);
    b.finish().expect("build")
}
