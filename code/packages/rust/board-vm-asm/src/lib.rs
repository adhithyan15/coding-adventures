//! # board-vm-asm — a small assembler for BVM1 modules
//!
//! Writing Board VM bytecode by hand means counting bytes to compute every
//! jump offset. That is error-prone: a branch's offset is measured from the
//! *end* of the branch instruction, and inserting one instruction anywhere
//! shifts every later target. This crate does the counting for you.
//!
//! You emit instructions (`board_vm_ir::Op` values) and *labels*. A label is
//! a name for "the position of the next instruction". Branches refer to
//! labels; [`Assembler::finish`] works out the byte offsets in a second pass:
//!
//! ```text
//!   pass 1: lay out every instruction, record each label's byte offset
//!   pass 2: encode; for a branch, offset = target - (branch_ip + 2)
//! ```
//!
//! Branches in BVM1 carry a signed 8-bit offset, so a target must lie within
//! -128..=127 bytes of the end of the branch. A branch that does not fit is
//! an [`AsmError::BranchOutOfRange`], never a silently wrapped offset.
//!
//! Finally, `finish` wraps the code in a module header and runs the IR's own
//! validator on the result. A module this crate returns has already passed
//! the same checks the VM applies before running it.
//!
//! ```
//! use board_vm_asm::Assembler;
//! use board_vm_ir::{FeatureSet, Op};
//!
//! // Count local 0 down from 3 and return it (0).
//! let mut asm = Assembler::new();
//! asm.op(Op::PushU8(3)).op(Op::LocalSet(0));
//! let top = asm.label();
//! asm.bind(top);
//! asm.op(Op::LocalGet(0)).op(Op::PushU8(1)).op(Op::SubU32).op(Op::LocalSet(0));
//! asm.op(Op::LocalGet(0)).op(Op::NezU32).jump_if_true(top);
//! asm.op(Op::LocalGet(0)).op(Op::ReturnTop);
//! let module = asm.finish(2, 0, FeatureSet::EMPTY, 8).unwrap();
//! assert_eq!(&module[..4], b"BVM1");
//! ```

use board_vm_ir::{
    encode_op, encoded_len, parse_module, validate, FeatureSet, ModuleError, Op, ValidateError,
    MODULE_MAGIC, MODULE_VERSION,
};

/// A position in the program that branches can target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Label(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsmError {
    /// A branch refers to a label that was never bound.
    UnboundLabel(Label),
    /// A label was bound twice.
    LabelRebound(Label),
    /// A branch at this byte offset cannot reach its label in 8 signed bits.
    BranchOutOfRange {
        ip: usize,
        distance: isize,
    },
    /// A branch passed to [`Assembler::op`] instead of a `jump*` method.
    RawBranch,
    Module(ModuleError),
    Validate(ValidateError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BranchKind {
    Always,
    IfFalse,
    IfTrue,
}

#[derive(Debug, Clone, Copy)]
enum Item {
    Op(Op),
    Branch(BranchKind, Label),
    Bind(Label),
}

/// Accumulates instructions and labels, then produces a validated module.
#[derive(Debug, Default, Clone)]
pub struct Assembler {
    items: Vec<Item>,
    labels: usize,
    error: Option<AsmError>,
}

impl Assembler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Append one non-branch instruction.
    pub fn op(&mut self, op: Op) -> &mut Self {
        if matches!(
            op,
            Op::JumpS8(_) | Op::JumpIfFalseS8(_) | Op::JumpIfTrueS8(_)
        ) {
            self.error.get_or_insert(AsmError::RawBranch);
        } else {
            self.items.push(Item::Op(op));
        }
        self
    }

    /// Create a fresh, unbound label.
    pub fn label(&mut self) -> Label {
        self.labels += 1;
        Label(self.labels - 1)
    }

    /// Bind `label` to the position of the next instruction.
    pub fn bind(&mut self, label: Label) -> &mut Self {
        if self
            .items
            .iter()
            .any(|item| matches!(item, Item::Bind(l) if *l == label))
        {
            self.error.get_or_insert(AsmError::LabelRebound(label));
        }
        self.items.push(Item::Bind(label));
        self
    }

    pub fn jump(&mut self, label: Label) -> &mut Self {
        self.items.push(Item::Branch(BranchKind::Always, label));
        self
    }

    pub fn jump_if_false(&mut self, label: Label) -> &mut Self {
        self.items.push(Item::Branch(BranchKind::IfFalse, label));
        self
    }

    pub fn jump_if_true(&mut self, label: Label) -> &mut Self {
        self.items.push(Item::Branch(BranchKind::IfTrue, label));
        self
    }

    /// Resolve labels and return the code section alone.
    pub fn assemble_code(&self) -> Result<Vec<u8>, AsmError> {
        if let Some(error) = self.error {
            return Err(error);
        }
        // Pass 1: every branch encodes as 2 bytes, so offsets are final.
        let mut positions = vec![None; self.labels];
        let mut ip = 0;
        for item in &self.items {
            match *item {
                Item::Op(op) => ip += encoded_len(op),
                Item::Branch(..) => ip += 2,
                Item::Bind(label) => positions[label.0] = Some(ip),
            }
        }
        // Pass 2: encode, now that every label has an address.
        let mut code = Vec::with_capacity(ip);
        let mut buf = [0u8; 8];
        for item in &self.items {
            let op = match *item {
                Item::Op(op) => op,
                Item::Bind(_) => continue,
                Item::Branch(kind, label) => {
                    let target = positions[label.0].ok_or(AsmError::UnboundLabel(label))?;
                    let branch_ip = code.len();
                    let distance = target as isize - (branch_ip as isize + 2);
                    let offset =
                        i8::try_from(distance).map_err(|_| AsmError::BranchOutOfRange {
                            ip: branch_ip,
                            distance,
                        })?;
                    match kind {
                        BranchKind::Always => Op::JumpS8(offset),
                        BranchKind::IfFalse => Op::JumpIfFalseS8(offset),
                        BranchKind::IfTrue => Op::JumpIfTrueS8(offset),
                    }
                }
            };
            let len = encode_op(op, &mut buf).expect("8 bytes hold any instruction");
            code.extend_from_slice(&buf[..len]);
        }
        Ok(code)
    }

    /// Assemble, wrap in a BVM1 header, and validate against `caps` and the
    /// board's stack limit. `max_stack` is the module's declared stack need.
    pub fn finish(
        &self,
        max_stack: u8,
        flags: u8,
        caps: FeatureSet,
        board_max_stack: u8,
    ) -> Result<Vec<u8>, AsmError> {
        let code = self.assemble_code()?;
        let mut module = Vec::with_capacity(code.len() + 16);
        module.extend_from_slice(&MODULE_MAGIC);
        module.extend_from_slice(&[MODULE_VERSION, flags, max_stack, 0]);
        push_uleb128(&mut module, code.len() as u32);
        module.extend_from_slice(&code);
        push_uleb128(&mut module, 0); // empty constant pool
        let parsed = parse_module(&module).map_err(AsmError::Module)?;
        validate(&parsed, caps, board_max_stack).map_err(AsmError::Validate)?;
        Ok(module)
    }
}

/// Unsigned LEB128: seven bits per byte, low bits first, high bit = "more".
fn push_uleb128(out: &mut Vec<u8>, mut value: u32) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use board_vm_ir::{decode_next, CAP_GPIO_OPEN, CAP_GPIO_WRITE};

    #[test]
    fn backward_branch_offset_is_relative_to_the_end_of_the_branch() {
        let mut asm = Assembler::new();
        let top = asm.label();
        asm.bind(top).op(Op::Nop).op(Op::PushTrue).jump_if_true(top);
        // NOP(0) PUSH_TRUE(1) JIT(2..4): target 0 - next 4 = -4.
        assert_eq!(asm.assemble_code().unwrap(), vec![0x01, 0x11, 0x32, 0xFC]);
    }

    #[test]
    fn forward_branch_to_the_end_of_code_is_allowed() {
        let mut asm = Assembler::new();
        let end = asm.label();
        asm.op(Op::PushFalse)
            .jump_if_false(end)
            .op(Op::Nop)
            .bind(end);
        assert_eq!(asm.assemble_code().unwrap(), vec![0x10, 0x31, 0x01, 0x01]);
    }

    #[test]
    fn branch_out_of_range_is_an_error_not_a_wrap() {
        let mut asm = Assembler::new();
        let end = asm.label();
        asm.jump(end);
        for _ in 0..128 {
            asm.op(Op::Nop);
        }
        asm.bind(end);
        assert_eq!(
            asm.assemble_code(),
            Err(AsmError::BranchOutOfRange {
                ip: 0,
                distance: 128
            })
        );
        // 127 bytes ahead still fits.
        let mut asm = Assembler::new();
        let end = asm.label();
        asm.jump(end);
        for _ in 0..127 {
            asm.op(Op::Nop);
        }
        asm.bind(end);
        assert_eq!(asm.assemble_code().unwrap()[..2], [0x30, 127]);
    }

    #[test]
    fn unbound_rebound_and_raw_branches_are_errors() {
        let mut asm = Assembler::new();
        let l = asm.label();
        asm.jump(l);
        assert_eq!(asm.assemble_code(), Err(AsmError::UnboundLabel(l)));

        let mut asm = Assembler::new();
        let l = asm.label();
        asm.bind(l).bind(l);
        assert_eq!(asm.assemble_code(), Err(AsmError::LabelRebound(l)));

        let mut asm = Assembler::new();
        asm.op(Op::JumpS8(0));
        assert_eq!(asm.assemble_code(), Err(AsmError::RawBranch));
    }

    #[test]
    fn finish_produces_a_module_the_ir_parses_and_validates() {
        let mut asm = Assembler::new();
        asm.op(Op::PushU8(2))
            .op(Op::PushU8(1))
            .op(Op::CallU8(CAP_GPIO_OPEN as u8))
            .op(Op::PushTrue)
            .op(Op::CallU8(CAP_GPIO_WRITE as u8))
            .op(Op::Halt);
        let module = asm.finish(2, 0, FeatureSet::blink_mvp(), 8).unwrap();
        let parsed = parse_module(&module).unwrap();
        assert_eq!(parsed.max_stack, 2);
        assert_eq!(decode_next(parsed.code, 0), Ok((Op::PushU8(2), 2)));
        // The same code fails validation on a board without GPIO.
        assert_eq!(
            asm.finish(2, 0, FeatureSet::EMPTY, 8),
            Err(AsmError::Validate(ValidateError::UnsupportedCapability(
                CAP_GPIO_OPEN
            )))
        );
    }

    #[test]
    fn uleb128_matches_hand_encoded_lengths() {
        let mut out = Vec::new();
        push_uleb128(&mut out, 127);
        push_uleb128(&mut out, 128);
        push_uleb128(&mut out, 300);
        assert_eq!(out, vec![0x7F, 0x80, 0x01, 0xAC, 0x02]);
    }
}
