//! # The shader validator (spec section 2.5): define-before-use
//!
//! The hardware does not clear `r0..r3` or `c` per group, so an unwritten resource holds the
//! previous group's value. To keep a colour a pure function of `(x, y, frame)` a shader must
//! obey:
//!
//! > **Define-before-use.** A resource (`r0..r3`, `c`) is *defined* at a program point if it was
//! > written under the **full mask** (every lane active: since slot 0 or since the last `MSET`,
//! > with no `CMP` since), **or** it was written under some mask `M` and again under `MNOT` of
//! > that same `M`, with no `CMP` or `MSET` in between. A resource may be **read** only when
//! > defined, and **`c` must be defined by `END` or by slot 15** (whichever executes last).
//!
//! ## How the checker tracks the mask
//!
//! As an identity-and-polarity pair, exactly as the spec says:
//!
//! ```text
//!   Full           every lane active (slot 0, after MSET)
//!   Empty          every lane inactive (MNOT of Full)
//!   Id(n, +/-)     "the lanes where condition #n held" / "where it did not"
//!
//!   CMP*   -> Id(fresh, +)        (sound under any mask: M AND cond, then its complement)
//!   MNOT   -> Full <-> Empty,  Id(n, p) -> Id(n, not p)
//!   MSET   -> Full
//! ```
//!
//! `MNOT` is an exact complement of `m_eff` (spec section 2.4), so a write under `Id(n, +)` and
//! a write under `Id(n, -)` together reach every lane, whatever `n` is. A `CMP` or `MSET`
//! forgets every half-written resource, because the identity they refer to is gone.
//!
//! ## Details the checker applies (spec section 2.5)
//!
//! * Bytes after the first `END` are ignored.
//! * The byte `0x00` (`MOV r0,r0`, the padding byte) is exempt: it is a no-op, so reading `r0`
//!   there is not a violation (and it defines nothing).
//! * `MOV` reads only `rs`; `LDI` and `RDS` read nothing.
//! * A reserved byte (`0xE6..=0xFE`) decodes as a no-op; it is *flagged* as a [`Warning`], not
//!   rejected (section 9 asks for reserved bytes to be flagged; the hardware behaviour is
//!   defined).
//!
//! ## The counterexample
//!
//! `RDS r0,X; LDI r1,8; CMPLT r0,r1; OUT r0; END` (`D0 98 71 E0 FF`): `OUT` runs under
//! `Id(1,+)`, so at `END` the colour is only half-defined and the validator returns
//! [`Violation::ColourUndefined`].

use crate::image::ShaderImage;
use crate::opcodes::{decode, Instr, SLOTS};
use std::fmt;

/// A resource a shader can read or write per lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    /// A general register `r0..r3`.
    Reg(u8),
    /// The colour register `c`.
    Colour,
}

impl fmt::Display for Resource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Resource::Reg(n) => write!(f, "r{n}"),
            Resource::Colour => write!(f, "c"),
        }
    }
}

/// Why a shader is not valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Violation {
    /// A resource is read before it is defined.
    ReadBeforeDefine {
        /// The slot of the reading instruction.
        slot: usize,
        /// The register read.
        resource: Resource,
    },
    /// `c` is not defined by `END` (or by slot 15 when there is no `END`).
    ColourUndefined {
        /// The slot after which `c` was required (the `END`, or 15).
        at_slot: usize,
    },
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Violation::ReadBeforeDefine { slot, resource } => {
                write!(f, "slot {slot}: {resource} is read before it is defined")
            }
            Violation::ColourUndefined { at_slot } => {
                write!(f, "c is not defined at slot {at_slot} (END or slot 15)")
            }
        }
    }
}

impl std::error::Error for Violation {}

/// Something worth flagging that does not make a shader invalid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warning {
    /// A reserved byte that the hardware decodes as a no-op.
    ReservedByte {
        /// The slot.
        slot: usize,
        /// The byte.
        byte: u8,
    },
}

/// The result of a successful validation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Reserved bytes found before `END`.
    pub warnings: Vec<Warning>,
}

/// The mask as the checker sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mask {
    Full,
    Empty,
    Id(u32, bool),
}

/// Per resource: defined, or half-written under a mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Def {
    No,
    Half(Mask),
    Yes,
}

/// What an instruction does to the mask, per the section 2.4 table.
struct Tracker {
    mask: Mask,
    next_id: u32,
    regs: [Def; 4],
    colour: Def,
}

impl Tracker {
    fn new() -> Tracker {
        Tracker {
            mask: Mask::Full,
            next_id: 1,
            regs: [Def::No; 4],
            colour: Def::No,
        }
    }

    fn write(&mut self, which: Resource) {
        let mask = self.mask;
        let cell = match which {
            Resource::Reg(n) => &mut self.regs[usize::from(n & 3)],
            Resource::Colour => &mut self.colour,
        };
        *cell = match (*cell, mask) {
            (Def::Yes, _) | (_, Mask::Full) => Def::Yes,
            (_, Mask::Empty) => *cell, // nobody is written
            (Def::Half(Mask::Id(n, p)), Mask::Id(m, q)) if n == m && p != q => Def::Yes,
            (_, m) => Def::Half(m),
        };
    }

    fn forget_halves(&mut self) {
        for cell in self.regs.iter_mut().chain([&mut self.colour]) {
            if matches!(cell, Def::Half(_)) {
                *cell = Def::No;
            }
        }
    }

    fn compare(&mut self) {
        self.forget_halves();
        self.mask = Mask::Id(self.next_id, true);
        self.next_id += 1;
    }

    fn mset(&mut self) {
        self.forget_halves();
        self.mask = Mask::Full;
    }

    fn mnot(&mut self) {
        self.mask = match self.mask {
            Mask::Full => Mask::Empty,
            Mask::Empty => Mask::Full,
            Mask::Id(n, p) => Mask::Id(n, !p),
        };
    }
}

/// Check a shader against define-before-use.
pub fn validate(image: &ShaderImage) -> Result<Report, Violation> {
    let mut t = Tracker::new();
    let mut report = Report::default();
    let mut last = SLOTS - 1;
    for slot in 0..SLOTS {
        let byte = image.slot(slot);
        if byte == 0x00 {
            continue; // the padding no-op (MOV r0,r0)
        }
        let instr = decode(byte);
        for r in instr.reads() {
            if t.regs[usize::from(r & 3)] != Def::Yes {
                return Err(Violation::ReadBeforeDefine {
                    slot,
                    resource: Resource::Reg(r & 3),
                });
            }
        }
        match instr {
            Instr::Two { op, .. } if op.is_compare() => t.compare(),
            Instr::Mset => t.mset(),
            Instr::Mnot => t.mnot(),
            Instr::Out { .. } => t.write(Resource::Colour),
            Instr::Nop(b) => report
                .warnings
                .push(Warning::ReservedByte { slot, byte: b }),
            Instr::End => {
                last = slot;
                break;
            }
            other => {
                if let Some(rd) = other.writes_reg() {
                    t.write(Resource::Reg(rd & 3));
                }
            }
        }
    }
    if t.colour == Def::Yes {
        Ok(report)
    } else {
        Err(Violation::ColourUndefined { at_slot: last })
    }
}
