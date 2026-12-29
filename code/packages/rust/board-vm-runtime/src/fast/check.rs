//! # The image check
//!
//! After translation, and before the image is marked usable, this routine
//! walks the image once. It **shares no code with the translator**: the
//! translator is the component it distrusts. What it shares are the operation
//! numbers (`op`) and the signature table.
//!
//! It proves the image is well formed: it cannot leave the frame, cannot call
//! a capability the module's bytecode does not call, and cannot loop without
//! counting. It does **not** prove the image computes what the bytecode
//! computes; that is the differential test's claim.
//!
//! ```text
//!   [ LOADK32 into constant slots ]  prologue
//!   [ operations                  ]
//!   [ HALT, count 0               ]
//!   [ TRAP TRAP TRAP ... to the end of the cache ]
//! ```
//!
//! Every field an operation does not use must be zero, so no field can be
//! changed without either changing the operation's meaning or being refused.

use board_vm_ir::{
    collect_required_capabilities, decode_next,
    signature::{call_signature, CallResult, TypeSet},
    CapabilitySet, Module, CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_READ, CAP_GPIO_WRITE,
    CAP_TIME_NOW_MS, CAP_TIME_SLEEP_MS, MAX_BYTE_BUFFER_LEN, MAX_LOCALS,
};

use super::op;
use super::{Port, MAX_CODE_WORDS};

/// Which rule an image breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckError {
    /// The cache is not a power of two, or the port is not supported.
    Shape,
    /// An undefined operation, or `TRAP` before the terminator.
    OpCode,
    /// An unused field or bit is not zero, or a literal word is malformed.
    Field,
    /// A slot number at or above the slot limit, or (in a mask) a slot that
    /// is neither a local nor a stack position.
    Slot,
    /// A constant slot written after the prologue.
    ConstantWrite,
    /// The temporary used outside the three moves of a swap.
    Temporary,
    /// A call to a capability the module does not call, or with the wrong
    /// number of arguments or the wrong shape.
    Call,
    /// A jump or a counted word with a count of 0 where at least 1 is
    /// needed.
    ZeroCount,
    /// A jump target outside the image, inside literal words, inside the
    /// prologue or inside a swap.
    JumpTarget,
    /// A call that may wait was emitted without its check point, and
    /// something other than a move, a count or a constant load follows it.
    CheckPoint,
    /// The counts do not sum to the module's instruction count.
    CountSum,
    /// A word charges more than the words of its flush segment allow
    /// (BVM25, "What a dispatched word may charge").
    Charge,
    /// The image does not end with a zero-count `HALT` and at least two
    /// `TRAP` words, with `TRAP` to the end.
    Ending,
}

/// The check's working storage: one bit per cache word, "an operation that
/// may be jumped to starts here".
pub struct CheckWorkspace {
    starts: [u32; MAX_CODE_WORDS / 32],
    /// The capability ids `validate` collects from the module.
    calls: [u16; 64],
}

impl Default for CheckWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl CheckWorkspace {
    pub const fn new() -> Self {
        Self {
            starts: [0; MAX_CODE_WORDS / 32],
            calls: [0; 64],
        }
    }
}

/// The "an operation starts here" bits.
struct Marks<'a>(&'a mut [u32; MAX_CODE_WORDS / 32]);

impl Marks<'_> {
    fn mark(&mut self, index: usize) {
        self.0[index / 32] |= 1 << (index % 32);
    }

    fn marked(&self, index: usize) -> bool {
        self.0[index / 32] & (1 << (index % 32)) != 0
    }
}

struct Checker<'a> {
    words: &'a [u32],
    module: &'a Module<'a>,
    port: Port,
    /// The capability ids `validate` collects from this module.
    calls: &'a [u16],
}

impl Checker<'_> {
    fn word(&self, index: usize) -> Result<u32, CheckError> {
        self.words.get(index).copied().ok_or(CheckError::Ending)
    }

    fn slot(&self, slot: u8) -> Result<(), CheckError> {
        if slot >= self.port.slot_limit() {
            return Err(CheckError::Slot);
        }
        Ok(())
    }

    /// A slot read by an operation: in range, and not the temporary.
    fn read(&self, slot: u8) -> Result<(), CheckError> {
        self.slot(slot)?;
        if slot == self.port.temporary() {
            return Err(CheckError::Temporary);
        }
        Ok(())
    }

    /// A slot written after the prologue.
    fn write(&self, slot: u8) -> Result<(), CheckError> {
        self.read(slot)?;
        if slot >= self.port.constant_base() {
            return Err(CheckError::ConstantWrite);
        }
        Ok(())
    }

    /// A recorded stack depth.
    fn depth(&self, depth: u8) -> Result<(), CheckError> {
        if depth > self.port.max_stack {
            return Err(CheckError::Field);
        }
        Ok(())
    }

    fn zero(value: u32) -> Result<(), CheckError> {
        if value != 0 {
            return Err(CheckError::Field);
        }
        Ok(())
    }

    fn counted(n: u8) -> Result<u32, CheckError> {
        if n == 0 {
            return Err(CheckError::ZeroCount);
        }
        Ok(u32::from(n))
    }

    fn calls_capability(&self, id: u16) -> Result<(), CheckError> {
        if !self.calls.contains(&id) {
            return Err(CheckError::Call);
        }
        Ok(())
    }

    fn stack_mask(&self, mask: u32) -> Result<(), CheckError> {
        if self.port.max_stack < 32 && mask >> self.port.max_stack != 0 {
            return Err(CheckError::Slot);
        }
        Ok(())
    }

    /// The three moves of a swap at `index`: `t = x; x = y; y = t`.
    fn swap_at(&self, index: usize) -> Result<bool, CheckError> {
        let t = self.port.temporary();
        let first = self.word(index)?;
        let [code, a, x, c] = first.to_le_bytes();
        if code != op::MOV || a != t {
            return Ok(false);
        }
        let [code2, x2, y, c2] = self.word(index + 1)?.to_le_bytes();
        let third = self.word(index + 2)?;
        if code2 != op::MOV || x2 != x || third != op::word(op::MOV, y, t, 0) {
            return Err(CheckError::Temporary);
        }
        Self::zero(u32::from(c) | u32::from(c2))?;
        self.write(x)?;
        self.write(y)?;
        Ok(true)
    }

    /// Whether the (already checked) operation at `index` is a call that may
    /// wait but tests no budget or clock afterwards.
    ///
    /// Every call that returns at once has a dedicated operation, so every
    /// bridged call may wait: a `BRIDGE` without its check point counts.
    fn is_last_call(&self, index: usize) -> bool {
        let Ok(word) = self.word(index) else {
            return false;
        };
        let [code, _, flags, _] = word.to_le_bytes();
        code == op::SLEEP_LAST || (code == op::BRIDGE && flags & op::BRIDGE_CHECK_POINT == 0)
    }

    /// Check the operation at `index` (not `TRAP`, not the final `HALT`).
    /// Returns its length in words and the instructions it counts.
    fn operation(&self, index: usize) -> Result<(usize, u32), CheckError> {
        let [code, a, b, c] = self.word(index)?.to_le_bytes();
        let mut length = 1;
        let mut count = 0;
        match code {
            op::TRAP => return Err(CheckError::OpCode),
            op::COUNT => {
                Self::zero(u32::from(b) | u32::from(c))?;
                count = Self::counted(a)?;
            }
            op::MOV | op::NEZ => {
                Self::zero(u32::from(c))?;
                self.write(a)?;
                self.read(b)?;
            }
            op::LOADK => {
                self.write(a)?;
            }
            op::LOADK32 => {
                Self::zero(u32::from(b) | u32::from(c))?;
                self.write(a)?;
                self.word(index + 1)?;
                length = 2;
            }
            _ if (op::BINARY_REG..op::BINARY_SMALL).contains(&code) => {
                self.write(a)?;
                self.read(b)?;
                self.read(c)?;
            }
            _ if (op::BINARY_SMALL..op::BINARY_LITERAL).contains(&code) => {
                self.write(a)?;
                self.read(b)?;
            }
            _ if (op::BINARY_LITERAL..op::NEZ).contains(&code) => {
                Self::zero(u32::from(c))?;
                self.write(a)?;
                self.read(b)?;
                self.word(index + 1)?;
                length = 2;
            }
            // A backward jump is a check point and records the depth of a
            // pause (`op::pause_depth`): `JMP` in `a`, a conditional jump
            // by naming a stack position's slot. The check can bound it, not
            // prove it; the differential test does that.
            op::JMP => {
                if (c as i8) < 0 {
                    self.depth(a)?;
                } else {
                    Self::zero(u32::from(a))?;
                }
                count = Self::counted(b)?;
            }
            op::JZ | op::JNZ => {
                self.read(a)?;
                if (c as i8) < 0 && !(Port::STACK_BASE..self.port.constant_base()).contains(&a) {
                    return Err(CheckError::Slot);
                }
                count = Self::counted(b)?;
            }
            op::GPIO_OPEN => {
                self.calls_capability(CAP_GPIO_OPEN)?;
                self.write(a)?;
                self.read(b)?;
                count = Self::counted(c)?;
                let mode = self.word(index + 1)?;
                Self::zero(mode >> 8)?;
                self.read(mode as u8)?;
                length = 2;
            }
            op::GPIO_WRITE => {
                self.calls_capability(CAP_GPIO_WRITE)?;
                self.read(a)?;
                self.read(b)?;
                count = Self::counted(c)?;
            }
            op::GPIO_READ => {
                self.calls_capability(CAP_GPIO_READ)?;
                self.write(a)?;
                self.read(b)?;
                count = Self::counted(c)?;
            }
            op::GPIO_CLOSE => {
                self.calls_capability(CAP_GPIO_CLOSE)?;
                self.read(a)?;
                count = Self::counted(c)?;
                // `b` is the local mask: eight bits for the eight locals,
                // so every value of it names only locals.
                const _: () = assert!(MAX_LOCALS == 8);
                self.stack_mask(self.word(index + 1)?)?;
                length = 2;
            }
            op::SLEEP | op::SLEEP_LAST => {
                self.calls_capability(CAP_TIME_SLEEP_MS)?;
                self.depth(c)?;
                self.read(a)?;
                count = Self::counted(b)?;
            }
            op::NOW => {
                self.calls_capability(CAP_TIME_NOW_MS)?;
                Self::zero(u32::from(c))?;
                self.write(a)?;
                count = Self::counted(b)?;
            }
            op::BRIDGE => {
                count = Self::counted(c)?;
                length = self.bridge(index, a, b)?;
            }
            op::HALT => {
                count = Self::counted(a)?;
                Self::zero(u32::from(c))?;
                if b > self.port.max_stack {
                    return Err(CheckError::Field);
                }
            }
            op::RETURN => {
                self.read(a)?;
                count = Self::counted(b)?;
                let tag = self.word(index + 1)?;
                if c >= self.port.max_stack || tag >= u32::from(op::TAG_BYTES) {
                    return Err(CheckError::Field);
                }
                length = 2;
            }
            _ => return Err(CheckError::OpCode),
        }
        Ok((length, count))
    }

    fn bridge(&self, index: usize, dest: u8, flags: u8) -> Result<usize, CheckError> {
        let header = self.word(index + 1)?;
        let id = header as u16;
        let arguments = (header >> 16) as usize;
        self.calls_capability(id)?;
        let dedicated = [
            CAP_GPIO_OPEN,
            CAP_GPIO_WRITE,
            CAP_GPIO_READ,
            CAP_GPIO_CLOSE,
            CAP_TIME_SLEEP_MS,
            CAP_TIME_NOW_MS,
        ];
        let row = call_signature(id).ok_or(CheckError::Call)?;
        if dedicated.contains(&id) || arguments != row.operands.len() {
            return Err(CheckError::Call);
        }
        let has_result = row.result.is_some();
        // A result that is bytes never has an image.
        if matches!(row.result, Some(CallResult::Value(set)) if set == TypeSet::BYTES) {
            return Err(CheckError::Call);
        }
        let allowed = op::BRIDGE_CHECK_POINT
            | if has_result { op::BRIDGE_HAS_RESULT } else { 0 }
            | if row.closes_handle {
                op::BRIDGE_CLOSES
            } else {
                0
            };
        let required = allowed & !op::BRIDGE_CHECK_POINT;
        if flags & !allowed != 0 || flags & required != required {
            return Err(CheckError::Field);
        }
        // The destination is the stack position the arguments started at. With
        // a result it is written. With none it is never written, and only
        // records that depth: a full stack makes it the first slot past the
        // stack, which is a constant slot.
        if has_result {
            self.write(dest)?;
        } else if !(Port::STACK_BASE..=self.port.constant_base()).contains(&dest) {
            return Err(CheckError::Slot);
        }

        for (i, &accepted) in row.operands.iter().enumerate() {
            let argument = self.word(index + 2 + i)?;
            let tag = argument as u8;
            if tag == op::TAG_BYTES {
                let offset = (argument >> 8) as u16 as usize;
                let len = (argument >> 24) as usize;
                if accepted != TypeSet::BYTES
                    || len > MAX_BYTE_BUFFER_LEN
                    || offset + len > self.module.const_pool.len()
                {
                    return Err(CheckError::Field);
                }
                continue;
            }
            if tag >= op::TAG_BYTES
                || !super::walk::Set(1 << tag).within(super::walk::Set::of(accepted))
            {
                return Err(CheckError::Field);
            }
            Self::zero(argument >> 16)?;
            self.read((argument >> 8) as u8)?;
        }
        let mut length = 2 + arguments;
        if row.closes_handle {
            Self::zero(self.word(index + length)? >> 8)?;
            self.stack_mask(self.word(index + length + 1)?)?;
            length += 2;
        }
        Ok(length)
    }
}

impl Checker<'_> {
    /// The charge bound, walked as the translator walks it: a segment runs
    /// from the last word that took a count, or from a jump target, and the
    /// count it ends with is at most the sum of `op::charge` over its words.
    ///
    /// Run last: it needs every operation already checked, and it reuses
    /// `marks` for the jump targets.
    fn charges(
        &self,
        prologue: usize,
        halt: usize,
        marks: &mut Marks<'_>,
    ) -> Result<(), CheckError> {
        marks.0.fill(0);
        let mut index = prologue;
        while index < halt {
            if self.swap_at(index)? {
                index += 3;
                continue;
            }
            let [code, _, _, c] = self.word(index)?.to_le_bytes();
            if matches!(code, op::JMP | op::JZ | op::JNZ) {
                if let Some(target) = (index + 1).checked_add_signed(isize::from(c as i8)) {
                    if target <= halt {
                        marks.mark(target);
                    }
                }
            }
            index += self.operation(index)?.0;
        }
        // The prologue's words are dispatched before the first charge.
        let mut allowed = (prologue / 2) as u32 * u32::from(op::charge(op::LOADK32));
        let mut index = prologue;
        while index < halt {
            if marks.marked(index) {
                allowed = 0;
            }
            if self.swap_at(index)? {
                allowed = allowed.saturating_add(3 * u32::from(op::charge(op::MOV)));
                index += 3;
                continue;
            }
            let [code, ..] = self.word(index)?.to_le_bytes();
            let (length, count) = self.operation(index)?;
            let may = u32::from(op::charge(code));
            if op::charges(code) {
                if count > allowed.saturating_add(may) {
                    return Err(CheckError::Charge);
                }
                allowed = 0;
            } else {
                allowed = allowed.saturating_add(may);
            }
            index += length;
        }
        Ok(())
    }
}

/// Check the image in `words`, which claims to be a translation of `module`.
pub fn check(
    module: &Module<'_>,
    capabilities: CapabilitySet,
    port: Port,
    words: &[u32],
    workspace: &mut CheckWorkspace,
) -> Result<(), CheckError> {
    let size = words.len();
    if !size.is_power_of_two() || size > MAX_CODE_WORDS || !port.is_supported() {
        return Err(CheckError::Shape);
    }
    workspace.starts.fill(0);
    let CheckWorkspace { starts, calls } = workspace;
    let count = collect_required_capabilities(module, calls).map_err(|_| CheckError::Call)?;
    let checker = Checker {
        words,
        module,
        port,
        calls: &calls[..count.min(calls.len())],
    };
    let mut marks = Marks(starts);
    if checker.calls.iter().any(|&id| !capabilities.supports(id)) {
        return Err(CheckError::Call);
    }
    let mut instructions = 0u32;
    let mut ip = 0;
    while let Ok((_, next)) = decode_next(module.code, ip) {
        instructions = instructions.saturating_add(1);
        ip = next;
    }

    // The prologue: constants into constant slots.
    let constants = port.constant_base()..port.temporary();
    let mut index = 0;
    loop {
        let [code, a, b, c] = checker.word(index)?.to_le_bytes();
        if code != op::LOADK32 || !constants.contains(&a) {
            break;
        }
        Checker::zero(u32::from(b) | u32::from(c))?;
        checker.word(index + 1)?;
        index += 2;
    }
    let prologue = index;

    // First walk: every operation, up to the zero-count HALT. A call that
    // may wait and has no check point must be the last thing that runs, so
    // after one only words that execute no bytecode may come.
    let mut counted = 0u32;
    let mut after_last_call = false;
    let halt = loop {
        let [code, a, b, c] = checker.word(index)?.to_le_bytes();
        if code == op::HALT && a == 0 {
            if b > port.max_stack || c != 0 {
                return Err(CheckError::Field);
            }
            marks.mark(index);
            break index;
        }
        marks.mark(index);
        if checker.swap_at(index)? {
            index += 3;
            continue;
        }
        let (length, count) = checker.operation(index)?;
        if after_last_call && !matches!(code, op::MOV | op::COUNT | op::LOADK | op::LOADK32) {
            return Err(CheckError::CheckPoint);
        }
        after_last_call |= checker.is_last_call(index);
        counted = counted.saturating_add(count);
        index += length;
        if index >= size {
            return Err(CheckError::Ending);
        }
    };
    if counted != instructions {
        return Err(CheckError::CountSum);
    }
    // The last word of the cache is never part of an image.
    if halt + 2 >= size || words[halt + 1..].iter().any(|&w| w != u32::from(op::TRAP)) {
        return Err(CheckError::Ending);
    }

    // Second walk: every jump lands on the start of an operation, and a
    // backward one counts. Only the first walk marks, and it marks where an
    // operation starts: never a prologue word, a literal word or the second
    // or third move of a swap.
    let mut index = prologue;
    while index < halt {
        if checker.swap_at(index)? {
            index += 3;
            continue;
        }
        let [code, _, _, c] = checker.word(index)?.to_le_bytes();
        if matches!(code, op::JMP | op::JZ | op::JNZ) {
            let target = (index + 1).checked_add_signed(isize::from(c as i8));
            let ok = target.is_some_and(|t| t <= halt && marks.marked(t));
            if !ok {
                return Err(CheckError::JumpTarget);
            }
        }
        index += checker.operation(index)?.0;
    }
    checker.charges(prologue, halt, &mut marks)
}
