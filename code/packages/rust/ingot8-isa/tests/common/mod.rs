#![allow(dead_code)] // each test binary uses a different part of this shared module

//! Shared test helpers.
//!
//! [`expected_fx`] derives what the effect record of a step must be **from the isa-table row and
//! the pre-state only** (port, `M` access, bus cycles, class), never from the model's own
//! decoder, so it is a second statement of the contract's section 3 canonical form:
//!
//! ```text
//!   undefined byte      cycles 1, fault, nothing else
//!   M read or written   mem_addr = {H[5:0], L}; otherwise mem_addr = 0
//!   M written           mem_we, mem_wdata = the register (MOV M,r), b1 (MVI M), mval +/- 1 (INR/DCR M)
//!   IN p                io_port = p, no write, io_wdata = 0
//!   OUT p               io_port = p, io_wdata = A, io_we only for p < 24 (F4)
//!   everything else     all of those fields zero
//! ```

use ingot8_isa::opcodes::info;
use ingot8_isa::{Class, Ext, Fx, State};

/// The register code of a table letter (`B C D E H L M A` = 0..=7).
pub fn code_of(letter: char) -> u8 {
    "BCDEHLMA".find(letter).expect("a register letter") as u8
}

/// The effect record the contract requires for `byte` from `pre` with environment `e`.
pub fn expected_fx(byte: u8, pre: &State, e: &Ext) -> Fx {
    let row = info(byte);
    let mut fx = Fx {
        cycles: row.cycles,
        ..Fx::default()
    };
    if !row.defined {
        fx.fault = true;
        return fx;
    }
    if row.mem.reads() || row.mem.writes() {
        // {H[5:0], L}, computed here rather than by `State::m_address`.
        fx.mem_addr = (u16::from(pre.reg(4).unwrap() & 0x3F) << 8) | u16::from(pre.reg(5).unwrap());
    }
    if row.mem.writes() {
        fx.mem_we = true;
        fx.mem_wdata = match row.class {
            Class::Mov => pre
                .reg(code_of(row.src.expect("MOV has a source")))
                .unwrap(),
            Class::Mvi => e.b1,
            Class::Inr => e.mval.wrapping_add(1),
            Class::Dcr => e.mval.wrapping_sub(1),
            other => panic!("{other:?} writes M?"),
        };
    }
    match row.class {
        Class::Out => {
            let port = row.port.expect("OUT has a port");
            fx.io_port = port;
            fx.io_wdata = pre.a();
            fx.io_we = port < 24;
        }
        Class::In => fx.io_port = row.port.expect("IN has a port"),
        _ => {}
    }
    fx
}

/// The ten flag combinations an ALU instruction can leave (`z s p` of a result byte, and `CY`):
/// the five result bytes below give `z s p` = 101, 010, 011, 000, 001.
pub const FLAG_SOURCES: [u8; 5] = [0x00, 0x80, 0x81, 0x01, 0x03];

/// Machine code that leaves the flag combination `idx` (`0..10`): `MVI A,r ; ORA A` sets `z s p`
/// of `r` and clears `CY`; `MVI A,0x80 ; RLC` then sets `CY` and touches nothing else.
pub fn flag_program(idx: usize) -> Vec<u8> {
    let mut p = vec![0x3E, FLAG_SOURCES[idx % 5], 0xB7];
    if idx >= 5 {
        p.extend_from_slice(&[0x3E, 0x80, 0x02]);
    }
    p
}

/// The flags `flag_program(idx)` leaves, as `(cy, z, s, p)`.
pub fn flags_of(idx: usize) -> (bool, bool, bool, bool) {
    let r = FLAG_SOURCES[idx % 5];
    (
        idx >= 5,
        r == 0,
        r & 0x80 != 0,
        r.count_ones().is_multiple_of(2),
    )
}

/// Is a conditional instruction taken from these flags? From the table's `cond` and `sense`
/// columns; an unconditional one (no `cond`) is always taken.
pub fn taken(byte: u8, flags: &ingot8_isa::Flags) -> bool {
    let row = info(byte);
    match (row.cond, row.sense) {
        (Some(c), Some(sense)) => {
            let f = match c {
                'C' => flags.cy,
                'Z' => flags.z,
                'S' => flags.s,
                _ => flags.p,
            };
            f == (sense == 'T')
        }
        _ => true,
    }
}

/// Frame conditions: what a step must **not** change, derived from the table row and the
/// pre-state only, so they also hold on states no oracle can reach (garbage above `depth`,
/// flag patterns an ALU cannot produce):
///
/// * registers other than the row's `dst` are unchanged;
/// * flags are unchanged unless the class is ALU/ALUI (all four recomputed), INR/DCR (not `CY`)
///   or ROT (only `CY`);
/// * the stack words and depth are unchanged unless the byte is a transfer, and a transfer
///   changes exactly what a jump, a push or a pop changes;
/// * the program counter is `pc + length` (mod 2^14) unless a transfer is taken.
pub fn frame_check(byte: u8, pre: &State, e: &Ext, post: &State) {
    let row = info(byte);
    let name = format!("{byte:#04x} {}", row.mnemonic);
    if !row.defined {
        let mut want = *pre;
        want.halted = true;
        want.fault = true;
        assert_eq!(*post, want, "{name}: a fault changes only halted and fault");
        return;
    }
    for code in [0u8, 1, 2, 3, 4, 5, 7] {
        if row.dst.map(code_of) != Some(code) {
            assert_eq!(
                post.reg(code),
                pre.reg(code),
                "{name}: register {code} must not change"
            );
        }
    }
    let (pf, qf) = (pre.flags, post.flags);
    match row.class {
        Class::Alu | Class::AluI => {}
        Class::Inr | Class::Dcr => assert_eq!(qf.cy, pf.cy, "{name}: CY"),
        Class::Rot => assert_eq!((qf.z, qf.s, qf.p), (pf.z, pf.s, pf.p), "{name}: z s p"),
        _ => assert_eq!(qf, pf, "{name}: no flag may change"),
    }
    assert_eq!(post.halted, row.class == Class::Hlt, "{name}: halted");
    assert!(!post.fault, "{name}: fault");
    let pc = pre.pc() & 0x3FFF;
    let next = (pc + u16::from(row.length)) & 0x3FFF;
    let target = ((u16::from(e.b2) & 0x3F) << 8) | u16::from(e.b1);
    let tk = taken(byte, &pf);
    let same_below =
        |from_pre: &[u16], to_post: &[u16]| assert_eq!(from_pre, to_post, "{name}: stack words");
    match row.class {
        Class::Jmp | Class::Jcc => {
            assert_eq!(post.pc(), if tk { target } else { next }, "{name}: pc");
            same_below(&pre.stack[1..], &post.stack[1..]);
            assert_eq!(post.depth, pre.depth, "{name}: depth");
        }
        Class::Cal | Class::Ccc | Class::Rst if tk => {
            let t = if row.class == Class::Rst {
                u16::from((byte >> 3) & 7) << 3
            } else {
                target
            };
            assert_eq!(post.pc(), t, "{name}: pc");
            assert_eq!(post.stack[1], next, "{name}: return address");
            same_below(&pre.stack[1..7], &post.stack[2..]);
            assert_eq!(post.depth, (pre.depth + 1).min(7), "{name}: depth");
        }
        Class::Ret | Class::Rcc if tk => {
            same_below(&pre.stack[1..], &post.stack[..7]);
            assert_eq!(post.stack[7], 0, "{name}: word 7 zero-filled");
            assert_eq!(post.depth, pre.depth.saturating_sub(1), "{name}: depth");
        }
        _ => {
            assert_eq!(post.pc(), next, "{name}: pc");
            same_below(&pre.stack[1..], &post.stack[1..]);
            assert_eq!(post.depth, pre.depth, "{name}: depth");
        }
    }
}
