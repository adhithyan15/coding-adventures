//! Hardened QuakeC (`progs.dat`-style) bytecode parser, verifier, lifter to
//! `InterpreterIR` (`LANG01`), and sandboxed `vm-core` (`LANG02`) execution world.
//!
//! ## Binary Format (`QCP6` v6)
//!
//! ```text
//! Offset  Size  Field
//! ------  ----  -----
//! 0       4     magic = b"QCP6"
//! 4       4     version = 6 (u32 LE)
//! 8       4     entity_fields (u32 LE, 1..=MAX_QC_ENTITY_FIELDS)
//! 12      4     ofs_statements (u32 LE)
//! 16      4     num_statements (u32 LE, <= MAX_QC_STATEMENTS)
//! 20      4     ofs_functions (u32 LE)
//! 24      4     num_functions (u32 LE, 1..=MAX_QC_FUNCTIONS)
//! 28      4     ofs_strings (u32 LE)
//! 32      4     num_strings (u32 LE, <= MAX_QC_STRINGS)
//! 36      4     ofs_globals (u32 LE)
//! 40      4     num_globals (u32 LE, <= MAX_QC_GLOBALS)
//! 44      4     initial_entities (u32 LE, <= MAX_QC_ENTITIES)
//! ```
//!
//! Each statement is 8 bytes (`op: u16, a: i16, b: i16, c: i16`).
//! Each function descriptor is 24 bytes (`first_statement: i32, parm_start: u32,
//! locals: u32, s_name: u32, num_parms: u32, stmt_count: u32`).
//!
//! ## Security Guarantees
//!
//! * **CWE-400 / CWE-835**: Strict caps on statements, functions, globals,
//!   strings, entities (`<= 512`), entity fields (`<= 64`), and VM steps
//!   (`<= MAX_VM_STEPS = 100_000`).
//! * **CWE-125 / CWE-190**: Checked lump offsets/lengths, validated global/vector
//!   slot bounds, validated jump targets within owning function boundaries, and
//!   bounds-checked entity-field accesses.
//! * **CWE-20**: Finite `f64` validation on initial globals, entity fields,
//!   arithmetic outputs, and atomic rollback of `QuakeCWorld` on any `Err`.
//! * **Zero ambient authority**: `VMCore` executes with zero OS/env/FS builtins.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use vm_core::value::Value;
use vm_core::{VMCore, VMError};

use crate::error::{
    BspQuakeError, MAX_QC_BYTES, MAX_QC_ENTITIES, MAX_QC_ENTITY_FIELDS, MAX_QC_FUNCTIONS,
    MAX_QC_GLOBALS, MAX_QC_STATEMENTS, MAX_QC_STRINGS, MAX_VM_STEPS, QC_MAGIC, QC_OFS_PARM0,
    QC_OFS_RETURN, QC_OFS_SELF, QC_VERSION,
};

const QC_HEADER_BYTES: usize = 48;
const QC_STATEMENT_STRIDE: usize = 8;
const QC_FUNCTION_STRIDE: usize = 24;
const QC_GLOBAL_STRIDE: usize = 4;

/// Maximum coordinate/scalar magnitude accepted in QuakeC globals and entity fields.
pub const MAX_QC_SCALAR: f64 = 1.0e12;

/// Supported QuakeC (`progs.dat` v6) opcodes lifted to `InterpreterIR`.
#[repr(u16)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuakeCOpcode {
    /// Terminate function (`DONE`).
    Done = 0,
    /// Scalar float multiply: `globals[c] = globals[a] * globals[b]`.
    MulF = 1,
    /// Vector dot product: `globals[c] = dot(globals[a..a+3], globals[b..b+3])`.
    MulV = 2,
    /// Scalar * Vector: `globals[c..c+3] = globals[a] * globals[b..b+3]`.
    MulFV = 3,
    /// Vector * Scalar: `globals[c..c+3] = globals[a..a+3] * globals[b]`.
    MulVF = 4,
    /// Scalar float divide (traps on zero): `globals[c] = globals[a] / globals[b]`.
    DivF = 5,
    /// Scalar float add: `globals[c] = globals[a] + globals[b]`.
    AddF = 6,
    /// Vector add: `globals[c..c+3] = globals[a..a+3] + globals[b..b+3]`.
    AddV = 7,
    /// Scalar float subtract: `globals[c] = globals[a] - globals[b]`.
    SubF = 8,
    /// Vector subtract: `globals[c..c+3] = globals[a..a+3] - globals[b..b+3]`.
    SubV = 9,
    /// Float equality: `globals[c] = (a == b) ? 1.0 : 0.0`.
    EqF = 10,
    /// Vector equality: `globals[c] = (vec(a) == vec(b)) ? 1.0 : 0.0`.
    EqV = 11,
    /// Float inequality: `globals[c] = (a != b) ? 1.0 : 0.0`.
    NeF = 12,
    /// Vector inequality: `globals[c] = (vec(a) != vec(b)) ? 1.0 : 0.0`.
    NeV = 13,
    /// Float less-or-equal: `globals[c] = (a <= b) ? 1.0 : 0.0`.
    Le = 14,
    /// Float greater-or-equal: `globals[c] = (a >= b) ? 1.0 : 0.0`.
    Ge = 15,
    /// Float less-than: `globals[c] = (a < b) ? 1.0 : 0.0`.
    Lt = 16,
    /// Float greater-than: `globals[c] = (a > b) ? 1.0 : 0.0`.
    Gt = 17,
    /// Load float entity field: `globals[c] = ent[globals[a]].fields[globals[b]]`.
    LoadF = 18,
    /// Load vec3 entity field: `globals[c..c+3] = ent[globals[a]].fields[globals[b]..+3]`.
    LoadV = 19,
    /// Load entity reference field: `globals[c] = ent[globals[a]].fields[globals[b]]`.
    LoadEnt = 20,
    /// Compute bounded entity-field pointer: `globals[c] = addr(ent=globals[a], fld=globals[b])`.
    Address = 24,
    /// Direct float global copy: `globals[b] = globals[a]`.
    StoreF = 25,
    /// Direct vector global copy: `globals[b..b+3] = globals[a..a+3]`.
    StoreV = 26,
    /// Direct entity ref global copy: `globals[b] = globals[a]`.
    StoreEnt = 27,
    /// Indirect float store through entity-field address: `*globals[b] = globals[a]`.
    StorepF = 28,
    /// Indirect vector store through entity-field address: `*globals[b][0..3] = globals[a..a+3]`.
    StorepV = 29,
    /// Return scalar `globals[a]` (or `0.0` if `a == 0`) via `OFS_RETURN`.
    Return = 31,
    /// Logical float NOT: `globals[c] = (globals[a] == 0.0) ? 1.0 : 0.0`.
    NotF = 32,
    /// Logical vector NOT: `globals[c] = (vec(a) == (0,0,0)) ? 1.0 : 0.0`.
    NotV = 33,
    /// Relative branch if `globals[a] != 0.0` (`ip += b`).
    If = 34,
    /// Relative branch if `globals[a] == 0.0` (`ip += b`).
    IfNot = 35,
    /// Call function index in `globals[a]` with 0 parameters.
    Call0 = 36,
    /// Call function index in `globals[a]` with 1 parameter.
    Call1 = 37,
    /// Call function index in `globals[a]` with 2 parameters.
    Call2 = 38,
    /// Call function index in `globals[a]` with 3 parameters.
    Call3 = 39,
    /// Call function index in `globals[a]` with 4 parameters.
    Call4 = 40,
    /// Call function index in `globals[a]` with 5 parameters.
    Call5 = 41,
    /// Call function index in `globals[a]` with 6 parameters.
    Call6 = 42,
    /// Call function index in `globals[a]` with 7 parameters.
    Call7 = 43,
    /// Call function index in `globals[a]` with 8 parameters.
    Call8 = 44,
    /// Unconditional relative jump (`ip += a`).
    Goto = 45,
    /// Logical AND: `globals[c] = (a != 0.0 && b != 0.0) ? 1.0 : 0.0`.
    And = 46,
    /// Logical OR: `globals[c] = (a != 0.0 || b != 0.0) ? 1.0 : 0.0`.
    Or = 47,
}

impl QuakeCOpcode {
    /// Decode a raw `u16` opcode value, returning `Err(InvalidOpcode)` for unknown codes.
    pub fn qc_opcode_from_u16(raw: u16) -> Result<Self, BspQuakeError> {
        match raw {
            0 => Ok(Self::Done),
            1 => Ok(Self::MulF),
            2 => Ok(Self::MulV),
            3 => Ok(Self::MulFV),
            4 => Ok(Self::MulVF),
            5 => Ok(Self::DivF),
            6 => Ok(Self::AddF),
            7 => Ok(Self::AddV),
            8 => Ok(Self::SubF),
            9 => Ok(Self::SubV),
            10 => Ok(Self::EqF),
            11 => Ok(Self::EqV),
            12 => Ok(Self::NeF),
            13 => Ok(Self::NeV),
            14 => Ok(Self::Le),
            15 => Ok(Self::Ge),
            16 => Ok(Self::Lt),
            17 => Ok(Self::Gt),
            18 => Ok(Self::LoadF),
            19 => Ok(Self::LoadV),
            20 => Ok(Self::LoadEnt),
            24 => Ok(Self::Address),
            25 => Ok(Self::StoreF),
            26 => Ok(Self::StoreV),
            27 => Ok(Self::StoreEnt),
            28 => Ok(Self::StorepF),
            29 => Ok(Self::StorepV),
            31 => Ok(Self::Return),
            32 => Ok(Self::NotF),
            33 => Ok(Self::NotV),
            34 => Ok(Self::If),
            35 => Ok(Self::IfNot),
            36 => Ok(Self::Call0),
            37 => Ok(Self::Call1),
            38 => Ok(Self::Call2),
            39 => Ok(Self::Call3),
            40 => Ok(Self::Call4),
            41 => Ok(Self::Call5),
            42 => Ok(Self::Call6),
            43 => Ok(Self::Call7),
            44 => Ok(Self::Call8),
            45 => Ok(Self::Goto),
            46 => Ok(Self::And),
            47 => Ok(Self::Or),
            _ => Err(BspQuakeError::InvalidOpcode),
        }
    }
}

/// A decoded, validated QuakeC bytecode statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuakeCStatement {
    /// Decoded QuakeC opcode.
    pub op: QuakeCOpcode,
    /// First operand (global slot or signed jump offset).
    pub a: i16,
    /// Second operand (global slot or signed jump offset).
    pub b: i16,
    /// Third operand (destination global slot).
    pub c: i16,
}

/// A decoded, validated QuakeC function descriptor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuakeCFunction {
    /// Function symbol name from string table.
    pub name: String,
    /// Starting statement index inside `QuakeCProgram::statements`.
    pub first_statement: usize,
    /// Number of statements belonging to this function.
    pub stmt_count: usize,
    /// First global slot reserved for function parameters.
    pub parm_start: usize,
    /// Number of local global slots.
    pub locals: usize,
    /// Parameter count (`0..=8`).
    pub num_parms: usize,
}

/// A parsed and structurally validated QuakeC `progs.dat` program.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCProgram {
    /// Number of float fields per entity (`1..=MAX_QC_ENTITY_FIELDS`).
    pub entity_fields: usize,
    /// Initial entity count declared by header (`<= MAX_QC_ENTITIES`).
    pub initial_entities: usize,
    /// Validated QuakeC statements.
    pub statements: Vec<QuakeCStatement>,
    /// Validated QuakeC function descriptors.
    pub functions: Vec<QuakeCFunction>,
    /// Initial finite global scalar values (`f64`).
    pub globals: Vec<f64>,
    /// Raw validated string table bytes.
    pub strings: Vec<u8>,
}

/// A single entity in [`QuakeCWorld`] carrying bounded finite `f64` fields.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCEntity {
    /// Entity field storage (`len == entity_fields <= MAX_QC_ENTITY_FIELDS`).
    pub fields: Vec<f64>,
}

/// Result returned by [`QuakeCWorld::world_tick_entity_fn`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuakeCTickOutcome {
    /// Scalar return value produced by the executed QuakeC function (`0.0` for `DONE`).
    pub return_value: f64,
    /// Actual `vm-core` instructions executed during the tick.
    pub steps_executed: u64,
}

/// Sandboxed QuakeC execution world backed by `InterpreterIR` and `vm-core`.
#[derive(Clone, Debug)]
pub struct QuakeCWorld {
    program: QuakeCProgram,
    module: IIRModule,
    globals: Vec<f64>,
    entities: Vec<QuakeCEntity>,
}

// ---------------------------------------------------------------------------
// Binary Reading & Validation Helpers
// ---------------------------------------------------------------------------

#[inline]
fn qc_read_u16_le(bytes: &[u8], offset: usize) -> Result<u16, BspQuakeError> {
    let end = offset
        .checked_add(2)
        .ok_or(BspQuakeError::ArithmeticOverflow)?;
    let s = bytes
        .get(offset..end)
        .ok_or(BspQuakeError::InvalidLumpBounds)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

#[inline]
fn qc_read_i16_le(bytes: &[u8], offset: usize) -> Result<i16, BspQuakeError> {
    let end = offset
        .checked_add(2)
        .ok_or(BspQuakeError::ArithmeticOverflow)?;
    let s = bytes
        .get(offset..end)
        .ok_or(BspQuakeError::InvalidLumpBounds)?;
    Ok(i16::from_le_bytes([s[0], s[1]]))
}

#[inline]
fn qc_read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, BspQuakeError> {
    let end = offset
        .checked_add(4)
        .ok_or(BspQuakeError::ArithmeticOverflow)?;
    let s = bytes
        .get(offset..end)
        .ok_or(BspQuakeError::InvalidLumpBounds)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn qc_read_i32_le(bytes: &[u8], offset: usize) -> Result<i32, BspQuakeError> {
    let end = offset
        .checked_add(4)
        .ok_or(BspQuakeError::ArithmeticOverflow)?;
    let s = bytes
        .get(offset..end)
        .ok_or(BspQuakeError::InvalidLumpBounds)?;
    Ok(i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn qc_check_finite(val: f64) -> Result<f64, BspQuakeError> {
    if !val.is_finite() {
        return Err(BspQuakeError::NonFiniteInput);
    }
    if val.abs() > MAX_QC_SCALAR {
        return Err(BspQuakeError::ValueOutOfBounds);
    }
    Ok(val)
}

fn qc_slice_lump(
    bytes: &[u8],
    ofs_u32: u32,
    count_u32: u32,
    stride: usize,
    max_count: usize,
) -> Result<&[u8], BspQuakeError> {
    let ofs = usize::try_from(ofs_u32).map_err(|_| BspQuakeError::ArithmeticOverflow)?;
    let count = usize::try_from(count_u32).map_err(|_| BspQuakeError::ArithmeticOverflow)?;
    if count > max_count {
        return Err(BspQuakeError::QuakeCLimitExceeded);
    }
    let byte_len = count
        .checked_mul(stride)
        .ok_or(BspQuakeError::ArithmeticOverflow)?;
    if byte_len > 0 && ofs < QC_HEADER_BYTES {
        return Err(BspQuakeError::InvalidLumpBounds);
    }
    let end = ofs
        .checked_add(byte_len)
        .ok_or(BspQuakeError::ArithmeticOverflow)?;
    bytes.get(ofs..end).ok_or(BspQuakeError::InvalidLumpBounds)
}

fn qc_read_cstr(strings: &[u8], offset: usize) -> Result<String, BspQuakeError> {
    if offset >= strings.len() {
        return Err(BspQuakeError::IndexOutOfBounds);
    }
    let tail = strings
        .get(offset..)
        .ok_or(BspQuakeError::IndexOutOfBounds)?;
    let nul_pos = tail
        .iter()
        .position(|&b| b == 0)
        .ok_or(BspQuakeError::InvalidLumpBounds)?;
    let raw = tail
        .get(..nul_pos)
        .ok_or(BspQuakeError::InvalidLumpBounds)?;
    let name = std::str::from_utf8(raw).map_err(|_| BspQuakeError::InvalidHeader)?;
    if name.is_empty() || name.starts_with("__qc_") {
        return Err(BspQuakeError::InvalidHeader);
    }
    Ok(name.to_string())
}

#[inline]
fn check_scalar_global(slot: i16, num_globals: usize) -> Result<usize, BspQuakeError> {
    if slot < 0 {
        return Err(BspQuakeError::IndexOutOfBounds);
    }
    let idx = slot as usize;
    if idx >= num_globals {
        return Err(BspQuakeError::IndexOutOfBounds);
    }
    Ok(idx)
}

#[inline]
fn check_vec3_global(slot: i16, num_globals: usize) -> Result<usize, BspQuakeError> {
    if slot < 0 {
        return Err(BspQuakeError::IndexOutOfBounds);
    }
    let idx = slot as usize;
    let end = idx
        .checked_add(3)
        .ok_or(BspQuakeError::ArithmeticOverflow)?;
    if end > num_globals {
        return Err(BspQuakeError::IndexOutOfBounds);
    }
    Ok(idx)
}

// ---------------------------------------------------------------------------
// Parser & Structural Verifier
// ---------------------------------------------------------------------------

/// Parse and strictly validate a `QCP6` v6 QuakeC `progs.dat` binary buffer.
pub fn parse_quakec_impl(bytes: &[u8]) -> Result<QuakeCProgram, BspQuakeError> {
    if bytes.len() > MAX_QC_BYTES {
        return Err(BspQuakeError::QuakeCLimitExceeded);
    }
    if bytes.len() < QC_HEADER_BYTES {
        return Err(BspQuakeError::InvalidHeader);
    }
    if bytes.get(0..4) != Some(&QC_MAGIC) {
        return Err(BspQuakeError::InvalidHeader);
    }
    if qc_read_u32_le(bytes, 4)? != QC_VERSION {
        return Err(BspQuakeError::InvalidHeader);
    }

    let entity_fields = usize::try_from(qc_read_u32_le(bytes, 8)?)
        .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
    if entity_fields == 0 || entity_fields > MAX_QC_ENTITY_FIELDS {
        return Err(BspQuakeError::EntityLimitExceeded);
    }

    let ofs_statements = qc_read_u32_le(bytes, 12)?;
    let num_statements = qc_read_u32_le(bytes, 16)?;
    let ofs_functions = qc_read_u32_le(bytes, 20)?;
    let num_functions = qc_read_u32_le(bytes, 24)?;
    let ofs_strings = qc_read_u32_le(bytes, 28)?;
    let num_strings = qc_read_u32_le(bytes, 32)?;
    let ofs_globals = qc_read_u32_le(bytes, 36)?;
    let num_globals = qc_read_u32_le(bytes, 40)?;
    let initial_entities = usize::try_from(qc_read_u32_le(bytes, 44)?)
        .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
    if initial_entities > MAX_QC_ENTITIES {
        return Err(BspQuakeError::EntityLimitExceeded);
    }

    let stmts_raw = qc_slice_lump(
        bytes,
        ofs_statements,
        num_statements,
        QC_STATEMENT_STRIDE,
        MAX_QC_STATEMENTS,
    )?;
    let funcs_raw = qc_slice_lump(
        bytes,
        ofs_functions,
        num_functions,
        QC_FUNCTION_STRIDE,
        MAX_QC_FUNCTIONS,
    )?;
    let strings_raw = qc_slice_lump(bytes, ofs_strings, num_strings, 1, MAX_QC_STRINGS)?;
    let globals_raw = qc_slice_lump(
        bytes,
        ofs_globals,
        num_globals,
        QC_GLOBAL_STRIDE,
        MAX_QC_GLOBALS,
    )?;

    // 1. Parse and validate globals
    let global_count = globals_raw.len() / QC_GLOBAL_STRIDE;
    let mut globals = Vec::with_capacity(global_count);
    for i in 0..global_count {
        let bits = qc_read_u32_le(globals_raw, i * QC_GLOBAL_STRIDE)?;
        let val = qc_check_finite(f64::from(f32::from_bits(bits)))?;
        globals.push(val);
    }

    // 2. Parse and decode statements
    let stmt_count_total = stmts_raw.len() / QC_STATEMENT_STRIDE;
    let mut statements = Vec::with_capacity(stmt_count_total);
    for i in 0..stmt_count_total {
        let base = i * QC_STATEMENT_STRIDE;
        let op = QuakeCOpcode::qc_opcode_from_u16(qc_read_u16_le(stmts_raw, base)?)?;
        let a = qc_read_i16_le(stmts_raw, base + 2)?;
        let b = qc_read_i16_le(stmts_raw, base + 4)?;
        let c = qc_read_i16_le(stmts_raw, base + 6)?;
        statements.push(QuakeCStatement { op, a, b, c });
    }

    // 3. Parse and validate function descriptors & per-function jump/operand bounds
    let fn_count = funcs_raw.len() / QC_FUNCTION_STRIDE;
    if fn_count == 0 {
        return Err(BspQuakeError::QuakeCLimitExceeded);
    }
    let mut functions = Vec::with_capacity(fn_count);
    let mut seen_names = HashSet::with_capacity(fn_count);

    for i in 0..fn_count {
        let base = i * QC_FUNCTION_STRIDE;
        let first_stmt_i32 = qc_read_i32_le(funcs_raw, base)?;
        if first_stmt_i32 < 0 {
            return Err(BspQuakeError::InvalidLumpBounds);
        }
        let first_statement =
            usize::try_from(first_stmt_i32).map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        let parm_start = usize::try_from(qc_read_u32_le(funcs_raw, base + 4)?)
            .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        let locals = usize::try_from(qc_read_u32_le(funcs_raw, base + 8)?)
            .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        let s_name = usize::try_from(qc_read_u32_le(funcs_raw, base + 12)?)
            .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        let num_parms = usize::try_from(qc_read_u32_le(funcs_raw, base + 16)?)
            .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        let stmt_count = usize::try_from(qc_read_u32_le(funcs_raw, base + 20)?)
            .map_err(|_| BspQuakeError::ArithmeticOverflow)?;

        if num_parms > 8 || stmt_count == 0 {
            return Err(BspQuakeError::InvalidLumpBounds);
        }
        let stmt_end = first_statement
            .checked_add(stmt_count)
            .ok_or(BspQuakeError::ArithmeticOverflow)?;
        if stmt_end > statements.len() {
            return Err(BspQuakeError::InvalidLumpBounds);
        }
        let local_end = parm_start
            .checked_add(locals)
            .ok_or(BspQuakeError::ArithmeticOverflow)?;
        if local_end > globals.len() {
            return Err(BspQuakeError::IndexOutOfBounds);
        }
        let parm_end = parm_start
            .checked_add(num_parms)
            .ok_or(BspQuakeError::ArithmeticOverflow)?;
        if parm_end > globals.len() {
            return Err(BspQuakeError::IndexOutOfBounds);
        }
        if num_parms > 0 {
            let max_parm_src = QC_OFS_PARM0
                .checked_add((num_parms - 1) * 3)
                .ok_or(BspQuakeError::ArithmeticOverflow)?;
            if max_parm_src >= globals.len() {
                return Err(BspQuakeError::IndexOutOfBounds);
            }
        }

        let name = qc_read_cstr(strings_raw, s_name)?;
        if !seen_names.insert(name.clone()) {
            return Err(BspQuakeError::InvalidHeader);
        }

        // Validate every statement in this function (global indices & jump target bounds)
        for local_ip in 0..stmt_count {
            let st = statements[first_statement + local_ip];
            validate_statement(&st, local_ip, stmt_count, globals.len())?;
        }

        functions.push(QuakeCFunction {
            name,
            first_statement,
            stmt_count,
            parm_start,
            locals,
            num_parms,
        });
    }

    Ok(QuakeCProgram {
        entity_fields,
        initial_entities,
        statements,
        functions,
        globals,
        strings: strings_raw.to_vec(),
    })
}

fn validate_statement(
    st: &QuakeCStatement,
    local_ip: usize,
    stmt_count: usize,
    num_globals: usize,
) -> Result<(), BspQuakeError> {
    match st.op {
        QuakeCOpcode::Done => Ok(()),
        QuakeCOpcode::MulF
        | QuakeCOpcode::DivF
        | QuakeCOpcode::AddF
        | QuakeCOpcode::SubF
        | QuakeCOpcode::EqF
        | QuakeCOpcode::NeF
        | QuakeCOpcode::Le
        | QuakeCOpcode::Ge
        | QuakeCOpcode::Lt
        | QuakeCOpcode::Gt
        | QuakeCOpcode::LoadF
        | QuakeCOpcode::LoadEnt
        | QuakeCOpcode::Address
        | QuakeCOpcode::And
        | QuakeCOpcode::Or => {
            check_scalar_global(st.a, num_globals)?;
            check_scalar_global(st.b, num_globals)?;
            check_scalar_global(st.c, num_globals)?;
            Ok(())
        }
        QuakeCOpcode::MulV | QuakeCOpcode::EqV | QuakeCOpcode::NeV => {
            check_vec3_global(st.a, num_globals)?;
            check_vec3_global(st.b, num_globals)?;
            check_scalar_global(st.c, num_globals)?;
            Ok(())
        }
        QuakeCOpcode::MulFV => {
            check_scalar_global(st.a, num_globals)?;
            check_vec3_global(st.b, num_globals)?;
            check_vec3_global(st.c, num_globals)?;
            Ok(())
        }
        QuakeCOpcode::MulVF => {
            check_vec3_global(st.a, num_globals)?;
            check_scalar_global(st.b, num_globals)?;
            check_vec3_global(st.c, num_globals)?;
            Ok(())
        }
        QuakeCOpcode::AddV | QuakeCOpcode::SubV => {
            check_vec3_global(st.a, num_globals)?;
            check_vec3_global(st.b, num_globals)?;
            check_vec3_global(st.c, num_globals)?;
            Ok(())
        }
        QuakeCOpcode::LoadV => {
            check_scalar_global(st.a, num_globals)?;
            check_scalar_global(st.b, num_globals)?;
            check_vec3_global(st.c, num_globals)?;
            Ok(())
        }
        QuakeCOpcode::StoreF | QuakeCOpcode::StoreEnt | QuakeCOpcode::StorepF => {
            check_scalar_global(st.a, num_globals)?;
            check_scalar_global(st.b, num_globals)?;
            Ok(())
        }
        QuakeCOpcode::StoreV | QuakeCOpcode::StorepV => {
            check_vec3_global(st.a, num_globals)?;
            check_scalar_global(st.b, num_globals)?;
            // For StoreV, b is also a 3-vector destination.
            if matches!(st.op, QuakeCOpcode::StoreV) {
                check_vec3_global(st.b, num_globals)?;
            }
            Ok(())
        }
        QuakeCOpcode::Return => {
            if st.a != 0 {
                check_scalar_global(st.a, num_globals)?;
            }
            Ok(())
        }
        QuakeCOpcode::NotF => {
            check_scalar_global(st.a, num_globals)?;
            check_scalar_global(st.c, num_globals)?;
            Ok(())
        }
        QuakeCOpcode::NotV => {
            check_vec3_global(st.a, num_globals)?;
            check_scalar_global(st.c, num_globals)?;
            Ok(())
        }
        QuakeCOpcode::If | QuakeCOpcode::IfNot => {
            check_scalar_global(st.a, num_globals)?;
            let target = (local_ip as i64) + i64::from(st.b);
            if target < 0 || target >= (stmt_count as i64) {
                return Err(BspQuakeError::InvalidJumpTarget);
            }
            Ok(())
        }
        QuakeCOpcode::Goto => {
            let target = (local_ip as i64) + i64::from(st.a);
            if target < 0 || target >= (stmt_count as i64) {
                return Err(BspQuakeError::InvalidJumpTarget);
            }
            Ok(())
        }
        QuakeCOpcode::Call0
        | QuakeCOpcode::Call1
        | QuakeCOpcode::Call2
        | QuakeCOpcode::Call3
        | QuakeCOpcode::Call4
        | QuakeCOpcode::Call5
        | QuakeCOpcode::Call6
        | QuakeCOpcode::Call7
        | QuakeCOpcode::Call8 => {
            check_scalar_global(st.a, num_globals)?;
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------
// Lifter to InterpreterIR (`IIRModule`)
// ---------------------------------------------------------------------------

#[inline]
fn global_sym(idx: usize) -> String {
    format!("g_{idx}")
}

struct IirEmitter {
    temp_idx: usize,
}

impl IirEmitter {
    fn new_emitter() -> Self {
        Self { temp_idx: 0 }
    }

    fn fresh_reg(&mut self) -> String {
        let name = format!("%t{}", self.temp_idx);
        self.temp_idx += 1;
        name
    }

    fn load_global(&mut self, out: &mut Vec<IIRInstr>, idx: usize) -> String {
        let r = self.fresh_reg();
        out.push(IIRInstr::new(
            "global_load",
            Some(r.clone()),
            vec![Operand::Str(global_sym(idx))],
            "f64",
        ));
        r
    }

    fn store_global(out: &mut Vec<IIRInstr>, idx: usize, val_reg: String) {
        out.push(IIRInstr::new(
            "global_store",
            None,
            vec![Operand::Str(global_sym(idx)), Operand::Var(val_reg)],
            "void",
        ));
    }
}

/// Lift a validated [`QuakeCProgram`] into an `interpreter_ir::IIRModule`.
pub fn lift_program_to_iir_impl(
    program: &QuakeCProgram,
    module_name: &str,
) -> Result<IIRModule, BspQuakeError> {
    let mut module = IIRModule::new(module_name, "quakec_v6");
    module.entry_point = program.functions.first().map(|f| f.name.clone());

    // 1. Emit __qc_load_state (populates VM globals from host snapshot before tick)
    let mut load_instrs = Vec::with_capacity(program.globals.len() * 2 + 1);
    let mut em_load = IirEmitter::new_emitter();
    for i in 0..program.globals.len() {
        let val = em_load.fresh_reg();
        load_instrs.push(IIRInstr::new(
            "call_builtin",
            Some(val.clone()),
            vec![
                Operand::Var("qc_host_get_global".to_string()),
                Operand::Int(i as i64),
            ],
            "f64",
        ));
        IirEmitter::store_global(&mut load_instrs, i, val);
    }
    load_instrs.push(IIRInstr::new("ret_void", None, vec![], "void"));
    module.add_or_replace(IIRFunction::new(
        "__qc_load_state",
        vec![],
        "void",
        load_instrs,
    ));

    // 2. Emit __qc_save_state (flushes VM globals back to host snapshot after tick)
    let mut save_instrs = Vec::with_capacity(program.globals.len() * 2 + 1);
    let mut em_save = IirEmitter::new_emitter();
    for i in 0..program.globals.len() {
        let r = em_save.load_global(&mut save_instrs, i);
        save_instrs.push(IIRInstr::new(
            "call_builtin",
            None,
            vec![
                Operand::Var("qc_host_set_global".to_string()),
                Operand::Int(i as i64),
                Operand::Var(r),
            ],
            "void",
        ));
    }
    save_instrs.push(IIRInstr::new("ret_void", None, vec![], "void"));
    module.add_or_replace(IIRFunction::new(
        "__qc_save_state",
        vec![],
        "void",
        save_instrs,
    ));

    // 3. Emit __qc_init_globals (allows standalone VMCore execution without QuakeCWorld)
    let mut init_instrs = Vec::with_capacity(program.globals.len() + 1);
    for (i, &val) in program.globals.iter().enumerate() {
        init_instrs.push(IIRInstr::new(
            "global_store",
            None,
            vec![Operand::Str(global_sym(i)), Operand::Float(val)],
            "void",
        ));
    }
    init_instrs.push(IIRInstr::new("ret_void", None, vec![], "void"));
    module.add_or_replace(IIRFunction::new(
        "__qc_init_globals",
        vec![],
        "void",
        init_instrs,
    ));

    // 4. Emit __qc_dispatch(fn_id) -> f64 for CALL0..CALL8 dynamic function index dispatch
    let mut disp_instrs = Vec::new();
    let mut em_disp = IirEmitter::new_emitter();
    for (fn_idx, func) in program.functions.iter().enumerate() {
        let cmp_reg = em_disp.fresh_reg();
        let next_lbl = format!("disp_next_{fn_idx}");
        disp_instrs.push(IIRInstr::new(
            "cmp_eq",
            Some(cmp_reg.clone()),
            vec![
                Operand::Var("fn_id".to_string()),
                Operand::Float(fn_idx as f64),
            ],
            "bool",
        ));
        disp_instrs.push(IIRInstr::new(
            "jmp_if_false",
            None,
            vec![Operand::Var(cmp_reg), Operand::Var(next_lbl.clone())],
            "void",
        ));
        let ret_reg = em_disp.fresh_reg();
        disp_instrs.push(IIRInstr::new(
            "call",
            Some(ret_reg.clone()),
            vec![Operand::Var(func.name.clone())],
            "f64",
        ));
        disp_instrs.push(IIRInstr::new(
            "ret",
            None,
            vec![Operand::Var(ret_reg)],
            "f64",
        ));
        disp_instrs.push(IIRInstr::new(
            "label",
            None,
            vec![Operand::Var(next_lbl)],
            "void",
        ));
    }
    disp_instrs.push(IIRInstr::new(
        "trap",
        None,
        vec![Operand::Str("Trap.Bounds".to_string())],
        "void",
    ));
    module.add_or_replace(IIRFunction::new(
        "__qc_dispatch",
        vec![("fn_id".to_string(), "f64".to_string())],
        "f64",
        disp_instrs,
    ));

    // 5. Lift each QuakeC function
    for func in &program.functions {
        let iir_fn = lift_single_function(program, func)?;
        module.add_or_replace(iir_fn);
    }

    let val_errs = module.validate();
    if !val_errs.is_empty() {
        return Err(BspQuakeError::VmExecutionError);
    }

    Ok(module)
}

fn lift_single_function(
    program: &QuakeCProgram,
    func: &QuakeCFunction,
) -> Result<IIRFunction, BspQuakeError> {
    let slice_end = func
        .first_statement
        .checked_add(func.stmt_count)
        .ok_or(BspQuakeError::ArithmeticOverflow)?;
    let stmts = program
        .statements
        .get(func.first_statement..slice_end)
        .ok_or(BspQuakeError::InvalidLumpBounds)?;

    // Collect all local statement indices targeted by branches.
    let mut jump_targets = HashSet::new();
    for (local_ip, st) in stmts.iter().enumerate() {
        match st.op {
            QuakeCOpcode::If | QuakeCOpcode::IfNot => {
                let target = (local_ip as i64) + i64::from(st.b);
                if target < 0 || target >= (stmts.len() as i64) {
                    return Err(BspQuakeError::InvalidJumpTarget);
                }
                jump_targets.insert(target as usize);
            }
            QuakeCOpcode::Goto => {
                let target = (local_ip as i64) + i64::from(st.a);
                if target < 0 || target >= (stmts.len() as i64) {
                    return Err(BspQuakeError::InvalidJumpTarget);
                }
                jump_targets.insert(target as usize);
            }
            _ => {}
        }
    }

    let mut instrs = Vec::new();
    let mut em = IirEmitter::new_emitter();

    // Prologue: copy OFS_PARM{k} -> parm_start + k if distinct
    for k in 0..func.num_parms {
        let src_slot = QC_OFS_PARM0 + k * 3;
        let dst_slot = func.parm_start + k;
        if src_slot != dst_slot {
            let tmp = em.load_global(&mut instrs, src_slot);
            IirEmitter::store_global(&mut instrs, dst_slot, tmp);
        }
    }

    for (local_ip, st) in stmts.iter().enumerate() {
        if jump_targets.contains(&local_ip) {
            let lbl = format!("qc_{}_s{local_ip}", func.name);
            instrs.push(IIRInstr::new(
                "label",
                None,
                vec![Operand::Var(lbl)],
                "void",
            ));
        }

        match st.op {
            QuakeCOpcode::Done => {
                instrs.push(IIRInstr::new("ret", None, vec![Operand::Float(0.0)], "f64"));
            }
            QuakeCOpcode::Return => {
                let ret_reg = if st.a == 0 {
                    let r = em.fresh_reg();
                    instrs.push(IIRInstr::new(
                        "const",
                        Some(r.clone()),
                        vec![Operand::Float(0.0)],
                        "f64",
                    ));
                    r
                } else {
                    em.load_global(&mut instrs, st.a as usize)
                };
                if program.globals.len() > QC_OFS_RETURN {
                    IirEmitter::store_global(&mut instrs, QC_OFS_RETURN, ret_reg.clone());
                }
                instrs.push(IIRInstr::new(
                    "ret",
                    None,
                    vec![Operand::Var(ret_reg)],
                    "f64",
                ));
            }
            QuakeCOpcode::AddF | QuakeCOpcode::SubF | QuakeCOpcode::MulF => {
                let iir_op = match st.op {
                    QuakeCOpcode::AddF => "f64_add",
                    QuakeCOpcode::SubF => "f64_sub",
                    _ => "f64_mul",
                };
                let ra = em.load_global(&mut instrs, st.a as usize);
                let rb = em.load_global(&mut instrs, st.b as usize);
                let rc = em.fresh_reg();
                instrs.push(IIRInstr::new(
                    iir_op,
                    Some(rc.clone()),
                    vec![Operand::Var(ra), Operand::Var(rb)],
                    "f64",
                ));
                IirEmitter::store_global(&mut instrs, st.c as usize, rc);
            }
            QuakeCOpcode::DivF => {
                let ra = em.load_global(&mut instrs, st.a as usize);
                let rb = em.load_global(&mut instrs, st.b as usize);
                let rc = em.fresh_reg();
                instrs.push(IIRInstr::new(
                    "call_builtin",
                    Some(rc.clone()),
                    vec![
                        Operand::Var("qc_div_f".to_string()),
                        Operand::Var(ra),
                        Operand::Var(rb),
                    ],
                    "f64",
                ));
                IirEmitter::store_global(&mut instrs, st.c as usize, rc);
            }
            QuakeCOpcode::AddV | QuakeCOpcode::SubV => {
                let iir_op = if matches!(st.op, QuakeCOpcode::AddV) {
                    "f64_add"
                } else {
                    "f64_sub"
                };
                for comp in 0..3 {
                    let ra = em.load_global(&mut instrs, st.a as usize + comp);
                    let rb = em.load_global(&mut instrs, st.b as usize + comp);
                    let rc = em.fresh_reg();
                    instrs.push(IIRInstr::new(
                        iir_op,
                        Some(rc.clone()),
                        vec![Operand::Var(ra), Operand::Var(rb)],
                        "f64",
                    ));
                    IirEmitter::store_global(&mut instrs, st.c as usize + comp, rc);
                }
            }
            QuakeCOpcode::MulV => {
                let mut products = [String::new(), String::new(), String::new()];
                for (comp, slot) in products.iter_mut().enumerate() {
                    let ra = em.load_global(&mut instrs, st.a as usize + comp);
                    let rb = em.load_global(&mut instrs, st.b as usize + comp);
                    let p = em.fresh_reg();
                    instrs.push(IIRInstr::new(
                        "f64_mul",
                        Some(p.clone()),
                        vec![Operand::Var(ra), Operand::Var(rb)],
                        "f64",
                    ));
                    *slot = p;
                }
                let s01 = em.fresh_reg();
                instrs.push(IIRInstr::new(
                    "f64_add",
                    Some(s01.clone()),
                    vec![
                        Operand::Var(products[0].clone()),
                        Operand::Var(products[1].clone()),
                    ],
                    "f64",
                ));
                let dot = em.fresh_reg();
                instrs.push(IIRInstr::new(
                    "f64_add",
                    Some(dot.clone()),
                    vec![Operand::Var(s01), Operand::Var(products[2].clone())],
                    "f64",
                ));
                IirEmitter::store_global(&mut instrs, st.c as usize, dot);
            }
            QuakeCOpcode::MulFV => {
                let scalar = em.load_global(&mut instrs, st.a as usize);
                for comp in 0..3 {
                    let v = em.load_global(&mut instrs, st.b as usize + comp);
                    let p = em.fresh_reg();
                    instrs.push(IIRInstr::new(
                        "f64_mul",
                        Some(p.clone()),
                        vec![Operand::Var(scalar.clone()), Operand::Var(v)],
                        "f64",
                    ));
                    IirEmitter::store_global(&mut instrs, st.c as usize + comp, p);
                }
            }
            QuakeCOpcode::MulVF => {
                let scalar = em.load_global(&mut instrs, st.b as usize);
                for comp in 0..3 {
                    let v = em.load_global(&mut instrs, st.a as usize + comp);
                    let p = em.fresh_reg();
                    instrs.push(IIRInstr::new(
                        "f64_mul",
                        Some(p.clone()),
                        vec![Operand::Var(v), Operand::Var(scalar.clone())],
                        "f64",
                    ));
                    IirEmitter::store_global(&mut instrs, st.c as usize + comp, p);
                }
            }
            QuakeCOpcode::EqF
            | QuakeCOpcode::NeF
            | QuakeCOpcode::Le
            | QuakeCOpcode::Ge
            | QuakeCOpcode::Lt
            | QuakeCOpcode::Gt => {
                let cmp_op = match st.op {
                    QuakeCOpcode::EqF => "cmp_eq",
                    QuakeCOpcode::NeF => "cmp_ne",
                    QuakeCOpcode::Le => "cmp_le",
                    QuakeCOpcode::Ge => "cmp_ge",
                    QuakeCOpcode::Lt => "cmp_lt",
                    _ => "cmp_gt",
                };
                let ra = em.load_global(&mut instrs, st.a as usize);
                let rb = em.load_global(&mut instrs, st.b as usize);
                let b_reg = em.fresh_reg();
                instrs.push(IIRInstr::new(
                    cmp_op,
                    Some(b_reg.clone()),
                    vec![Operand::Var(ra), Operand::Var(rb)],
                    "bool",
                ));
                let f_reg = em.fresh_reg();
                instrs.push(IIRInstr::new(
                    "call_builtin",
                    Some(f_reg.clone()),
                    vec![
                        Operand::Var("qc_bool_to_f64".to_string()),
                        Operand::Var(b_reg),
                    ],
                    "f64",
                ));
                IirEmitter::store_global(&mut instrs, st.c as usize, f_reg);
            }
            QuakeCOpcode::EqV | QuakeCOpcode::NeV => {
                let builtin = if matches!(st.op, QuakeCOpcode::EqV) {
                    "qc_eq_v"
                } else {
                    "qc_ne_v"
                };
                let mut args = vec![Operand::Var(builtin.to_string())];
                for comp in 0..3 {
                    let r = em.load_global(&mut instrs, st.a as usize + comp);
                    args.push(Operand::Var(r));
                }
                for comp in 0..3 {
                    let r = em.load_global(&mut instrs, st.b as usize + comp);
                    args.push(Operand::Var(r));
                }
                let res = em.fresh_reg();
                instrs.push(IIRInstr::new(
                    "call_builtin",
                    Some(res.clone()),
                    args,
                    "f64",
                ));
                IirEmitter::store_global(&mut instrs, st.c as usize, res);
            }
            QuakeCOpcode::NotF => {
                let ra = em.load_global(&mut instrs, st.a as usize);
                let b_reg = em.fresh_reg();
                instrs.push(IIRInstr::new(
                    "cmp_eq",
                    Some(b_reg.clone()),
                    vec![Operand::Var(ra), Operand::Float(0.0)],
                    "bool",
                ));
                let f_reg = em.fresh_reg();
                instrs.push(IIRInstr::new(
                    "call_builtin",
                    Some(f_reg.clone()),
                    vec![
                        Operand::Var("qc_bool_to_f64".to_string()),
                        Operand::Var(b_reg),
                    ],
                    "f64",
                ));
                IirEmitter::store_global(&mut instrs, st.c as usize, f_reg);
            }
            QuakeCOpcode::NotV => {
                let r0 = em.load_global(&mut instrs, st.a as usize);
                let r1 = em.load_global(&mut instrs, st.a as usize + 1);
                let r2 = em.load_global(&mut instrs, st.a as usize + 2);
                let res = em.fresh_reg();
                instrs.push(IIRInstr::new(
                    "call_builtin",
                    Some(res.clone()),
                    vec![
                        Operand::Var("qc_not_v".to_string()),
                        Operand::Var(r0),
                        Operand::Var(r1),
                        Operand::Var(r2),
                    ],
                    "f64",
                ));
                IirEmitter::store_global(&mut instrs, st.c as usize, res);
            }
            QuakeCOpcode::And | QuakeCOpcode::Or => {
                let builtin = if matches!(st.op, QuakeCOpcode::And) {
                    "qc_and_f"
                } else {
                    "qc_or_f"
                };
                let ra = em.load_global(&mut instrs, st.a as usize);
                let rb = em.load_global(&mut instrs, st.b as usize);
                let res = em.fresh_reg();
                instrs.push(IIRInstr::new(
                    "call_builtin",
                    Some(res.clone()),
                    vec![
                        Operand::Var(builtin.to_string()),
                        Operand::Var(ra),
                        Operand::Var(rb),
                    ],
                    "f64",
                ));
                IirEmitter::store_global(&mut instrs, st.c as usize, res);
            }
            QuakeCOpcode::StoreF | QuakeCOpcode::StoreEnt => {
                let ra = em.load_global(&mut instrs, st.a as usize);
                IirEmitter::store_global(&mut instrs, st.b as usize, ra);
            }
            QuakeCOpcode::StoreV => {
                for comp in 0..3 {
                    let ra = em.load_global(&mut instrs, st.a as usize + comp);
                    IirEmitter::store_global(&mut instrs, st.b as usize + comp, ra);
                }
            }
            QuakeCOpcode::LoadF | QuakeCOpcode::LoadEnt => {
                let r_ent = em.load_global(&mut instrs, st.a as usize);
                let r_fld = em.load_global(&mut instrs, st.b as usize);
                let res = em.fresh_reg();
                instrs.push(IIRInstr::new(
                    "call_builtin",
                    Some(res.clone()),
                    vec![
                        Operand::Var("qc_load_f".to_string()),
                        Operand::Var(r_ent),
                        Operand::Var(r_fld),
                    ],
                    "f64",
                ));
                IirEmitter::store_global(&mut instrs, st.c as usize, res);
            }
            QuakeCOpcode::LoadV => {
                let r_ent = em.load_global(&mut instrs, st.a as usize);
                let r_fld = em.load_global(&mut instrs, st.b as usize);
                for comp in 0..3 {
                    let res = em.fresh_reg();
                    instrs.push(IIRInstr::new(
                        "call_builtin",
                        Some(res.clone()),
                        vec![
                            Operand::Var("qc_load_v".to_string()),
                            Operand::Var(r_ent.clone()),
                            Operand::Var(r_fld.clone()),
                            Operand::Int(comp as i64),
                        ],
                        "f64",
                    ));
                    IirEmitter::store_global(&mut instrs, st.c as usize + comp, res);
                }
            }
            QuakeCOpcode::Address => {
                let r_ent = em.load_global(&mut instrs, st.a as usize);
                let r_fld = em.load_global(&mut instrs, st.b as usize);
                let res = em.fresh_reg();
                instrs.push(IIRInstr::new(
                    "call_builtin",
                    Some(res.clone()),
                    vec![
                        Operand::Var("qc_address".to_string()),
                        Operand::Var(r_ent),
                        Operand::Var(r_fld),
                    ],
                    "f64",
                ));
                IirEmitter::store_global(&mut instrs, st.c as usize, res);
            }
            QuakeCOpcode::StorepF => {
                let r_val = em.load_global(&mut instrs, st.a as usize);
                let r_addr = em.load_global(&mut instrs, st.b as usize);
                instrs.push(IIRInstr::new(
                    "call_builtin",
                    None,
                    vec![
                        Operand::Var("qc_storep_f".to_string()),
                        Operand::Var(r_addr),
                        Operand::Var(r_val),
                    ],
                    "void",
                ));
            }
            QuakeCOpcode::StorepV => {
                let r_x = em.load_global(&mut instrs, st.a as usize);
                let r_y = em.load_global(&mut instrs, st.a as usize + 1);
                let r_z = em.load_global(&mut instrs, st.a as usize + 2);
                let r_addr = em.load_global(&mut instrs, st.b as usize);
                instrs.push(IIRInstr::new(
                    "call_builtin",
                    None,
                    vec![
                        Operand::Var("qc_storep_v".to_string()),
                        Operand::Var(r_addr),
                        Operand::Var(r_x),
                        Operand::Var(r_y),
                        Operand::Var(r_z),
                    ],
                    "void",
                ));
            }
            QuakeCOpcode::If | QuakeCOpcode::IfNot => {
                let cond = em.load_global(&mut instrs, st.a as usize);
                let target = ((local_ip as i64) + i64::from(st.b)) as usize;
                let lbl = format!("qc_{}_s{target}", func.name);
                let jmp_op = if matches!(st.op, QuakeCOpcode::If) {
                    "jmp_if_true"
                } else {
                    "jmp_if_false"
                };
                instrs.push(IIRInstr::new(
                    jmp_op,
                    None,
                    vec![Operand::Var(cond), Operand::Var(lbl)],
                    "void",
                ));
            }
            QuakeCOpcode::Goto => {
                let target = ((local_ip as i64) + i64::from(st.a)) as usize;
                let lbl = format!("qc_{}_s{target}", func.name);
                instrs.push(IIRInstr::new("jmp", None, vec![Operand::Var(lbl)], "void"));
            }
            QuakeCOpcode::Call0
            | QuakeCOpcode::Call1
            | QuakeCOpcode::Call2
            | QuakeCOpcode::Call3
            | QuakeCOpcode::Call4
            | QuakeCOpcode::Call5
            | QuakeCOpcode::Call6
            | QuakeCOpcode::Call7
            | QuakeCOpcode::Call8 => {
                let fn_id_reg = em.load_global(&mut instrs, st.a as usize);
                let ret_reg = em.fresh_reg();
                instrs.push(IIRInstr::new(
                    "call",
                    Some(ret_reg.clone()),
                    vec![
                        Operand::Var("__qc_dispatch".to_string()),
                        Operand::Var(fn_id_reg),
                    ],
                    "f64",
                ));
                if program.globals.len() > QC_OFS_RETURN {
                    IirEmitter::store_global(&mut instrs, QC_OFS_RETURN, ret_reg);
                }
            }
        }
    }

    // Ensure function terminates cleanly even if last statement was not Done/Return.
    instrs.push(IIRInstr::new("ret", None, vec![Operand::Float(0.0)], "f64"));

    Ok(IIRFunction::new(func.name.clone(), vec![], "f64", instrs))
}

// ---------------------------------------------------------------------------
// Sandboxed QuakeCWorld Execution
// ---------------------------------------------------------------------------

struct QcHostState {
    globals: Vec<f64>,
    entities: Vec<QuakeCEntity>,
    entity_fields: usize,
}

fn decode_entity_index(v: f64, entity_count: usize) -> Result<usize, VMError> {
    if !v.is_finite() || v < 0.0 || v >= (entity_count as f64) {
        return Err(VMError::Custom("invalid entity index".to_string()));
    }
    let idx = v.trunc() as usize;
    if idx >= entity_count {
        return Err(VMError::Custom("invalid entity index".to_string()));
    }
    Ok(idx)
}

fn decode_field_offset(v: f64, field_count: usize) -> Result<usize, VMError> {
    if !v.is_finite() || v < 0.0 || v >= (field_count as f64) {
        return Err(VMError::Custom("invalid field offset".to_string()));
    }
    let fld = v.trunc() as usize;
    if fld >= field_count {
        return Err(VMError::Custom("invalid field offset".to_string()));
    }
    Ok(fld)
}

fn decode_packed_address(
    addr: f64,
    entity_count: usize,
    field_count: usize,
) -> Result<(usize, usize), VMError> {
    if !addr.is_finite() || addr < 0.0 {
        return Err(VMError::Custom("invalid entity-field address".to_string()));
    }
    let raw = addr.trunc() as u64;
    let ent = (raw >> 16) as usize;
    let fld = (raw & 0xFFFF) as usize;
    if ent >= entity_count {
        return Err(VMError::Custom("invalid entity index".to_string()));
    }
    if fld >= field_count {
        return Err(VMError::Custom("invalid field offset".to_string()));
    }
    Ok((ent, fld))
}

#[inline]
fn arg_f64(args: &[Value], idx: usize) -> Result<f64, VMError> {
    let val = args
        .get(idx)
        .and_then(|v| v.as_f64().or_else(|| v.as_i64().map(|n| n as f64)))
        .ok_or_else(|| VMError::Custom("expected numeric operand".to_string()))?;
    if !val.is_finite() || val.abs() > MAX_QC_SCALAR {
        return Err(VMError::Custom("non-finite float operand".to_string()));
    }
    Ok(val)
}

fn register_quakec_builtins(vm: &mut VMCore, state: &Arc<Mutex<QcHostState>>) {
    let builtins = vm.builtins_mut();

    let st_get_g = Arc::clone(state);
    builtins.register("qc_host_get_global", move |args| {
        let idx = args
            .first()
            .and_then(|v| v.as_i64())
            .ok_or_else(|| VMError::Custom("global index missing".to_string()))?;
        if idx < 0 {
            return Err(VMError::Custom("negative global index".to_string()));
        }
        let guard = st_get_g
            .lock()
            .map_err(|_| VMError::Custom("state lock poisoned".to_string()))?;
        let val = guard
            .globals
            .get(idx as usize)
            .copied()
            .ok_or_else(|| VMError::Custom("global index out of bounds".to_string()))?;
        Ok(Value::Float(val))
    });

    let st_set_g = Arc::clone(state);
    builtins.register("qc_host_set_global", move |args| {
        let idx = args
            .first()
            .and_then(|v| v.as_i64())
            .ok_or_else(|| VMError::Custom("global index missing".to_string()))?;
        if idx < 0 {
            return Err(VMError::Custom("negative global index".to_string()));
        }
        let val = arg_f64(args, 1)?;
        let mut guard = st_set_g
            .lock()
            .map_err(|_| VMError::Custom("state lock poisoned".to_string()))?;
        let slot = guard
            .globals
            .get_mut(idx as usize)
            .ok_or_else(|| VMError::Custom("global index out of bounds".to_string()))?;
        *slot = val;
        Ok(Value::Null)
    });

    builtins.register("qc_div_f", |args| {
        let a = arg_f64(args, 0)?;
        let b = arg_f64(args, 1)?;
        if b == 0.0 {
            return Err(VMError::DivisionByZero);
        }
        let res = a / b;
        if !res.is_finite() || res.abs() > MAX_QC_SCALAR {
            return Err(VMError::Custom("non-finite division result".to_string()));
        }
        Ok(Value::Float(res))
    });

    builtins.register("qc_bool_to_f64", |args| {
        let cond = args.first().map(|v| v.is_truthy()).unwrap_or(false);
        Ok(Value::Float(if cond { 1.0 } else { 0.0 }))
    });

    builtins.register("qc_not_v", |args| {
        let x = arg_f64(args, 0)?;
        let y = arg_f64(args, 1)?;
        let z = arg_f64(args, 2)?;
        Ok(Value::Float(if x == 0.0 && y == 0.0 && z == 0.0 {
            1.0
        } else {
            0.0
        }))
    });

    builtins.register("qc_eq_v", |args| {
        let ax = arg_f64(args, 0)?;
        let ay = arg_f64(args, 1)?;
        let az = arg_f64(args, 2)?;
        let bx = arg_f64(args, 3)?;
        let by = arg_f64(args, 4)?;
        let bz = arg_f64(args, 5)?;
        Ok(Value::Float(if ax == bx && ay == by && az == bz {
            1.0
        } else {
            0.0
        }))
    });

    builtins.register("qc_ne_v", |args| {
        let ax = arg_f64(args, 0)?;
        let ay = arg_f64(args, 1)?;
        let az = arg_f64(args, 2)?;
        let bx = arg_f64(args, 3)?;
        let by = arg_f64(args, 4)?;
        let bz = arg_f64(args, 5)?;
        Ok(Value::Float(if ax != bx || ay != by || az != bz {
            1.0
        } else {
            0.0
        }))
    });

    builtins.register("qc_and_f", |args| {
        let a = arg_f64(args, 0)?;
        let b = arg_f64(args, 1)?;
        Ok(Value::Float(if a != 0.0 && b != 0.0 { 1.0 } else { 0.0 }))
    });

    builtins.register("qc_or_f", |args| {
        let a = arg_f64(args, 0)?;
        let b = arg_f64(args, 1)?;
        Ok(Value::Float(if a != 0.0 || b != 0.0 { 1.0 } else { 0.0 }))
    });

    let st_lf = Arc::clone(state);
    builtins.register("qc_load_f", move |args| {
        let ent_f = arg_f64(args, 0)?;
        let fld_f = arg_f64(args, 1)?;
        let guard = st_lf
            .lock()
            .map_err(|_| VMError::Custom("state lock poisoned".to_string()))?;
        let ent = decode_entity_index(ent_f, guard.entities.len())?;
        let fld = decode_field_offset(fld_f, guard.entity_fields)?;
        let val = guard.entities[ent].fields[fld];
        Ok(Value::Float(val))
    });

    let st_lv = Arc::clone(state);
    builtins.register("qc_load_v", move |args| {
        let ent_f = arg_f64(args, 0)?;
        let fld_f = arg_f64(args, 1)?;
        let comp = args
            .get(2)
            .and_then(|v| v.as_i64())
            .ok_or_else(|| VMError::Custom("missing component".to_string()))?;
        if !(0..=2).contains(&comp) {
            return Err(VMError::Custom("invalid field offset".to_string()));
        }
        let guard = st_lv
            .lock()
            .map_err(|_| VMError::Custom("state lock poisoned".to_string()))?;
        let ent = decode_entity_index(ent_f, guard.entities.len())?;
        let base_fld = decode_field_offset(fld_f, guard.entity_fields)?;
        let end = base_fld
            .checked_add(3)
            .ok_or_else(|| VMError::Custom("invalid field offset".to_string()))?;
        if end > guard.entity_fields {
            return Err(VMError::Custom("invalid field offset".to_string()));
        }
        Ok(Value::Float(
            guard.entities[ent].fields[base_fld + comp as usize],
        ))
    });

    let st_addr = Arc::clone(state);
    builtins.register("qc_address", move |args| {
        let ent_f = arg_f64(args, 0)?;
        let fld_f = arg_f64(args, 1)?;
        let guard = st_addr
            .lock()
            .map_err(|_| VMError::Custom("state lock poisoned".to_string()))?;
        let ent = decode_entity_index(ent_f, guard.entities.len())?;
        let fld = decode_field_offset(fld_f, guard.entity_fields)?;
        let packed = ((ent as u64) << 16) | (fld as u64);
        Ok(Value::Float(packed as f64))
    });

    let st_spf = Arc::clone(state);
    builtins.register("qc_storep_f", move |args| {
        let addr_f = arg_f64(args, 0)?;
        let val = arg_f64(args, 1)?;
        let mut guard = st_spf
            .lock()
            .map_err(|_| VMError::Custom("state lock poisoned".to_string()))?;
        let (ent, fld) = decode_packed_address(addr_f, guard.entities.len(), guard.entity_fields)?;
        guard.entities[ent].fields[fld] = val;
        Ok(Value::Null)
    });

    let st_spv = Arc::clone(state);
    builtins.register("qc_storep_v", move |args| {
        let addr_f = arg_f64(args, 0)?;
        let x = arg_f64(args, 1)?;
        let y = arg_f64(args, 2)?;
        let z = arg_f64(args, 3)?;
        let mut guard = st_spv
            .lock()
            .map_err(|_| VMError::Custom("state lock poisoned".to_string()))?;
        let (ent, fld) = decode_packed_address(addr_f, guard.entities.len(), guard.entity_fields)?;
        let end = fld
            .checked_add(3)
            .ok_or_else(|| VMError::Custom("invalid field offset".to_string()))?;
        if end > guard.entity_fields {
            return Err(VMError::Custom("invalid field offset".to_string()));
        }
        guard.entities[ent].fields[fld] = x;
        guard.entities[ent].fields[fld + 1] = y;
        guard.entities[ent].fields[fld + 2] = z;
        Ok(Value::Null)
    });
}

fn map_vm_error(err: VMError) -> BspQuakeError {
    let msg = err.to_string();
    if msg.contains("execution step limit") {
        BspQuakeError::StepBudgetExceeded
    } else if msg.contains("non-finite") {
        BspQuakeError::NonFiniteInput
    } else if msg.contains("invalid entity index") {
        BspQuakeError::InvalidEntityIndex
    } else if msg.contains("invalid field offset") {
        BspQuakeError::InvalidFieldOffset
    } else {
        BspQuakeError::VmExecutionError
    }
}

impl QuakeCWorld {
    /// Construct a sandboxed [`QuakeCWorld`] from a `QCP6` v6 `progs.dat` byte buffer.
    pub fn world_from_progs(
        bytes: &[u8],
        module_name: &str,
        entity_count: usize,
    ) -> Result<Self, BspQuakeError> {
        if entity_count > MAX_QC_ENTITIES {
            return Err(BspQuakeError::EntityLimitExceeded);
        }
        let program = parse_quakec_impl(bytes)?;
        let actual_entities = entity_count.max(program.initial_entities);
        if actual_entities > MAX_QC_ENTITIES {
            return Err(BspQuakeError::EntityLimitExceeded);
        }
        let module = lift_program_to_iir_impl(&program, module_name)?;
        let globals = program.globals.clone();
        let entities = vec![
            QuakeCEntity {
                fields: vec![0.0; program.entity_fields]
            };
            actual_entities
        ];
        Ok(Self {
            program,
            module,
            globals,
            entities,
        })
    }

    /// Number of active entities in the world.
    #[inline]
    pub fn world_entity_count(&self) -> usize {
        self.entities.len()
    }

    /// Number of scalar `f64` fields per entity.
    #[inline]
    pub fn world_entity_fields(&self) -> usize {
        self.program.entity_fields
    }

    /// Number of scalar global slots.
    #[inline]
    pub fn world_global_count(&self) -> usize {
        self.globals.len()
    }

    /// Read-only reference to the lifted `InterpreterIR` module.
    #[inline]
    pub fn world_iir_module(&self) -> &IIRModule {
        &self.module
    }

    /// Read a field from entity `entity_idx` at `field_offset`.
    pub fn world_get_entity_field(
        &self,
        entity_idx: usize,
        field_offset: usize,
    ) -> Result<f64, BspQuakeError> {
        let ent = self
            .entities
            .get(entity_idx)
            .ok_or(BspQuakeError::InvalidEntityIndex)?;
        ent.fields
            .get(field_offset)
            .copied()
            .ok_or(BspQuakeError::InvalidFieldOffset)
    }

    /// Write a validated finite `f64` value to entity `entity_idx` at `field_offset`.
    pub fn world_set_entity_field(
        &mut self,
        entity_idx: usize,
        field_offset: usize,
        value: f64,
    ) -> Result<(), BspQuakeError> {
        let checked = qc_check_finite(value)?;
        let ent = self
            .entities
            .get_mut(entity_idx)
            .ok_or(BspQuakeError::InvalidEntityIndex)?;
        let slot = ent
            .fields
            .get_mut(field_offset)
            .ok_or(BspQuakeError::InvalidFieldOffset)?;
        *slot = checked;
        Ok(())
    }

    /// Read a scalar global slot.
    pub fn world_get_global(&self, global_idx: usize) -> Result<f64, BspQuakeError> {
        self.globals
            .get(global_idx)
            .copied()
            .ok_or(BspQuakeError::IndexOutOfBounds)
    }

    /// Write a validated finite `f64` value to a scalar global slot.
    pub fn world_set_global(&mut self, global_idx: usize, value: f64) -> Result<(), BspQuakeError> {
        let checked = qc_check_finite(value)?;
        let slot = self
            .globals
            .get_mut(global_idx)
            .ok_or(BspQuakeError::IndexOutOfBounds)?;
        *slot = checked;
        Ok(())
    }

    /// Execute lifted function `fn_name` for `entity_idx` on `vm_core::VMCore` under a strict
    /// `step_budget` (`1..=MAX_VM_STEPS`).
    ///
    /// **Atomic rollback**: if execution exceeds `step_budget`, divides by zero, indexes out of
    /// bounds, or produces any non-finite float, all entity fields and globals remain completely
    /// unchanged.
    pub fn tick_entity_fn(
        &mut self,
        entity_idx: usize,
        fn_name: &str,
        step_budget: u64,
    ) -> Result<QuakeCTickOutcome, BspQuakeError> {
        if entity_idx >= self.entities.len() {
            return Err(BspQuakeError::InvalidEntityIndex);
        }
        if step_budget == 0 || step_budget > MAX_VM_STEPS {
            return Err(BspQuakeError::StepBudgetExceeded);
        }
        if fn_name.starts_with("__qc_") || self.module.get_function(fn_name).is_none() {
            return Err(BspQuakeError::VmExecutionError);
        }

        // Validate all current state upfront (CWE-20)
        for &g in &self.globals {
            qc_check_finite(g)?;
        }
        for ent in &self.entities {
            for &f in &ent.fields {
                qc_check_finite(f)?;
            }
        }

        let mut staging_globals = self.globals.clone();
        if staging_globals.len() > QC_OFS_SELF {
            staging_globals[QC_OFS_SELF] = entity_idx as f64;
        }

        let host_state = Arc::new(Mutex::new(QcHostState {
            globals: staging_globals,
            entities: self.entities.clone(),
            entity_fields: self.program.entity_fields,
        }));

        let mut vm = VMCore::new();
        vm.profiler_enabled = false;
        register_quakec_builtins(&mut vm, &host_state);

        let mut mod_clone = self.module.clone();

        // Sync globals into VMCore before counting step_budget
        vm.execute(&mut mod_clone, "__qc_load_state", &[])
            .map_err(map_vm_error)?;

        // Enforce strict step budget on the QuakeC function execution itself
        vm.max_instructions = Some(step_budget);
        let instrs_before = vm.metrics_instrs();
        let exec_res = vm
            .execute(&mut mod_clone, fn_name, &[])
            .map_err(map_vm_error)?;
        let steps_executed = vm.metrics_instrs().saturating_sub(instrs_before);

        // Flush updated VM globals back to staging snapshot
        vm.max_instructions = None;
        vm.execute(&mut mod_clone, "__qc_save_state", &[])
            .map_err(map_vm_error)?;

        let return_value = match exec_res {
            Some(Value::Float(f)) => qc_check_finite(f)?,
            Some(Value::Int(i)) => qc_check_finite(i as f64)?,
            Some(Value::Bool(b)) => {
                if b {
                    1.0
                } else {
                    0.0
                }
            }
            None | Some(Value::Null) => 0.0,
            _ => return Err(BspQuakeError::VmExecutionError),
        };

        // Validate every staged global and entity field before committing
        let final_state = host_state
            .lock()
            .map_err(|_| BspQuakeError::VmExecutionError)?;
        for &g in &final_state.globals {
            qc_check_finite(g)?;
        }
        for ent in &final_state.entities {
            for &f in &ent.fields {
                qc_check_finite(f)?;
            }
        }

        self.globals = final_state.globals.clone();
        self.entities = final_state.entities.clone();

        Ok(QuakeCTickOutcome {
            return_value,
            steps_executed,
        })
    }
}

// ---------------------------------------------------------------------------
// Deterministic Binary Encoder Helper (For Tests & Tooling)
// ---------------------------------------------------------------------------

/// Input QuakeC function descriptor for [`encode_quakec_to_bytes`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawQuakeCFunction<'a> {
    /// Function symbol name.
    pub name: &'a str,
    /// First statement index.
    pub first_statement: i32,
    /// Number of statements in this function.
    pub stmt_count: u32,
    /// First global parameter slot.
    pub parm_start: u32,
    /// Local global count.
    pub locals: u32,
    /// Parameter count (`0..=8`).
    pub num_parms: u32,
}

/// Input QuakeC statement for [`encode_quakec_to_bytes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawQuakeCStatement {
    /// Raw numeric opcode (`QuakeCOpcode as u16`).
    pub op: u16,
    /// Operand A.
    pub a: i16,
    /// Operand B.
    pub b: i16,
    /// Operand C.
    pub c: i16,
}

/// Encode structured QuakeC lumps into a canonical `QCP6` v6 `progs.dat` byte buffer.
pub fn encode_quakec_to_bytes(
    entity_fields: u32,
    initial_entities: u32,
    statements: &[RawQuakeCStatement],
    functions: &[RawQuakeCFunction<'_>],
    globals: &[f32],
) -> Vec<u8> {
    let mut strings = Vec::new();
    strings.push(0u8); // offset 0 = empty NUL string

    let mut l_funcs = Vec::with_capacity(functions.len() * QC_FUNCTION_STRIDE);
    for f in functions {
        let name_ofs = strings.len() as u32;
        strings.extend_from_slice(f.name.as_bytes());
        strings.push(0u8);

        l_funcs.extend_from_slice(&f.first_statement.to_le_bytes());
        l_funcs.extend_from_slice(&f.parm_start.to_le_bytes());
        l_funcs.extend_from_slice(&f.locals.to_le_bytes());
        l_funcs.extend_from_slice(&name_ofs.to_le_bytes());
        l_funcs.extend_from_slice(&f.num_parms.to_le_bytes());
        l_funcs.extend_from_slice(&f.stmt_count.to_le_bytes());
    }

    let mut l_stmts = Vec::with_capacity(statements.len() * QC_STATEMENT_STRIDE);
    for s in statements {
        l_stmts.extend_from_slice(&s.op.to_le_bytes());
        l_stmts.extend_from_slice(&s.a.to_le_bytes());
        l_stmts.extend_from_slice(&s.b.to_le_bytes());
        l_stmts.extend_from_slice(&s.c.to_le_bytes());
    }

    let mut l_globals = Vec::with_capacity(globals.len() * QC_GLOBAL_STRIDE);
    for &g in globals {
        l_globals.extend_from_slice(&g.to_le_bytes());
    }

    let ofs_statements = QC_HEADER_BYTES as u32;
    let ofs_functions = ofs_statements.saturating_add(l_stmts.len() as u32);
    let ofs_strings = ofs_functions.saturating_add(l_funcs.len() as u32);
    let ofs_globals = ofs_strings.saturating_add(strings.len() as u32);

    let total = QC_HEADER_BYTES + l_stmts.len() + l_funcs.len() + strings.len() + l_globals.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&QC_MAGIC);
    out.extend_from_slice(&QC_VERSION.to_le_bytes());
    out.extend_from_slice(&entity_fields.to_le_bytes());
    out.extend_from_slice(&ofs_statements.to_le_bytes());
    out.extend_from_slice(&(statements.len() as u32).to_le_bytes());
    out.extend_from_slice(&ofs_functions.to_le_bytes());
    out.extend_from_slice(&(functions.len() as u32).to_le_bytes());
    out.extend_from_slice(&ofs_strings.to_le_bytes());
    out.extend_from_slice(&(strings.len() as u32).to_le_bytes());
    out.extend_from_slice(&ofs_globals.to_le_bytes());
    out.extend_from_slice(&(globals.len() as u32).to_le_bytes());
    out.extend_from_slice(&initial_entities.to_le_bytes());

    out.extend_from_slice(&l_stmts);
    out.extend_from_slice(&l_funcs);
    out.extend_from_slice(&strings);
    out.extend_from_slice(&l_globals);
    out
}
