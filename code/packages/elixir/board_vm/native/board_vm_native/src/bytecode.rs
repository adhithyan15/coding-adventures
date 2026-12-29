//! # Bytecode: Elixir instruction terms ⇄ the Rust IR
//!
//! Elixir writes an instruction as a term — `:dup`, `{:push_u8, 13}`,
//! `{:call_u8, 0x01}` — and Rust writes it as a `board_vm_ir::Op`. This
//! module is the dictionary between the two, plus the four bytecode NIFs:
//!
//! | NIF | Rust it calls |
//! | --- | --- |
//! | `assemble/6` | `board_vm_asm::Assembler`, `build_raw_module`, `parse_module`, `validate` |
//! | `validate/3` | `parse_module`, `validate`, `decode_next` + `called_capability` |
//! | `decode_module/1` | `parse_module`, `decode_next` |
//! | `stack_effect/1` | `stack_effect` |
//!
//! Nothing here encodes a byte. The dictionary turns names into `Op`
//! values; `board-vm-asm` and `board-vm-language-core` turn those into
//! bytes, and `board-vm-ir` decides what is valid. So the bytes this SDK
//! sends are, by construction, the bytes every other Board VM SDK sends.
//!
//! ## Validation against a board's capabilities
//!
//! `board_vm_ir::validate` checks capabilities by *family* (GPIO, time, …),
//! but a board advertises individual capability ids in its CAPS_REPORT.
//! So validation runs in two steps:
//!
//! 1. `validate` with every family allowed: stack depth, locals, jump
//!    targets, constant-pool slices, and that each called id is one Rust
//!    knows at all;
//! 2. a walk over the decoded instructions checking that each `CALL` id is
//!    in the callable set the caller passed — exactly the board's list.

use std::collections::HashSet;

use board_vm_asm::{AsmError, Assembler, Label};
use board_vm_ir::features::{FeatureSet, CALL_FEATURES};
use board_vm_ir::{
    called_capability, decode_next, parse_module, stack_effect, validate, DecodeError, ModuleError,
    Op, ValidateError,
};
use board_vm_language_core::{build_raw_module, raw_module_len};
use erl_nif_bridge::{ErlNifEnv, ERL_NIF_TERM};

use crate::terms::*;

/// Most items one `assemble/6` call accepts. A Board VM program that fits a
/// board is a few hundred instructions; 65,536 is far past any real one and
/// still cheap to walk on a dirty scheduler.
pub const MAX_ITEMS: usize = 65_536;
/// Largest module `validate/3` and `decode_module/1` will look at.
pub const MAX_MODULE_BYTES: usize = 1 << 20;
/// Largest constant pool: `PUSH_BYTES` addresses it with a `u16` offset.
pub const MAX_CONST_POOL: usize = u16::MAX as usize;
/// Most callable ids in a capability list (there are 65,536 possible ids).
pub const MAX_CALLABLE: usize = 65_536;

/// Every feature some call needs, for step 1 of validation above. Read from
/// the registry's call table, so a new call cannot be left out.
const ALL_FAMILIES: FeatureSet = {
    let mut set = FeatureSet::EMPTY;
    let mut next = 0;
    while next < CALL_FEATURES.len() {
        set = set.with(CALL_FEATURES[next].feature);
        next += 1;
    }
    set
};

// -- the dictionary -----------------------------------------------------------

/// Instructions with no operand: `(atom, Op)`. One table serves both
/// directions, so the names cannot disagree between encode and decode.
const BARE: [(&str, Op); 21] = [
    ("halt", Op::Halt),
    ("nop", Op::Nop),
    ("push_false", Op::PushFalse),
    ("push_true", Op::PushTrue),
    ("dup", Op::Dup),
    ("drop", Op::Drop),
    ("swap", Op::Swap),
    ("over", Op::Over),
    ("return_top", Op::ReturnTop),
    ("add_u32", Op::AddU32),
    ("sub_u32", Op::SubU32),
    ("mul_u32", Op::MulU32),
    ("and_u32", Op::AndU32),
    ("or_u32", Op::OrU32),
    ("xor_u32", Op::XorU32),
    ("shl_u32", Op::ShlU32),
    ("shr_u32", Op::ShrU32),
    ("eq_u32", Op::EqU32),
    ("lt_u32", Op::LtU32),
    ("nez_u32", Op::NezU32),
    ("bool_to_u32", Op::BoolToU32),
];

/// One item of an assembler program: an instruction, a label position, or a
/// branch to a label. Labels are small integers here; Elixir maps the
/// caller's label names to them and back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Op(Op),
    Label(usize),
    Jump(usize),
    JumpIfFalse(usize),
    JumpIfTrue(usize),
}

/// Why an item term could not be read. `Shape` is a `Badarg` (not a tuple or
/// atom at all); `Invalid` is a well-formed term naming no instruction, or an
/// operand out of range, reported back as `{:invalid_instruction, term}`.
pub enum ItemError {
    Shape,
    Invalid,
}

impl From<Badarg> for ItemError {
    fn from(_: Badarg) -> Self {
        ItemError::Invalid
    }
}

/// Read one item term. Label indices must be below `MAX_ITEMS`.
pub unsafe fn term_to_item(env: ErlNifEnv, term: ERL_NIF_TERM) -> Result<Item, ItemError> {
    if let Ok(name) = get_atom(env, term) {
        return BARE
            .iter()
            .find(|(bare, _)| *bare == name)
            .map(|(_, op)| Item::Op(*op))
            .ok_or(ItemError::Invalid);
    }
    let elements = get_any_tuple(env, term).map_err(|_| ItemError::Shape)?;
    let (tag, args) = match elements.split_first() {
        Some((tag, args)) => (get_atom(env, *tag)?, args),
        None => return Err(ItemError::Invalid),
    };
    let label = |term| -> Result<usize, ItemError> {
        Ok(get_int_in(env, term, 0, MAX_ITEMS as i64 - 1)? as usize)
    };
    let item = match (tag.as_str(), args) {
        ("push_u8", [n]) => Item::Op(Op::PushU8(get_u8(env, *n)?)),
        ("push_u16", [n]) => Item::Op(Op::PushU16(get_u16(env, *n)?)),
        ("push_u32", [n]) => Item::Op(Op::PushU32(get_u32(env, *n)?)),
        ("push_i16", [n]) => Item::Op(Op::PushI16(get_i16(env, *n)?)),
        ("push_bytes", [offset, len]) => Item::Op(Op::PushBytes {
            offset: get_u16(env, *offset)?,
            len: get_u8(env, *len)?,
        }),
        ("local_get", [i]) => Item::Op(Op::LocalGet(get_u8(env, *i)?)),
        ("local_set", [i]) => Item::Op(Op::LocalSet(get_u8(env, *i)?)),
        ("jump_s8", [off]) => Item::Op(Op::JumpS8(get_i8(env, *off)?)),
        ("jump_if_false_s8", [off]) => Item::Op(Op::JumpIfFalseS8(get_i8(env, *off)?)),
        ("jump_if_true_s8", [off]) => Item::Op(Op::JumpIfTrueS8(get_i8(env, *off)?)),
        ("call_u8", [id]) => Item::Op(Op::CallU8(get_u8(env, *id)?)),
        ("call_u16", [id]) => Item::Op(Op::CallU16(get_u16(env, *id)?)),
        ("label", [n]) => Item::Label(label(*n)?),
        ("jump", [n]) => Item::Jump(label(*n)?),
        ("jump_if_false", [n]) => Item::JumpIfFalse(label(*n)?),
        ("jump_if_true", [n]) => Item::JumpIfTrue(label(*n)?),
        _ => return Err(ItemError::Invalid),
    };
    Ok(item)
}

/// The term for one decoded instruction (the inverse of `term_to_item` for
/// real instructions).
pub unsafe fn op_to_term(env: ErlNifEnv, op: Op) -> ERL_NIF_TERM {
    if let Some((name, _)) = BARE.iter().find(|(_, bare)| *bare == op) {
        return make_atom(env, name);
    }
    let pair =
        |name: &str, value: i64| make_tuple(env, &[make_atom(env, name), make_int(env, value)]);
    match op {
        Op::PushU8(n) => pair("push_u8", n as i64),
        Op::PushU16(n) => pair("push_u16", n as i64),
        Op::PushU32(n) => pair("push_u32", n as i64),
        Op::PushI16(n) => pair("push_i16", n as i64),
        Op::PushBytes { offset, len } => make_tuple(
            env,
            &[
                make_atom(env, "push_bytes"),
                make_int(env, offset as i64),
                make_int(env, len as i64),
            ],
        ),
        Op::LocalGet(i) => pair("local_get", i as i64),
        Op::LocalSet(i) => pair("local_set", i as i64),
        Op::JumpS8(off) => pair("jump_s8", off as i64),
        Op::JumpIfFalseS8(off) => pair("jump_if_false_s8", off as i64),
        Op::JumpIfTrueS8(off) => pair("jump_if_true_s8", off as i64),
        Op::CallU8(id) => pair("call_u8", id as i64),
        Op::CallU16(id) => pair("call_u16", id as i64),
        // Every bare instruction was found in `BARE` above.
        _ => make_atom(env, "unknown"),
    }
}

// -- error terms ---------------------------------------------------------------

pub unsafe fn decode_error_term(env: ErlNifEnv, error: DecodeError) -> ERL_NIF_TERM {
    match error {
        DecodeError::UnexpectedEof => make_atom(env, "unexpected_eof"),
        DecodeError::UnknownOpcode(byte) => {
            tagged(env, "unknown_opcode", make_int(env, byte as i64))
        }
    }
}

pub unsafe fn module_error_term(env: ErlNifEnv, error: ModuleError) -> ERL_NIF_TERM {
    match error {
        ModuleError::TooShort => make_atom(env, "too_short"),
        ModuleError::BadMagic => make_atom(env, "bad_magic"),
        ModuleError::UnsupportedVersion(v) => {
            tagged(env, "unsupported_version", make_int(env, v as i64))
        }
        ModuleError::ReservedFlags(f) => tagged(env, "reserved_flags", make_int(env, f as i64)),
        ModuleError::ReservedHeaderByte(b) => {
            tagged(env, "reserved_header_byte", make_int(env, b as i64))
        }
        ModuleError::TruncatedUleb => make_atom(env, "truncated_uleb"),
        ModuleError::LengthOutOfBounds => make_atom(env, "length_out_of_bounds"),
        ModuleError::TrailingBytes => make_atom(env, "trailing_bytes"),
    }
}

pub unsafe fn validate_error_term(env: ErlNifEnv, error: ValidateError) -> ERL_NIF_TERM {
    let at = |name: &str, n: usize| tagged(env, name, make_int(env, n as i64));
    match error {
        ValidateError::Decode(e) => tagged(env, "decode", decode_error_term(env, e)),
        ValidateError::MaxStackIsZero => make_atom(env, "max_stack_is_zero"),
        ValidateError::DeclaredStackTooLarge => make_atom(env, "declared_stack_too_large"),
        ValidateError::StackUnderflow(ip) => at("stack_underflow", ip),
        ValidateError::StackOverflow(ip) => at("stack_overflow", ip),
        ValidateError::JumpTargetOutOfBounds(t) => at("jump_target_out_of_bounds", t),
        ValidateError::JumpTargetNotBoundary(t) => at("jump_target_not_boundary", t),
        ValidateError::ConstPoolOutOfBounds(ip) => at("const_pool_out_of_bounds", ip),
        ValidateError::ByteBufferTooLarge(ip) => at("byte_buffer_too_large", ip),
        ValidateError::UnsupportedCapability(id) => at("unsupported_capability", id as usize),
        ValidateError::LocalOutOfRange(ip) => at("local_out_of_range", ip),
        // Two paths reach this instruction with different stack depths
        // (BVM02, "Stack depth on every path"): a loop that grows the stack
        // each lap, or a jump over a push.
        ValidateError::StackDepthMismatch(ip) => at("stack_depth_mismatch", ip),
    }
}

// -- validation ------------------------------------------------------------------

/// Validate a module against an exact list of callable ids and a stack bound.
/// Returns the Elixir reason term on failure.
pub unsafe fn validate_module(
    env: ErlNifEnv,
    bytes: &[u8],
    callable: &HashSet<u16>,
    board_max_stack: u8,
) -> Result<(), ERL_NIF_TERM> {
    let module =
        parse_module(bytes).map_err(|e| tagged(env, "module", module_error_term(env, e)))?;
    validate(&module, ALL_FAMILIES, board_max_stack).map_err(|e| validate_error_term(env, e))?;
    // `validate` decoded every instruction, so this walk cannot fail to
    // decode; it is kept fallible rather than unwrapped all the same.
    let mut ip = 0;
    while ip < module.code.len() {
        let (op, next) = decode_next(module.code, ip)
            .map_err(|e| tagged(env, "decode", decode_error_term(env, e)))?;
        if let Some(id) = called_capability(op) {
            if !callable.contains(&id) {
                return Err(tagged(
                    env,
                    "unsupported_capability",
                    make_int(env, id as i64),
                ));
            }
        }
        ip = next;
    }
    Ok(())
}

/// Read a list of callable capability ids into a set.
pub unsafe fn get_callable(env: ErlNifEnv, term: ERL_NIF_TERM) -> TermResult<HashSet<u16>> {
    get_list(env, term, MAX_CALLABLE)?
        .into_iter()
        .map(|id| get_u16(env, id))
        .collect()
}

// -- assembly --------------------------------------------------------------------

/// The term for an assembler error, with label indices (Elixir maps them back
/// to the caller's names).
unsafe fn asm_error_term(env: ErlNifEnv, error: AsmError, labels: &[Label]) -> ERL_NIF_TERM {
    let index = |label: Label| {
        labels
            .iter()
            .position(|l| *l == label)
            .unwrap_or(usize::MAX)
    };
    match error {
        AsmError::UnboundLabel(l) => tagged(env, "unbound_label", make_int(env, index(l) as i64)),
        AsmError::LabelRebound(l) => tagged(env, "label_rebound", make_int(env, index(l) as i64)),
        AsmError::BranchOutOfRange { ip, distance } => make_tuple(
            env,
            &[
                make_atom(env, "branch_out_of_range"),
                make_int(env, ip as i64),
                make_int(env, distance as i64),
            ],
        ),
        AsmError::RawBranch => make_atom(env, "raw_branch"),
        AsmError::Module(e) => tagged(env, "module", module_error_term(env, e)),
        AsmError::Validate(e) => tagged(env, "validate", validate_error_term(env, e)),
    }
}

/// `assemble(items, max_stack, flags, const_pool, callable_ids, board_max_stack)`.
pub unsafe fn assemble(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let item_terms = get_list(env, argv[0], MAX_ITEMS)?;
    let max_stack = get_u8(env, argv[1])?;
    let flags = get_u8(env, argv[2])?;
    let pool = get_binary(env, argv[3], MAX_CONST_POOL)?;
    let callable = get_callable(env, argv[4])?;
    let board_max_stack = get_u8(env, argv[5])?;

    let mut items = Vec::with_capacity(item_terms.len());
    for term in item_terms {
        match term_to_item(env, term) {
            Ok(item) => items.push(item),
            Err(_) => return Ok(error(env, tagged(env, "invalid_instruction", term))),
        }
    }

    // Labels are created on first mention, in index order, so index `n`
    // always names the same `Label` value.
    let mut asm = Assembler::new();
    let mut labels: Vec<Label> = Vec::new();
    let mut label = |asm: &mut Assembler, n: usize| {
        while labels.len() <= n {
            labels.push(asm.label());
        }
        labels[n]
    };
    for item in items {
        match item {
            Item::Op(op) => {
                asm.op(op);
            }
            Item::Label(n) => {
                let l = label(&mut asm, n);
                asm.bind(l);
            }
            Item::Jump(n) => {
                let l = label(&mut asm, n);
                asm.jump(l);
            }
            Item::JumpIfFalse(n) => {
                let l = label(&mut asm, n);
                asm.jump_if_false(l);
            }
            Item::JumpIfTrue(n) => {
                let l = label(&mut asm, n);
                asm.jump_if_true(l);
            }
        }
    }
    let code = match asm.assemble_code() {
        Ok(code) => code,
        Err(e) => return Ok(error(env, asm_error_term(env, e, &labels))),
    };

    // The header, lengths and constant pool are written by the shared
    // language core, the same function the Ruby and Python SDKs call.
    let len = match raw_module_len(code.len() as u64, pool.len() as u64) {
        Ok(len) => len,
        Err(_) => return Ok(error(env, make_atom(env, "module_too_large"))),
    };
    let mut module = vec![0u8; len];
    let written = match build_raw_module(flags, max_stack, &code, pool, &mut module) {
        Ok(written) => written,
        Err(_) => return Ok(error(env, make_atom(env, "module_too_large"))),
    };
    module.truncate(written);

    match validate_module(env, &module, &callable, board_max_stack) {
        Ok(()) => Ok(ok(env, make_binary(env, &module))),
        Err(reason) => Ok(error(env, tagged(env, "validate", reason))),
    }
}

/// `validate(module, callable_ids, board_max_stack)`.
pub unsafe fn validate_nif(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let module = get_binary(env, argv[0], MAX_MODULE_BYTES)?;
    let callable = get_callable(env, argv[1])?;
    let board_max_stack = get_u8(env, argv[2])?;
    Ok(
        match validate_module(env, module, &callable, board_max_stack) {
            Ok(()) => make_atom(env, "ok"),
            Err(reason) => error(env, reason),
        },
    )
}

/// `decode_module(module)` → `{:ok, %{flags, max_stack, code, const_pool}}`.
pub unsafe fn decode_module(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let bytes = get_binary(env, argv[0], MAX_MODULE_BYTES)?;
    let module = match parse_module(bytes) {
        Ok(module) => module,
        Err(e) => return Ok(error(env, tagged(env, "module", module_error_term(env, e)))),
    };
    let mut ops = Vec::new();
    let mut ip = 0;
    while ip < module.code.len() {
        match decode_next(module.code, ip) {
            Ok((op, next)) => {
                ops.push(op_to_term(env, op));
                ip = next;
            }
            Err(e) => {
                let at = make_tuple(env, &[decode_error_term(env, e), make_int(env, ip as i64)]);
                return Ok(error(env, tagged(env, "decode", at)));
            }
        }
    }
    let map = make_atom_map(
        env,
        &[
            ("flags", make_int(env, module.flags as i64)),
            ("max_stack", make_int(env, module.max_stack as i64)),
            ("code", make_list_of(env, &ops)),
            ("const_pool", make_binary(env, module.const_pool)),
        ],
    );
    Ok(ok(env, map))
}

/// `stack_effect(item)` → `{pops, pushes}`, for instructions and the
/// assembler's branch pseudo-items (a label moves nothing; a conditional
/// branch pops its condition).
pub unsafe fn stack_effect_nif(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let (pops, pushes) = match term_to_item(env, argv[0]) {
        Ok(Item::Op(op)) => stack_effect(op),
        Ok(Item::Label(_)) | Ok(Item::Jump(_)) => (0, 0),
        Ok(Item::JumpIfFalse(_)) => stack_effect(Op::JumpIfFalseS8(0)),
        Ok(Item::JumpIfTrue(_)) => stack_effect(Op::JumpIfTrueS8(0)),
        Err(_) => return Err(Badarg),
    };
    Ok(make_tuple(
        env,
        &[make_int(env, pops as i64), make_int(env, pushes as i64)],
    ))
}
