//! # The architectural state of Ingot-8 (`ING07` section 4.1, contract section 2)
//!
//! Everything an instruction can change, and nothing else. The 16 KiB memory, the eight input
//! latches and the 24 output latches are **not** here: they belong to the environment, which
//! hands the model the bytes it needs ([`crate::step::Ext`]) and receives the writes it must
//! perform ([`crate::step::Fx`]).
//!
//! ```text
//!   field          width  meaning
//!   -------------  -----  ------------------------------------------------------------
//!   regs[0..7]     8 x 7  B C D E H L A   (slots 0..5 are the instruction codes of
//!                                          B..L; A, code 7, lives in slot 6)
//!   flags          4      CY Z S P         (all 0 at reset, P too: F11)
//!   stack[0..8]    14 x 8 word 0 is the PROGRAM COUNTER, words 1..7 are return addresses
//!   depth          3      saved return addresses, saturating 0..=7
//!   halted         1      set by HLT and by a fault; only reset clears it
//!   fault          1      set by an undefined first byte; invariant: fault implies halted
//! ```
//!
//! That is the oracles' 176 architectural bits (56 + 4 + 112 + 3 + 1, finding F15) plus `fault`:
//! **177 bits**.
//!
//! ## Why the register file has seven slots
//!
//! An instruction names a register with three bits, `B C D E H L M A` = `0..=7`, but code 6 is
//! `M`, *the byte of memory at `{H[5:0], L}`*, not a register. Storing the seven real registers
//! densely would make `A` slot 6, and that is what [`State::reg`] and [`State::set_reg`] hide:
//! callers use the instruction code, and asking for code 6 is a typed `None`, never a panic.
//!
//! ```text
//!   code:  0 1 2 3 4 5 6 7            slot:  0 1 2 3 4 5 6
//!          B C D E H L M A                   B C D E H L A
//! ```

/// A register code of an instruction (`0..=7`); code 6 is `M` and has no storage here.
pub type RegCode = u8;

/// The register code of `H`.
pub const H: RegCode = 4;
/// The register code of `L`.
pub const L: RegCode = 5;
/// The register code that names memory, not a register.
pub const M: RegCode = 6;
/// The register code of the accumulator.
pub const A: RegCode = 7;

/// Width of every program counter, return address, jump target and memory address.
pub const ADDR_BITS: u32 = 14;
/// The mask of a 14-bit address.
pub const ADDR_MASK: u16 = (1 << ADDR_BITS) - 1;
/// The number of 14-bit stack words (word 0 is the program counter).
pub const STACK_WORDS: usize = 8;
/// The deepest the saved-return-address count goes (the depth saturates here).
pub const MAX_DEPTH: u8 = 7;

/// The four condition flags.
///
/// `p` is **even parity** (`1` when the result has an even number of ones), and it is `0` at
/// reset although zero has even parity (F11): reset clears every flag, it does not compute them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Flags {
    /// Carry / borrow.
    pub cy: bool,
    /// Zero.
    pub z: bool,
    /// Sign (bit 7 of the result).
    pub s: bool,
    /// Even parity of the result.
    pub p: bool,
}

impl Flags {
    /// The flags a result byte produces, with the carry supplied by the caller:
    ///
    /// ```text
    ///   r = 0x81 = 1000 0001      two ones -> even   ->  z = 0, s = 1, p = 1
    ///   r = 0x00                                     ->  z = 1, s = 0, p = 1
    /// ```
    pub fn of_result(r: u8, cy: bool) -> Flags {
        Flags {
            cy,
            z: r == 0,
            s: r & 0x80 != 0,
            p: r.count_ones().is_multiple_of(2),
        }
    }

    /// The flag named by a 2-bit condition code `ccc`: `0 = CY, 1 = Z, 2 = S, 3 = P`.
    /// Only the low two bits are used, which is why the conditional-return aliases exist (F9).
    pub fn by_code(&self, ccc: u8) -> bool {
        match ccc & 3 {
            0 => self.cy,
            1 => self.z,
            2 => self.s,
            _ => self.p,
        }
    }
}

/// The architectural state: see the module documentation for the layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct State {
    regs: [u8; 7],
    /// The flags.
    pub flags: Flags,
    /// The eight 14-bit stack words; word 0 is the program counter.
    pub stack: [u16; STACK_WORDS],
    /// The number of saved return addresses, `0..=7`.
    pub depth: u8,
    /// Set by `HLT` and by a fault.
    pub halted: bool,
    /// Set by an undefined first byte.
    pub fault: bool,
}

impl Default for State {
    fn default() -> Self {
        State::reset()
    }
}

/// Why a [`State`] is not a legal state of the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateError {
    /// A stack word does not fit in 14 bits.
    WideStackWord {
        /// The word index.
        index: usize,
        /// Its value.
        value: u16,
    },
    /// `depth` is above 7.
    DepthTooLarge(u8),
    /// `fault` is set but `halted` is not.
    FaultWithoutHalt,
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StateError::WideStackWord { index, value } => {
                write!(f, "stack word {index} is {value:#06x}, wider than 14 bits")
            }
            StateError::DepthTooLarge(d) => write!(f, "depth {d} is above 7"),
            StateError::FaultWithoutHalt => write!(f, "fault is set but halted is not"),
        }
    }
}

impl std::error::Error for StateError {}

impl State {
    /// The reset state (F11): every field zero. Memory and the input latches are the
    /// environment's and are not touched by reset on either oracle.
    pub fn reset() -> State {
        State {
            regs: [0; 7],
            flags: Flags::default(),
            stack: [0; STACK_WORDS],
            depth: 0,
            halted: false,
            fault: false,
        }
    }

    /// The program counter (stack word 0).
    pub fn pc(&self) -> u16 {
        self.stack[0]
    }

    /// The value of register `code` (`0..=7`), or `None` for `M` (code 6) and for codes above 7.
    pub fn reg(&self, code: RegCode) -> Option<u8> {
        slot(code).map(|i| self.regs[i])
    }

    /// Set register `code`. Returns `false`, changing nothing, for `M` and for codes above 7.
    pub fn set_reg(&mut self, code: RegCode, value: u8) -> bool {
        match slot(code) {
            Some(i) => {
                self.regs[i] = value;
                true
            }
            None => false,
        }
    }

    /// The accumulator.
    pub fn a(&self) -> u8 {
        self.regs[6]
    }

    /// The seven registers in storage order `B C D E H L A`.
    pub fn regs(&self) -> &[u8; 7] {
        &self.regs
    }

    /// Build a state from its parts, refusing an illegal one (hostile or corrupted input).
    pub fn from_parts(
        regs: [u8; 7],
        flags: Flags,
        stack: [u16; STACK_WORDS],
        depth: u8,
        halted: bool,
        fault: bool,
    ) -> Result<State, StateError> {
        let s = State {
            regs,
            flags,
            stack,
            depth,
            halted,
            fault,
        };
        s.check()?;
        Ok(s)
    }

    /// The memory address `{H[5:0], L}` that `M` names: **14 bits**, bits 7:6 of `H` are ignored
    /// (contract section 2; observed on both oracles).
    pub fn m_address(&self) -> u16 {
        (u16::from(self.regs[H as usize] & 0x3F) << 8) | u16::from(self.regs[L as usize])
    }

    /// Check the invariants: 14-bit stack words, `depth <= 7`, `fault` implies `halted`.
    pub fn check(&self) -> Result<(), StateError> {
        for (index, &value) in self.stack.iter().enumerate() {
            if value > ADDR_MASK {
                return Err(StateError::WideStackWord { index, value });
            }
        }
        if self.depth > MAX_DEPTH {
            return Err(StateError::DepthTooLarge(self.depth));
        }
        if self.fault && !self.halted {
            return Err(StateError::FaultWithoutHalt);
        }
        Ok(())
    }

    /// Push a return/target pair, the literal push-down shift register of F12:
    ///
    /// ```text
    ///   before:  [ pc , r1 , r2 , r3 , r4 , r5 , r6 , r7 ]
    ///   after:   [ target , pc , r1 , r2 , r3 , r4 , r5 , r6 ]        (r7 is lost)
    ///            depth <- min(depth + 1, 7)
    /// ```
    ///
    /// `pc` must already be the address after the instruction (the caller advanced it).
    pub(crate) fn push(&mut self, target: u16) {
        for i in (1..STACK_WORDS).rev() {
            self.stack[i] = self.stack[i - 1];
        }
        self.stack[0] = target & ADDR_MASK;
        if self.depth < MAX_DEPTH {
            self.depth += 1;
        }
    }

    /// Pop: shift everything up and **zero-fill** word 7 (F12); the shifts happen whatever the
    /// depth is, so a return at depth 0 loads word 1 into the program counter.
    ///
    /// ```text
    ///   before:  [ x , r1 , r2 , r3 , r4 , r5 , r6 , r7 ]
    ///   after:   [ r1 , r2 , r3 , r4 , r5 , r6 , r7 , 0 ]
    ///            depth <- max(depth - 1, 0)
    /// ```
    pub(crate) fn pop(&mut self) {
        for i in 0..STACK_WORDS - 1 {
            self.stack[i] = self.stack[i + 1];
        }
        self.stack[STACK_WORDS - 1] = 0;
        self.depth = self.depth.saturating_sub(1);
    }
}

/// The storage slot of a register code: `B..L` are 0..=5, `A` is 6, `M` has none.
fn slot(code: RegCode) -> Option<usize> {
    match code {
        0..=5 => Some(code as usize),
        A => Some(6),
        _ => None,
    }
}
