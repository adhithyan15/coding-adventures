//! Architectural state and the PF46 section 10.1 trace normaliser.
//!
//! PF46 says that after every retired instruction each oracle reports the tuple
//!
//! ```text
//! (pc_before, mnemonic, acc, carry, r0..r15, stack_ptr, stack_slots, halted)
//! ```
//!
//! and the harness asserts equality.  The oracles do not speak the same
//! dialect: `intel4004-simulator` prints `JCN 0x4,0x0E`, the gate-level one
//! prints `JCN 4,0E`, one stores the PC as `usize`, the other as `u16`, one
//! keeps the stack as a fixed array, the other as a `Vec`.  [`normalise`] is the
//! single place where those dialects are folded into one [`TraceRow`].
//!
//! ## What the normaliser does, exactly
//!
//! * `mnemonic` becomes the **opcode word only**: the first
//!   whitespace-separated token, ASCII upper-cased, every character that is not
//!   an ASCII letter or digit dropped, at most [`MNEMONIC_MAX`] characters.
//!   Operand formatting (`0x4` vs `4`) is dialect, not behaviour; the operands'
//!   *effects* are compared through the registers, stack and PC.  Dropping
//!   punctuation and capping the length also means a hostile oracle cannot smuggle
//!   control characters or megabytes of text into a divergence report (CWE-117).
//! * Values are **not** masked.  If an oracle reports `acc = 0x1F` the
//!   comparison sees `0x1F`; masking would hide exactly the bug we are hunting.
//! * `carry` and `halted` are booleans; the stack is three slots plus a pointer.
//!
//! RAM, status characters, ports, the `DCL` bank and the `SRC` latch are not part
//! of the PF46 tuple.  They travel beside it in [`TraceRow::ext`] and are
//! compared field by field between the oracles that vote on them (see
//! [`crate::ext`]).  `same_tuple`, `fields`, `FIELD_NAMES` and `FIELD_COUNT`
//! keep their PF46 meaning.
//!
//! One deliberate reading of the tuple: it records `pc_before` only, not the PC
//! after the instruction.  The next row's `pc_before` reveals every PC except
//! the one after the last instruction, so the runner additionally compares
//! [`ArchState::pc`] once at termination (see `runner`).

use crate::ext::ExtState;

/// Number of index registers, `R0..R15`.
pub const REGISTER_COUNT: usize = 16;
/// Depth of the hardware return-address stack (PF46 section 5).
pub const STACK_DEPTH: usize = 3;
/// Longest normalised mnemonic, in characters.
pub const MNEMONIC_MAX: usize = 8;
/// Number of compared fields in a [`TraceRow`]: `pc_before`, `mnemonic`, `acc`,
/// `carry`, 16 registers, `stack_ptr`, 3 stack slots, `halted`.
pub const FIELD_COUNT: usize = 4 + REGISTER_COUNT + 1 + STACK_DEPTH + 1;

/// Names of the compared fields, in [`TraceRow::fields`] order.
pub const FIELD_NAMES: [&str; FIELD_COUNT] = [
    "pc_before",
    "mnemonic",
    "acc",
    "carry",
    "r0",
    "r1",
    "r2",
    "r3",
    "r4",
    "r5",
    "r6",
    "r7",
    "r8",
    "r9",
    "r10",
    "r11",
    "r12",
    "r13",
    "r14",
    "r15",
    "stack_ptr",
    "stack0",
    "stack1",
    "stack2",
    "halted",
];

/// The architectural state of a 4-bit CPU, as an oracle reports it.
///
/// This is the programmer's model of PF46 section 5: accumulator, carry, sixteen
/// 4-bit registers, the PC, the three-slot return stack with its pointer, and the
/// halted flag.  Fields are wide enough to carry *wrong* values (an `acc` of
/// 0x1F) so that a faulty oracle's fault is visible rather than silently masked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ArchState {
    /// Accumulator (architecturally 4 bits).
    pub acc: u8,
    /// Carry / not-borrow flag.
    pub carry: bool,
    /// `R0..R15` (architecturally 4 bits each).
    pub regs: [u8; REGISTER_COUNT],
    /// Program counter after the most recent instruction.
    pub pc: u16,
    /// The three return-address slots.
    pub stack: [u16; STACK_DEPTH],
    /// Stack pointer (counts modulo 3).
    pub stack_ptr: u8,
    /// Set by `HLT`.
    pub halted: bool,
}

/// One normalised trace row: the PF46 tuple for one retired instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceRow {
    /// 1-based index of the retired instruction in this run.
    pub step: u64,
    /// PC of the instruction that just retired.
    pub pc_before: u16,
    /// Opcode word, normalised (see the module docs).
    pub mnemonic: String,
    /// Accumulator after the instruction.
    pub acc: u8,
    /// Carry after the instruction.
    pub carry: bool,
    /// Registers after the instruction.
    pub regs: [u8; REGISTER_COUNT],
    /// Stack pointer after the instruction.
    pub stack_ptr: u8,
    /// Stack slots after the instruction.
    pub stack_slots: [u16; STACK_DEPTH],
    /// Halted flag after the instruction.
    pub halted: bool,
    /// RAM, ports, bank and `SRC` latch after the instruction.  Not part of the
    /// PF46 tuple: [`normalise`] leaves it at [`ExtState::NONE`] and the runner
    /// fills it from [`Oracle::ext_state`](crate::Oracle::ext_state).
    pub ext: ExtState,
}

impl TraceRow {
    /// True if every PF46 tuple field is equal (`step` is bookkeeping and `ext`
    /// is compared separately, by voters only; both are ignored).  The fast path of the runner: only when this is false does it
    /// pay to render [`TraceRow::fields`] for a diff.
    pub fn same_tuple(&self, other: &TraceRow) -> bool {
        self.pc_before == other.pc_before
            && self.mnemonic == other.mnemonic
            && self.acc == other.acc
            && self.carry == other.carry
            && self.regs == other.regs
            && self.stack_ptr == other.stack_ptr
            && self.stack_slots == other.stack_slots
            && self.halted == other.halted
    }

    /// The PF46 tuple fields as `(name, rendered value)` pairs, in
    /// [`FIELD_NAMES`] order.  `step` is bookkeeping and is not compared.
    ///
    /// Values are rendered as decimal text (the mnemonic as itself, booleans as
    /// `0`/`1`) so the diff of two rows is a plain string comparison.
    pub fn fields(&self) -> [String; FIELD_COUNT] {
        let mut out: [String; FIELD_COUNT] = std::array::from_fn(|_| String::new());
        out[0] = self.pc_before.to_string();
        out[1] = self.mnemonic.clone();
        out[2] = self.acc.to_string();
        out[3] = u8::from(self.carry).to_string();
        for (i, r) in self.regs.iter().enumerate() {
            out[4 + i] = r.to_string();
        }
        out[4 + REGISTER_COUNT] = self.stack_ptr.to_string();
        for (i, s) in self.stack_slots.iter().enumerate() {
            out[5 + REGISTER_COUNT + i] = s.to_string();
        }
        out[FIELD_COUNT - 1] = u8::from(self.halted).to_string();
        out
    }
}

/// Fold an oracle's raw mnemonic text into the canonical opcode word.
///
/// ```
/// use cpu_lockstep::state::normalise_mnemonic;
/// assert_eq!(normalise_mnemonic("JCN 0x4,0x0E"), "JCN");
/// assert_eq!(normalise_mnemonic("  ld R3"), "LD");
/// assert_eq!(normalise_mnemonic("W\u{1b}R0\nforged line"), "WR0");
/// assert_eq!(normalise_mnemonic(""), "");
/// ```
pub fn normalise_mnemonic(raw: &str) -> String {
    raw.split_whitespace()
        .next()
        .unwrap_or("")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(MNEMONIC_MAX)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// The PF46 section 10.1 trace normaliser.
///
/// Combines what the oracle said about the retired instruction (`pc_before`
/// and its raw `mnemonic`) with the architectural `state` read straight after
/// it, producing the one row type the runner compares.
///
/// ```
/// use cpu_lockstep::{normalise, ArchState};
/// let mut st = ArchState::default();
/// st.acc = 5;
/// let row = normalise(1, 0, "LDM 5", &st);
/// assert_eq!(row.mnemonic, "LDM");
/// assert_eq!(row.acc, 5);
/// ```
pub fn normalise(step: u64, pc_before: u16, raw_mnemonic: &str, state: &ArchState) -> TraceRow {
    TraceRow {
        step,
        pc_before,
        mnemonic: normalise_mnemonic(raw_mnemonic),
        acc: state.acc,
        carry: state.carry,
        regs: state.regs,
        stack_ptr: state.stack_ptr,
        stack_slots: state.stack,
        halted: state.halted,
        ext: ExtState::NONE,
    }
}
