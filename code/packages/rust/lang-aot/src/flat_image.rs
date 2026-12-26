//! # Flat images: one byte string, no symbol table, execution at byte 0
//!
//! The historical targets get a bare `.bin`.  There is no linker, no symbol
//! table and no loader to say where to begin: the CPU starts at the first
//! byte.  So the **entry function must come first**.
//!
//! Frontends do not promise that order.  Twig appends `main` after the
//! `define`d functions, and concatenating in declaration order once made
//! `(define (f) 7) 42` answer 7 — the CPU ran `f` and halted (#23023):
//!
//! ```text
//!   declaration order          image
//!   ┌──────┐                   0 ┌──────┐ <- CPU starts here
//!   │  f   │                     │ main │
//!   │ main │   ── lay out ──▶    ├──────┤
//!   └──────┘                     │  f   │
//!                                └──────┘
//! ```
//!
//! Moving the entry to the front beats a jump stub at byte 0: it costs no
//! bytes (the 4004 and 8008 have very few), needs no per-ISA jump encoder,
//! and also keeps `main`'s own branch targets right on back ends that encode
//! them relative to the start of the function (Z80 `JP`, GE-225 `BR`).
//!
//! None of these back ends lowers a cross-function `call` yet, so reordering
//! cannot break a call target.  RV32I does, and links its own module
//! (`riscv_backend::compile_module`), so it is not listed here.  It needs real
//! returns for its helpers, so byte 0 there is a stub that calls `main` and
//! halts, with `main` next (#23054).

use std::collections::HashMap;

use interpreter_ir::{IIRFunction, IIRModule};
use jit_core::backend::FunctionContext;
use jit_core::cir::{CIRInstr, CIROperand};

use crate::LangAotError;

/// A machine whose `.bin` output is a flat image started at byte 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FlatTarget {
    /// Intel 4004.
    Intel4004,
    /// Intel 8008.
    Intel8008,
    /// Intel 8080.
    Intel8080,
    /// Intel 8051.
    Intel8051,
    /// Intel 8086.
    Intel8086,
    /// Zilog Z80.
    Z80,
    /// MOS 6502.
    Mos6502,
    /// Motorola 68000.
    M68000,
    /// MIPS R2000.
    MipsR2000,
    /// SPARC V8.
    SparcV8,
    /// ARM1 (ARMv1).
    Arm1,
    /// ARMv7 (A32).
    Armv7,
    /// GE-225.
    Ge225,
    /// IBM 704.
    Ibm704,
}

/// A lowered module and where each function landed in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatImage {
    /// The bytes of the `.bin`.
    pub bytes: Vec<u8>,
    /// Byte offset of the entry function.  Execution starts at byte 0, so
    /// this is 0 for every image this module produces; it is exposed so that
    /// harnesses can assert it.
    pub entry_offset: usize,
    /// Each function's name and byte offset, in image order.
    pub function_offsets: Vec<(String, usize)>,
}

/// The module's functions, entry first, the rest in declaration order.
///
/// The entry is `module.entry_point`, or `main` when unset.  An `entry_point`
/// that names no function is refused (LANG107 V02).  With it unset, a module
/// with several functions and no `main` is refused too: any order would start
/// execution in an arbitrary one.
fn entry_first(module: &IIRModule) -> Result<Vec<&IIRFunction>, LangAotError> {
    let entry = module.entry_point.as_deref().unwrap_or("main");
    let mut ordered: Vec<&IIRFunction> = module.functions.iter().collect();
    match ordered.iter().position(|f| f.name == entry) {
        Some(index) => ordered[..=index].rotate_right(1),
        None if module.entry_point.is_some() || ordered.len() > 1 => {
            return Err(LangAotError::MissingEntryPoint {
                name: entry.to_string(),
            });
        }
        None => {}
    }
    Ok(ordered)
}

fn specialise(function: &IIRFunction) -> Vec<CIRInstr> {
    let inferred = aot_core::infer::infer_types(function);
    aot_core::specialise::aot_specialise(function, Some(&inferred))
}

/// The 4004 has no linker-managed data section: module globals live in RAM
/// characters.  One first-seen (declaration order) map for the whole module
/// makes every function use the same address for a name.
fn intel4004_global_slots(module: &IIRModule) -> HashMap<String, usize> {
    let mut slots = HashMap::new();
    for function in &module.functions {
        for instr in specialise(function) {
            if instr.op == "global_load"
                || instr.op == "global_store"
                || instr.op.starts_with("global_load_")
                || instr.op.starts_with("global_store_")
            {
                if let Some(name) = instr.srcs.first().and_then(CIROperand::as_var) {
                    let next = slots.len();
                    slots.entry(name.to_string()).or_insert(next);
                }
            }
        }
    }
    slots
}

impl FlatTarget {
    fn error(self, message: String) -> LangAotError {
        use LangAotError as E;
        match self {
            Self::Intel4004 => E::Intel4004BackendError(message),
            Self::Intel8008 => E::Intel8008BackendError(message),
            Self::Intel8080 => E::Intel8080BackendError(message),
            Self::Intel8051 => E::Intel8051BackendError(message),
            Self::Intel8086 => E::Intel8086BackendError(message),
            Self::Z80 => E::Z80BackendError(message),
            Self::Mos6502 => E::Mos6502BackendError(message),
            Self::M68000 => E::M68kBackendError(message),
            Self::MipsR2000 => E::MipsR2000BackendError(message),
            Self::SparcV8 => E::SparcV8BackendError(message),
            Self::Arm1 => E::Arm1BackendError(message),
            Self::Armv7 => E::Armv7BackendError(message),
            Self::Ge225 => E::Ge225BackendError(message),
            Self::Ibm704 => E::Ibm704BackendError(message),
        }
    }

    /// Lower one function that will sit at byte `offset` of the image.
    fn compile_function(
        self,
        ctx: &FunctionContext<'_>,
        cir: &[CIRInstr],
        offset: usize,
        global_slots: &HashMap<String, usize>,
    ) -> Result<Vec<u8>, LangAotError> {
        let fail = |e: &dyn std::fmt::Display| self.error(e.to_string());
        match self {
            Self::Intel4004 => intel4004_backend::compile_with_global_slots(ctx, cir, global_slots)
                .map_err(|e| fail(&e)),
            Self::Intel8008 => intel8008_backend::compile(ctx, cir).map_err(|e| fail(&e)),
            Self::Intel8080 => intel8080_backend::compile(ctx, cir).map_err(|e| fail(&e)),
            Self::Intel8051 => intel8051_backend::compile(ctx, cir).map_err(|e| fail(&e)),
            Self::Intel8086 => intel8086_backend::compile(ctx, cir).map_err(|e| fail(&e)),
            Self::Z80 => z80_backend::compile(ctx, cir).map_err(|e| fail(&e)),
            Self::Mos6502 => mos6502_backend::compile(ctx, cir).map_err(|e| fail(&e)),
            Self::M68000 => m68k_backend::compile(ctx, cir).map_err(|e| fail(&e)),
            Self::MipsR2000 => mips_r2000_backend::compile(ctx, cir).map_err(|e| fail(&e)),
            Self::SparcV8 => sparc_v8_backend::compile(ctx, cir).map_err(|e| fail(&e)),
            Self::Arm1 => arm1_backend::compile(ctx, cir).map_err(|e| fail(&e)),
            Self::Armv7 => armv7_backend::compile(ctx, cir).map_err(|e| fail(&e)),
            Self::Ge225 => ge225_backend::compile(ctx, cir).map_err(|e| fail(&e)),
            // IBM 704 literal addresses are absolute, so it needs to know
            // where the function lands.
            Self::Ibm704 => {
                let load_address = offset / ibm704_encoder::BYTES_PER_WORD;
                ibm704_backend::compile_at(ctx, cir, load_address).map_err(|e| fail(&e))
            }
        }
    }

    /// The image of a module with no code: a bare halt, so that the CPU does
    /// not run off into whatever follows.  ARMv7 keeps its empty output.
    fn empty_image(self) -> Vec<u8> {
        match self {
            Self::Intel4004 => vec![intel4004_encoder::HLT_OPCODE],
            Self::Intel8008 => vec![intel8008_encoder::HLT],
            Self::Intel8080 => vec![intel8080_encoder::HLT],
            Self::Intel8051 => vec![intel8051_encoder::encode_halt()],
            Self::Intel8086 => vec![intel8086_encoder::HALT_BYTE],
            Self::Z80 => vec![z80_encoder::HALT],
            Self::Mos6502 => vec![mos6502_encoder::HALT_BYTE],
            Self::M68000 => m68k_encoder::HALT_BYTES.to_vec(),
            Self::MipsR2000 => mips_r2000_backend::HALT_WORD.to_be_bytes().to_vec(),
            Self::SparcV8 => sparc_v8_encoder::HALT_WORD.to_be_bytes().to_vec(),
            Self::Arm1 => arm1_encoder::HALT_WORD.to_le_bytes().to_vec(),
            Self::Armv7 => Vec::new(),
            Self::Ge225 => ge225_encoder::HALT_WORD.to_vec(),
            Self::Ibm704 => ibm704_encoder::HTR_HALT_BYTES.to_vec(),
        }
    }
}

/// Specialise and compile every function of `module` for `target`, and lay
/// them out with the entry function at byte 0.
///
/// # Errors
///
/// [`LangAotError::MissingEntryPoint`] when the entry function is missing, and
/// the target's `LangAotError::*BackendError` when the back end refuses a
/// function.
pub fn lower_iir_to_flat_image(
    module: &IIRModule,
    target: FlatTarget,
) -> Result<FlatImage, LangAotError> {
    let ordered = entry_first(module)?;
    let global_slots = if target == FlatTarget::Intel4004 {
        intel4004_global_slots(module)
    } else {
        HashMap::new()
    };

    let mut bytes = Vec::new();
    let mut function_offsets = Vec::with_capacity(ordered.len());
    let params: Vec<(String, String)> = Vec::new();
    for function in ordered {
        let cir = specialise(function);
        let ctx = FunctionContext {
            name: function.name.as_str(),
            params: &params,
            return_type: function.return_type.as_str(),
        };
        let offset = bytes.len();
        let code = target.compile_function(&ctx, &cir, offset, &global_slots)?;
        function_offsets.push((function.name.clone(), offset));
        bytes.extend_from_slice(&code);
    }
    if bytes.is_empty() {
        bytes = target.empty_image();
    }

    let entry = module.entry_point.as_deref().unwrap_or("main");
    let entry_offset = function_offsets
        .iter()
        .find(|(name, _)| name == entry)
        .map_or(0, |(_, offset)| *offset);
    Ok(FlatImage {
        bytes,
        entry_offset,
        function_offsets,
    })
}
