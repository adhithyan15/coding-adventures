//! # The plain interpreter
//!
//! A second implementation of section 2.3, written in a deliberately different style from
//! [`crate::step`]: ordinary `u8` arithmetic, one byte at a time, a `match` on the decoded
//! [`Instr`] instead of bit predicates and mux chains. It shares no code with `lane_step`
//! (only the byte decoder table of [`crate::opcodes`], which an exhaustive test cross-checks
//! against `lane_step`'s own bit-level decode).
//!
//! ```text
//!   byte --decode--> Instr --match--> u8 arithmetic on one lane --> next lane state
//! ```
//!
//! The mask follows spec section 2.4 literally:
//!
//! ```text
//!   m_eff = 1 if t == 0 else m        (before the instruction)
//!   m'    = m_eff, unless the instruction is a compare / MSET / MNOT
//! ```

use crate::image::ShaderImage;
use crate::opcodes::{decode, Instr, Op1, Op2, Sel, LANES, SLOTS};
use crate::state::{ArrayScalar, Clock, LaneScalar};

/// One clock of one lane, on plain integers. `x` is the lane's `X`, `lane` its number `k`.
fn lane(l: &LaneScalar, done_eff: bool, clk: &Clock, x: u8, k: u8) -> LaneScalar {
    let mut n = *l;
    let m_eff = clk.t == 0 || !l.moff;
    if !done_eff {
        let mut new_m = m_eff;
        match decode(clk.byte) {
            Instr::Two { op, rd, rs } => {
                let (a, b) = (l.r[usize::from(rd & 3)], l.r[usize::from(rs & 3)]);
                let v = match op {
                    Op2::Mov => Some(b),
                    Op2::Add => Some(a.wrapping_add(b)),
                    Op2::Sub => Some(a.wrapping_sub(b)),
                    Op2::And => Some(a & b),
                    Op2::Or => Some(a | b),
                    Op2::Xor => Some(a ^ b),
                    Op2::CmpEq => {
                        new_m = m_eff && a == b;
                        None
                    }
                    Op2::CmpLt => {
                        new_m = m_eff && a < b;
                        None
                    }
                };
                if let (Some(v), true) = (v, m_eff) {
                    n.r[usize::from(rd & 3)] = v;
                }
            }
            Instr::Ldi { rd, imm } => {
                if m_eff {
                    n.r[usize::from(rd & 3)] = imm;
                }
            }
            Instr::One { op, rd } => {
                let a = l.r[usize::from(rd & 3)];
                let v = match op {
                    Op1::Shl => a << 1,
                    Op1::Shr => a >> 1,
                    Op1::Not => !a,
                    Op1::Swp => a.rotate_left(4),
                };
                if m_eff {
                    n.r[usize::from(rd & 3)] = v;
                }
            }
            Instr::Rds { rd, sel } => {
                let v = match sel {
                    Sel::X => x,
                    Sel::Y => clk.y,
                    Sel::F => clk.f,
                    Sel::Lane => k,
                };
                if m_eff {
                    n.r[usize::from(rd & 3)] = v;
                }
            }
            Instr::Out { rs } => {
                if m_eff {
                    n.c = l.r[usize::from(rs & 3)] & 0x3F;
                }
            }
            Instr::Mset => new_m = true,
            Instr::Mnot => new_m = !m_eff,
            Instr::End | Instr::Nop(_) => {}
        }
        n.moff = !new_m;
    }
    if clk.t == (SLOTS - 1) as u8 {
        n.d = n.c; // loaded from c's next value, whatever `done` says
    }
    n
}

/// One clock of the whole array, in place.
pub fn step(s: &mut ArrayScalar, clk: &Clock) {
    let done_eff = s.done && clk.t != 0;
    let mut next = *s;
    for k in 0..LANES {
        let x = clk.g.wrapping_mul(4).wrapping_add(k as u8);
        next.lanes[k] = lane(&s.lanes[k], done_eff, clk, x, k as u8);
    }
    next.done = done_eff || clk.byte == 0xFF;
    *s = next;
}

/// Run a whole group (slots 0..=15) of `image` from `start`, at group `g`, line `y`, frame `f`.
/// Returns the state after slot 15; the four colours are [`ArrayScalar::colours`].
pub fn run_group(image: &ShaderImage, start: ArrayScalar, g: u8, y: u8, f: u8) -> ArrayScalar {
    let mut s = start;
    for t in 0..SLOTS {
        let clk = Clock {
            byte: image.slot(t),
            t: t as u8,
            g,
            y,
            f,
        };
        step(&mut s, &clk);
    }
    s
}
