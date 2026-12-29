//! # The type pass
//!
//! A **set** of types is computed for every value the program can hold, and
//! the program is accepted only if every consumer accepts every member.
//!
//! ```text
//!   PUSH_U16 500; LOCAL_SET 1          local 1: {u16}
//!   top: LOCAL_GET 1; PUSH_U8 1; SUB   SUB accepts {u8,u16,u32}: fine
//!        LOCAL_SET 1                   local 1: {u16, u32}
//! ```
//!
//! Two different disciplines are used (BVM25, "Types"):
//!
//! * **Locals are flow-insensitive**: one set per local for the whole
//!   program, plus an 8-bit definite-assignment mask carried along every
//!   path. A `LOCAL_GET` of a local not certainly assigned adds `unit`.
//! * **Stack positions are flow-sensitive** and must agree exactly where
//!   paths join.
//!
//! The pass walks the code in offset order and is repeated until nothing
//! changes, at most [`MAX_PASSES`] times. [`Walk`] does **one instruction at
//! a time**, so the translator can run the same walk beside itself and never
//! has to restate a typing rule.
//!
//! ## Targets
//!
//! A position is a jump target if a forward jump has named it (it is in the
//! record table) or a backward jump will (a lookahead cursor runs ahead of
//! the walk and marks a 256-bit ring, the same device `validate` uses).

use board_vm_ir::{
    decode_next,
    signature::{
        call_signature, instruction_signature, CallResult, InstructionEffect, Output, TypeSet,
    },
    Op, MAX_LOCALS,
};

use super::{HighWater, NoImage};

/// Passes before giving up with [`NoImage::TypePassLimit`].
pub const MAX_PASSES: u8 = 4;
pub const LIVE_TARGETS: usize = 16;
pub const LATE_TARGETS: usize = 8;
/// The deepest stack a join may have.
pub const JOIN_DEPTH: usize = 4;
/// The deepest stack any port has.
pub const STACK: usize = 32;
/// No capability takes more operands.
pub const MAX_OPERANDS: usize = 8;
/// How far behind a jump its backward target can be, plus the longest
/// instruction: once the walk is this far past a target, nothing returns.
const REACH: usize = 134;

/// A set of the eight slot types, bit `n` being type code `n`
/// (`op::TAG_*`). Built only from the signature table's `TypeSet`s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Set(pub u8);

impl Set {
    pub const EMPTY: Self = Self(0);
    pub const UNIT: Self = Self(1);
    pub const BOOL: Self = Self(1 << 1);
    pub const HANDLE: Self = Self(1 << 6);
    pub const BYTES: Self = Self(1 << 7);

    /// The table's set, re-expressed as bits.
    pub fn of(types: TypeSet) -> Self {
        const ONE: [TypeSet; 8] = [
            TypeSet::UNIT,
            TypeSet::BOOL,
            TypeSet::U8,
            TypeSet::U16,
            TypeSet::U32,
            TypeSet::I16,
            TypeSet::HANDLE,
            TypeSet::BYTES,
        ];
        let mut bits = 0;
        for (bit, one) in ONE.iter().enumerate() {
            if types.contains(*one) {
                bits |= 1 << bit;
            }
        }
        Self(bits)
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether every member is accepted: the operand test.
    pub const fn within(self, accepted: Self) -> bool {
        self.0 & !accepted.0 == 0
    }

    pub const fn has(self, one: Self) -> bool {
        self.0 & one.0 != 0
    }

    /// At most one member (none, in code nothing reaches).
    pub const fn single(self) -> bool {
        self.0 & self.0.wrapping_sub(1) == 0
    }

    /// The highest member's type code; for a set of integer widths that is
    /// the widest. An empty set (dead code) is given `u32`'s.
    pub const fn widest(self) -> u8 {
        if self.0 == 0 {
            super::op::TAG_U32
        } else {
            (7 - self.0.leading_zeros()) as u8
        }
    }

    /// A handle may share a set with nothing (accepting condition 4).
    const fn handle_is_exact(self) -> bool {
        !self.has(Self::HANDLE) || self.0 == Self::HANDLE.0
    }
}

/// What is known just before an instruction.
#[derive(Debug, Clone, Copy)]
pub struct State {
    pub stack: [Set; STACK],
    pub depth: u8,
    /// Bit `n`: local `n` is assigned on every path here.
    pub assigned: u8,
    /// Some path reaches here. Unreached code is walked with empty sets and
    /// a full assignment mask, so it constrains nothing.
    pub live: bool,
}

impl State {
    const fn unreached(depth: u8) -> Self {
        Self {
            stack: [Set::EMPTY; STACK],
            depth,
            assigned: 0xFF,
            live: false,
        }
    }
}

/// The recorded state of a target: eight bytes, plus liveness.
#[derive(Debug, Clone, Copy)]
struct Record {
    offset: u16,
    depth: u8,
    assigned: u8,
    live: bool,
    /// The walk has passed `offset`; only backward jumps still need it.
    walked: bool,
    stack: [Set; JOIN_DEPTH],
}

impl Record {
    fn matches(&self, state: &State) -> bool {
        self.depth == state.depth && self.stack[..] == state.stack[..JOIN_DEPTH]
    }
}

/// One instruction as the walk saw it.
#[derive(Debug, Clone, Copy)]
pub struct Step {
    pub op: Op,
    pub next: usize,
    /// The sets of the popped operands, in pop order.
    pub operands: [Set; MAX_OPERANDS],
    pub popped: u8,
}

/// The working storage of the type pass.
pub struct Walk {
    /// One set per local, growing across passes.
    pub locals: [Set; MAX_LOCALS],
    late: [Option<Record>; LATE_TARGETS],
    records: [Option<Record>; LIVE_TARGETS],
    /// Backward targets ahead of the walk, indexed by offset mod 256.
    ring: [u32; 8],
    looked: usize,
    cleared: usize,
    pub state: State,
    /// Whether the previous instruction can continue into this one.
    pub falls_through: bool,
    pub ip: usize,
    pub changed: bool,
    /// The first accepting condition this pass broke.
    pub failure: Option<NoImage>,
    pub high_water: HighWater,
    max_stack: u8,
}

impl Default for Walk {
    fn default() -> Self {
        Self::new()
    }
}

impl Walk {
    pub const fn new() -> Self {
        Self {
            locals: [Set::EMPTY; MAX_LOCALS],
            late: [None; LATE_TARGETS],
            records: [None; LIVE_TARGETS],
            ring: [0; 8],
            looked: 0,
            cleared: 0,
            state: State::unreached(0),
            falls_through: true,
            ip: 0,
            changed: false,
            failure: None,
            high_water: HighWater::EMPTY,
            max_stack: 0,
        }
    }

    /// Forget everything, for a new module.
    pub fn reset(&mut self, max_stack: u8) {
        *self = Self::new();
        self.max_stack = max_stack;
    }

    /// Start one pass. A module with the persistent-handles flag starts with
    /// one handle on the stack.
    pub fn begin(&mut self, entry_handle: bool) {
        self.records = [None; LIVE_TARGETS];
        self.ring = [0; 8];
        self.looked = 0;
        self.cleared = 0;
        self.ip = 0;
        self.falls_through = true;
        self.changed = false;
        self.failure = None;
        let mut state = State {
            stack: [Set::EMPTY; STACK],
            depth: 0,
            assigned: 0,
            live: true,
        };
        if entry_handle {
            state.depth = 1;
            state.stack[0] = Set::HANDLE;
        }
        self.state = state;
    }

    fn fail(&mut self, reason: NoImage) {
        if self.failure.is_none() {
            self.failure = Some(reason);
        }
    }

    /// Is `offset` (at or ahead of the walk, within reach of it) the target
    /// of any jump?
    pub fn is_target(&self, offset: usize) -> bool {
        self.is_backward_target(offset)
            || self.record(offset).is_some()
            || self.late_at(offset).is_some()
    }

    pub fn is_backward_target(&self, offset: usize) -> bool {
        self.ring[(offset % 256) / 32] & (1 << (offset % 32)) != 0
    }

    fn record(&self, offset: usize) -> Option<usize> {
        self.records
            .iter()
            .position(|r| r.is_some_and(|r| usize::from(r.offset) == offset))
    }

    fn late_at(&self, offset: usize) -> Option<usize> {
        self.late
            .iter()
            .position(|r| r.is_some_and(|r| usize::from(r.offset) == offset))
    }

    /// Decode ahead until every backward jump that could name a position near
    /// the walk has been seen, marking those targets.
    pub fn look_ahead(&mut self, code: &[u8]) {
        // Positions behind the walk leave the ring, so their bits are free
        // for the positions 256 further on.
        while self.cleared < self.ip {
            self.ring[(self.cleared % 256) / 32] &= !(1 << (self.cleared % 32));
            self.cleared += 1;
        }
        while self.looked < code.len() && self.looked <= self.ip + REACH {
            let Ok((op, next)) = decode_next(code, self.looked) else {
                break;
            };
            if let Op::JumpS8(o) | Op::JumpIfFalseS8(o) | Op::JumpIfTrueS8(o) = op {
                if o < 0 {
                    if let Some(target) = next.checked_add_signed(isize::from(o)) {
                        if target >= self.ip {
                            self.ring[(target % 256) / 32] |= 1 << (target % 32);
                        }
                    }
                }
            }
            self.looked = next;
        }
    }

    fn record_of(&mut self, offset: usize, state: &State) -> Result<Record, NoImage> {
        if usize::from(state.depth) > JOIN_DEPTH {
            return Err(NoImage::TranslatorLimit);
        }
        self.high_water.join_depth = self.high_water.join_depth.max(state.depth);
        let mut stack = [Set::EMPTY; JOIN_DEPTH];
        stack.copy_from_slice(&state.stack[..JOIN_DEPTH]);
        // Slots above the depth are not part of the state.
        for slot in stack.iter_mut().skip(usize::from(state.depth)) {
            *slot = Set::EMPTY;
        }
        Ok(Record {
            offset: u16::try_from(offset).map_err(|_| NoImage::TranslatorLimit)?,
            depth: state.depth,
            assigned: state.assigned,
            live: state.live,
            walked: false,
            stack,
        })
    }

    fn insert_record(&mut self, record: Record) -> Result<(), NoImage> {
        let ip = self.ip;
        let free = self
            .records
            .iter()
            .position(|r| r.is_none_or(|r| r.walked && usize::from(r.offset) + REACH < ip));
        let index = free.ok_or(NoImage::TranslatorLimit)?;
        self.records[index] = Some(record);
        let used = self
            .records
            .iter()
            .filter(|r| r.is_some_and(|r| !r.walked || usize::from(r.offset) + REACH >= ip))
            .count() as u8;
        self.high_water.live_targets = self.high_water.live_targets.max(used);
        Ok(())
    }

    /// Merge `edge` into `into`. Positions must agree exactly; the masks
    /// intersect. A disagreement is remembered, not returned: it may be an
    /// artefact of local sets still growing.
    fn join(&mut self, into: &mut Record, edge: Record) {
        if !edge.live {
            return;
        }
        if !into.live {
            let walked = into.walked;
            *into = edge;
            into.walked = walked;
            return;
        }
        if into.depth != edge.depth || into.stack != edge.stack {
            self.fail(NoImage::TypeMismatchPossible);
            for (slot, other) in into.stack.iter_mut().zip(edge.stack) {
                *slot = slot.union(other);
            }
        }
        into.assigned &= edge.assigned;
    }

    /// Come to the instruction at `self.ip` (or the end of the code): join
    /// whatever reaches it. Returns whether it is a jump target.
    pub fn arrive(&mut self, code: &[u8]) -> Result<bool, NoImage> {
        self.look_ahead(code);
        let ip = self.ip;
        if !self.is_target(ip) {
            if !self.falls_through {
                self.state = State::unreached(self.state.depth);
            }
            return Ok(false);
        }
        let mut joined = State::unreached(self.state.depth);
        if self.falls_through {
            joined = self.state;
        }
        let forward = self.record(ip).and_then(|i| self.records[i].take());
        let late = self.late_at(ip).and_then(|i| self.late[i]);
        if forward.is_some() || late.is_some() {
            let mut merged = self.record_of(ip, &joined)?;
            for edge in [forward, late].into_iter().flatten() {
                self.join(&mut merged, edge);
            }
            joined = State::unreached(merged.depth);
            if merged.live {
                joined.live = true;
                joined.assigned = merged.assigned;
                joined.stack[..JOIN_DEPTH].copy_from_slice(&merged.stack);
            }
        }
        if usize::from(joined.depth) > JOIN_DEPTH {
            return Err(NoImage::TranslatorLimit);
        }
        self.state = joined;
        if self.is_backward_target(ip) {
            let mut record = self.record_of(ip, &joined)?;
            record.walked = true;
            self.insert_record(record)?;
        }
        Ok(true)
    }

    /// The edge of a jump from `self.ip` to `target`.
    fn jump_edge(&mut self, target: usize) -> Result<(), NoImage> {
        let state = self.state;
        let edge = self.record_of(target, &state)?;
        if target > self.ip {
            match self.record(target) {
                Some(index) => {
                    if let Some(mut record) = self.records[index] {
                        self.join(&mut record, edge);
                        self.records[index] = Some(record);
                    }
                }
                None => self.insert_record(edge)?,
            }
            return Ok(());
        }
        // Backward (or to itself): the target has been walked.
        let walked = self.record(target).and_then(|i| self.records[i]);
        let Some(walked) = walked else {
            // Evicted or never recorded: nothing can be concluded.
            return Err(NoImage::TranslatorLimit);
        };
        if !edge.live {
            return Ok(());
        }
        if walked.live {
            // Accepting condition 3: the jump may only bring at least the
            // assignments the target's code was typed with, and condition 2:
            // exactly its stack.
            if walked.assigned & !edge.assigned != 0 || !walked.matches(&state) {
                self.fail(NoImage::TypeMismatchPossible);
            }
            // A target that was late in an earlier pass keeps its record up
            // to date with every edge.
            if self.late_at(target).is_none() {
                return Ok(());
            }
        }
        self.remember_late(target, edge)
    }

    /// A target first reached by a backward jump: the next pass types it
    /// with the union of the sets and the intersection of the masks.
    fn remember_late(&mut self, target: usize, edge: Record) -> Result<(), NoImage> {
        match self.late_at(target) {
            Some(index) => {
                if let Some(mut late) = self.late[index] {
                    let before = (late.stack, late.assigned, late.depth);
                    for (slot, other) in late.stack.iter_mut().zip(edge.stack) {
                        *slot = slot.union(other);
                    }
                    late.assigned &= edge.assigned;
                    late.depth = edge.depth;
                    if before != (late.stack, late.assigned, late.depth) {
                        self.changed = true;
                    }
                    self.late[index] = Some(late);
                }
            }
            None => {
                let free = self
                    .late
                    .iter()
                    .position(Option::is_none)
                    .ok_or(NoImage::TranslatorLimit)?;
                self.late[free] = Some(edge);
                self.changed = true;
                let used = self.late.iter().flatten().count() as u8;
                self.high_water.late_targets = self.high_water.late_targets.max(used);
            }
        }
        Ok(())
    }

    fn push(&mut self, set: Set) -> Result<(), NoImage> {
        let depth = usize::from(self.state.depth);
        if depth >= usize::from(self.max_stack).min(STACK) {
            return Err(NoImage::TranslatorLimit);
        }
        if !set.handle_is_exact() {
            self.fail(NoImage::HandleSetNotExact);
        }
        self.state.stack[depth] = set;
        self.state.depth += 1;
        Ok(())
    }

    fn pop(&mut self) -> Result<Set, NoImage> {
        // `validate` proves there is no underflow; fail closed all the same.
        let depth = self.state.depth.checked_sub(1);
        let depth = depth.ok_or(NoImage::TypeMismatchPossible)?;
        self.state.depth = depth;
        Ok(core::mem::take(&mut self.state.stack[usize::from(depth)]))
    }

    fn accept(&mut self, operand: Set, accepted: TypeSet) {
        if !operand.within(Set::of(accepted)) {
            self.fail(NoImage::TypeMismatchPossible);
        }
    }

    /// Type the instruction at `self.ip` and move past it.
    pub fn step(&mut self, code: &[u8]) -> Result<Step, NoImage> {
        let (op, next) = decode_next(code, self.ip).map_err(|_| NoImage::TypeMismatchPossible)?;
        let mut operands = [Set::EMPTY; MAX_OPERANDS];
        let mut popped = 0;
        let mut falls_through = true;
        match instruction_signature(op).effect {
            InstructionEffect::Stack {
                operands: accepted,
                results,
            } => {
                for (index, &accepted) in accepted.iter().enumerate() {
                    operands[index] = self.pop()?;
                    popped += 1;
                    self.accept(operands[index], accepted);
                }
                for &result in results {
                    let set = match result {
                        Output::Of(types) => Set::of(types),
                        Output::Operand(n) => operands[usize::from(n)],
                        Output::Local => self.local_value(op),
                    };
                    self.push(set)?;
                }
            }
            InstructionEffect::Call => {
                let id = match op {
                    Op::CallU8(id) => u16::from(id),
                    Op::CallU16(id) => id,
                    _ => return Err(NoImage::OutsideFastSet),
                };
                let row = call_signature(id).ok_or(NoImage::OutsideFastSet)?;
                if row.operands.len() > MAX_OPERANDS {
                    return Err(NoImage::OutsideFastSet);
                }
                for (index, &accepted) in row.operands.iter().enumerate() {
                    operands[index] = self.pop()?;
                    popped += 1;
                    self.accept(operands[index], accepted);
                }
                match row.result {
                    Some(CallResult::Value(types)) => {
                        let set = Set::of(types);
                        if set.has(Set::BYTES) {
                            return Err(NoImage::UsesByteValues);
                        }
                        self.push(set)?;
                    }
                    Some(CallResult::Handle(_)) => self.push(Set::HANDLE)?,
                    None => {}
                }
            }
        }
        match op {
            Op::LocalSet(index) => self.local_set(index, operands[0])?,
            Op::ReturnTop => {
                if operands[0].has(Set::BYTES) {
                    return Err(NoImage::UsesByteValues);
                }
                if !operands[0].single() {
                    self.fail(NoImage::ReturnTypeNotSingle);
                }
                falls_through = false;
            }
            Op::Halt => falls_through = false,
            Op::JumpS8(o) | Op::JumpIfFalseS8(o) | Op::JumpIfTrueS8(o) => {
                // Bytes are not carried across a join.
                // A mutant without this test survives, and is equivalent: the
                // translator refuses the same programs at the jump, where it
                // cannot make a bytes entry home.
                if self.holds_bytes() {
                    return Err(NoImage::UsesByteValues);
                }
                let target = next
                    .checked_add_signed(isize::from(o))
                    .filter(|&t| t <= code.len())
                    .ok_or(NoImage::TypeMismatchPossible)?;
                self.jump_edge(target)?;
                falls_through = !matches!(op, Op::JumpS8(_));
            }
            Op::Dup | Op::Over
                if self.state.stack[..usize::from(self.state.depth)]
                    .last()
                    .is_some_and(|top| top.has(Set::BYTES)) =>
            {
                return Err(NoImage::UsesByteValues);
            }
            _ => {}
        }
        self.falls_through = falls_through;
        self.ip = next;
        Ok(Step {
            op,
            next,
            operands,
            popped,
        })
    }

    /// Whether any live stack position may hold bytes.
    pub fn holds_bytes(&self) -> bool {
        self.state.stack[..usize::from(self.state.depth)]
            .iter()
            .any(|set| set.has(Set::BYTES))
    }

    /// What `LOCAL_GET` pushes: the local's set, with `unit` added if it may
    /// still be unassigned.
    fn local_value(&mut self, op: Op) -> Set {
        let Op::LocalGet(index) = op else {
            return Set::EMPTY;
        };
        let index = usize::from(index) % MAX_LOCALS;
        // A mutant without this test survives, and is equivalent: it only
        // gives dead code wider sets, which can refuse more, never accept more.
        if !self.state.live {
            return Set::EMPTY;
        }
        if self.state.assigned & (1 << index) == 0 {
            self.locals[index].union(Set::UNIT)
        } else {
            self.locals[index]
        }
    }

    fn local_set(&mut self, index: u8, value: Set) -> Result<(), NoImage> {
        if value.has(Set::BYTES) {
            return Err(NoImage::UsesByteValues);
        }
        let index = usize::from(index) % MAX_LOCALS;
        let union = self.locals[index].union(value);
        if union != self.locals[index] {
            self.locals[index] = union;
            self.changed = true;
        }
        if !union.handle_is_exact() {
            self.fail(NoImage::HandleSetNotExact);
        }
        self.state.assigned |= 1 << index;
        Ok(())
    }

    /// Run passes over `code` until one changes nothing, and accept it only
    /// if it broke no condition. Returns the number of passes.
    pub fn prove(&mut self, code: &[u8], entry_handle: bool) -> Result<u8, NoImage> {
        for pass in 1..=MAX_PASSES {
            self.begin(entry_handle);
            while self.ip < code.len() {
                self.arrive(code)?;
                self.step(code)?;
            }
            // The end of the code is a target like any other if jumps name it.
            self.arrive(code)?;
            if !self.changed {
                return match self.failure {
                    Some(reason) => Err(reason),
                    None => Ok(pass),
                };
            }
        }
        Err(NoImage::TypePassLimit)
    }
}
