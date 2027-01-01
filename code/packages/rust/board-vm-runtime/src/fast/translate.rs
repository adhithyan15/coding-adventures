//! # The translator, and the replay
//!
//! One forward pass over the bytecode, beside the accepting type pass, keeping
//! a compile-time **picture** of the operand stack. An entry says where the
//! value of a stack position is right now:
//!
//! | entry      | the value is                        | emitted when pushed |
//! |------------|-------------------------------------|---------------------|
//! | `Small(k)` | the constant `k` (0..=255), nowhere | nothing             |
//! | `Literal`  | in a constant slot                  | nothing             |
//! | `Local(n)` | in local `n`'s slot                 | nothing             |
//! | `Home`     | in this position's own slot         | already there       |
//! | `Bytes`    | in the module's constant pool       | nothing             |
//!
//! No entry ever says "in some *other* position's slot": only constants move
//! in the picture; `DUP`, `SWAP` and `OVER` of anything else emit real moves,
//! so a type can never be separated from its contents.
//!
//! ```text
//!   LOCAL_GET 1      picture [local 1]          (no word)
//!   PUSH_U8 1        picture [local 1, 1]       (no word)
//!   SUB_U32          SUBI slot8, local1, 1  ... and because the next
//!   LOCAL_SET 1      instruction stores it:  SUBI local1, local1, 1
//! ```
//!
//! ## The replay
//!
//! Translation is a pure function of the bytes and the port, so what an image
//! does not store can be recomputed: the source offset of a fault, the
//! picture at a halt whose stack is kept, the stack depth at a pause. The
//! **replay** is the same translation with a sink that only counts words and
//! stops noting when it has passed the word asked about.

use board_vm_ir::{
    decode_next,
    signature::{call_signature, CallResult},
    FeatureSet, Module, Op, CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_READ, CAP_GPIO_WRITE,
    CAP_TIME_NOW_MS, CAP_TIME_SLEEP_MS, FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
};

use super::check::CheckWorkspace;
use super::op::{self, Binary};
use super::walk::{Set, Step, Walk, LIVE_TARGETS, STACK};
use super::{has_loop, ImageInfo, NoImage, Port, MAX_CODE_WORDS};

/// Forward jumps waiting for their target's word index.
pub const PENDING_JUMPS: usize = 16;

/// One stack position of the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Entry {
    #[default]
    Home,
    Local(u8),
    Small(u8),
    Literal {
        slot: u8,
        value: u32,
    },
    Bytes {
        offset: u16,
        len: u8,
    },
}

impl Entry {
    /// The value, if translation knows it.
    const fn constant(self) -> Option<u32> {
        match self {
            Self::Small(k) => Some(k as u32),
            Self::Literal { value, .. } => Some(value),
            Self::Home | Self::Local(_) | Self::Bytes { .. } => None,
        }
    }

    /// Moving an entry about the picture changes nothing at run time.
    const fn is_constant(self) -> bool {
        matches!(
            self,
            Self::Small(_) | Self::Literal { .. } | Self::Bytes { .. }
        )
    }
}

/// What the replay learnt about one word. The picture and the position types
/// at that point stay in the [`Workspace`] the replay used
/// ([`Workspace::picture`], [`Workspace::position_type`]): a copy of them
/// would be a few hundred bytes returned by value on a 1 KB stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// The source offset of the instruction that emitted the word.
    pub ip: usize,
    /// Where the stack interpreter's instruction pointer is after it: the
    /// target of a jump taken backwards, the next instruction otherwise.
    pub resume_ip: usize,
    pub depth: u8,
}

// A single immutable-source replay result. The remaining picture and
// position types of a zero-depth exit are empty. No dynamic values,
// capabilities, HAL data, or return values are cached.
struct EmptyExit {
    module: Module<'static>,
    key: super::ImageKey,
    size: u16,
    word: u16,
}

/// All the working storage of translation: a static on a board.
pub struct Workspace {
    empty: Option<EmptyExit>,
    candidate: u16,
    walk: Walk,
    picture: [Entry; STACK],
    /// The values of the constant slots, in slot order.
    literals: [u32; Port::MAX_CONSTANTS as usize],
    literal_count: u8,
    /// (target offset, index of the jump word) of unpatched forward jumps.
    pending: [Option<(u16, u16)>; PENDING_JUMPS],
    /// (target offset, word index) of backward targets already passed.
    labels: [Option<(u16, u16)>; LIVE_TARGETS],
    /// The image check's storage. It is here, not on the stack, for the same
    /// reason as everything else; the check itself shares no code with the
    /// translator and clears it before use.
    pub(super) check: CheckWorkspace,
}

impl Default for Workspace {
    fn default() -> Self {
        Self::new()
    }
}

impl Workspace {
    pub(super) fn reset_exit(&mut self) {
        self.empty = None;
        self.candidate = u16::MAX;
    }

    pub(super) fn bind_exit(&mut self, module: Module<'static>, key: super::ImageKey, size: usize) {
        if self.candidate != u16::MAX {
            self.empty = Some(EmptyExit {
                module,
                key,
                size: size as u16,
                word: self.candidate,
            });
        }
    }

    #[inline(always)]
    pub(super) fn proves_empty(
        &self,
        module: &Module<'_>,
        key: super::ImageKey,
        size: usize,
        word: usize,
    ) -> bool {
        let Some(proof) = self.empty.as_ref() else {
            return false;
        };
        let super::ImageKey {
            slot,
            generation,
            capabilities,
            port,
            epoch,
        } = key;
        usize::from(proof.word) == word
            && usize::from(proof.size) == size
            && slot == proof.key.slot
            && generation == proof.key.generation
            && capabilities == proof.key.capabilities
            && port == proof.key.port
            && epoch == proof.key.epoch
            && module.flags == proof.module.flags
            && module.max_stack == proof.module.max_stack
            && core::ptr::eq(module.code, proof.module.code)
            && core::ptr::eq(module.const_pool, proof.module.const_pool)
    }

    /// `const`, so that a board can lay the workspace out in a static at
    /// compile time. Building it at run time would pass all of it through the
    /// caller's stack, and the Uno R4's main stack (1 KB) is smaller than it.
    pub const fn new() -> Self {
        Self {
            empty: None,
            candidate: u16::MAX,
            walk: Walk::new(),
            picture: [Entry::Home; STACK],
            literals: [0; Port::MAX_CONSTANTS as usize],
            literal_count: 0,
            pending: [None; PENDING_JUMPS],
            labels: [None; LIVE_TARGETS],
            check: CheckWorkspace::new(),
        }
    }

    /// After a replay that returned a [`Hit`]: where the value of each stack
    /// position is.
    pub fn picture(&self) -> &[Entry; STACK] {
        &self.picture
    }

    /// After a replay that returned a [`Hit`]: the tag a kept value of this
    /// position is written with.
    pub fn position_type(&self, position: usize) -> u32 {
        u32::from(self.walk.state.stack[position % STACK].widest())
    }
}

/// Where the words go: into the cache, or nowhere while a replay counts.
struct Sink<'a> {
    words: Option<&'a mut [u32]>,
    len: usize,
    /// The first index an image may not use.
    cap: usize,
}

impl Sink<'_> {
    fn emit(&mut self, word: u32) -> Result<(), NoImage> {
        if self.len >= self.cap {
            return Err(NoImage::ImageTooLarge);
        }
        if let Some(slot) = self.words.as_mut().and_then(|w| w.get_mut(self.len)) {
            *slot = word;
        }
        self.len += 1;
        Ok(())
    }

    fn patch(&mut self, index: usize, bits: u32) {
        if let Some(word) = self.words.as_mut().and_then(|w| w.get_mut(index)) {
            *word |= bits;
        }
    }
}

struct Translator<'a, 'w> {
    module: &'a Module<'a>,
    port: Port,
    ws: &'w mut Workspace,
    sink: Sink<'w>,
    /// Instructions not yet counted by any word.
    since: u32,
    /// The sum of `op::charge` over the current flush segment's words.
    allowance: u32,
    keepable: bool,
    high_pending: u8,
}

/// A literal too wide for an operation's field, as the value its slot holds.
fn literal_of(op: Op) -> Option<u32> {
    match op {
        Op::PushFalse => Some(0),
        Op::PushTrue => Some(1),
        Op::PushU8(v) => Some(u32::from(v)),
        Op::PushU16(v) => Some(u32::from(v)),
        Op::PushU32(v) => Some(v),
        // An i16 is sign-extended in its slot.
        Op::PushI16(v) => Some(i32::from(v) as u32),
        _ => None,
    }
}

fn binary_of(op: Op) -> Option<Binary> {
    Some(match op {
        Op::AddU32 => Binary::Add,
        Op::SubU32 => Binary::Sub,
        Op::MulU32 => Binary::Mul,
        Op::AndU32 => Binary::And,
        Op::OrU32 => Binary::Or,
        Op::XorU32 => Binary::Xor,
        Op::ShlU32 => Binary::Shl,
        Op::ShrU32 => Binary::Shr,
        Op::EqU32 => Binary::Eq,
        Op::LtU32 => Binary::Lt,
        _ => return None,
    })
}

impl Translator<'_, '_> {
    fn depth(&self) -> usize {
        usize::from(self.ws.walk.state.depth)
    }

    fn home(&self, position: usize) -> u8 {
        Port::STACK_BASE + position as u8
    }

    fn emit(&mut self, op: u8, a: u8, b: u8, c: u8) -> Result<(), NoImage> {
        // A word that takes a count ends its segment; any other adds what
        // it may carry. Literal words go to the sink directly: they are not
        // dispatched.
        self.allowance = if op::charges(op) {
            0
        } else {
            self.allowance.saturating_add(u32::from(op::charge(op)))
        };
        self.sink.emit(op::word(op, a, b, c))
    }

    /// Count an instruction that emits nothing of its own.
    ///
    /// No count field may pass 255, so the pending count is written out as a
    /// `COUNT` word before it could.
    fn tally(&mut self) -> Result<(), NoImage> {
        self.room(1)?;
        self.since += 1;
        Ok(())
    }

    /// Make sure `own` more instructions fit a count field.
    fn room(&mut self, own: u32) -> Result<(), NoImage> {
        if self.since + own > 255 {
            self.flush_count()?;
        }
        Ok(())
    }

    // dispatch-form: begin (hashed, see `DISPATCH_FORM`)
    /// Write one `COUNT` word taking as much of the pending count as the
    /// segment so far allows.
    fn count_word(&mut self) -> Result<(), NoImage> {
        let allowed = self.allowance.saturating_add(u32::from(op::MAX_CHARGE));
        let n = self.since.min(allowed).min(255);
        self.emit(op::COUNT, n as u8, 0, 0)?;
        self.since -= n;
        Ok(())
    }

    fn flush_count(&mut self) -> Result<(), NoImage> {
        while self.since > 0 {
            self.count_word()?;
        }
        Ok(())
    }

    /// The count a counted word of kind `code` carries: everything pending,
    /// plus its own. What the segment's words may not carry is written out
    /// first.
    fn take(&mut self, own: u32, code: u8) -> Result<u8, NoImage> {
        while self.since > 0
            && self.since + own
                > self
                    .allowance
                    .saturating_add(u32::from(op::charge(code)))
                    .min(255)
        {
            self.count_word()?;
        }
        let n = self.since + own;
        self.since = 0;
        Ok(n as u8)
    }
    // dispatch-form: end

    fn mov(&mut self, dest: u8, source: u8) -> Result<(), NoImage> {
        if dest == source {
            return Ok(());
        }
        self.emit(op::MOV, dest, source, 0)
    }

    /// Put `entry`'s value in slot `dest`.
    fn load(&mut self, dest: u8, entry: Entry, position: usize) -> Result<(), NoImage> {
        match entry {
            Entry::Home => self.mov(dest, self.home(position)),
            Entry::Local(n) => self.mov(dest, n),
            Entry::Literal { slot, .. } => self.mov(dest, slot),
            Entry::Small(k) => self.emit(op::LOADK, dest, k, 0),
            Entry::Bytes { .. } => Err(NoImage::UsesByteValues),
        }
    }

    /// Make stack position `i` live in its own slot.
    fn make_home(&mut self, i: usize) -> Result<(), NoImage> {
        let entry = self.ws.picture[i];
        self.load(self.home(i), entry, i)?;
        self.ws.picture[i] = Entry::Home;
        Ok(())
    }

    /// Make every entry below `depth` home. The sources are local and
    /// constant slots and the destinations stack slots, so the moves can be
    /// made in any order.
    fn make_all_home(&mut self, depth: usize) -> Result<(), NoImage> {
        for i in 0..depth {
            self.make_home(i)?;
        }
        Ok(())
    }

    /// The slot an operation reads position `i`'s popped value from.
    fn source(&mut self, i: usize) -> Result<u8, NoImage> {
        match self.ws.picture[i] {
            Entry::Home => Ok(self.home(i)),
            Entry::Local(n) => Ok(n),
            Entry::Literal { slot, .. } => Ok(slot),
            Entry::Small(value) => {
                // Effects can read a preinitialized slot. Binary operations
                // still see Small and use their inline right operand.
                if let Some(slot) = self.literal_slot(u32::from(value)) {
                    return Ok(slot);
                }
                self.make_home(i)?;
                Ok(self.home(i))
            }
            Entry::Bytes { .. } => Err(NoImage::UsesByteValues),
        }
    }

    /// Before local `n` is overwritten, copy home every entry below `depth`
    /// that still refers to it.
    fn detach_local(&mut self, n: u8, depth: usize) -> Result<(), NoImage> {
        for i in 0..depth {
            if self.ws.picture[i] == Entry::Local(n) {
                self.make_home(i)?;
            }
        }
        Ok(())
    }

    /// If the next instruction is a `LOCAL_SET` that nothing jumps to, its
    /// local and length.
    fn next_local_set(&self) -> Option<(u8, usize)> {
        let ip = self.ws.walk.ip;
        match decode_next(self.module.code, ip) {
            Ok((Op::LocalSet(n), next)) if !self.ws.walk.is_target(ip) => Some((n, next - ip)),
            _ => None,
        }
    }

    /// Retarget a result at stack position `position` straight into a local,
    /// consuming the `LOCAL_SET` that follows.
    fn retarget(&mut self, position: usize) -> Result<u8, NoImage> {
        let Some((n, _)) = self.next_local_set() else {
            return Ok(self.home(position));
        };
        self.detach_local(n, position)?;
        Ok(n)
    }

    /// Walk past the `LOCAL_SET` a producer has already performed.
    fn consume_local_set(&mut self) -> Result<(), NoImage> {
        self.ws.walk.arrive(self.module.code)?;
        self.ws.walk.step(self.module.code)?;
        self.tally()
    }

    fn all_single(&self, depth: usize) -> bool {
        self.ws.walk.state.stack[..depth]
            .iter()
            .zip(&self.ws.picture)
            .all(|(set, entry)| set.single() && !matches!(entry, Entry::Bytes { .. }))
    }

    /// Point the jumps waiting for `offset` at the next word.
    fn land(&mut self, offset: usize) -> Result<(), NoImage> {
        let here = self.sink.len;
        for i in 0..PENDING_JUMPS {
            let Some((target, at)) = self.ws.pending[i] else {
                continue;
            };
            if usize::from(target) != offset {
                continue;
            }
            let at = usize::from(at);
            let bits = Self::offset_bits(at, here)?;
            self.sink.patch(at, bits);
            self.ws.pending[i] = None;
        }
        Ok(())
    }

    /// The offset field (byte `c`) of the jump word at `at` going to word
    /// `target`, already shifted into place.
    fn offset_bits(at: usize, target: usize) -> Result<u32, NoImage> {
        let offset = target as isize - (at as isize + 1);
        let offset = i8::try_from(offset).map_err(|_| NoImage::JumpTooFar)?;
        Ok(u32::from(offset as u8) << 24)
    }

    fn jump(
        &mut self,
        opcode: u8,
        slot: u8,
        n: u8,
        target: usize,
        from: usize,
    ) -> Result<(), NoImage> {
        let at = self.sink.len;
        self.emit(opcode, slot, n, 0)?;
        if target > from {
            let used = self.ws.pending.iter().flatten().count() as u8;
            let free = self
                .ws
                .pending
                .iter()
                .position(Option::is_none)
                .ok_or(NoImage::TranslatorLimit)?;
            self.ws.pending[free] = Some((target as u16, at as u16));
            self.high_pending = self.high_pending.max(used + 1);
        } else {
            let label = self
                .ws
                .labels
                .iter()
                .flatten()
                .find(|(offset, _)| usize::from(*offset) == target)
                .ok_or(NoImage::TranslatorLimit)?;
            let bits = Self::offset_bits(at, usize::from(label.1))?;
            self.sink.patch(at, bits);
        }
        Ok(())
    }

    /// The work owed before the instruction (or the end) at `ip`.
    fn arrive(&mut self) -> Result<(), NoImage> {
        let ip = self.ws.walk.ip;
        // The lookahead must have run before "is this a target?" is asked.
        self.ws.walk.look_ahead(self.module.code);
        let fell = self.ws.walk.falls_through;
        let depth_before = self.depth();
        let is_target = self.ws.walk.is_target(ip);
        if is_target && fell {
            // Every path into a target must agree on where the operands are.
            self.make_all_home(depth_before)?;
        }
        self.ws.walk.arrive(self.module.code)?;
        if !fell {
            self.ws.picture = [Entry::Home; STACK];
        }
        if is_target {
            // Every path arrives owing no count, and starts a segment: a
            // jump here does not run the words before.
            self.flush_count()?;
            self.allowance = 0;
            self.land(ip)?;
            if self.ws.walk.is_backward_target(ip) {
                let free = self
                    .ws
                    .labels
                    .iter()
                    .position(|l| l.is_none_or(|(o, _)| usize::from(o) + 134 < ip))
                    .ok_or(NoImage::TranslatorLimit)?;
                self.ws.labels[free] = Some((ip as u16, self.sink.len as u16));
            }
        }
        Ok(())
    }

    /// Translate one instruction. Returns the offset execution resumes at if
    /// the word emitted is a check point.
    fn instruction(&mut self) -> Result<usize, NoImage> {
        let from = self.ws.walk.ip;
        let before = self.depth();
        let step = self.ws.walk.step(self.module.code)?;
        let next = step.next;
        match step.op {
            Op::Nop | Op::BoolToU32 => {
                // BOOL_TO_U32 changes the type, not the bits.
                self.tally()?;
            }
            Op::PushFalse
            | Op::PushTrue
            | Op::PushU8(_)
            | Op::PushU16(_)
            | Op::PushU32(_)
            | Op::PushI16(_) => {
                self.tally()?;
                let value = literal_of(step.op).unwrap_or(0);
                self.ws.picture[before] = self.constant(value, before)?;
            }
            Op::PushBytes { offset, len } => {
                self.tally()?;
                self.ws.picture[before] = Entry::Bytes { offset, len };
            }
            Op::Dup | Op::Over => {
                self.tally()?;
                let source = before - if step.op == Op::Dup { 1 } else { 2 };
                let entry = self.ws.picture[source];
                self.ws.picture[before] = if entry.is_constant() {
                    entry
                } else {
                    self.load(self.home(before), entry, source)?;
                    Entry::Home
                };
            }
            Op::Drop => self.tally()?,
            Op::Swap => {
                self.tally()?;
                let (a, b) = (before - 2, before - 1);
                if self.ws.picture[a].is_constant() && self.ws.picture[b].is_constant() {
                    self.ws.picture.swap(a, b);
                } else {
                    self.make_home(a)?;
                    self.make_home(b)?;
                    let (x, y, t) = (self.home(a), self.home(b), self.port.temporary());
                    self.mov(t, x)?;
                    self.mov(x, y)?;
                    self.mov(y, t)?;
                }
            }
            Op::LocalGet(n) => {
                self.tally()?;
                self.ws.picture[before] = Entry::Local(n);
            }
            Op::LocalSet(n) => {
                self.tally()?;
                let top = before - 1;
                let entry = self.ws.picture[top];
                if entry != Entry::Local(n) {
                    self.detach_local(n, top)?;
                    self.load(n, entry, top)?;
                }
            }
            Op::Halt => {
                let n = self.take(1, op::HALT)?;
                self.keepable &= self.all_single(before);
                // On an explicit halt, this is the exact replay PC and
                // post-instruction depth that note() will observe.
                if before == 0 && self.ws.walk.state.depth == 0 && self.sink.words.is_some() {
                    self.ws.candidate = self.sink.len as u16;
                }
                self.emit(op::HALT, n, before as u8, 0)?;
            }
            Op::ReturnTop => {
                let top = before - 1;
                let value = self.source(top)?;
                let n = self.take(1, op::RETURN)?;
                self.keepable &= self.all_single(top);
                // RETURN has already consumed the value being returned.
                // Its dynamic tag and value are still read by execute_fast.
                if top == 0 && self.ws.walk.state.depth == 0 && self.sink.words.is_some() {
                    self.ws.candidate = self.sink.len as u16;
                }
                self.emit(op::RETURN, value, n, top as u8)?;
                self.sink.emit(u32::from(step.operands[0].widest()))?;
            }
            Op::JumpS8(offset) => {
                self.make_all_home(before)?;
                let n = self.take(1, op::JMP)?;
                let target = next.wrapping_add_signed(isize::from(offset));
                // A backward jump is a check point and records the depth.
                let depth = if target > from { 0 } else { before as u8 };
                self.jump(op::JMP, depth, n, target, from)?;
                return Ok(target);
            }
            Op::JumpIfFalseS8(offset) | Op::JumpIfTrueS8(offset) => {
                let top = before - 1;
                let target = next.wrapping_add_signed(isize::from(offset));
                let slot = self.condition(top, target <= from)?;
                let n = self.take(1, op::JZ)?;
                let opcode = if matches!(step.op, Op::JumpIfTrueS8(_)) {
                    op::JNZ
                } else {
                    op::JZ
                };
                self.jump(opcode, slot, n, target, from)?;
                return Ok(target);
            }
            Op::NezU32 => return self.nez(before),
            Op::CallU8(id) => return self.call(u16::from(id), &step, before),
            Op::CallU16(id) => return self.call(id, &step, before),
            _ => {
                let binary = binary_of(step.op).ok_or(NoImage::OutsideFastSet)?;
                self.binary(binary, before)?;
            }
        }
        Ok(next)
    }

    fn literal_slot(&self, value: u32) -> Option<u8> {
        self.ws.literals[..usize::from(self.ws.literal_count)]
            .iter()
            .position(|&candidate| candidate == value)
            .map(|index| self.port.constant_base() + index as u8)
    }

    fn prologue_constant(&mut self, value: u32) -> Result<(), NoImage> {
        let count = self.ws.literal_count;
        if count < self.port.constant_slots && self.literal_slot(value).is_none() {
            self.ws.literals[usize::from(count)] = value;
            self.ws.literal_count += 1;
            let slot = self.port.constant_base() + count;
            self.emit(op::LOADK32, slot, 0, 0)?;
            self.sink.emit(value)?;
        }
        Ok(())
    }

    /// The picture entry of a pushed constant.
    fn constant(&mut self, value: u32, position: usize) -> Result<Entry, NoImage> {
        if let Ok(small) = u8::try_from(value) {
            return Ok(Entry::Small(small));
        }
        match self.literal_slot(value) {
            Some(slot) => Ok(Entry::Literal { slot, value }),
            None => {
                // More literals than constant slots: load it where it goes.
                let home = self.home(position);
                self.emit(op::LOADK32, home, 0, 0)?;
                self.sink.emit(value)?;
                Ok(Entry::Home)
            }
        }
    }

    /// The operand of a conditional jump: flush what stays, then read the
    /// popped value from wherever it is.
    ///
    /// A backward jump is a check point and its word has no field to spare,
    /// so its condition is made home first: the slot it names is then
    /// `STACK_BASE + depth` (see [`op::pause_depth`]).
    fn condition(&mut self, top: usize, backward: bool) -> Result<u8, NoImage> {
        self.make_all_home(top)?;
        if backward {
            self.make_home(top)?;
        }
        self.source(top)
    }

    /// `NEZ`, fused with a following conditional jump that nothing targets.
    fn nez(&mut self, before: usize) -> Result<usize, NoImage> {
        let top = before - 1;
        let from = self.ws.walk.ip;
        let next = decode_next(self.module.code, from).ok();
        if let Some((Op::JumpIfTrueS8(offset) | Op::JumpIfFalseS8(offset), after)) = next {
            if !self.ws.walk.is_target(from) {
                let opcode = if matches!(next, Some((Op::JumpIfTrueS8(_), _))) {
                    op::JNZ
                } else {
                    op::JZ
                };
                self.ws.walk.arrive(self.module.code)?;
                self.ws.walk.step(self.module.code)?;
                let target = after.wrapping_add_signed(isize::from(offset));
                let slot = self.condition(top, target <= from)?;
                let n = self.take(2, op::JZ)?;
                self.jump(opcode, slot, n, target, from)?;
                return Ok(target);
            }
        }
        let source = self.source(top)?;
        self.tally()?;
        let dest = self.retarget(top)?;
        self.emit(op::NEZ, dest, source, 0)?;
        self.finish_producer(dest, top)
    }

    /// After a producer: either the result is home, or the `LOCAL_SET` that
    /// would have moved it is done.
    fn finish_producer(&mut self, dest: u8, position: usize) -> Result<usize, NoImage> {
        if dest == self.home(position) {
            self.ws.picture[position] = Entry::Home;
        } else {
            self.consume_local_set()?;
        }
        Ok(self.ws.walk.ip)
    }

    fn binary(&mut self, binary: Binary, before: usize) -> Result<(), NoImage> {
        let (a, b) = (before - 2, before - 1);
        // The left operand is always read from a slot.
        let left = self.source(a)?;
        let code = binary as u8;
        let right = self.ws.picture[b];
        let (opcode, c, literal) = match right {
            Entry::Small(k) => (op::BINARY_SMALL + code, k, None),
            Entry::Literal { value, .. } => (op::BINARY_LITERAL + code, 0, Some(value)),
            _ => (op::BINARY_REG + code, self.source(b)?, None),
        };
        self.tally()?;
        let dest = self.retarget(a)?;
        self.emit(opcode, dest, left, c)?;
        if let Some(value) = literal {
            self.sink.emit(value)?;
        }
        self.finish_producer(dest, a)?;
        Ok(())
    }

    /// Slots, at `depth`, that certainly hold handles: what a close rewrites.
    fn handle_masks(&self, depth: usize) -> (u8, u32) {
        let mut locals = 0u8;
        for (n, set) in self.ws.walk.locals.iter().enumerate() {
            if *set == Set::HANDLE {
                locals |= 1 << n;
            }
        }
        let mut stack = 0u32;
        for (i, set) in self.ws.walk.state.stack[..depth].iter().enumerate() {
            if *set == Set::HANDLE {
                stack |= 1 << i;
            }
        }
        (locals, stack)
    }

    fn call(&mut self, id: u16, step: &Step, before: usize) -> Result<usize, NoImage> {
        let row = call_signature(id).ok_or(NoImage::OutsideFastSet)?;
        let base = before - usize::from(step.popped);
        // Position of operand `i` (pop order: 0 is the top).
        let at = |i: usize| before - 1 - i;

        // A range fault on a constant is certain or impossible: decide it now.
        for fault in row.faults {
            let Some(operand) = fault.operand else {
                continue;
            };
            let value = self.ws.picture[at(usize::from(operand))].constant();
            if value.is_some_and(|v| fault.cause.admits(v, self.port.pin_count) == Some(false)) {
                return Err(NoImage::CallWouldFault);
            }
        }

        let next = step.next;
        let waits = !row.returns_at_once && next < self.module.code.len();
        let depth_after = base + usize::from(row.result.is_some());
        match id {
            CAP_GPIO_OPEN => {
                let mode = self.source(at(0))?;
                let pin = self.source(at(1))?;
                let n = self.take(1, op::GPIO_OPEN)?;
                let dest = self.retarget(base)?;
                self.emit(op::GPIO_OPEN, dest, pin, n)?;
                self.sink.emit(u32::from(mode))?;
                self.finish_producer(dest, base)
            }
            CAP_GPIO_WRITE => {
                let level = self.source(at(0))?;
                let handle = self.source(at(1))?;
                let n = self.take(1, op::GPIO_WRITE)?;
                self.emit(op::GPIO_WRITE, handle, level, n)?;
                Ok(next)
            }
            CAP_GPIO_READ => {
                let handle = self.source(at(0))?;
                let n = self.take(1, op::GPIO_READ)?;
                let dest = self.retarget(base)?;
                self.emit(op::GPIO_READ, dest, handle, n)?;
                self.finish_producer(dest, base)
            }
            CAP_GPIO_CLOSE => {
                let handle = self.source(at(0))?;
                let (locals, stack) = self.handle_masks(depth_after);
                let n = self.take(1, op::GPIO_CLOSE)?;
                self.emit(op::GPIO_CLOSE, handle, locals, n)?;
                self.sink.emit(stack)?;
                Ok(next)
            }
            CAP_TIME_SLEEP_MS => {
                let duration = self.source(at(0))?;
                let n = self.take(1, op::SLEEP)?;
                let opcode = if waits { op::SLEEP } else { op::SLEEP_LAST };
                // Either may pause the run in an owed sleep, so both
                // record the depth.
                self.emit(opcode, duration, n, depth_after as u8)?;
                Ok(next)
            }
            CAP_TIME_NOW_MS => {
                let n = self.take(1, op::NOW)?;
                let dest = self.retarget(base)?;
                self.emit(op::NOW, dest, n, 0)?;
                self.finish_producer(dest, base)
            }
            _ => {
                self.bridge(id, step, before)?;
                Ok(next)
            }
        }
    }

    fn bridge(&mut self, id: u16, step: &Step, before: usize) -> Result<(), NoImage> {
        let row = call_signature(id).ok_or(NoImage::OutsideFastSet)?;
        let base = before - usize::from(step.popped);
        let next = step.next;
        // Put constants in their slots first: these words are not part of
        // the call's.
        let mut arguments = [0u32; super::walk::MAX_OPERANDS];
        for i in 0..usize::from(step.popped) {
            let position = before - 1 - i;
            arguments[i] = match self.ws.picture[position] {
                Entry::Bytes { offset, len } => {
                    u32::from(op::TAG_BYTES) | u32::from(offset) << 8 | u32::from(len) << 24
                }
                // In code nothing reaches, a value from before it has no
                // type at all. The word must still say something the image
                // check accepts, so it takes a type the call accepts. A byte
                // argument there is the empty string.
                _ if step.operands[i] == Set::EMPTY
                    && row.operands[i] == board_vm_ir::signature::TypeSet::BYTES =>
                {
                    u32::from(op::TAG_BYTES)
                }
                _ => {
                    let slot = self.source(position)?;
                    let types = if step.operands[i] == Set::EMPTY {
                        Set::of(row.operands[i])
                    } else {
                        step.operands[i]
                    };
                    u32::from(types.widest()) | u32::from(slot) << 8
                }
            };
        }
        let mut flags = 0;
        if !row.returns_at_once && next < self.module.code.len() {
            flags |= op::BRIDGE_CHECK_POINT;
        }
        if matches!(
            row.result,
            Some(CallResult::Value(_) | CallResult::Handle(_))
        ) {
            flags |= op::BRIDGE_HAS_RESULT;
        }
        if row.closes_handle {
            flags |= op::BRIDGE_CLOSES;
        }
        let n = self.take(1, op::BRIDGE)?;
        self.emit(op::BRIDGE, self.home(base), flags, n)?;
        self.sink
            .emit(u32::from(id) | u32::from(step.popped) << 16)?;
        for &argument in &arguments[..usize::from(step.popped)] {
            self.sink.emit(argument)?;
        }
        if row.closes_handle {
            let (locals, stack) = self.handle_masks(base);
            self.sink.emit(u32::from(locals))?;
            self.sink.emit(stack)?;
        }
        if row.result.is_some() {
            self.ws.picture[base] = Entry::Home;
        }
        Ok(())
    }

    /// The answer to a replay, if the last instruction emitted the word it
    /// asks about.
    fn note(&self, word: usize, first: usize, ip: usize, resume_ip: usize) -> Option<Hit> {
        (word >= first && word < self.sink.len).then_some(Hit {
            ip,
            resume_ip,
            depth: self.ws.walk.state.depth,
        })
    }

    /// Translate. A replay passes a [`Probe`] and stops as soon as it is
    /// answered, which leaves the workspace holding the picture and the types
    /// at exactly that instruction.
    fn run(&mut self, mut probe: Option<&mut Probe>) -> Result<ImageInfo, NoImage> {
        let code = self.module.code;
        // The prologue: load each distinct wide literal into its slot.
        let mut ip = 0;
        while let Ok((instruction, next)) = decode_next(code, ip) {
            if let Some(value) = literal_of(instruction).filter(|&v| v > 255) {
                self.prologue_constant(value)?;
            }
            ip = next;
        }
        // Reuse spare slots for small literals that feed a GPIO write or
        // sleep. These calls would otherwise materialize the operand at the
        // call site. Wide literals keep their existing priority.
        let mut previous = None;
        let mut ip = 0;
        while self.ws.literal_count < self.port.constant_slots {
            let Ok((instruction, next)) = decode_next(code, ip) else {
                break;
            };
            let id = match instruction {
                Op::CallU8(id) => Some(u16::from(id)),
                Op::CallU16(id) => Some(id),
                _ => None,
            };
            if matches!(id, Some(CAP_GPIO_WRITE | CAP_TIME_SLEEP_MS)) {
                if let Some(value) = previous {
                    self.prologue_constant(value)?;
                }
            }
            previous = literal_of(instruction).filter(|&value| value <= 255);
            ip = next;
        }
        let prologue = self.sink.len;

        let mut instructions = 0u32;
        let entry_handle = self.module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0;
        self.ws.walk.begin(entry_handle);
        while self.ws.walk.ip < code.len() {
            self.arrive()?;
            let first = self.sink.len;
            let from = self.ws.walk.ip;
            let resume = self.instruction()?;
            if let Some(probe) = probe.as_deref_mut() {
                probe.hit = self.note(probe.word, first, from, resume);
                if probe.hit.is_some() {
                    return Ok(ImageInfo::default());
                }
            }
        }
        // Running off the end halts without executing anything.
        self.arrive()?;
        self.flush_count()?;
        let depth = self.depth();
        self.keepable &= self.all_single(depth);
        let halt = self.sink.len;
        self.emit(op::HALT, 0, depth as u8, 0)?;
        if let Some(probe) = probe {
            probe.hit = self.note(probe.word, halt, code.len(), code.len());
        }
        let mut ip = 0;
        while let Ok((_, next)) = decode_next(code, ip) {
            instructions += 1;
            ip = next;
        }
        Ok(ImageInfo {
            words: self.sink.len as u16,
            prologue_words: prologue as u16,
            keepable: self.keepable,
            passes: 0,
            constants: self.ws.literal_count,
            instructions,
            high_water: super::HighWater {
                pending_jumps: self.high_pending,
                ..self.ws.walk.high_water
            },
        })
    }
}

struct Probe {
    word: usize,
    hit: Option<Hit>,
}

/// The type pass, then the translation, into `words` or (counting) nowhere.
fn compile(
    module: &Module<'_>,
    port: Port,
    words: Option<&mut [u32]>,
    size: usize,
    workspace: &mut Workspace,
    probe: Option<&mut Probe>,
) -> Result<ImageInfo, NoImage> {
    if !has_loop(module.code) {
        return Err(NoImage::NoLoop);
    }
    // A cache is a power of two; the last word is always TRAP, and two TRAPs
    // follow the HALT.
    if !size.is_power_of_two() || !(8..=MAX_CODE_WORDS).contains(&size) {
        return Err(NoImage::ImageTooLarge);
    }
    if !port.is_supported() || module.max_stack > port.max_stack {
        return Err(NoImage::TranslatorLimit);
    }
    // Offsets are recorded in 16 bits.
    if module.code.len() > usize::from(u16::MAX) {
        return Err(NoImage::ImageTooLarge);
    }
    workspace.picture = [Entry::Home; STACK];
    workspace.literal_count = 0;
    workspace.pending = [None; PENDING_JUMPS];
    workspace.labels = [None; LIVE_TARGETS];
    workspace.walk.reset(port.max_stack);
    let entry_handle = module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0;
    let passes = workspace.walk.prove(module.code, entry_handle)?;
    let mut translator = Translator {
        module,
        port,
        ws: workspace,
        sink: Sink {
            words,
            len: 0,
            cap: size - 2,
        },
        since: 0,
        allowance: 0,
        keepable: true,
        high_pending: 0,
    };
    let info = translator.run(probe)?;
    Ok(ImageInfo { passes, ..info })
}

/// Translate `module` into `words`, filling the rest with `TRAP`.
///
/// The module must have passed `validate` under `capabilities` and
/// `port.max_stack`; it is validated again here, and one that does not pass
/// gets no image.
pub fn translate(
    module: &Module<'_>,
    capabilities: FeatureSet,
    port: Port,
    words: &mut [u32],
    workspace: &mut Workspace,
) -> Result<ImageInfo, NoImage> {
    words.fill(u32::from(op::TRAP));
    if board_vm_ir::validate(module, capabilities, port.max_stack).is_err() {
        return Err(NoImage::OutsideFastSet);
    }
    let size = words.len();
    let outcome = compile(module, port, Some(&mut *words), size, workspace, None);
    if outcome.is_err() {
        words.fill(u32::from(op::TRAP));
    }
    outcome
}

/// Replay the translation of `module`, for a cache of `size` words, and
/// report the instruction that emitted word `word`. `None` if the replay
/// does not reach it or cannot complete: the caller must then end the run
/// with a board fault, and never guess.
pub fn replay(
    module: &Module<'_>,
    port: Port,
    size: usize,
    word: usize,
    workspace: &mut Workspace,
) -> Option<Hit> {
    let mut probe = Probe { word, hit: None };
    compile(module, port, None, size, workspace, Some(&mut probe)).ok()?;
    probe.hit
}
