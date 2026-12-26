//! The instruction decoder: opcode byte + phase in, control lines out.
//!
//! # Inputs
//!
//! * `op[8]`: the instruction byte.  In phase 0 it is the byte just fetched; in
//!   phase 1 it is the *first* byte of the two-byte instruction, held in the
//!   instruction register.
//! * `phase`: 0 = the byte is the first (or only) byte of an instruction; 1 =
//!   the second byte of a two-byte instruction has just arrived.
//!
//! # The 21 opcodes (PF46 section 4)
//!
//! ```text
//!  byte   name  bytes  what the decoder asserts
//!  -----  ----  -----  -----------------------------------------------------
//!  0x00   NOP     1    nothing
//!  0x01   HLT     1    halt
//!  0x1C   JCN     2    ph0: next_phase           ph1: jcn
//!  0x2P   FIM     2    ph0: next_phase           ph1: fim_we   (P even only)
//!  0x4A   JUN     2    ph0: next_phase           ph1: jump
//!  0x5A   JMS     2    ph0: next_phase           ph1: jump, push
//!  0x8R   ADD     1    alu_op=ADD  acc_we cy_we
//!  0x9R   SUB     1    alu_op=SUB  acc_we cy_we
//!  0xAR   LD      1    alu_op=PASS_B  acc_we
//!  0xBR   XCH     1    alu_op=PASS_B  acc_we xch_we
//!  0xCN   BBL     1    alu_op=PASS_B  b_imm acc_we ret
//!  0xDN   LDM     1    alu_op=PASS_B  b_imm acc_we
//!  0xF0   CLB     1    alu_op=CLB  acc_we cy_we
//!  0xF1   CLC     1    alu_op=CLC  cy_we
//!  0xF2   IAC     1    alu_op=IAC  acc_we cy_we
//!  0xF3   CMC     1    alu_op=CMC  cy_we
//!  0xF4   CMA     1    alu_op=CMA  acc_we
//!  0xF5   RAL     1    alu_op=RAL  acc_we cy_we
//!  0xF6   RAR     1    alu_op=RAR  acc_we cy_we
//!  0xF7   TCC     1    alu_op=TCC  acc_we cy_we
//!  0xF9   TCS     1    alu_op=TCS  acc_we cy_we
//! ```
//!
//! **Every other byte decodes as `NOP`** (all lines 0, `alu_op = HOLD`), as a
//! one-byte instruction: a stray byte never wedges the machine.  That includes
//! `0x02..=0x0F`, `SRC` (odd `0x2_`), `0x3_`, `INC`/`ISZ` (`0x6_`/`0x7_`), the I/O
//! page `0xE_` and the `0xF8`/`0xFA..=0xFF` accumulator codes.  (The oracle
//! `intel4004-gatelevel` *implements* many of these and *rejects* `0x02..=0x0F`,
//! `0xFE`, `0xFF`; PF46 wins: they are `NOP` here.  See the README.)
//!
//! **Phase 1 of a one-byte opcode** cannot happen architecturally (the fetch
//! logic only enters phase 1 after `next_phase`).  It is defined anyway: every
//! line is 0.  So `phase` gates *every* output, and a corrupted phase flop
//! cannot make a one-byte instruction execute twice.
//!
//! # How it is built
//!
//! The high nibble is matched with one 4-input AND per family (`0x8_` is
//! `b7 & ~b6 & ~b5 & ~b4`), the `0xF_` family adds a low-nibble match, and each
//! output is an OR of the families that assert it, ANDed with the phase.
//! Pure combinational logic: no flops.
//!
//! ## The JCN condition
//!
//! The condition *test* needs `ACC` and `CY`, which the decoder does not see, so
//! it is a small separate block, [`jcn_taken`]:
//!
//! ```text
//!   cond = C3 C2 C1 C0       test = (C2 & ACC==0) | (C1 & CY) | (C0 & TEST pin)
//!   taken = test XOR C3      (C3 inverts the sense)
//! ```

use hnl_builder::{Bus, NetlistBuilder, Sig};

use crate::{one, NIBBLE};

/// The decoder's control lines (all 1 bit except `alu_op`).
#[derive(Clone, Debug)]
pub struct Decoded {
    /// ALU operation code ([`crate::alu_op`]), 4 bits; `HOLD` when idle.
    pub alu_op: Bus,
    /// ALU operand B is the immediate nibble (`LDM`, `BBL`), not `Rn`.
    pub b_imm: Sig,
    /// Latch the ALU result into `ACC`.
    pub acc_we: Sig,
    /// Latch the ALU carry into `CY`.
    pub cy_we: Sig,
    /// Write `ACC` into `Rn` (`XCH`).
    pub xch_we: Sig,
    /// Write the register pair from the second byte (`FIM`, phase 1).
    pub fim_we: Sig,
    /// Push the return address (`JMS`, phase 1).
    pub push: Sig,
    /// Pop the stack and load the PC from it (`BBL`).
    pub ret: Sig,
    /// Load the PC with the 12-bit `JUN`/`JMS` address (phase 1).
    pub jump: Sig,
    /// Conditional jump pending (`JCN`, phase 1); combine with [`jcn_taken`].
    pub jcn: Sig,
    /// Set `HALTED` (`HLT`).
    pub halt: Sig,
    /// Go to phase 1 next (first byte of a two-byte instruction).
    pub next_phase: Sig,
}

/// A generous bound on the decoder's cell count, reserved up front.
const DECODER_CELL_BOUND: usize = 160;

impl Decoded {
    fn failed(b: &NetlistBuilder) -> Self {
        let p = b.placeholder();
        Decoded {
            alu_op: Vec::new(),
            b_imm: p,
            acc_we: p,
            cy_we: p,
            xch_we: p,
            fim_we: p,
            push: p,
            ret: p,
            jump: p,
            jcn: p,
            halt: p,
            next_phase: p,
        }
    }
}

/// The 1-bit output ports of the decoder module, in order (everything but
/// `alu_op`).
const SINGLE_PORTS: [&str; 11] = [
    "b_imm",
    "acc_we",
    "cy_we",
    "xch_we",
    "fim_we",
    "push",
    "ret",
    "jump",
    "jcn",
    "halt",
    "next_phase",
];

/// Literals of `bits` that match `value` (true bit or its inverse), one AND.
fn matches(b: &mut NetlistBuilder, bits: &[Sig], inv: &[Sig], value: u8) -> Sig {
    let lits: Vec<Sig> = (0..bits.len())
        .map(|k| {
            if (value >> k) & 1 == 1 {
                bits[k]
            } else {
                inv[k]
            }
        })
        .collect();
    b.and_n(&lits)
}

/// Inline decoder.  `op` must be 8 bits.
pub fn decode(b: &mut NetlistBuilder, op: &Bus, phase: Sig) -> Decoded {
    if !(b.check_eq("decoder op", 8, op.len()) && b.budget(Some(DECODER_CELL_BOUND))) {
        return Decoded::failed(b);
    }
    let lo: Vec<Sig> = op[..4].to_vec();
    let hi: Vec<Sig> = op[4..].to_vec();
    let nlo: Vec<Sig> = lo.iter().map(|&s| b.not(s)).collect();
    let nhi: Vec<Sig> = hi.iter().map(|&s| b.not(s)).collect();
    let p0 = b.not(phase);

    // High-nibble families.
    let h = |b: &mut NetlistBuilder, v: u8| matches(b, &hi, &nhi, v);
    let (h0, h1, h2, h4, h5) = (h(b, 0), h(b, 1), h(b, 2), h(b, 4), h(b, 5));
    let (h8, h9, ha, hb) = (h(b, 8), h(b, 9), h(b, 10), h(b, 11));
    let (hc, hd, hf) = (h(b, 12), h(b, 13), h(b, 15));

    // 0x01 = HLT; 0x2_ with an even low nibble = FIM.
    let lo1 = matches(b, &lo, &nlo, 1);
    let hlt = b.and(h0, lo1);
    let fim = b.and(h2, nlo[0]);

    // 0xF_ accumulator group: one line per implemented low nibble.
    let f = |b: &mut NetlistBuilder, v: u8| {
        let l = matches(b, &lo, &nlo, v);
        b.and(hf, l)
    };
    let (f0, f1, f2, f3) = (f(b, 0), f(b, 1), f(b, 2), f(b, 3));
    let (f4, f5, f6, f7, f9) = (f(b, 4), f(b, 5), f(b, 6), f(b, 7), f(b, 9));

    // One-byte instructions (executed in phase 0) ----------------------------
    let acc_raw = b.or_n(&[hd, ha, hb, hc, h8, h9, f0, f2, f4, f5, f6, f7, f9]);
    let cy_raw = b.or_n(&[h8, h9, f0, f1, f2, f3, f5, f6, f7, f9]);
    let imm_raw = b.or(hd, hc);
    // alu_op bit k = OR of the ops whose code has bit k set (see alu_op).
    let op0_raw = b.or_n(&[hd, ha, hb, hc, h9, f4, f3, f0, f6]); // 1,3,5,7,9,11
    let op1_raw = b.or_n(&[h8, h9, f1, f3, f5, f6]); // 2,3,6,7,10,11
    let op2_raw = b.or_n(&[f2, f4, f1, f3, f9]); // 4,5,6,7,12
    let op3_raw = b.or_n(&[f7, f0, f5, f6, f9]); // 8,9,10,11,12

    let acc_we = b.and(p0, acc_raw);
    let cy_we = b.and(p0, cy_raw);
    let b_imm = b.and(p0, imm_raw);
    let xch_we = b.and(p0, hb);
    let ret = b.and(p0, hc);
    let halt = b.and(p0, hlt);
    let alu_op: Bus = [op0_raw, op1_raw, op2_raw, op3_raw]
        .iter()
        .map(|&r| b.and(p0, r))
        .collect();

    // Two-byte instructions --------------------------------------------------
    let first = b.or_n(&[h1, h4, h5, fim]);
    let next_phase = b.and(p0, first);
    let jcn = b.and(phase, h1);
    let jmp = b.or(h4, h5);
    let jump = b.and(phase, jmp);
    let push = b.and(phase, h5);
    let fim_we = b.and(phase, fim);

    Decoded {
        alu_op,
        b_imm,
        acc_we,
        cy_we,
        xch_we,
        fim_we,
        push,
        ret,
        jump,
        jcn,
        halt,
        next_phase,
    }
}

impl Decoded {
    /// The 1-bit lines in [`SINGLE_PORTS`] order.
    fn singles(&self) -> [Sig; 11] {
        [
            self.b_imm,
            self.acc_we,
            self.cy_we,
            self.xch_we,
            self.fim_we,
            self.push,
            self.ret,
            self.jump,
            self.jcn,
            self.halt,
            self.next_phase,
        ]
    }
}

/// Defines module `ingot4_decoder`: inputs `op[8]`, `phase`; outputs
/// `alu_op[4]` and the 1-bit lines `b_imm`, `acc_we`, `cy_we`, `xch_we`,
/// `fim_we`, `push`, `ret`, `jump`, `jcn`, `halt`, `next_phase`.
pub fn decode_module(b: &mut NetlistBuilder) -> String {
    let name = "ingot4_decoder".to_string();
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let op = m.input("op", 8);
            let phase = m.input_bit("phase");
            let d = decode(m, &op, phase);
            m.output_bus("alu_op", &d.alu_op);
            for (port, sig) in SINGLE_PORTS.iter().zip(d.singles()) {
                m.output_sig(port, sig);
            }
        });
    });
    name
}

/// Instance form of [`decode`].
pub fn decode_inst(b: &mut NetlistBuilder, inst: &str, op: &Bus, phase: Sig) -> Decoded {
    let m = decode_module(b);
    let o = b.instance(inst, &m, &[("op", op), ("phase", &one(phase))]);
    let alu_op = b.out_bus(&o, "alu_op");
    // The eleven names are read in the order of SINGLE_PORTS.
    let s: Vec<Sig> = SINGLE_PORTS.iter().map(|p| b.out_sig(&o, p)).collect();
    let ph = b.placeholder();
    let at = |i: usize| s.get(i).copied().unwrap_or(ph);
    let (b_imm, acc_we, cy_we, xch_we, fim_we) = (at(0), at(1), at(2), at(3), at(4));
    let (push, ret, jump, jcn, halt, next_phase) = (at(5), at(6), at(7), at(8), at(9), at(10));
    Decoded {
        alu_op,
        b_imm,
        acc_we,
        cy_we,
        xch_we,
        fim_we,
        push,
        ret,
        jump,
        jcn,
        halt,
        next_phase,
    }
}

/// The `JCN` condition: 1 when the jump is taken.
///
/// ```text
///   C3 C2 C1 C0 │ meaning
///   ────────────┼─────────────────────────────────────────────
///    0  1  0  0 │ jump if ACC == 0          (Nib emits 0x4)
///    1  1  0  0 │ jump if ACC != 0          (Nib emits 0xC)
///    x  x  1  x │ ... or CY == 1
///    x  x  x  1 │ ... or the TEST pin is asserted
///    1  x  x  x │ invert the whole test
/// ```
///
/// `cond` is 4 bits.  Five cells: three ANDs, an OR3 and the inverting XOR.
pub fn jcn_taken(b: &mut NetlistBuilder, cond: &Bus, acc_zero: Sig, cy: Sig, test: Sig) -> Sig {
    if !(b.check_eq("jcn condition", NIBBLE, cond.len()) && b.budget(Some(5))) {
        return b.placeholder();
    }
    let t_zero = b.and(cond[2], acc_zero);
    let t_cy = b.and(cond[1], cy);
    let t_pin = b.and(cond[0], test);
    let t = b.or_n(&[t_zero, t_cy, t_pin]);
    b.xor(t, cond[3])
}

/// Defines module `ingot4_jcn_taken`: inputs `cond[4]`, `acc_zero`, `cy`,
/// `test`; output `taken`.
pub fn jcn_taken_module(b: &mut NetlistBuilder) -> String {
    let name = "ingot4_jcn_taken".to_string();
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let cond = m.input("cond", NIBBLE);
            let acc_zero = m.input_bit("acc_zero");
            let cy = m.input_bit("cy");
            let test = m.input_bit("test");
            let t = jcn_taken(m, &cond, acc_zero, cy, test);
            m.output_sig("taken", t);
        });
    });
    name
}
