//! # `intel4004-backend` — Intel 4004 backend for jit-core / aot-core.
//!
//! Lowers a `Vec<CIRInstr>` into Intel 4004 machine code via
//! [`intel4004_encoder`].  Mirror of `ge225-backend` /
//! `aarch64-backend` in shape and intent.
//!
//! ## Scope (v0.3.0)
//!
//! Same op set the deprecated `iir-to-intel4004` v0.3.0 covered,
//! but consuming **monomorphised CIR** (`const_i64`, `ret_i64`,
//! …) instead of dynamically-typed IIR.
//!
//! | Family | CIR mnemonics | Lowering |
//! |--------|---------------|----------|
//! | Constants | `const_i8` … `const_i64`, `const_u8` … `const_u64`, `const_bool` | `(XCH r_evict)?` + `LDM n` |
//! | Move | `mov_*` | `(XCH r_evict_src)?` + `LD r_src` + `XCH r_dest` |
//! | Nib `u4` addition | `add_u4` | `LD r_lhs; CLC; ADD r_rhs` |
//! | Globals | `global_store`, `global_load` | module slot → DCL/FIM/SRC + WRM/RDM or WR0..3/RD0..3 |
//! | Returns | `ret_*`, `ret_void` | `(LD r_var)?` + `JUN 0x000` (halt loop) |
//! | Ports (NIB00 N18) | `io_out port, value`, `io_in port -> dest` | `SRC` + `WRR` / `WMP` / `RDR` |
//! | Anything else, including other arithmetic | — | returns `None` (graceful AOT/JIT fallback) |
//!
//! ## Port functions
//!
//! A function that uses `io_in` / `io_out` differs from the others in three
//! ways, all of which would otherwise be visible on the pins:
//!
//! 1. **It halts in place.**  The return is a `JUN` to its own address.  The
//!    ordinary `JUN 0x000` restarts the program, which would repeat every port
//!    write; so the caller says where the function will sit
//!    ([`compile_with_global_slots`]'s `origin`; [`compile`] assumes 0, and the
//!    `Backend` trait methods decline port functions).
//! 2. **It frees dead registers.**  The code is straight-line, so a value's
//!    last use is known; its register is reused.  Without this an unrolled
//!    blink or counter runs out of registers after a dozen steps.
//! 3. **It never clobbers a live accumulator value**: every sequence that
//!    loads ACC spills its live owner to a register first.
//!
//! Port numbers 0 to 15 are ROM ports and 16 to 19 RAM output ports 0 to 3:
//!
//! ```text
//! io_out p, v   (p < 16)   FIM P0,p<<4 ; SRC P0 ; (LD Rv)? ; WRR
//! io_in  p                 FIM P0,p<<4 ; SRC P0 ; RDR
//! io_out 16+c, v           LDM 0 ; DCL ; FIM P0,c<<6 ; SRC P0 ; LD Rv ; WMP
//! ```
//!
//! ## Why is `Backend::run` not implemented?
//!
//! Per the migration spec, the historical-arch backends are
//! **emit-only**.  Bytes go to a downstream simulator
//! (`intel4004-simulator`), the in-tree `intel-4004-assembler`
//! for round-trip, or an EPROM burner for a 4004 dev board.
//! `Backend::run` panics with a clear message.

use intel4004_encoder::{
    encode_add, encode_clc, encode_dcl, encode_fim, encode_jun, encode_ld, encode_ldm,
    encode_rd_status, encode_rdm, encode_rdr, encode_src, encode_wmp, encode_wr_status, encode_wrm,
    encode_wrr, encode_xch, HALT_LOOP,
};
use jit_core::backend::{Backend, FunctionContext};
use jit_core::cir::{CIRInstr, CIROperand};
use std::collections::HashMap;
use std::fmt;
use vm_core::value::Value;

// ===========================================================================
// Public types
// ===========================================================================

#[derive(Debug, Default, Clone, Copy)]
pub struct Intel4004Backend;

impl Intel4004Backend {
    pub fn new() -> Self {
        Intel4004Backend
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendError {
    UnsupportedOp(String),
    InvalidOperand(String),
    UndefinedVariable(String),
    ImmediateOutOfRange(i64),
    OutOfRegisters(String),
    OutOfRam(String),
    /// A port number the 4004 lowering cannot address (NIB00 N18).
    PortOutOfRange(i64),
    /// A port program too long for the 12-bit ROM address of its halt loop.
    OutOfRom(usize),
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedOp(op) => write!(f, "intel4004-backend: unsupported op {op:?}"),
            Self::InvalidOperand(d) => write!(f, "intel4004-backend: invalid operand: {d}"),
            Self::UndefinedVariable(n) => {
                write!(f, "intel4004-backend: undefined variable {n:?}")
            }
            Self::ImmediateOutOfRange(n) => write!(
                f,
                "intel4004-backend: const {n} exceeds 4-bit nibble range [-8, 15]"
            ),
            Self::OutOfRegisters(n) => write!(
                f,
                "intel4004-backend: out of registers (r0/r1 are reserved for RAM addressing) while binding {n:?}"
            ),
            Self::OutOfRam(n) => write!(
                f,
                "intel4004-backend: global {n:?} exceeds the 320-nibble RAM capacity"
            ),
            Self::PortOutOfRange(p) => write!(
                f,
                "intel4004-backend: port {p} does not exist (ROM ports are 0..=15; \
                 RAM output ports are 16..=19 for writes only)"
            ),
            Self::OutOfRom(n) => write!(
                f,
                "intel4004-backend: the halt loop at byte {n} is beyond the 4096-byte ROM"
            ),
        }
    }
}

impl std::error::Error for BackendError {}

// ===========================================================================
// Public compile() — single-function emit
// ===========================================================================

///
/// The result is taken to be the whole image, loaded at ROM address 0.  That
/// matters only for a port function, whose halt is a jump to its own address;
/// use [`compile_with_global_slots`] to place a function anywhere else.
pub fn compile(_ctx: &FunctionContext<'_>, cir: &[CIRInstr]) -> Result<Vec<u8>, BackendError> {
    let slots = collect_global_slots(cir)?;
    compile_single_function(cir, &slots, 0)
}

/// Compile with a module-wide global-slot map.  The AOT driver uses this entry
/// point so every function addresses a given global through the same 4004 RAM
/// character even when functions mention globals in different orders.
///
/// `origin` is the ROM address at which the caller will place the first byte
/// (the length of the image so far, when functions are concatenated).  A port
/// function halts with a `JUN` to its own address, so a wrong origin would send
/// it into other code.  Other functions do not depend on it.  A halt that would
/// fall outside the ROM is [`BackendError::OutOfRom`].
pub fn compile_with_global_slots(
    _ctx: &FunctionContext<'_>,
    cir: &[CIRInstr],
    global_slots: &HashMap<String, usize>,
    origin: usize,
) -> Result<Vec<u8>, BackendError> {
    compile_single_function(cir, global_slots, origin)
}

// ===========================================================================
// Internals
// ===========================================================================

const ACC_MARKER: u8 = 16;
const GP_REGISTER_COUNT: usize = intel4004_encoder::GP_REGISTER_COUNT;

const RAM_ADDRESS_PAIR: u8 = 0;
const FIRST_VALUE_REGISTER: usize = 2;
const RAM_MAIN_CHARACTER_COUNT: usize = 4 * 4 * 16;
const RAM_STATUS_CHARACTER_COUNT: usize = 4 * 4 * 4;
const RAM_NIBBLE_COUNT: usize = RAM_MAIN_CHARACTER_COUNT + RAM_STATUS_CHARACTER_COUNT;

fn compile_single_function(
    cir: &[CIRInstr],
    global_slots: &HashMap<String, usize>,
    origin: usize,
) -> Result<Vec<u8>, BackendError> {
    if cir.is_empty() {
        return Ok(HALT_LOOP.to_vec());
    }

    let mut bytes = Vec::new();
    let mut env: HashMap<String, u8> = HashMap::new();
    // NIB00 N18: see "Port functions" in the module docs.
    let ports = cir.iter().any(is_port_instr);
    let last_use = if ports {
        last_uses(cir)
    } else {
        HashMap::new()
    };
    let mut free: Vec<u8> = Vec::new();

    // Preserve the original 16-register allocator for functions without RAM
    // or port traffic.  A function that addresses globals or ports reserves P0
    // (r0/r1) for FIM/SRC and allocates ordinary values from r2 upward.
    let mut next_reg: usize = if global_slots.is_empty() && !ports {
        0
    } else {
        FIRST_VALUE_REGISTER
    };
    let mut acc_owner: Option<String> = None;

    for (index, instr) in cir.iter().enumerate() {
        let op = instr.op.as_str();

        if ports {
            // Before this instruction, forget the values nobody reads again.
            release_dead(&last_use, index, &mut env, &mut acc_owner, &mut free);
            // Port functions have their own forms of the instructions that
            // would otherwise lose a live accumulator value or a register.
            if lower_port_function_instr(
                instr,
                &mut bytes,
                &mut env,
                &mut acc_owner,
                &mut next_reg,
                &mut free,
            )? {
                continue;
            }
        }

        // ── ret_void: JUN 0x000 ──────────────────────────────────────
        if op == "ret_void" {
            push_halt(&mut bytes, ports, origin)?;
            continue;
        }

        // ── ret_<ty>: (LD r_var)? + JUN 0x000 ────────────────────────
        if op.strip_prefix("ret_").is_some() {
            let src_name = parse_var_src(instr, 0, op)?;
            let loc = *env
                .get(&src_name)
                .ok_or_else(|| BackendError::UndefinedVariable(src_name.clone()))?;
            if loc != ACC_MARKER {
                bytes.push(encode_ld(loc));
            }
            push_halt(&mut bytes, ports, origin)?;
            continue;
        }

        // ── const_<ty> dest, lit ─────────────────────────────────────
        if op.strip_prefix("const_").is_some() {
            let dest = require_dest(instr, op)?;
            let nibble = encode_immediate_nibble(instr.srcs.first())?;
            if ports {
                // The old value of `dest` is being replaced: free it, unspilled.
                unbind(dest, &mut env, &mut acc_owner, &mut free);
            }
            evict_acc(
                &mut bytes,
                &mut env,
                &mut acc_owner,
                &mut next_reg,
                &mut free,
            )?;
            bytes.push(encode_ldm(nibble));
            env.insert(dest.to_string(), ACC_MARKER);
            acc_owner = Some(dest.to_string());
            continue;
        }

        // ── mov_<ty> dest, src ───────────────────────────────────────
        if op.strip_prefix("mov_").is_some() {
            let dest = require_dest(instr, op)?;
            let src_name = parse_var_src(instr, 0, op)?;
            if !env.contains_key(&src_name) {
                return Err(BackendError::UndefinedVariable(src_name));
            }
            if matches!(env.get(&src_name), Some(&ACC_MARKER)) {
                evict_acc(
                    &mut bytes,
                    &mut env,
                    &mut acc_owner,
                    &mut next_reg,
                    &mut free,
                )?;
            }
            let src_reg = env[&src_name];
            bytes.push(encode_ld(src_reg));
            let r_dest = alloc_register(&mut next_reg, &mut free, dest)?;
            bytes.push(encode_xch(r_dest));
            env.insert(dest.to_string(), r_dest);
            acc_owner = None;
            continue;
        }

        // ── add_u4: clear carry, then add one nibble register ────────
        //
        // The 4004 ADD instruction includes the carry flag as an input. Nib's
        // `u4` addition is ordinary modulo-16 addition, so clear carry for
        // every operation; otherwise an earlier overflowing add would leak
        // into the next sum. The result remains in ACC, just like a const or
        // global load, and is spilled only when a later instruction needs it.
        if op == "add_u4" {
            let dest = require_dest(instr, op)?;
            let lhs = parse_var_src(instr, 0, op)?;
            let rhs = parse_var_src(instr, 1, op)?;

            if !env.contains_key(&lhs) {
                return Err(BackendError::UndefinedVariable(lhs));
            }
            if !env.contains_key(&rhs) {
                return Err(BackendError::UndefinedVariable(rhs));
            }

            evict_acc(
                &mut bytes,
                &mut env,
                &mut acc_owner,
                &mut next_reg,
                &mut free,
            )?;
            // The operands may have been released just above if this is
            // their last use; `release_dead` runs before an instruction, so
            // both are still bound here.
            let lhs_reg = env[&lhs];
            let rhs_reg = env[&rhs];
            if lhs_reg == ACC_MARKER || rhs_reg == ACC_MARKER {
                return Err(BackendError::InvalidOperand(
                    "add_u4 operand remained in the accumulator after eviction".into(),
                ));
            }
            bytes.push(encode_ld(lhs_reg));
            bytes.push(encode_clc());
            bytes.push(encode_add(rhs_reg));
            if ports {
                // Only now: `dest` may also be an operand (`x = x + y`).
                unbind(dest, &mut env, &mut acc_owner, &mut free);
            }
            env.insert(dest.to_string(), ACC_MARKER);
            acc_owner = Some(dest.to_string());
            continue;
        }

        // ── global_store_<ty> name, value ────────────────────────────
        if op == "global_store" || op.starts_with("global_store_") {
            let name = parse_var_src(instr, 0, op)?;
            let value = parse_var_src(instr, 1, op)?;
            if !env.contains_key(&value) {
                return Err(BackendError::UndefinedVariable(value));
            }
            if matches!(env.get(&value), Some(&ACC_MARKER)) {
                evict_acc(
                    &mut bytes,
                    &mut env,
                    &mut acc_owner,
                    &mut next_reg,
                    &mut free,
                )?;
            }
            let value_reg = env[&value];
            let slot = global_slot(global_slots, &name)?;
            if ports {
                // RAM selection loads ACC: keep a live value.
                evict_acc(
                    &mut bytes,
                    &mut env,
                    &mut acc_owner,
                    &mut next_reg,
                    &mut free,
                )?;
            }
            let address = emit_ram_select(&mut bytes, slot);
            bytes.push(encode_ld(value_reg));
            bytes.push(match address {
                RamAddress::Main => encode_wrm(),
                RamAddress::Status(index) => encode_wr_status(index),
            });
            acc_owner = None;
            continue;
        }

        // ── global_load_<ty> name -> dest ─────────────────────────────
        if op == "global_load" || op.starts_with("global_load_") {
            let name = parse_var_src(instr, 0, op)?;
            let dest = require_dest(instr, op)?;
            let slot = global_slot(global_slots, &name)?;
            if ports {
                unbind(dest, &mut env, &mut acc_owner, &mut free);
            }
            evict_acc(
                &mut bytes,
                &mut env,
                &mut acc_owner,
                &mut next_reg,
                &mut free,
            )?;
            let address = emit_ram_select(&mut bytes, slot);
            bytes.push(match address {
                RamAddress::Main => encode_rdm(),
                RamAddress::Status(index) => encode_rd_status(index),
            });
            env.insert(dest.to_string(), ACC_MARKER);
            acc_owner = Some(dest.to_string());
            continue;
        }

        return Err(BackendError::UnsupportedOp(op.to_string()));
    }

    if bytes.is_empty() {
        bytes.extend_from_slice(&HALT_LOOP);
    }
    Ok(bytes)
}

fn collect_global_slots(cir: &[CIRInstr]) -> Result<HashMap<String, usize>, BackendError> {
    let mut slots = HashMap::new();
    for instr in cir {
        if instr.op == "global_load"
            || instr.op == "global_store"
            || instr.op.starts_with("global_load_")
            || instr.op.starts_with("global_store_")
        {
            let name = parse_var_src(instr, 0, &instr.op)?;
            let next = slots.len();
            if next >= RAM_NIBBLE_COUNT {
                return Err(BackendError::OutOfRam(name));
            }
            slots.entry(name).or_insert(next);
        }
    }
    Ok(slots)
}

fn global_slot(slots: &HashMap<String, usize>, name: &str) -> Result<usize, BackendError> {
    let slot = slots
        .get(name)
        .copied()
        .ok_or_else(|| BackendError::InvalidOperand(format!("unknown global {name:?}")))?;
    if slot >= RAM_NIBBLE_COUNT {
        return Err(BackendError::OutOfRam(name.to_string()));
    }
    Ok(slot)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RamAddress {
    Main,
    Status(u8),
}

fn emit_ram_select(bytes: &mut Vec<u8>, slot: usize) -> RamAddress {
    let (bank, register, character, address) = if slot < RAM_MAIN_CHARACTER_COUNT {
        let bank = (slot / 64) as u8;
        let within_bank = slot % 64;
        (
            bank,
            (within_bank / 16) as u8,
            (within_bank % 16) as u8,
            RamAddress::Main,
        )
    } else {
        let status_slot = slot - RAM_MAIN_CHARACTER_COUNT;
        (
            (status_slot / 16) as u8,
            ((status_slot % 16) / 4) as u8,
            0,
            RamAddress::Status((status_slot % 4) as u8),
        )
    };
    bytes.push(encode_ldm(bank));
    bytes.push(encode_dcl());
    bytes.extend_from_slice(&encode_fim(RAM_ADDRESS_PAIR, (register << 4) | character));
    bytes.push(encode_src(RAM_ADDRESS_PAIR));
    address
}

// ===========================================================================
// Helpers
// ===========================================================================

fn require_dest<'a>(instr: &'a CIRInstr, op: &str) -> Result<&'a str, BackendError> {
    instr
        .dest
        .as_deref()
        .ok_or_else(|| BackendError::InvalidOperand(format!("{op} requires a dest")))
}

fn parse_var_src(instr: &CIRInstr, idx: usize, op: &str) -> Result<String, BackendError> {
    match instr.srcs.get(idx) {
        Some(CIROperand::Var(s)) => Ok(s.clone()),
        _ => Err(BackendError::InvalidOperand(format!(
            "{op} srcs[{idx}] must be Var"
        ))),
    }
}

fn evict_acc(
    bytes: &mut Vec<u8>,
    env: &mut HashMap<String, u8>,
    acc_owner: &mut Option<String>,
    next_reg: &mut usize,
    free: &mut Vec<u8>,
) -> Result<(), BackendError> {
    if let Some(name) = acc_owner.take() {
        let r = alloc_register(next_reg, free, &name)?;
        bytes.push(encode_xch(r));
        env.insert(name, r);
    }
    Ok(())
}

/// A free register: a released one first, else the next never used.  The free
/// list is only ever filled in port functions, so other functions allocate
/// exactly as before.
fn alloc_register(
    next_reg: &mut usize,
    free: &mut Vec<u8>,
    dest: &str,
) -> Result<u8, BackendError> {
    if let Some(r) = free.pop() {
        return Ok(r);
    }
    if *next_reg >= GP_REGISTER_COUNT {
        return Err(BackendError::OutOfRegisters(dest.to_string()));
    }
    let r = *next_reg as u8;
    *next_reg += 1;
    Ok(r)
}

// ===========================================================================
// Port functions (NIB00 N18)
// ===========================================================================

/// IIR port numbers 16..=19 are RAM output ports 0..=3.
const RAM_PORT_BASE: i64 = 16;

/// `io_in`, or the port form of `io_out` (`port, value`).  The one-operand
/// `io_out` is a `print`, which the 4004 does not have: it stays an
/// unsupported op, as `lang-aot`'s port check also does not count it.
fn is_port_instr(instr: &CIRInstr) -> bool {
    instr.op == "io_in" || is_port_write(instr)
}

fn is_port_write(instr: &CIRInstr) -> bool {
    instr.op == "io_out" && instr.srcs.len() == 2
}

/// Forget `name` and give its register back, before it is bound again.
/// Without this a rebinding would leave the old register unused but taken.
fn unbind(
    name: &str,
    env: &mut HashMap<String, u8>,
    acc_owner: &mut Option<String>,
    free: &mut Vec<u8>,
) {
    if let Some(loc) = env.remove(name) {
        if loc != ACC_MARKER {
            free.push(loc);
        }
    }
    if acc_owner.as_deref() == Some(name) {
        *acc_owner = None;
    }
}

/// The index of the last instruction that reads each variable.
fn last_uses(cir: &[CIRInstr]) -> HashMap<String, usize> {
    let mut uses = HashMap::new();
    for (index, instr) in cir.iter().enumerate() {
        for src in &instr.srcs {
            if let CIROperand::Var(name) = src {
                uses.insert(name.clone(), index);
            }
        }
    }
    uses
}

/// Unbind every variable that no instruction from `index` on reads, and give
/// its register back.  Sound only because the code is straight-line (this
/// backend rejects labels and jumps).
fn release_dead(
    last_use: &HashMap<String, usize>,
    index: usize,
    env: &mut HashMap<String, u8>,
    acc_owner: &mut Option<String>,
    free: &mut Vec<u8>,
) {
    let mut dead: Vec<String> = env
        .keys()
        .filter(|name| last_use.get(*name).is_none_or(|&last| last < index))
        .cloned()
        .collect();
    // HashMap order varies between runs; the image must not.
    dead.sort_unstable();
    for name in dead {
        unbind(&name, env, acc_owner, free);
    }
}

/// Lower `mov`, `io_out` and `io_in` in a port function.  Returns `false` for
/// every other instruction.
fn lower_port_function_instr(
    instr: &CIRInstr,
    bytes: &mut Vec<u8>,
    env: &mut HashMap<String, u8>,
    acc_owner: &mut Option<String>,
    next_reg: &mut usize,
    free: &mut Vec<u8>,
) -> Result<bool, BackendError> {
    let op = instr.op.as_str();
    let lookup = |env: &HashMap<String, u8>, name: &str| {
        env.get(name)
            .copied()
            .ok_or_else(|| BackendError::UndefinedVariable(name.to_string()))
    };

    // `mov dest, src`: unlike the general path, keep a live accumulator value
    // that `LD` would overwrite, and reuse the register `dest` already has
    // (an assignment), so a counter does not consume one per step.
    if op.starts_with("mov_") {
        let dest = require_dest(instr, op)?;
        let src = parse_var_src(instr, 0, op)?;
        if lookup(env, &src)? == ACC_MARKER {
            evict_acc(bytes, env, acc_owner, next_reg, free)?;
        }
        if acc_owner.as_deref() == Some(dest) {
            // The old value of `dest` is being replaced.
            *acc_owner = None;
        } else {
            evict_acc(bytes, env, acc_owner, next_reg, free)?;
        }
        let r_dest = match env.get(dest) {
            Some(&r) if r != ACC_MARKER => r,
            _ => alloc_register(next_reg, free, dest)?,
        };
        let r_src = lookup(env, &src)?;
        bytes.push(encode_ld(r_src));
        bytes.push(encode_xch(r_dest));
        env.insert(dest.to_string(), r_dest);
        return Ok(true);
    }

    if is_port_write(instr) {
        let port = parse_port(instr, op)?;
        let value = parse_var_src(instr, 1, op)?;
        lookup(env, &value)?;
        if (0..RAM_PORT_BASE).contains(&port) {
            // ROM port.  FIM and SRC leave ACC alone, so a value already
            // there is written directly.
            bytes.extend_from_slice(&encode_fim(RAM_ADDRESS_PAIR, (port as u8) << 4));
            bytes.push(encode_src(RAM_ADDRESS_PAIR));
            let loc = lookup(env, &value)?;
            if loc != ACC_MARKER {
                evict_acc(bytes, env, acc_owner, next_reg, free)?;
                bytes.push(encode_ld(loc));
            }
            bytes.push(encode_wrr());
        } else if (RAM_PORT_BASE..RAM_PORT_BASE + 4).contains(&port) {
            // RAM output port: bank 0 (`DCL` reads ACC), chip in the top two
            // bits of the `SRC` address.
            evict_acc(bytes, env, acc_owner, next_reg, free)?;
            let chip = (port - RAM_PORT_BASE) as u8;
            bytes.push(encode_ldm(0));
            bytes.push(encode_dcl());
            bytes.extend_from_slice(&encode_fim(RAM_ADDRESS_PAIR, chip << 6));
            bytes.push(encode_src(RAM_ADDRESS_PAIR));
            bytes.push(encode_ld(lookup(env, &value)?));
            bytes.push(encode_wmp());
        } else {
            return Err(BackendError::PortOutOfRange(port));
        }
        return Ok(true);
    }

    if op == "io_in" {
        let port = parse_port(instr, op)?;
        let dest = require_dest(instr, op)?;
        if !(0..RAM_PORT_BASE).contains(&port) {
            return Err(BackendError::PortOutOfRange(port));
        }
        unbind(dest, env, acc_owner, free);
        evict_acc(bytes, env, acc_owner, next_reg, free)?;
        bytes.extend_from_slice(&encode_fim(RAM_ADDRESS_PAIR, (port as u8) << 4));
        bytes.push(encode_src(RAM_ADDRESS_PAIR));
        bytes.push(encode_rdr());
        // An unread result is still read; `release_dead` drops it next.
        env.insert(dest.to_string(), ACC_MARKER);
        *acc_owner = Some(dest.to_string());
        return Ok(true);
    }

    Ok(false)
}

fn parse_port(instr: &CIRInstr, op: &str) -> Result<i64, BackendError> {
    match instr.srcs.first() {
        Some(CIROperand::Int(n)) => Ok(*n),
        _ => Err(BackendError::InvalidOperand(format!(
            "{op} srcs[0] must be an immediate port number"
        ))),
    }
}

/// The return sequence: `JUN 0x000`, or in a port function a jump to itself,
/// at `origin` plus the bytes emitted so far.
fn push_halt(bytes: &mut Vec<u8>, ports: bool, origin: usize) -> Result<(), BackendError> {
    if !ports {
        bytes.extend_from_slice(&HALT_LOOP);
        return Ok(());
    }
    let address = origin.saturating_add(bytes.len());
    // `JUN` is two bytes, so it must start at 4094 at the latest.
    let here = u16::try_from(address)
        .ok()
        .filter(|&a| a < 4095)
        .ok_or(BackendError::OutOfRom(address))?;
    bytes.extend_from_slice(&encode_jun(here));
    Ok(())
}

/// Decode and range-check a `const_*` immediate into a 4-bit value.
/// Accepts `[0, 15]` directly and `[-8, -1]` via two's-complement
/// reinterpretation (matching the deprecated iir-to-intel4004's
/// behaviour).
fn encode_immediate_nibble(op: Option<&CIROperand>) -> Result<u8, BackendError> {
    let n: i64 = match op {
        Some(CIROperand::Int(n)) => *n,
        Some(CIROperand::Bool(b)) => {
            if *b {
                1
            } else {
                0
            }
        }
        _ => {
            return Err(BackendError::InvalidOperand(
                "const_* srcs[0] must be Int or Bool".into(),
            ));
        }
    };
    if (0..=15).contains(&n) {
        Ok(n as u8)
    } else if (-8..0).contains(&n) {
        Ok((n & 0xF) as u8)
    } else {
        Err(BackendError::ImmediateOutOfRange(n))
    }
}

// ===========================================================================
// Backend trait impl
// ===========================================================================

/// The [`Backend`] methods cannot say where the caller will place the code, and
/// a driver may concatenate functions, so they decline port functions rather
/// than emit a halt that jumps to the wrong place.
fn compile_relocatable(ir: &[CIRInstr]) -> Option<Vec<u8>> {
    if ir.iter().any(is_port_instr) {
        return None;
    }
    let slots = collect_global_slots(ir).ok()?;
    compile_single_function(ir, &slots, 0).ok()
}

impl Backend for Intel4004Backend {
    fn name(&self) -> &str {
        "intel4004"
    }

    fn compile(&self, ir: &[CIRInstr]) -> Option<Vec<u8>> {
        compile_relocatable(ir)
    }

    fn compile_function(&self, _ctx: &FunctionContext<'_>, ir: &[CIRInstr]) -> Option<Vec<u8>> {
        compile_relocatable(ir)
    }

    fn run(&self, _binary: &[u8], _args: &[Value]) -> Value {
        panic!(
            "intel4004 backend is emit-only; load bytes into an Intel 4004 simulator to execute.  \
             See code/specs/HISTORICAL-ARCH-BACKEND-MIGRATION.md."
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instr(op: &str, dest: Option<&str>, srcs: Vec<CIROperand>) -> CIRInstr {
        CIRInstr {
            op: op.to_string(),
            dest: dest.map(str::to_string),
            srcs,
            ty: "i64".to_string(),
            deopt_to: None,
        }
    }

    #[test]
    fn global_store_then_load_uses_4004_ram() {
        let cir = vec![
            instr("const_i64", Some("v0"), vec![CIROperand::Int(9)]),
            instr(
                "global_store",
                None,
                vec![
                    CIROperand::Var("digit".into()),
                    CIROperand::Var("v0".into()),
                ],
            ),
            instr(
                "global_load",
                Some("v1"),
                vec![CIROperand::Var("digit".into())],
            ),
            instr("ret_i64", None, vec![CIROperand::Var("v1".into())]),
        ];
        let bytes = compile_single_function(&cir, &collect_global_slots(&cir).unwrap(), 0).unwrap();
        assert_eq!(
            bytes,
            vec![
                0xd9, 0xb2, // const 9, evicted to r2 before RAM selection
                0xd0, 0xfd, 0x20, 0x00, 0x21, 0xa2, 0xe0, // bank 0, RAM[0][0][0] = r2
                0xd0, 0xfd, 0x20, 0x00, 0x21, 0xe9, // reload RAM[0][0][0]
                0x40, 0x00,
            ]
        );
    }

    #[test]
    fn module_slot_selects_last_main_character() {
        let mut slots = HashMap::new();
        slots.insert("last".to_string(), 255);
        let cir = vec![instr(
            "global_load",
            Some("v0"),
            vec![CIROperand::Var("last".into())],
        )];
        let bytes = compile_single_function(&cir, &slots, 0).unwrap();
        assert_eq!(&bytes[..6], &[0xd3, 0xfd, 0x20, 0x3f, 0x21, 0xe9]);
    }

    #[test]
    fn module_slot_selects_last_status_character() {
        let mut slots = HashMap::new();
        slots.insert("last".to_string(), 319);
        let cir = vec![instr(
            "global_load",
            Some("v0"),
            vec![CIROperand::Var("last".into())],
        )];
        let bytes = compile_single_function(&cir, &slots, 0).unwrap();
        assert_eq!(&bytes[..6], &[0xd3, 0xfd, 0x20, 0x30, 0x21, 0xef]);
    }
}
