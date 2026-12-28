//! # The step function: one definition of what an Ingot-8 instruction does
//!
//! ```text
//!   step :  (state, ext)  ->  (state', fx)
//! ```
//!
//! The contract is `code/specs/ISA-ingot8-step-model.md`; every rule below cites its section or
//! the oracle-ledger finding of `ING07` section 3.4 (`F4`, `F7` to `F13`). The model contains
//! **no memory and no port array**: [`Ext`] is what the bus returned (the three instruction
//! bytes, the byte at `M`, the byte on the addressed input port) and [`Fx`] is what the bus must
//! carry out (a memory write, an output-latch write, the cycle count, the fault flag).
//!
//! ```text
//!                         +-------------------------------------------+
//!   state  -------------->|                                           |----> state'
//!   ext.b0 (mem[PC])    ->|   step   (own `match` on the first byte)  |----> fx.cycles   (0..=3)
//!   ext.b1 (mem[PC+1])  ->|                                           |----> fx.mem_we, mem_addr, mem_wdata
//!   ext.b2 (mem[PC+2])  ->|                                           |----> fx.io_we,  io_port,  io_wdata
//!   ext.mval (mem[M])   ->|                                           |----> fx.fault
//!   ext.pin (input port)->|                                           |
//!                         +-------------------------------------------+
//! ```
//!
//! ## How the text is organised
//!
//! 1. [`decode`] turns the first byte into an [`Op`] by looking at its **fields**, exactly the way
//!    the oracles' own `match` does, but written here, by hand, from their behaviour. It is the
//!    model's own decoder; it does not read the isa-table (see `opcodes`).
//! 2. [`step`] applies the rule of that `Op` to the state.
//!
//! ## The opcode map, in one picture
//!
//! The first byte is `GG DDD SSS`. Group `00` and group `10` are regular; group `01` is shared
//! out irregularly (F8), which is why 63 bytes are undefined and why `MOV` has only 37 slots.
//!
//! ```text
//!   GG = 00   SSS: 000 INR   001 DCR   010 ROT (DDD<4) / OUT (DDD>=4)   011 R<F>cc
//!                  100 ----- (undefined, 8 bytes)                       101 RST
//!                  110 MVI   111 R<T>cc, except 0x3F = RET
//!   GG = 01   0x76 HLT   0x7C JMP   0x7E CAL
//!             SSS=001           IN  port DDD
//!             SSS in {000,100}, DDD<=3   J<F|T>cc      (T = SSS bit 2)
//!             SSS in {010,110}, DDD<=3   C<F|T>cc
//!             everything else    MOV DDD,SSS            (37 slots)
//!   GG = 10   ALU op DDD, source SSS (110 = M)           (64 bytes)
//!   GG = 11   0xFF HLT;  SSS = 100: ALU immediate op DDD; all else undefined (55 bytes)
//! ```
//!
//! ## A worked example: `SBB C` with `A = 0x10`, `C = 0x10`, `CY = 1`
//!
//! ```text
//!   byte 0x99 = 10 011 001     group 10, op 3 (SBB), source code 1 (C)
//!   r  = A - C - CY = 0x10 - 0x10 - 1 = 0xFF       (mod 256)
//!   CY = A < C + CY ?  0x10 < 0x11 ?  yes -> borrow, CY = 1
//!   z = 0, s = 1, p = 1 (0xFF has eight ones: even)     A <- 0xFF, PC <- PC + 1
//! ```

use crate::opcodes::Class;
use crate::state::{Flags, RegCode, State, A, ADDR_MASK, M};

/// What the bus returned for this step (contract section 3).
///
/// `b1` and `b2` are read only by instructions of length 2 or 3, `mval` only by those that read
/// `M`, `pin` only by `IN`; elsewhere a field is a don't-care and is never looked at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Ext {
    /// The byte at `PC` (the first byte of the instruction).
    pub b0: u8,
    /// The byte at `PC + 1` (modulo 2^14).
    pub b1: u8,
    /// The byte at `PC + 2` (modulo 2^14).
    pub b2: u8,
    /// The byte at `{H[5:0], L}`.
    pub mval: u8,
    /// The byte on the input port the instruction names (`IN p`).
    pub pin: u8,
}

/// What the bus must carry out (contract section 3). All fields are zero for a halted state.
///
/// `mem_addr`, `mem_wdata`, `io_port` and `io_wdata` are **canonical**: zero unless the
/// instruction uses them (`mem_addr` whenever `M` is read or written; `io_port` for `IN` and
/// `OUT`), so equality of two `Fx` is equality of the observable effect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Fx {
    /// Bus cycles (three clocks each): 0 for a halted state, 1 for a fault, else 1..=3
    /// ([`cycles_of`]).
    pub cycles: u8,
    /// A byte is written to memory (`MOV M,r`, `MVI M`, `INR M`, `DCR M`).
    pub mem_we: bool,
    /// The address `{H[5:0], L}` when `M` is touched.
    pub mem_addr: u16,
    /// The byte to write when `mem_we`.
    pub mem_wdata: u8,
    /// An output latch is written: `OUT p` with `p < 24` (F4: `OUT 25` and `OUT 29` write nothing).
    pub io_we: bool,
    /// The 5-bit port field of `OUT`, or the port of `IN`.
    pub io_port: u8,
    /// The byte to write when `io_we` (the accumulator).
    pub io_wdata: u8,
    /// The first byte was undefined.
    pub fault: bool,
}

impl Fx {
    /// The clocks the netlist spends on the step, READY high: 3 per bus cycle, and one clock
    /// for the halted stutter (contract section 5).
    ///
    /// The result is 16 bits wide because `cycles` is a public byte: any value of it has a
    /// defined clock count, with no overflow.
    pub fn clocks(&self) -> u16 {
        if self.cycles == 0 {
            1
        } else {
            3 * u16::from(self.cycles)
        }
    }
}

/// The result of one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// The state after the instruction.
    pub next: State,
    /// The bus effects.
    pub fx: Fx,
}

/// The eight ALU operations, in the order of the `OOO` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AluOp {
    /// `A + b`
    Add,
    /// `A + b + CY`
    Adc,
    /// `A - b`
    Sub,
    /// `A - b - CY`
    Sbb,
    /// `A & b`
    Ana,
    /// `A ^ b`
    Xra,
    /// `A | b`
    Ora,
    /// flags of `A - b`, `A` unchanged
    Cmp,
}

impl AluOp {
    fn from_field(f: u8) -> AluOp {
        match f & 7 {
            0 => AluOp::Add,
            1 => AluOp::Adc,
            2 => AluOp::Sub,
            3 => AluOp::Sbb,
            4 => AluOp::Ana,
            5 => AluOp::Xra,
            6 => AluOp::Ora,
            _ => AluOp::Cmp,
        }
    }

    /// The register-form mnemonic head.
    pub fn name(self) -> &'static str {
        ["ADD", "ADC", "SUB", "SBB", "ANA", "XRA", "ORA", "CMP"][self as usize]
    }

    /// The immediate-form mnemonic.
    pub fn name_imm(self) -> &'static str {
        ["ADI", "ACI", "SUI", "SBI", "ANI", "XRI", "ORI", "CPI"][self as usize]
    }
}

/// The four rotates, in the order of the `DDD` field (`0..=3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RotOp {
    /// `CY <- A[7]`, `A <- {A[6:0], A[7]}`
    Rlc,
    /// `CY <- A[0]`, `A <- {A[0], A[7:1]}`
    Rrc,
    /// `CY <- A[7]`, `A <- {A[6:0], CY_old}`
    Ral,
    /// `CY <- A[0]`, `A <- {CY_old, A[7:1]}`
    Rar,
}

impl RotOp {
    /// The mnemonic.
    pub fn name(self) -> &'static str {
        ["RLC", "RRC", "RAL", "RAR"][self as usize]
    }
}

/// A decoded first byte. Register fields are instruction codes (`0..=7`, 6 = `M`); `ccc` is the
/// 2-bit flag code (`0 = CY, 1 = Z, 2 = S, 3 = P`); `sense` is `true` for the `T` (taken when
/// the flag is set) form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    /// One of the 63 undefined first bytes.
    Undefined,
    /// `MOV d,s` (37 slots; never both `M`).
    Mov {
        /// Destination register code.
        d: RegCode,
        /// Source register code.
        s: RegCode,
    },
    /// `MVI d,b1`.
    Mvi {
        /// Destination register code.
        d: RegCode,
    },
    /// `INR d`.
    Inr {
        /// The register code.
        d: RegCode,
    },
    /// `DCR d`.
    Dcr {
        /// The register code.
        d: RegCode,
    },
    /// ALU operation with a register or `M` source.
    Alu {
        /// The operation.
        op: AluOp,
        /// Source register code.
        s: RegCode,
    },
    /// ALU operation with the immediate `b1`.
    AluI {
        /// The operation.
        op: AluOp,
    },
    /// A rotate of `A`.
    Rot(RotOp),
    /// `IN port`.
    In {
        /// The port, `0..=7`.
        port: u8,
    },
    /// `OUT port` (the 5-bit field: 17, 21, 25 or 29 are the defined ones).
    Out {
        /// The port field.
        port: u8,
    },
    /// `JMP`.
    Jmp,
    /// Conditional jump.
    Jcc {
        /// Flag code.
        ccc: u8,
        /// Taken when the flag is set (`T`) or clear (`F`).
        sense: bool,
    },
    /// `CAL`.
    Cal,
    /// Conditional call.
    Ccc {
        /// Flag code.
        ccc: u8,
        /// Taken when the flag is set (`T`) or clear (`F`).
        sense: bool,
    },
    /// `RET` (`0x3F`).
    Ret,
    /// Conditional return (15 bytes: F9).
    Rcc {
        /// Flag code.
        ccc: u8,
        /// Taken when the flag is set (`T`) or clear (`F`).
        sense: bool,
    },
    /// `RST n`: a one-byte call to `n * 8`.
    Rst {
        /// The vector number, `0..=7`.
        n: u8,
    },
    /// `HLT` (`0x76` and `0xFF`).
    Hlt,
}

/// Decode a first byte by its fields (see the module documentation for the map).
pub fn decode(b: u8) -> Op {
    let ddd = (b >> 3) & 7;
    let sss = b & 7;
    match b >> 6 {
        0 => match sss {
            0 => Op::Inr { d: ddd },
            1 => Op::Dcr { d: ddd },
            2 => match ddd {
                0 => Op::Rot(RotOp::Rlc),
                1 => Op::Rot(RotOp::Rrc),
                2 => Op::Rot(RotOp::Ral),
                3 => Op::Rot(RotOp::Rar),
                _ => Op::Out {
                    port: (b >> 1) & 0x1F,
                },
            },
            3 => Op::Rcc {
                ccc: ddd & 3,
                sense: false,
            },
            4 => Op::Undefined,
            5 => Op::Rst { n: ddd },
            6 => Op::Mvi { d: ddd },
            _ if b == 0x3F => Op::Ret,
            _ => Op::Rcc {
                ccc: ddd & 3,
                sense: true,
            },
        },
        1 => match b {
            0x76 => Op::Hlt,
            0x7C => Op::Jmp,
            0x7E => Op::Cal,
            _ if sss == 1 => Op::In { port: ddd },
            _ if ddd <= 3 && (sss == 0 || sss == 4) => Op::Jcc {
                ccc: ddd,
                sense: sss == 4,
            },
            _ if ddd <= 3 && (sss == 2 || sss == 6) => Op::Ccc {
                ccc: ddd,
                sense: sss == 6,
            },
            _ => Op::Mov { d: ddd, s: sss },
        },
        2 => Op::Alu {
            op: AluOp::from_field(ddd),
            s: sss,
        },
        _ => match b {
            0xFF => Op::Hlt,
            _ if sss == 4 => Op::AluI {
                op: AluOp::from_field(ddd),
            },
            _ => Op::Undefined,
        },
    }
}

const REG_LETTERS: [char; 8] = ['B', 'C', 'D', 'E', 'H', 'L', 'M', 'A'];
const FLAG_LETTERS: [char; 4] = ['C', 'Z', 'S', 'P'];

fn reg_letter(code: RegCode) -> char {
    REG_LETTERS[(code & 7) as usize]
}

fn cond_name(ccc: u8, sense: bool) -> String {
    format!(
        "{}{}",
        if sense { 'T' } else { 'F' },
        FLAG_LETTERS[(ccc & 3) as usize]
    )
}

impl Op {
    /// The class of this instruction (the table's `class` column).
    pub fn class(&self) -> Class {
        match self {
            Op::Undefined => Class::Undef,
            Op::Mov { .. } => Class::Mov,
            Op::Mvi { .. } => Class::Mvi,
            Op::Inr { .. } => Class::Inr,
            Op::Dcr { .. } => Class::Dcr,
            Op::Alu { .. } => Class::Alu,
            Op::AluI { .. } => Class::AluI,
            Op::Rot(_) => Class::Rot,
            Op::In { .. } => Class::In,
            Op::Out { .. } => Class::Out,
            Op::Jmp => Class::Jmp,
            Op::Jcc { .. } => Class::Jcc,
            Op::Cal => Class::Cal,
            Op::Ccc { .. } => Class::Ccc,
            Op::Ret => Class::Ret,
            Op::Rcc { .. } => Class::Rcc,
            Op::Rst { .. } => Class::Rst,
            Op::Hlt => Class::Hlt,
        }
    }

    /// Is this a defined instruction?
    pub fn is_defined(&self) -> bool {
        !matches!(self, Op::Undefined)
    }

    /// The mnemonic with operand data removed, spelled as the isa-table spells it (`-` for an
    /// undefined byte): `MOV A,B`, `MVI M`, `ADD M`, `JTZ`, `RST 3`, `OUT 17`.
    pub fn mnemonic(&self) -> String {
        match *self {
            Op::Undefined => "-".to_string(),
            Op::Mov { d, s } => format!("MOV {},{}", reg_letter(d), reg_letter(s)),
            Op::Mvi { d } => format!("MVI {}", reg_letter(d)),
            Op::Inr { d } => format!("INR {}", reg_letter(d)),
            Op::Dcr { d } => format!("DCR {}", reg_letter(d)),
            Op::Alu { op, s } => format!("{} {}", op.name(), reg_letter(s)),
            Op::AluI { op } => op.name_imm().to_string(),
            Op::Rot(r) => r.name().to_string(),
            Op::In { port } => format!("IN {port}"),
            Op::Out { port } => format!("OUT {port}"),
            Op::Jmp => "JMP".to_string(),
            Op::Jcc { ccc, sense } => format!("J{}", cond_name(ccc, sense)),
            Op::Cal => "CAL".to_string(),
            Op::Ccc { ccc, sense } => format!("C{}", cond_name(ccc, sense)),
            Op::Ret => "RET".to_string(),
            Op::Rcc { ccc, sense } => format!("R{}", cond_name(ccc, sense)),
            Op::Rst { n } => format!("RST {n}"),
            Op::Hlt => "HLT".to_string(),
        }
    }

    /// The instruction length in bytes (1 for an undefined byte: the fault consumes no operand).
    pub fn length(&self) -> u8 {
        match self {
            Op::Mvi { .. } | Op::AluI { .. } => 2,
            Op::Jmp | Op::Jcc { .. } | Op::Cal | Op::Ccc { .. } => 3,
            _ => 1,
        }
    }

    /// Does the instruction read the byte at `M`?
    pub fn reads_m(&self) -> bool {
        match *self {
            Op::Mov { s, .. } => s == M,
            Op::Inr { d } | Op::Dcr { d } => d == M,
            Op::Alu { s, .. } => s == M,
            _ => false,
        }
    }

    /// Does the instruction write the byte at `M`?
    pub fn writes_m(&self) -> bool {
        match *self {
            Op::Mov { d, .. } | Op::Mvi { d } | Op::Inr { d } | Op::Dcr { d } => d == M,
            _ => false,
        }
    }
}

/// The bus cycles of a running core (contract section 5): one per instruction byte, plus one
/// for a read of `M`, one for a write of `M`, one for `IN` or `OUT`. An undefined byte costs the
/// one fetch that found the fault.
///
/// ```text
///   INR r  1      MOV r,M  2      INR M  3 (IF, MR, MW)      JMP  3      MVI M  3 (IF, IF, MW)
/// ```
pub fn cycles_of(op: &Op) -> u8 {
    op.length()
        + u8::from(op.reads_m())
        + u8::from(op.writes_m())
        + u8::from(matches!(op, Op::In { .. } | Op::Out { .. }))
}

/// One ALU operation: the 8-bit result, the carry (borrow for the subtracts), and whether the
/// result goes back to `A` (everything but `CMP`).
///
/// ```text
///   ADD/ADC   carry out of bit 7 of  A + b (+ CY)              (computed in 9 bits)
///   SUB/SBB   borrow:  A < b (+ CY)                            (so CY = 1 means "A was smaller")
///   ANA XRA ORA   CY = 0
///   CMP       flags of A - b, A unchanged
/// ```
fn alu(op: AluOp, a: u8, b: u8, cy: bool) -> (u8, bool, bool) {
    let (a16, b16, c16) = (u16::from(a), u16::from(b), u16::from(cy));
    match op {
        AluOp::Add => {
            let w = a16 + b16;
            (w as u8, w > 0xFF, true)
        }
        AluOp::Adc => {
            let w = a16 + b16 + c16;
            (w as u8, w > 0xFF, true)
        }
        AluOp::Sub => (a.wrapping_sub(b), a16 < b16, true),
        AluOp::Sbb => (
            a.wrapping_sub(b).wrapping_sub(u8::from(cy)),
            a16 < b16 + c16,
            true,
        ),
        AluOp::Ana => (a & b, false, true),
        AluOp::Xra => (a ^ b, false, true),
        AluOp::Ora => (a | b, false, true),
        AluOp::Cmp => (a.wrapping_sub(b), a16 < b16, false),
    }
}

/// The 14-bit jump/call target `{ b2[5:0], b1 }`: **`b2[7:6]` are ignored** (contract section 4;
/// operand byte `0xD2` gives target `0x1234`).
fn target(e: &Ext) -> u16 {
    ((u16::from(e.b2) & 0x3F) << 8) | u16::from(e.b1)
}

/// One instruction. Total: every state and every [`Ext`] gives a result; there is no panic path
/// and no error. (A state that breaks the invariants of [`State::check`] is the caller's
/// responsibility; the result is still computed. **Every running instruction ends with the
/// program counter masked to 14 bits**, a popped return address included; the other stack words
/// pass through the shifts unchanged, and a halted or faulting step returns the state unchanged,
/// so a wide word stays wide there. On reachable states every word is already 14 bits, so the
/// mask changes nothing.)
///
/// Rules, in the order the contract states them:
///
/// * **Halted.** Nothing changes, `fx` is all zero, `cycles = 0` (one stutter clock).
/// * **Undefined first byte.** `halted <- 1`, `fault <- 1`, **everything else unchanged and the
///   program counter not advanced**, `cycles = 1`, `fx.fault = 1`. Atomic: no register, flag,
///   stack word or bus effect. The oracles return `UnknownOpcode` and change nothing; the
///   model's fault is the same event.
/// * Otherwise the instruction runs and `pc' = (pc + length) mod 2^14` unless it transfers.
///   The model never refuses an instruction for crossing `0x3FFF` (F13): the environment
///   supplies `b1`, `b2` from `pc + 1`, `pc + 2` modulo 2^14. **The oracles refuse** there; see
///   `tests/oracles.rs` for the recorded difference.
pub fn step(s: &State, e: &Ext) -> Step {
    if s.halted {
        return Step {
            next: *s,
            fx: Fx::default(),
        };
    }
    let op = decode(e.b0);
    let mut n = *s;
    let mut fx = Fx {
        cycles: cycles_of(&op),
        ..Fx::default()
    };

    if !op.is_defined() {
        n.halted = true;
        n.fault = true;
        fx.fault = true;
        return Step { next: n, fx };
    }

    let pc = s.pc() & ADDR_MASK;
    let pc_next = pc.wrapping_add(u16::from(op.length())) & ADDR_MASK;
    // Every instruction except a taken transfer ends at `pc_next`; the arms below that
    // transfer overwrite this.
    n.stack[0] = pc_next;

    if op.reads_m() || op.writes_m() {
        fx.mem_addr = s.m_address();
    }

    match op {
        Op::Undefined => {} // handled above; kept so the match is exhaustive without a panic

        // MOV d,s: d <- s, no flags. Never both M (that byte is HLT).
        Op::Mov { d, s: src } => {
            let v = if src == M {
                e.mval
            } else {
                s.reg(src).unwrap_or(0)
            };
            write_dest(&mut n, &mut fx, d, v);
        }

        // MVI d: d <- b1, no flags; d = M writes b1 to memory.
        Op::Mvi { d } => write_dest(&mut n, &mut fx, d, e.b1),

        // INR / DCR: r = d +/- 1 mod 256; z s p from r; CY unchanged; d = M is read-modify-write.
        Op::Inr { d } | Op::Dcr { d } => {
            let old = if d == M {
                e.mval
            } else {
                s.reg(d).unwrap_or(0)
            };
            let r = if matches!(op, Op::Inr { .. }) {
                old.wrapping_add(1)
            } else {
                old.wrapping_sub(1)
            };
            write_dest(&mut n, &mut fx, d, r);
            n.flags = Flags::of_result(r, s.flags.cy);
        }

        // ALU with a register / M source, or with the immediate.
        Op::Alu { op: o, s: src } => {
            let b = if src == M {
                e.mval
            } else {
                s.reg(src).unwrap_or(0)
            };
            run_alu(&mut n, o, b);
        }
        Op::AluI { op: o } => run_alu(&mut n, o, e.b1),

        // Rotates: CY and A only; z s p unchanged.
        Op::Rot(r) => {
            let a = s.a();
            let cy = s.flags.cy;
            let (res, out) = match r {
                // {A[6:0], A[7]} is a circular shift by one
                RotOp::Rlc => (a.rotate_left(1), a & 0x80 != 0),
                // {A[0], A[7:1]}
                RotOp::Rrc => (a.rotate_right(1), a & 1 != 0),
                RotOp::Ral => ((a << 1) | u8::from(cy), a & 0x80 != 0),
                RotOp::Rar => ((a >> 1) | (u8::from(cy) << 7), a & 1 != 0),
            };
            n.set_reg(A, res);
            n.flags.cy = out;
        }

        // IN p: A <- the byte on port p; no flags. The port number is in the opcode.
        Op::In { port } => {
            n.set_reg(A, e.pin);
            fx.io_port = port;
        }

        // OUT p: write A to latch p, but only p < 24 (F4: 25 and 29 decode and write nothing).
        Op::Out { port } => {
            fx.io_port = port;
            fx.io_wdata = s.a();
            fx.io_we = port < 24;
        }

        Op::Jmp => n.stack[0] = target(e),
        Op::Jcc { ccc, sense } => {
            if s.flags.by_code(ccc) == sense {
                n.stack[0] = target(e);
            }
        }

        // CAL: the return address is already in word 0 (pc'), then the target is pushed over it.
        Op::Cal => n.push(target(e)),
        Op::Ccc { ccc, sense } => {
            if s.flags.by_code(ccc) == sense {
                n.push(target(e));
            }
        }

        Op::Ret => n.pop(),
        Op::Rcc { ccc, sense } => {
            if s.flags.by_code(ccc) == sense {
                n.pop();
            }
        }

        // RST n: push pc', then pc <- n * 8.
        Op::Rst { n: vector } => n.push(u16::from(vector) << 3),

        // HLT: the program counter IS advanced past the halt byte (set above).
        Op::Hlt => n.halted = true,
    }

    // A popped return address may be wide only on an illegal state; the program counter never is.
    n.stack[0] &= ADDR_MASK;
    Step { next: n, fx }
}

/// Write `v` to register `d`, or to memory when `d` is `M` (recording the write in `fx`).
fn write_dest(n: &mut State, fx: &mut Fx, d: RegCode, v: u8) {
    if d == M {
        fx.mem_we = true;
        fx.mem_wdata = v;
    } else {
        n.set_reg(d, v);
    }
}

/// Apply an ALU operation with second operand `b` to `A` and the flags of `n`.
fn run_alu(n: &mut State, op: AluOp, b: u8) {
    let (r, cy, writes_a) = alu(op, n.a(), b, n.flags.cy);
    n.flags = Flags::of_result(r, cy);
    if writes_a {
        n.set_reg(A, r);
    }
}
