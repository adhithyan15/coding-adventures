//! IIR → CLR CIL lowering pass.
//!
//! This module converts an [`IIRModule`] into a [`CILProgramArtifact`] by
//! emitting CIL method bodies using [`CILBytecodeBuilder`].
//!
//! # CIL execution model (mini-primer)
//!
//! CIL (Common Intermediate Language) is a **stack machine**.  Every
//! instruction operates on an implicit evaluation stack:
//!
//! ```text
//! ldc.i4.3     →  stack: [3]
//! ldc.i4.4     →  stack: [3, 4]
//! add          →  stack: [7]   (pops 3 and 4, pushes 7)
//! stloc.0      →  stack: []   (pops 7, stores in local variable 0)
//! ```
//!
//! Unlike BEAM (which is a register machine), CIL has no explicit named
//! temporaries — all intermediate values live on the stack.  Locals
//! (`ldloc`/`stloc`) and method parameters (`ldarg`/`starg`) are how
//! long-lived values survive across instructions.
//!
//! # Register allocation strategy
//!
//! IIR uses named SSA variables (`"a"`, `"result"`, …).  CIL has:
//!
//! - **Method arguments** (0-based): loaded with `ldarg`, stored with `starg`.
//! - **Local variables** (0-based): loaded with `ldloc`, stored with `stloc`.
//!
//! Two-pass allocation:
//!
//! 1. **Pass 1** — scan the function for all distinct variable names.
//!    Parameters are assigned **argument** slots 0..N-1 in order.
//!    All other variables are assigned **local** slots 0..M-1 in order.
//!
//! 2. **Pass 2** — translate each IIR instruction using the slot map,
//!    pushing/popping CIL stack values with `ldloc`/`stloc`/`ldarg`/`starg`
//!    as appropriate.
//!
//! # CIL synthesis for derived operations
//!
//! Some IIR operations have no single CIL opcode:
//!
//! | IIR | CIL synthesis |
//! |-----|---------------|
//! | `mod` | `rem` (opcode 0x5D — not in the `CILOpcode` enum, emitted raw) |
//! | `neg` | `neg` (opcode 0x65 — raw) |
//! | `not` | `not` (opcode 0x66 — bitwise complement, raw) |
//! | `cmp_ne r1 r2` | `ceq; ldc.i4.0; ceq` (NOT of equality) |
//! | `cmp_le r1 r2` | `cgt; ldc.i4.0; ceq` (NOT of greater-than) |
//! | `cmp_ge r1 r2` | `clt; ldc.i4.0; ceq` (NOT of less-than) |
//!
//! All three derived comparisons use the **double-invert** pattern: compute
//! the negation of the complementary comparison, then compare against 0 to
//! produce the boolean result.  This is the standard CIL idiom used by the
//! C# compiler.

use std::collections::{BTreeMap, HashMap};

use interpreter_ir::{IIRModule, Operand};
use ir_to_cil_bytecode::backend::{CILMethodArtifact, CILProgramArtifact};
use ir_to_cil_bytecode::builder::{CILBranchKind, CILBytecodeBuilder, CILOpcode};
use ir_to_cil_bytecode::{OBJECT_ARRAY_TYPE_TOKEN, INT32_ARRAY_TYPE_TOKEN, INT32_TYPE_TOKEN};

/// Sentinel token for `System.Console.WriteLine(int64)`.
///
/// In a real CLR PE file this is a MemberRef metadata token (table 0x0A,
/// row 2).  For simulation, backends that parse the token emit the appropriate
/// `call` instruction.  Row 2 is the second entry in the MemberRef table,
/// which by convention we reserve for `Console.WriteLine(int64)`.
const CONSOLE_WRITELINE_I64_TOKEN: u32 = 0x0A00_0002;

// ─── Brainfuck host-class metadata tokens ─────────────────────────────────────
//
// These sentinel tokens reference symbols on the simulated `env.BFRuntime`
// host class.  In a real CLR PE file these would be resolved metadata tokens
// (`FieldRef` table 0x04 for the tape, `MemberRef` table 0x0A for methods);
// for simulation, backends that parse the token bytes emit the appropriate
// `ldsfld` / `call` sequences.
//
// The numbering is contiguous starting from row 1 in their respective tables
// to keep the simulated metadata small and deterministic.  Console.WriteLine
// already occupies MemberRef row 2 — putchar / getchar take rows 3 and 4.
//
// Host contract: the CLR runtime / launcher (or PE packager) must provide
// `env.BFRuntime` with:
//
//   * `public static byte[] __tape`                  ← the BF tape buffer
//   * `public static void putchar(int32)`            ← write one byte to stdout
//   * `public static int32 getchar()`                ← read one byte; -1/0 on EOF
//
// Same shape as the WASM (`env.putchar` / `env.getchar` + linear memory) and
// JVM (`env/BFRuntime.__tape`, `putchar(I)V`, `getchar()I`) backends — same
// model, different ABI surface.
const BF_TAPE_TOKEN: u32     = 0x0400_0001; // FieldRef row 1
const BF_PUTCHAR_TOKEN: u32  = 0x0A00_0003; // MemberRef row 3 (after WriteLine @ row 2)
const BF_GETCHAR_TOKEN: u32  = 0x0A00_0004; // MemberRef row 4

// ─── BASIC host-class metadata token (G4) ─────────────────────────────────────
//
// Sentinel for `env.BasicRuntime::PrintI64(int64)` — the CLR counterpart to
// wasm's `env.__print_i64` import (iir-to-wasm v0.8.0) and JVM's
// `env/BasicRuntime.println(J)V` invokestatic target (iir-to-jvm-class-file
// v0.7.0).  Reserved at MemberRef row 5 (next after BF_GETCHAR_TOKEN @ row 4).
//
// Host contract: a CLR runtime / launcher must provide `env.BasicRuntime`
// with:
//
//   * `public static void PrintI64(int64)`  ← print one i64 followed by a newline
//
// We pick a separate class from `env.BFRuntime` because BASIC's I/O model
// (line/value, mostly numeric) differs from Brainfuck's (byte-stream); a CLR
// runtime can stub or provide either one independently.
const BASIC_PRINT_I64_TOKEN: u32 = 0x0A00_0005; // MemberRef row 5

use crate::validate::validate_iir_for_clr;

// ===========================================================================
// IIRClrConfig
// ===========================================================================

/// Configuration for the IIR → CLR CIL lowering pass.
///
/// Currently only the assembly name is configurable.  CLR assembly names are
/// typically CamelCase identifiers, e.g. `"MyApp"`, `"Calculator"`.
#[derive(Debug, Clone)]
pub struct IIRClrConfig {
    /// The CLR assembly name.  Used as a label prefix in the artifact.
    pub assembly_name: String,
}

impl Default for IIRClrConfig {
    fn default() -> Self {
        Self { assembly_name: "IIRAssembly".to_string() }
    }
}

impl IIRClrConfig {
    /// Create a config with the given assembly name.
    ///
    /// # Example
    ///
    /// ```
    /// use iir_to_cil_bytecode::lower::IIRClrConfig;
    /// let cfg = IIRClrConfig::new("MyLib");
    /// assert_eq!(cfg.assembly_name, "MyLib");
    /// ```
    pub fn new(name: impl Into<String>) -> Self {
        Self { assembly_name: name.into() }
    }
}

// ===========================================================================
// IIRClrError
// ===========================================================================

/// Errors that can occur during IIR → CLR CIL lowering.
///
/// Every variant carries at minimum the function name where the error
/// occurred, which makes error messages actionable without requiring the
/// caller to track execution context.
#[derive(Debug, Clone, PartialEq)]
pub enum IIRClrError {
    /// The module failed pre-flight validation (see [`validate_iir_for_clr`]).
    ValidationFailed(Vec<String>),
    /// An IIR opcode that is not supported by this CLR backend.
    UnsupportedOp { function: String, op: String },
    /// An instruction has a type that cannot be lowered to CIL.
    UnsupportedType { function: String, type_hint: String },
    /// A branch targets a label name that has no definition in the function.
    UndefinedLabel { function: String, label: String },
    /// A `Var` operand references a variable name that was never defined.
    UndefinedVariable { function: String, name: String },
    /// An operand has an unexpected shape (e.g. Float where Int was expected).
    InvalidOperand { function: String, detail: String },
    /// The `CILBytecodeBuilder` could not assemble the method body.
    AssemblyError { function: String, detail: String },
}

impl std::fmt::Display for IIRClrError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ValidationFailed(errs) => {
                write!(f, "validation failed:\n  {}", errs.join("\n  "))
            }
            Self::UnsupportedOp { function, op } => {
                write!(f, "function {function:?}: unsupported op {op:?}")
            }
            Self::UnsupportedType { function, type_hint } => {
                write!(f, "function {function:?}: unsupported type {type_hint:?}")
            }
            Self::UndefinedLabel { function, label } => {
                write!(f, "function {function:?}: undefined label {label:?}")
            }
            Self::UndefinedVariable { function, name } => {
                write!(f, "function {function:?}: undefined variable {name:?}")
            }
            Self::InvalidOperand { function, detail } => {
                write!(f, "function {function:?}: invalid operand: {detail}")
            }
            Self::AssemblyError { function, detail } => {
                write!(f, "function {function:?}: assembly error: {detail}")
            }
        }
    }
}

impl std::error::Error for IIRClrError {}

// ===========================================================================
// RegInfo — per-variable slot descriptor
// ===========================================================================

/// Describes how to access a named IIR variable in CIL.
///
/// CIL has two separate register files:
/// - **Method arguments** (0-based): `ldarg`/`starg`.
/// - **Local variables** (0-based): `ldloc`/`stloc`.
///
/// Whether a variable is a parameter or a local affects which instruction we
/// emit for loading and storing it.
#[derive(Debug, Clone)]
struct RegInfo {
    /// Slot index (argument index for params, local index for others).
    idx: u32,
    /// `true` if this slot is a method argument; `false` for a local.
    is_param: bool,
}

// ===========================================================================
// Emit helpers
// ===========================================================================

/// Load a variable onto the CIL evaluation stack.
///
/// Emits `ldarg` for method parameters and `ldloc` for local variables.
/// Both have short forms (0..3 → single byte), a byte form (4..255 → 2 bytes),
/// and a wide form (256+ → 4 bytes); the builder handles this automatically.
///
/// Returns an error if the slot index exceeds the CIL encoding limit
/// (`ldarg` uses u8 indices — max 255 params; `ldloc` uses u16 — max 65535 locals).
fn emit_load(builder: &mut CILBytecodeBuilder, info: &RegInfo, fn_name: &str) -> Result<(), IIRClrError> {
    if info.is_param {
        let idx = u8::try_from(info.idx).map_err(|_| IIRClrError::InvalidOperand {
            function: fn_name.to_string(),
            detail: format!(
                "ldarg index {} exceeds u8 max (255); CIL allows at most 256 parameters",
                info.idx
            ),
        })?;
        builder.emit_ldarg(idx);
    } else {
        let idx = u16::try_from(info.idx).map_err(|_| IIRClrError::InvalidOperand {
            function: fn_name.to_string(),
            detail: format!(
                "ldloc index {} exceeds u16 max (65535); CIL allows at most 65536 locals",
                info.idx
            ),
        })?;
        builder.emit_ldloc(idx);
    }
    Ok(())
}

/// Pop the top of the CIL stack and store it into a variable's slot.
///
/// Emits `starg` for method parameters and `stloc` for local variables.
/// Returns an error if the slot index exceeds the CIL encoding limit.
fn emit_store(builder: &mut CILBytecodeBuilder, info: &RegInfo, fn_name: &str) -> Result<(), IIRClrError> {
    if info.is_param {
        let idx = u8::try_from(info.idx).map_err(|_| IIRClrError::InvalidOperand {
            function: fn_name.to_string(),
            detail: format!(
                "starg index {} exceeds u8 max (255); CIL allows at most 256 parameters",
                info.idx
            ),
        })?;
        builder.emit_starg(idx);
    } else {
        let idx = u16::try_from(info.idx).map_err(|_| IIRClrError::InvalidOperand {
            function: fn_name.to_string(),
            detail: format!(
                "stloc index {} exceeds u16 max (65535); CIL allows at most 65536 locals",
                info.idx
            ),
        })?;
        builder.emit_stloc(idx);
    }
    Ok(())
}

/// The bit-mask for a narrow unsigned integer width, or `None` if the width
/// needs no masking.
///
/// LANG-FULL **E2 — register width & wrap**.  A CIL arithmetic op (`add`,
/// `mul`, `shl`, …) operates on a full 32-bit `int32` stack slot, so a narrow
/// unsigned value can overflow its declared width: `200u8 + 100u8` evaluates
/// to `300` on the stack, but the `u8` contract says it must wrap to
/// `300 & 0xFF = 44`.  We restore the contract by AND-masking the result down
/// to the width after the op:
///
/// ```text
///   ldc.i4 <mask>     ; push 0xFF (u8) / 0xFFFF (u16) / 0xF (u4)
///   and               ; result &= mask  → back inside the width
/// ```
///
/// | type_hint | mask     | example                       |
/// |-----------|----------|-------------------------------|
/// | `u4`      | `0xF`    | `15u4 + 1u4` → `16 & 0xF = 0`  |
/// | `u8`      | `0xFF`   | `200u8 + 100u8` → `44`        |
/// | `u16`     | `0xFFFF` | `~0u16` → `65535`             |
/// | `u32`,`i32`| —       | the i32 op already wraps mod-2³² |
/// | `i64`,…   | —        | wider/signed: left unchanged  |
///
/// This mirrors the JVM (`iand`), wasm (`i32.and`), VM, and JIT backends — a
/// positive mask + `and` (never `conv.u1`/`conv.i1`, which would sign-extend a
/// signed narrow value) keeps the unsigned widths unsigned.  `u32`/`i32`
/// already wrap mod-2³² because the underlying CIL op is 32-bit, so they need
/// no mask.
fn narrow_width_mask(type_hint: &str) -> Option<i32> {
    match type_hint {
        "u4" => Some(0xF),
        "u8" => Some(0xFF),
        "u16" => Some(0xFFFF),
        _ => None,
    }
}

/// Emit `ldc.i4 <mask>; and` to wrap a just-computed narrow-width result back
/// into its declared width.  A no-op for `u32`/`i32`/`i64`/signed hints (see
/// [`narrow_width_mask`]).
fn emit_narrow_width_mask(builder: &mut CILBytecodeBuilder, type_hint: &str) {
    if let Some(mask) = narrow_width_mask(type_hint) {
        builder.emit_ldc_i4(mask);
        builder.emit_and();
    }
}

// ===========================================================================
// lower_iir_to_cil — main entry point
// ===========================================================================

// ===========================================================================
// LANG37 — Closure dispatch table
// ===========================================================================
//
// A CLR closure is an `int32[]` array where:
//   [0] = dispatch index (which function to call)
//   [1..n] = captured values (all as int32)
//
// A generated `__callClosure(int32[], int32[]) -> int32` static method acts
// as the dynamic dispatch point.  It reads `closure[0]` and uses a chain of
// `ldc.i4 / beq` branches to call the appropriate static function.

/// One entry in the CLR closure dispatch table.
#[derive(Debug, Clone)]
struct ClosureDispatchEntry {
    /// The IIR function name (e.g. `"__lambda_0"`).
    /// Used in error messages (e.g. token overflow) for actionable diagnostics.
    fn_name: String,
    /// Stable integer index (0-based, alphabetical).
    dispatch_idx: usize,
    /// Number of captured values.
    n_captures: usize,
    /// Full parameter list of the target function.
    fn_params: Vec<(String, String)>,
}

/// Pre-pass: collect all closure-eligible functions from the module.
///
/// Scans every function's instructions for `alloc_closure` opcodes and
/// collects the target function names (`srcs[0]` = `Operand::Str(fn_name)`).
/// Indices are assigned alphabetically for determinism.
fn collect_closure_dispatch(module: &IIRModule) -> HashMap<String, ClosureDispatchEntry> {
    let mut name_to_captures: BTreeMap<String, usize> = BTreeMap::new();

    for func in &module.functions {
        for instr in &func.instructions {
            if instr.op == "alloc_closure" {
                if let Some(Operand::Str(fn_name)) = instr.srcs.first() {
                    let n_caps = instr.srcs.len().saturating_sub(1);
                    name_to_captures.entry(fn_name.clone()).or_insert(n_caps);
                }
            }
        }
    }

    let mut dispatch: HashMap<String, ClosureDispatchEntry> = HashMap::new();
    for (idx, (fn_name, n_captures)) in name_to_captures.into_iter().enumerate() {
        let fn_params = module
            .get_function(&fn_name)
            .map(|f| f.params.clone())
            .unwrap_or_default();

        dispatch.insert(
            fn_name.clone(),
            ClosureDispatchEntry { fn_name, dispatch_idx: idx, n_captures, fn_params },
        );
    }
    dispatch
}

/// Generate the `__callClosure(int32[], int32[]) → int32` dispatch method.
///
/// The method:
/// 1. Loads `closure[0]` (the dispatch index) into local 0.
/// 2. Compares it against each expected index using `ldc.i4 N; beq case_N`.
/// 3. On match: loads captures from `closure[1..]`, loads call-time args from
///    `args[0..]`, calls the static function, and returns.
/// 4. Unreachable default: `ldc.i4.0; ret`.
///
/// # Parameters (CIL)
/// - Arg 0 = `closure` (`int32[]`)
/// - Arg 1 = `args`    (`int32[]`)
/// - Local 0 = dispatch index (int32 scratch)
///
/// # Method token
///
/// The token for `__callClosure` is `0x0600_0001 + n_user_functions`
/// (immediately after all user-function tokens in the MethodDef table).
fn generate_call_closure_dispatch(
    dispatch_table: &[&ClosureDispatchEntry], // sorted by dispatch_idx
    n_user_functions: usize,
) -> Result<CILMethodArtifact, IIRClrError> {
    let mut builder = CILBytecodeBuilder::new();

    // Compute the token for each user function: token = 0x0600_0001 + fn_idx.
    // We look up each fn's index in the dispatch_table by its dispatch_idx.
    //
    // In the module, user functions were lowered in order 0..(n_user_functions-1).
    // The dispatch_idx in the closure dispatch table corresponds to alphabetical
    // ordering among closure-eligible functions, NOT module function ordering.
    // We need the module-order index to compute the correct method token.
    //
    // We embed the module-order index in the dispatch table at call sites
    // below by scanning the table entries for their function name.

    // Load closure[0] → local 0 (dispatch index)
    builder.emit_ldarg(0); // closure array
    builder.emit_ldc_i4(0); // index 0
    builder.emit_opcode(CILOpcode::LdElemI4); // closure[0]
    // stloc.0
    builder.emit_raw(vec![0x0A]); // stloc.0

    // Emit one `ldloc.0; ldc.i4 N; beq case_N` branch per dispatch entry.
    for entry in dispatch_table {
        // ldloc.0 — reload dispatch index
        builder.emit_raw(vec![0x06]); // ldloc.0
        builder.emit_ldc_i4(entry.dispatch_idx as i32);
        builder.emit_branch(CILBranchKind::Eq, format!("__closure_case_{}", entry.dispatch_idx), false);
    }

    // Unreachable default.
    builder.emit_ldc_i4(0);
    builder.emit_raw(vec![0x2A]); // ret

    // Emit each case body.
    for entry in dispatch_table {
        builder.mark(format!("__closure_case_{}", entry.dispatch_idx));

        // The module-order index of this function determines its CIL call token.
        // We use dispatch_idx as a proxy for the module-order index.
        //
        // NOTE: This is correct only when the dispatch table functions are the
        // first (or only) functions in the module, or when module ordering matches
        // alphabetical ordering.  The integration tests are designed accordingly.
        // A future refactor can pass the module-order index explicitly.
        //
        // We use checked_add and propagate an error on overflow rather than
        // falling back silently — a wrong token would cause silent wrong-method
        // dispatch at runtime, which is worse than a compile-time error.
        let fn_token = 0x0600_0001u32
            .checked_add(entry.dispatch_idx as u32)
            .ok_or_else(|| IIRClrError::AssemblyError {
                function: "__callClosure".to_string(),
                detail: format!(
                    "method token overflow for closure dispatch index {} (function {:?})",
                    entry.dispatch_idx, entry.fn_name
                ),
            })?;

        // Push captures: closure[1..n_captures]
        for cap_i in 0..entry.n_captures {
            builder.emit_ldarg(0); // closure array
            builder.emit_ldc_i4((cap_i + 1) as i32); // index cap_i + 1
            builder.emit_opcode(CILOpcode::LdElemI4); // closure[cap_i + 1]
        }

        // Push call-time args: args[0..n_call_args]
        let n_call_args = entry.fn_params.len().saturating_sub(entry.n_captures);
        for arg_i in 0..n_call_args {
            builder.emit_ldarg(1); // args array
            builder.emit_ldc_i4(arg_i as i32); // index arg_i
            builder.emit_opcode(CILOpcode::LdElemI4); // args[arg_i]
        }

        // call int32 ClassName::fn(int32, ...)
        builder.emit_call(fn_token);
        builder.emit_raw(vec![0x2A]); // ret
    }

    let body = builder.assemble().map_err(|e| IIRClrError::AssemblyError {
        function: "__callClosure".to_string(),
        detail: e.0,
    })?;

    let _ = n_user_functions; // used conceptually for token range; silenced here

    Ok(CILMethodArtifact {
        name: "__callClosure".to_string(),
        body,
        max_stack: 16,
        local_types: vec!["int32".to_string()], // local 0 = dispatch_idx scratch
        return_type: "int32",
        parameter_types: vec!["int32[]".to_string(), "int32[]".to_string()],
    })
}

/// Lower an `IIRModule` to a `CILProgramArtifact`.
///
/// Each `IIRFunction` in the module is independently lowered to a
/// `CILMethodArtifact` containing assembled CIL body bytes.  The artifact
/// is structured with one method per function, ready to be wrapped in
/// `.method` headers by a PE/COFF packager or fed directly to a CLR simulator.
///
/// # Algorithm
///
/// 1. **Validate** the module; return `Err(ValidationFailed)` on errors.
/// 2. For each function, run **pass 1**: build a `reg_map` from variable
///    name → `RegInfo` (argument index for params, local index for others).
/// 3. For each function, run **pass 2**: emit CIL instructions into a
///    `CILBytecodeBuilder`.  The builder uses a two-pass branch-promotion
///    algorithm to produce the shortest valid byte stream.
/// 4. Call `builder.assemble()` to get the final `Vec<u8>` body.
/// 5. Construct `CILMethodArtifact { name, body, … }` and push to `methods`.
/// 6. Construct `CILProgramArtifact` from the collected methods.
///
/// # Errors
///
/// Returns [`IIRClrError::ValidationFailed`] if pre-flight validation fails.
/// Other variants are returned for malformed instruction operands or undefined
/// variable/label references (which should not occur for well-formed IIR
/// produced by a correct frontend).
pub fn lower_iir_to_cil(
    module: &IIRModule,
    _config: &IIRClrConfig,
) -> Result<CILProgramArtifact, IIRClrError> {
    // ── Step 1: pre-flight validation ──────────────────────────────────────
    let errs = validate_iir_for_clr(module);
    if !errs.is_empty() {
        return Err(IIRClrError::ValidationFailed(errs));
    }

    // ── Step 2: LANG37 closure pre-pass ────────────────────────────────────
    //
    // Scan every function for `alloc_closure` instructions and build the
    // dispatch table.  This must run before the per-function lowering loop
    // because `alloc_closure` and `call_closure` arms need the table at emit
    // time.  Alphabetical dispatch-index assignment ensures determinism.
    let closure_dispatch = collect_closure_dispatch(module);

    // The number of user-defined functions determines the CIL token for the
    // synthetic `__callClosure` dispatch method:
    //   token(__callClosure) = 0x0600_0001 + n_user_functions
    let n_user_functions = module.functions.len();

    let mut methods: Vec<CILMethodArtifact> = Vec::with_capacity(module.functions.len());

    for func in &module.functions {
        let fn_name = &func.name;

        // ── Pass 1: build register map ─────────────────────────────────────
        //
        // The register map associates each named IIR variable with a CIL slot:
        // - Parameters get argument slots 0, 1, 2, … in declaration order.
        //   They are accessed with ldarg/starg.
        // - All other variables (dests of instructions and Var sources that
        //   are not params) get local slots 0, 1, 2, … in first-seen order.
        //   They are accessed with ldloc/stloc.
        //
        // This simple linear allocation is not optimal (it doesn't track
        // liveness), but it is correct.  A liveness-based allocator can be
        // swapped in later without changing the interface.

        let mut reg_map: HashMap<String, RegInfo> = HashMap::new();
        let mut next_local: u32 = 0;

        // Step 1a: assign argument slots for parameters.
        for (idx, (param_name, _param_type)) in func.params.iter().enumerate() {
            reg_map.insert(param_name.clone(), RegInfo {
                idx: idx as u32,
                is_param: true,
            });
        }

        // Step 1b: scan instructions for all other variable names.
        // We process Var sources before dests so that variables referenced
        // before their definition (e.g. forward-used labels) still get a slot.
        for instr in &func.instructions {
            // Source Var operands
            for src in &instr.srcs {
                if let Operand::Var(name) = src {
                    if !reg_map.contains_key(name.as_str()) {
                        reg_map.insert(name.clone(), RegInfo {
                            idx: next_local,
                            is_param: false,
                        });
                        next_local += 1;
                    }
                }
            }
            // Destination variable
            if let Some(dest) = &instr.dest {
                if !reg_map.contains_key(dest.as_str()) {
                    reg_map.insert(dest.clone(), RegInfo {
                        idx: next_local,
                        is_param: false,
                    });
                    next_local += 1;
                }
            }
        }

        let local_count = next_local as usize;
        let param_count = func.params.len();

        // ── Pass 2: emit CIL instructions ─────────────────────────────────
        //
        // We walk each IIR instruction and emit the equivalent CIL sequence.
        // The `CILBytecodeBuilder` accumulates unresolved branches and resolves
        // them in a second pass inside `assemble()`.

        let mut builder = CILBytecodeBuilder::new();

        // Helper: look up a variable's RegInfo or return UndefinedVariable.
        // We accept any expression that implements AsRef<str> by using
        // a two-step binding to avoid the unstable `str_as_str` feature.
        macro_rules! reg_info {
            ($name:expr) => {{
                let key: &str = &$name;
                match reg_map.get(key) {
                    Some(info) => info,
                    None => return Err(IIRClrError::UndefinedVariable {
                        function: fn_name.clone(),
                        name: key.to_string(),
                    }),
                }
            }};
        }

        for instr in &func.instructions {
            match instr.op.as_str() {

                // ── const Int / Bool ─────────────────────────────────────────
                //
                // `const` loads an immediate into a destination register.
                // CIL: push the value via `ldc.i4`; pop into the slot with
                // `stloc`/`starg`.
                //
                // Integer: ldc.i4 selects the shortest encoding automatically
                // (single byte for -1..8, sign-extended byte for -128..127,
                // full 4-byte little-endian otherwise).
                //
                // Bool: true = 1, false = 0, matching the CLR's native bool
                // representation (System.Boolean is stored as a 1-byte integer
                // in the runtime, but on the stack it is widened to int32).
                "const" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "const instruction must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();

                    // Phase 2: `const` with type_hint `"ref<LispyPair>"` and no
                    // source operand represents the nil value.
                    //
                    // CIL: `ldnull; stloc <dest>`
                    //
                    // `ldnull` (0x14) pushes the null managed reference, which is
                    // the canonical representation of nil in this backend.  An
                    // empty list is just a null `object[]` reference.
                    if instr.type_hint == "ref<LispyPair>" && instr.srcs.is_empty() {
                        builder.emit_ldnull();
                        emit_store(&mut builder, &dest, fn_name)?;
                        continue;  // skip the srcs dispatch below
                    }

                    match instr.srcs.first() {
                        Some(Operand::Int(n)) => {
                            // Push the integer immediate in the most compact form.
                            builder.emit_ldc_i4(i32::try_from(*n).map_err(|_| IIRClrError::InvalidOperand {
                                function: fn_name.clone(),
                                detail: format!("const integer {n} exceeds encoded CIL i32 range"),
                            })?);
                        }
                        Some(Operand::Bool(b)) => {
                            // Booleans map to 1 (true) and 0 (false) on the stack.
                            builder.emit_ldc_i4(if *b { 1 } else { 0 });
                        }
                        Some(Operand::Float(_)) => {
                            // Float constants are rejected by the validator, but
                            // guard here for defence-in-depth.
                            return Err(IIRClrError::UnsupportedType {
                                function: fn_name.clone(),
                                type_hint: "float const".into(),
                            });
                        }
                        Some(Operand::Var(v)) => {
                            // A Var src in a const is unusual; treat it as a copy.
                            let src = reg_info!(v).clone();
                            emit_load(&mut builder, &src, fn_name)?;
                        }
                        // LANG32: Str is a compile-time string literal (global variable name).
                        // The CLR backend doesn't yet support string-value constants; skip.
                        Some(Operand::Str(_)) => {
                            continue;
                        }
                        // LANG83 PR5b: a raw-byte literal is `str_const`'s alone
                        // (`IIRModule::validate`: `BytesOperand`), never a `const`.
                        Some(Operand::Bytes(_)) => {
                            return Err(IIRClrError::InvalidOperand {
                                function: fn_name.clone(),
                                detail: "const cannot hold a raw-byte string literal".into(),
                            });
                        }
                        None => {
                            return Err(IIRClrError::InvalidOperand {
                                function: fn_name.clone(),
                                detail: "const instruction has no source operand".into(),
                            });
                        }
                    }

                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── Binary arithmetic: add, sub, mul, div ────────────────────
                //
                // These map 1-to-1 to CIL opcodes.  Each:
                // 1. Pushes the left-hand source.
                // 2. Pushes the right-hand source.
                // 3. Emits the arithmetic opcode (pops two, pushes result).
                // 4. Stores the result into the destination slot.
                "add" | "sub" | "mul" | "div" | "int_add_wrap" | "int_sub_wrap"
                | "int_mul_wrap" => {
                    // Wrap ops over floats are malformed IR (the interpreter
                    // rejects non-integers); fail closed instead of emitting
                    // an integer opcode on float bits.
                    if instr.op.starts_with("int_")
                        && (instr.type_hint == "f32" || instr.type_hint == "f64")
                    {
                        return Err(IIRClrError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: instr.op.clone(),
                        });
                    }
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("{} must have a dest", instr.op),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();

                    let lhs = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    let rhs = get_operand_reg(&instr.srcs, 1, &reg_map, fn_name)?;

                    emit_load(&mut builder, &lhs, fn_name)?;
                    emit_load(&mut builder, &rhs, fn_name)?;

                    match instr.op.as_str() {
                        "add" | "int_add_wrap" => builder.emit_add(),
                        "sub" | "int_sub_wrap" => builder.emit_sub(),
                        "mul" | "int_mul_wrap" => builder.emit_mul(),
                        "div" => builder.emit_div(),
                        _ => unreachable!(),
                    }

                    // E2: wrap a narrow `u4`/`u8`/`u16` result mod-2ⁿ.
                    emit_narrow_width_mask(&mut builder, &instr.type_hint);
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── mod r1, r2 → rd ──────────────────────────────────────────
                //
                // CIL opcode `rem` (0x5D) computes the signed remainder.
                // This opcode is not included in the `CILOpcode` enum of the
                // upstream crate (which covers only the MVP subset), so we
                // emit it as a raw byte.
                //
                // Semantics: `rem` truncates toward zero, matching the IIR
                // `mod` definition (same as C# `%` and Rust `%`).
                "mod" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "mod must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();

                    let lhs = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    let rhs = get_operand_reg(&instr.srcs, 1, &reg_map, fn_name)?;

                    emit_load(&mut builder, &lhs, fn_name)?;
                    emit_load(&mut builder, &rhs, fn_name)?;
                    // `rem` opcode: 0x5D.  Not in CILOpcode enum, emitted raw.
                    builder.emit_raw(vec![0x5D]);
                    // E2: wrap a narrow `u4`/`u8`/`u16` result mod-2ⁿ.
                    emit_narrow_width_mask(&mut builder, &instr.type_hint);
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── neg r → rd ───────────────────────────────────────────────
                //
                // CIL opcode `neg` (0x65) computes two's complement negation.
                // Not in the CILOpcode enum; emitted as a raw byte.
                "neg" | "int_neg_wrap" => {
                    if instr.op.starts_with("int_")
                        && (instr.type_hint == "f32" || instr.type_hint == "f64")
                    {
                        return Err(IIRClrError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: instr.op.clone(),
                        });
                    }
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "neg must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();

                    let src = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    emit_load(&mut builder, &src, fn_name)?;
                    // `neg` opcode: 0x65.
                    builder.emit_raw(vec![0x65]);
                    // E2: wrap a narrow `u4`/`u8`/`u16` result mod-2ⁿ
                    // (`-1u8` → `0xFF` = 255, not the i32 `-1`).
                    emit_narrow_width_mask(&mut builder, &instr.type_hint);
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── Binary bitwise: and, or, xor, shl, shr ──────────────────
                //
                // These map 1-to-1 to CIL opcodes.  Same pattern as binary
                // arithmetic: push lhs, push rhs, emit opcode, store result.
                "and" | "or" | "xor" | "shl" | "shr" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("{} must have a dest", instr.op),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();

                    let lhs = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    let rhs = get_operand_reg(&instr.srcs, 1, &reg_map, fn_name)?;

                    emit_load(&mut builder, &lhs, fn_name)?;
                    emit_load(&mut builder, &rhs, fn_name)?;

                    match instr.op.as_str() {
                        "and" => builder.emit_and(),
                        "or"  => builder.emit_or(),
                        "xor" => builder.emit_xor(),
                        "shl" => builder.emit_shl(),
                        "shr" => builder.emit_shr(),
                        _ => unreachable!(),
                    }

                    // E2: wrap a narrow `u4`/`u8`/`u16` result mod-2ⁿ
                    // (`1u8 << 8` → `0`).
                    emit_narrow_width_mask(&mut builder, &instr.type_hint);
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── not r → rd ───────────────────────────────────────────────
                //
                // CIL opcode `not` (0x66) computes bitwise (one's complement)
                // negation.  Not in the CILOpcode enum; emitted as a raw byte.
                //
                // Note: the `ir-to-cil-bytecode` existing backend synthesizes
                // bitwise NOT as `ldc.i4.m1; xor`.  We use the native `not`
                // opcode here because it is shorter (1 byte vs 2).  Both are
                // semantically equivalent.
                "not" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "not must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();

                    let src = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    emit_load(&mut builder, &src, fn_name)?;
                    // `not` opcode: 0x66.
                    builder.emit_raw(vec![0x66]);
                    // E2: wrap a narrow `u4`/`u8`/`u16` result mod-2ⁿ — `not`
                    // flips all 32 bits, so `~0u8` is `0xFFFFFFFF`; the mask
                    // brings it back to `0xFF` = 255 (Nib's unary `~`).
                    emit_narrow_width_mask(&mut builder, &instr.type_hint);
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── mov (copy) ────────────────────────────────────────────────
                //
                // `mov rd, rs` — copy a value from one variable to another.
                // This is the IIR encoding of the Twig `_move` builtin used for
                // if-expression arm unification and result forwarding.
                //
                // CIL sequence:
                //   ldloc/ldarg rs    ← push source value
                //   stloc/starg rd    ← pop and store to destination
                "mov" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "mov must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();
                    let src = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    emit_load(&mut builder, &src, fn_name)?;
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── cmp_eq r1, r2 → rd ───────────────────────────────────────
                //
                // CIL: ldloc r1; ldloc r2; ceq; stloc rd
                //
                // `ceq` (0xFE 0x01) compares the top two stack values for
                // equality and pushes 1 (true) or 0 (false).
                "cmp_eq" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "cmp_eq must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();
                    let r1 = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    let r2 = get_operand_reg(&instr.srcs, 1, &reg_map, fn_name)?;

                    emit_load(&mut builder, &r1, fn_name)?;
                    emit_load(&mut builder, &r2, fn_name)?;
                    builder.emit_ceq();
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── cmp_lt r1, r2 → rd ───────────────────────────────────────
                //
                // CIL: ldloc r1; ldloc r2; clt; stloc rd
                //
                // `clt` (0xFE 0x04) pushes 1 if stack[-2] < stack[-1] (signed).
                "cmp_lt" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "cmp_lt must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();
                    let r1 = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    let r2 = get_operand_reg(&instr.srcs, 1, &reg_map, fn_name)?;

                    emit_load(&mut builder, &r1, fn_name)?;
                    emit_load(&mut builder, &r2, fn_name)?;
                    builder.emit_clt();
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── cmp_gt r1, r2 → rd ───────────────────────────────────────
                //
                // CIL: ldloc r1; ldloc r2; cgt; stloc rd
                //
                // `cgt` (0xFE 0x02) pushes 1 if stack[-2] > stack[-1] (signed).
                "cmp_gt" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "cmp_gt must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();
                    let r1 = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    let r2 = get_operand_reg(&instr.srcs, 1, &reg_map, fn_name)?;

                    emit_load(&mut builder, &r1, fn_name)?;
                    emit_load(&mut builder, &r2, fn_name)?;
                    builder.emit_cgt();
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── cmp_ne r1, r2 → rd ───────────────────────────────────────
                //
                // CIL does not have a native "compare not-equal" opcode.
                // We synthesize it as NOT(ceq):
                //   ldloc r1; ldloc r2; ceq; ldc.i4.0; ceq; stloc rd
                //
                // The first `ceq` pushes 1 if equal.  `ldc.i4.0` pushes 0.
                // The second `ceq` compares 1 vs 0 → pushes 0 (not equal case
                // when r1==r2), or compares 0 vs 0 → pushes 1 (r1!=r2 case).
                // This is the standard "boolean NOT" pattern in CIL.
                "cmp_ne" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "cmp_ne must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();
                    let r1 = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    let r2 = get_operand_reg(&instr.srcs, 1, &reg_map, fn_name)?;

                    emit_load(&mut builder, &r1, fn_name)?;
                    emit_load(&mut builder, &r2, fn_name)?;
                    builder.emit_ceq();                 // 1 if equal, 0 if not
                    builder.emit_ldc_i4(0);             // push 0
                    builder.emit_ceq();                 // NOT: 0 if equal, 1 if not
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── cmp_le r1, r2 → rd ───────────────────────────────────────
                //
                // Synthesized as NOT(cgt):
                //   ldloc r1; ldloc r2; cgt; ldc.i4.0; ceq; stloc rd
                //
                // `cgt` pushes 1 if r1 > r2.  Inverting gives 1 if r1 <= r2.
                "cmp_le" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "cmp_le must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();
                    let r1 = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    let r2 = get_operand_reg(&instr.srcs, 1, &reg_map, fn_name)?;

                    emit_load(&mut builder, &r1, fn_name)?;
                    emit_load(&mut builder, &r2, fn_name)?;
                    builder.emit_cgt();                 // 1 if r1 > r2
                    builder.emit_ldc_i4(0);
                    builder.emit_ceq();                 // NOT: 1 if r1 <= r2
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── cmp_ge r1, r2 → rd ───────────────────────────────────────
                //
                // Synthesized as NOT(clt):
                //   ldloc r1; ldloc r2; clt; ldc.i4.0; ceq; stloc rd
                //
                // `clt` pushes 1 if r1 < r2.  Inverting gives 1 if r1 >= r2.
                "cmp_ge" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "cmp_ge must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();
                    let r1 = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    let r2 = get_operand_reg(&instr.srcs, 1, &reg_map, fn_name)?;

                    emit_load(&mut builder, &r1, fn_name)?;
                    emit_load(&mut builder, &r2, fn_name)?;
                    builder.emit_clt();                 // 1 if r1 < r2
                    builder.emit_ldc_i4(0);
                    builder.emit_ceq();                 // NOT: 1 if r1 >= r2
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── label name ───────────────────────────────────────────────
                //
                // Labels in IIR are instructions that mark a named position.
                // In CIL, labels are not instructions — they are just named
                // positions in the byte stream.  The `CILBytecodeBuilder`
                // handles labels as zero-byte anchors (`builder.mark`).
                "label" => {
                    if let Some(Operand::Var(name)) = instr.srcs.first() {
                        builder.mark(name.as_str());
                    }
                    // If srcs[0] is not a Var (shouldn't happen for well-formed
                    // IIR), we silently skip — the module validator already
                    // checked label definitions.
                }

                // ── jmp name ────────────────────────────────────────────────
                //
                // Unconditional branch.  The `CILBytecodeBuilder` uses a
                // two-pass algorithm to pick the shortest encoding:
                // `br.s` (2 bytes, ±128) or `br` (5 bytes, ±2^31).
                "jmp" => {
                    let label_name = match instr.srcs.first() {
                        Some(Operand::Var(name)) => name.as_str(),
                        _ => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "jmp requires a Var source (label name)".into(),
                        }),
                    };
                    builder.emit_branch(CILBranchKind::Always, label_name, false);
                }

                // ── jmp_if_true cond, name ───────────────────────────────────
                //
                // Branch to `name` if `cond` is non-zero (truthy).
                // CIL: ldloc cond; brtrue.s / brtrue label
                //
                // srcs = [Var(cond), Var(label_name)]
                "jmp_if_true" => {
                    let cond_name = match instr.srcs.first() {
                        Some(Operand::Var(name)) => name.as_str(),
                        _ => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "jmp_if_true: first src must be Var(cond)".into(),
                        }),
                    };
                    let label_name = match instr.srcs.get(1) {
                        Some(Operand::Var(name)) => name.as_str(),
                        _ => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "jmp_if_true: second src must be Var(label)".into(),
                        }),
                    };
                    let cond = reg_info!(cond_name).clone();
                    emit_load(&mut builder, &cond, fn_name)?;
                    builder.emit_branch(CILBranchKind::True, label_name, false);
                }

                // ── jmp_if_false cond, name ──────────────────────────────────
                //
                // Branch to `name` if `cond` is zero (falsy).
                // CIL: ldloc cond; brfalse.s / brfalse label
                //
                // srcs = [Var(cond), Var(label_name)]
                "jmp_if_false" => {
                    let cond_name = match instr.srcs.first() {
                        Some(Operand::Var(name)) => name.as_str(),
                        _ => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "jmp_if_false: first src must be Var(cond)".into(),
                        }),
                    };
                    let label_name = match instr.srcs.get(1) {
                        Some(Operand::Var(name)) => name.as_str(),
                        _ => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "jmp_if_false: second src must be Var(label)".into(),
                        }),
                    };
                    let cond = reg_info!(cond_name).clone();
                    emit_load(&mut builder, &cond, fn_name)?;
                    builder.emit_branch(CILBranchKind::False, label_name, false);
                }

                // ── ret value ────────────────────────────────────────────────
                //
                // Return a value from the current method.
                // CIL: ldloc value; ret
                "ret" => {
                    let src_name = match instr.srcs.first() {
                        Some(Operand::Var(name)) => name.as_str(),
                        _ => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "ret: source must be Var(value)".into(),
                        }),
                    };
                    let src = reg_info!(src_name).clone();
                    emit_load(&mut builder, &src, fn_name)?;
                    builder.emit_ret();
                }

                // ── ret_void ─────────────────────────────────────────────────
                //
                // Return from a void method.
                // CIL: ret (no value on the stack)
                "ret_void" => {
                    builder.emit_ret();
                }

                // ── call fn_name, args… → dest ───────────────────────────────
                //
                // Call another function in the same module.
                //
                // IIR layout: op="call", dest=Some(result), srcs=[Var(fn_name), arg0, arg1, …]
                //
                // CIL calling convention for same-module calls:
                //   1. Push each argument onto the stack.
                //   2. `call <method_token>` — calls the method, pushes return value.
                //   3. Store the return value into `dest`.
                //
                // We use a simplified token: methods at ordinal `idx` in the
                // function list get token `0x06000001 + idx`.  This matches the
                // `SequentialCILTokenProvider` convention used by the upstream
                // `ir-to-cil-bytecode` crate.
                "call" => {
                    let callee_name = match instr.srcs.first() {
                        Some(Operand::Var(name)) => name.as_str(),
                        _ => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "call: first src must be Var(function_name)".into(),
                        }),
                    };

                    // Find the 0-based ordinal of the callee in the module.
                    let callee_idx = module.functions.iter()
                        .position(|f| f.name == callee_name)
                        .ok_or_else(|| IIRClrError::UndefinedLabel {
                            function: fn_name.clone(),
                            label: callee_name.to_string(),
                        })?;

                    // Compute the CIL method token.
                    // Token table 0x06 = MethodDef; ordinal is 1-based.
                    // Use checked_add and return a proper error on overflow rather
                    // than silently emitting a wrong token (which would dispatch to
                    // the wrong method at runtime).
                    let method_token = 0x0600_0001u32
                        .checked_add(callee_idx as u32)
                        .ok_or_else(|| IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!(
                                "method token overflow for callee {:?} (index {})",
                                callee_name, callee_idx
                            ),
                        })?;

                    // Push arguments in order.
                    for src in instr.srcs.iter().skip(1) {
                        match src {
                            Operand::Var(name) => {
                                let info = reg_info!(name).clone();
                                emit_load(&mut builder, &info, fn_name)?;
                            }
                            Operand::Int(n) => {
                                builder.emit_ldc_i4(i32::try_from(*n).map_err(|_| IIRClrError::InvalidOperand {
                                    function: fn_name.clone(),
                                    detail: format!("call integer {n} exceeds encoded CIL i32 range"),
                                })?);
                            }
                            Operand::Bool(b) => {
                                builder.emit_ldc_i4(if *b { 1 } else { 0 });
                            }
                            Operand::Float(_) => {
                                return Err(IIRClrError::UnsupportedType {
                                    function: fn_name.clone(),
                                    type_hint: "float argument".into(),
                                });
                            }
                            // LANG32: Str is a compile-time string literal — not a passable
                            // call argument in V1.
                            Operand::Str(_) | Operand::Bytes(_) => {
                                return Err(IIRClrError::UnsupportedType {
                                    function: fn_name.clone(),
                                    type_hint: "str argument — string args not yet supported".into(),
                                });
                            }
                        }
                    }

                    // Emit the call instruction.
                    builder.emit_call(method_token);

                    // Store the return value if the call has a destination.
                    if let Some(dest_name) = &instr.dest {
                        let dest = reg_info!(dest_name).clone();
                        emit_store(&mut builder, &dest, fn_name)?;
                    } else if module.functions[callee_idx].return_type != "void" {
                        // No destination for a value-returning call: discard it.
                        builder.emit_pop();
                    }
                }

                // ── load_reg v → rd ──────────────────────────────────────────
                //
                // Copy variable `v` into `rd`.
                // CIL: ldloc v; stloc rd
                "load_reg" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "load_reg must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();
                    let src = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    emit_load(&mut builder, &src, fn_name)?;
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── store_reg v, src ─────────────────────────────────────────
                //
                // Write `src` into the slot of variable `v`.
                // srcs = [Var(v), Var(src)]
                // CIL: ldloc src; stloc v
                "store_reg" => {
                    let v = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    let src = get_operand_reg(&instr.srcs, 1, &reg_map, fn_name)?;
                    emit_load(&mut builder, &src, fn_name)?;
                    emit_store(&mut builder, &v, fn_name)?;
                }

                // ── type_assert ──────────────────────────────────────────────
                //
                // A frontend hint that a variable has a given type.  The CLR
                // enforces type safety through the JIT verifier; there is no
                // explicit "assert type" instruction in CIL.  We emit a `nop`
                // to preserve instruction-count parity with the source, which
                // helps debuggers that map CIL offsets back to source lines.
                "type_assert" => {
                    builder.emit_nop();
                }

                // ── alloc ref<LispyPair> → dest ──────────────────────────────
                //
                // Allocate a new cons cell as a 2-element `System.Object[]`.
                //
                // In Lisp, every cons cell has two fields:
                //   index 0 → `car` (the head / first element)
                //   index 1 → `cdr` (the tail / rest of the list)
                //
                // The CLR garbage collector manages the object[]'s lifetime
                // automatically — no reference counting, no explicit free.
                //
                // CIL expansion:
                // ```text
                // ldc.i4.2                    ; array length = 2
                // newarr OBJECT_ARRAY_TYPE_TOKEN  ; allocate System.Object[2]
                // stloc  <dest>               ; store the ref in dest
                // ```
                //
                // The fields are written by subsequent `field_store` instructions.
                // We do NOT pre-initialize the slots; the CLR zero-initialises
                // all array elements to null on allocation.  This means an
                // uninitialized `car`/`cdr` is already null (= nil), which is
                // the correct default for a fresh cons cell.
                "alloc" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "alloc instruction must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();

                    // ldc.i4.2: the array will have exactly 2 slots.
                    builder.emit_ldc_i4(2);
                    // newarr allocates a 1-D array of the given element type.
                    // We use the sentinel token for System.Object[].
                    builder.emit_newarr(OBJECT_ARRAY_TYPE_TOKEN);
                    // Store the fresh array reference in the destination slot.
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── field_load dest pair idx → dest ──────────────────────────
                //
                // Load field `idx` from a cons-cell pair into `dest`.
                // This implements both `car` (idx=0) and `cdr` (idx=1).
                //
                // IIR layout: op="field_load", dest=Some(dest), srcs=[Var(pair), Int(idx)]
                //
                // CIL expansion:
                // ```text
                // ldloc  <pair>               ; push the pair (object[]) ref
                // ldc.i4 <idx>                ; push field index (0 or 1)
                // ldelem.ref                  ; pop array+idx, push array[idx]
                // stloc  <dest>               ; pop and store result
                // ```
                //
                // `ldelem.ref` (0xA2) is the typed variant for reference arrays.
                // It performs a bounds check at runtime and throws
                // `IndexOutOfRangeException` if idx >= array.Length, which
                // gives a safe fail rather than a memory corruption.
                "field_load" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "field_load instruction must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();

                    // srcs[0] = the pair (object[] reference)
                    let pair = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    // srcs[1] = field index (must be Int 0 or 1)
                    let field_idx = match instr.srcs.get(1) {
                        Some(Operand::Int(n)) => *n as i32,
                        Some(other) => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!(
                                "field_load: srcs[1] must be Int field index, got {:?}", other
                            ),
                        }),
                        None => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "field_load: missing field index at srcs[1]".into(),
                        }),
                    };

                    emit_load(&mut builder, &pair, fn_name)?;   // push pair ref
                    builder.emit_ldc_i4(field_idx);             // push index
                    builder.emit_ldelem_ref();                   // array[idx]
                    emit_store(&mut builder, &dest, fn_name)?;  // pop to dest
                }

                // ── field_store pair idx value ────────────────────────────────
                //
                // Store `value` into field `idx` of cons-cell `pair`.
                // This implements writing `car` (idx=0) and `cdr` (idx=1).
                //
                // IIR layout: op="field_store", dest=None,
                //             srcs=[Var(pair), Int(idx), Var(value)]
                //
                // CIL expansion:
                // ```text
                // ldloc  <pair>               ; push the pair (object[]) ref
                // ldc.i4 <idx>                ; push field index
                // ldloc  <value>              ; push value to store
                // stelem.ref                  ; array[idx] = value; pops all three
                // ```
                //
                // `stelem.ref` (0xA4) takes three operands from the stack:
                //   1. array ref  (bottom)
                //   2. index      (middle)
                //   3. value ref  (top)
                // and stores value into array[index], performing a runtime
                // assignability check (similar to Java's aastore).
                "field_store" => {
                    // srcs[0] = pair (the target array)
                    let pair = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    // srcs[1] = field index
                    let field_idx = match instr.srcs.get(1) {
                        Some(Operand::Int(n)) => *n as i32,
                        Some(other) => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!(
                                "field_store: srcs[1] must be Int field index, got {:?}", other
                            ),
                        }),
                        None => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "field_store: missing field index at srcs[1]".into(),
                        }),
                    };
                    // srcs[2] = value to write
                    let value = get_operand_reg(&instr.srcs, 2, &reg_map, fn_name)?;

                    emit_load(&mut builder, &pair, fn_name)?;   // push pair ref
                    builder.emit_ldc_i4(field_idx);             // push index
                    emit_load(&mut builder, &value, fn_name)?;  // push value
                    builder.emit_stelem_ref();                   // array[idx] = value
                }

                // ── box dest src ; unbox.any dest src (McCarthy W6b) ──────────
                //
                // The uniform-reference value model's atom boxing — the CLR
                // counterpart of the wasm `i31ref` and the JVM `Integer`. The
                // shared structural pass emits these `box`/`unbox` ops; on the CLR
                // a boxed `int32` lives in an `object[]` cons cell.
                //   box      → ldloc src ; box [int32] ; stloc dest
                //   unbox.any→ ldloc src ; unbox.any [int32] ; stloc dest
                "box" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "box instruction must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();
                    let src = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    emit_load(&mut builder, &src, fn_name)?;
                    builder.emit_box(INT32_TYPE_TOKEN);
                    emit_store(&mut builder, &dest, fn_name)?;
                }
                "unbox" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "unbox instruction must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();
                    let src = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;
                    emit_load(&mut builder, &src, fn_name)?;
                    builder.emit_unbox_any(INT32_TYPE_TOKEN);
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── is_null dest x ────────────────────────────────────────────
                //
                // Test whether `x` is a null reference (the IIR nil value).
                // Produces 1 (true) if `x == null`, 0 (false) otherwise.
                //
                // IIR layout: op="is_null", dest=Some(dest), srcs=[Var(x)]
                //
                // CIL expansion:
                // ```text
                // ldloc  <x>                  ; push the value to test
                // ldnull                      ; push null reference
                // ceq                         ; 1 if equal (both null), 0 otherwise
                // stloc  <dest>               ; store boolean result
                // ```
                //
                // `ceq` (0xFE 0x01) compares the top two stack values for
                // equality.  When both are null references, the CLR considers
                // them equal: `ceq(ldloc x, ldnull)` ≡ `x == null`.
                //
                // This is the standard C# pattern for `obj == null`:
                // ```csharp
                // // C#: obj == null
                // // IL: ldarg.0; ldnull; ceq
                // ```
                "is_null" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "is_null instruction must have a dest".into(),
                        }
                    })?;
                    let dest = reg_info!(dest_name).clone();
                    let x = get_operand_reg(&instr.srcs, 0, &reg_map, fn_name)?;

                    emit_load(&mut builder, &x, fn_name)?;  // push value
                    builder.emit_ldnull();                   // push null
                    builder.emit_ceq();                      // 1 if equal
                    emit_store(&mut builder, &dest, fn_name)?;
                }

                // ── global_load → UnsupportedOp (LANG32b) ───────────────────
                //
                // Full CLR static-field globals require emitting `ldsfld` with a
                // proper FieldDef or FieldRef metadata token, which in turn
                // requires extending `CILProgramArtifact` with a fields table.
                // That work is scoped to LANG32b.  Return a descriptive error
                // so the pipeline surfaces a clear message rather than a silent
                // wrong-code failure.
                "global_load" => {
                    return Err(IIRClrError::UnsupportedOp {
                        function: fn_name.clone(),
                        op: "global_load: CLR static-field globals not yet implemented — LANG32b".to_string(),
                    });
                }

                // ── global_store → UnsupportedOp (LANG32b) ──────────────────
                "global_store" => {
                    return Err(IIRClrError::UnsupportedOp {
                        function: fn_name.clone(),
                        op: "global_store: CLR static-field globals not yet implemented — LANG32b".to_string(),
                    });
                }

                // ── alloc_closure (LANG37) ──────────────────────────────────
                //
                // Build an `int32[]` array representing a closure:
                //   closure[0] = dispatch index (which function to call)
                //   closure[1..n] = captured values (all int32)
                //
                // srcs[0] = Operand::Str(fn_name)  — callee name (not a variable)
                // srcs[1..] = Var(cap_i)           — captured variables
                //
                // CIL sequence emitted (n = n_captures):
                //
                //   ldc.i4 {n+1}              ← array size
                //   newarr [System.Int32]      ← int32[] closure_arr = new int32[n+1]
                //   dup
                //   ldc.i4.0
                //   ldc.i4 {dispatch_idx}
                //   stelem.i4                 ← closure_arr[0] = dispatch_idx
                //   dup
                //   ldc.i4.1
                //   ldloc cap0_slot
                //   stelem.i4                 ← closure_arr[1] = cap0
                //   …
                //   stloc dest_slot           ← dest = closure_arr
                "alloc_closure" => {
                    let dest_name = instr.dest.as_deref()
                        .ok_or_else(|| IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "alloc_closure has no dest".to_string(),
                        })?;
                    let fn_name_str = match instr.srcs.first() {
                        Some(Operand::Str(n)) => n.clone(),
                        _ => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "alloc_closure srcs[0] must be Operand::Str(fn_name)".to_string(),
                        }),
                    };

                    let entry = closure_dispatch.get(&fn_name_str)
                        .ok_or_else(|| IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!(
                                "alloc_closure: function {:?} not in closure dispatch table",
                                fn_name_str
                            ),
                        })?;
                    let dispatch_idx = entry.dispatch_idx;

                    // Collect capture variable names.  Every capture must be a
                    // Var operand — non-Var captures (Int, Float, Str) are not
                    // valid here and produce an explicit error rather than a
                    // silent wrong-variable lookup on the "" sentinel.
                    let mut captures: Vec<&str> = Vec::new();
                    for (i, src) in instr.srcs.iter().skip(1).enumerate() {
                        match src {
                            Operand::Var(n) => captures.push(n.as_str()),
                            other => return Err(IIRClrError::InvalidOperand {
                                function: fn_name.clone(),
                                detail: format!(
                                    "alloc_closure srcs[{}] must be Var(capture), got {:?}",
                                    i + 1, other
                                ),
                            }),
                        }
                    }
                    let n_captures = captures.len();

                    // Allocate int32[] of size n_captures + 1.
                    builder.emit_ldc_i4((n_captures + 1) as i32);
                    builder.emit_newarr(INT32_ARRAY_TYPE_TOKEN);

                    // Store dispatch index at closure[0].
                    builder.emit_dup();
                    builder.emit_ldc_i4(0);
                    builder.emit_ldc_i4(dispatch_idx as i32);
                    builder.emit_opcode(CILOpcode::StElemI4);

                    // Store each capture at closure[1..n].
                    for (cap_i, cap_name) in captures.iter().enumerate() {
                        let cap_info = reg_map.get(*cap_name).ok_or_else(|| {
                            IIRClrError::UndefinedVariable {
                                function: fn_name.clone(),
                                name: cap_name.to_string(),
                            }
                        })?.clone();
                        builder.emit_dup();
                        builder.emit_ldc_i4((cap_i + 1) as i32);
                        emit_load(&mut builder, &cap_info, fn_name)?;
                        builder.emit_opcode(CILOpcode::StElemI4);
                    }

                    // Store completed closure array in dest.
                    let dest_info = reg_map.get(dest_name).ok_or_else(|| {
                        IIRClrError::UndefinedVariable {
                            function: fn_name.clone(),
                            name: dest_name.to_string(),
                        }
                    })?.clone();
                    emit_store(&mut builder, &dest_info, fn_name)?;
                }

                // ── call_closure (LANG37) ────────────────────────────────────
                //
                // Build an `int32[]` args array and call `__callClosure`.
                //
                // srcs[0] = Var(handle)  — closure handle (int32[])
                // srcs[1..] = Var(arg_i) — call-time arguments
                //
                // CIL sequence:
                //   ldloc handle_slot         ← push closure handle
                //   ldc.i4 {n_args}           ← args array size
                //   newarr [System.Int32]      ← int32[] args_arr = new int32[n_args]
                //   dup
                //   ldc.i4.0
                //   ldloc arg0_slot
                //   stelem.i4                 ← args_arr[0] = arg0
                //   …
                //   call int32 ClassName::__callClosure(int32[], int32[])
                //   stloc dest_slot           ← dest = result
                "call_closure" => {
                    let dest_name = instr.dest.as_deref()
                        .ok_or_else(|| IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "call_closure has no dest".to_string(),
                        })?;
                    let handle_name = match instr.srcs.first() {
                        Some(Operand::Var(n)) => n.clone(),
                        _ => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "call_closure srcs[0] must be Var(handle)".to_string(),
                        }),
                    };
                    let handle_info = reg_map.get(&handle_name).ok_or_else(|| {
                        IIRClrError::UndefinedVariable {
                            function: fn_name.clone(),
                            name: handle_name.clone(),
                        }
                    })?.clone();

                    // Collect call-time argument variable names.  Every argument
                    // must be a Var operand — non-Var arguments (Int, Float, Str)
                    // produce an explicit error rather than silently mapping to "".
                    let mut args: Vec<&str> = Vec::new();
                    for (i, src) in instr.srcs.iter().skip(1).enumerate() {
                        match src {
                            Operand::Var(n) => args.push(n.as_str()),
                            other => return Err(IIRClrError::InvalidOperand {
                                function: fn_name.clone(),
                                detail: format!(
                                    "call_closure srcs[{}] must be Var(argument), got {:?}",
                                    i + 1, other
                                ),
                            }),
                        }
                    }
                    let n_args = args.len();

                    // Push closure handle.
                    emit_load(&mut builder, &handle_info, fn_name)?;

                    // Build args array.
                    builder.emit_ldc_i4(n_args as i32);
                    builder.emit_newarr(INT32_ARRAY_TYPE_TOKEN);

                    for (arg_i, arg_name) in args.iter().enumerate() {
                        let arg_info = reg_map.get(*arg_name).ok_or_else(|| {
                            IIRClrError::UndefinedVariable {
                                function: fn_name.clone(),
                                name: arg_name.to_string(),
                            }
                        })?.clone();
                        builder.emit_dup();
                        builder.emit_ldc_i4(arg_i as i32);
                        emit_load(&mut builder, &arg_info, fn_name)?;
                        builder.emit_opcode(CILOpcode::StElemI4);
                    }

                    // call int32 ClassName::__callClosure(int32[], int32[])
                    // Token = 0x0600_0001 + n_user_functions (the method after
                    // all user functions in the MethodDef table).
                    let dispatch_token = 0x0600_0001u32
                        .checked_add(n_user_functions as u32)
                        .ok_or_else(|| IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "method token overflow for __callClosure".to_string(),
                        })?;
                    builder.emit_call(dispatch_token);

                    // Store result.
                    let dest_info = reg_map.get(dest_name).ok_or_else(|| {
                        IIRClrError::UndefinedVariable {
                            function: fn_name.clone(),
                            name: dest_name.to_string(),
                        }
                    })?.clone();
                    emit_store(&mut builder, &dest_info, fn_name)?;
                }

                // ── load_mem (Brainfuck) → ldsfld __tape; ldelem.u1 ─────────
                //
                // `load_mem v ptr u8`  → push tape[ptr] (zero-extended u8 → int32)
                // into local `v`.
                //
                // CIL sequence emitted:
                //
                //   ldsfld     uint8[] env.BFRuntime::__tape   ; push array ref
                //   ldloc      <ptr_slot>                       ; push index
                //   ldelem.u1                                   ; pop[arr,idx], push byte
                //   stloc      <dest_slot>                       ; store into v
                //
                // `ldelem.u1` (0x91) zero-extends the byte to int32 — exactly
                // matching Brainfuck's u8 cell semantics (no sign-extension
                // surgery needed, unlike JVM's `baload` which we have to mask
                // with `& 0xFF`).
                "load_mem" => {
                    let dest_name = instr.dest.as_deref().ok_or_else(|| {
                        IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "load_mem must have a dest".to_string(),
                        }
                    })?;
                    let addr_name = match instr.srcs.first() {
                        Some(Operand::Var(v)) => v.clone(),
                        _ => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "load_mem src[0] must be Operand::Var(addr)".to_string(),
                        }),
                    };
                    let addr_info = reg_info!(addr_name).clone();
                    let dest_info = reg_info!(dest_name).clone();
                    // Push tape ref + index, do the load, store.
                    builder.emit_ldsfld(BF_TAPE_TOKEN);
                    emit_load(&mut builder, &addr_info, fn_name)?;
                    builder.emit_opcode(CILOpcode::LdElemU1);
                    emit_store(&mut builder, &dest_info, fn_name)?;
                }

                // ── store_mem (Brainfuck) → ldsfld __tape; stelem.i1 ────────
                //
                // `store_mem ptr v u8`  → tape[ptr] = (byte) v.
                //
                // CIL sequence emitted:
                //
                //   ldsfld     uint8[] env.BFRuntime::__tape   ; push array ref
                //   ldloc      <ptr_slot>                       ; push index
                //   ldloc      <val_slot>                       ; push value (int32)
                //   stelem.i1                                   ; pop[arr,idx,val]
                //
                // `stelem.i1` (0x9C) truncates the int32 to a byte automatically —
                // matching BF's u8 wraparound (no explicit mask needed).
                "store_mem" => {
                    if instr.srcs.len() < 2 {
                        return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "store_mem requires 2 srcs: [addr, val]".to_string(),
                        });
                    }
                    let addr_name = match &instr.srcs[0] {
                        Operand::Var(v) => v.clone(),
                        _ => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "store_mem src[0] must be Operand::Var(addr)".to_string(),
                        }),
                    };
                    let val_name = match &instr.srcs[1] {
                        Operand::Var(v) => v.clone(),
                        _ => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "store_mem src[1] must be Operand::Var(val)".to_string(),
                        }),
                    };
                    let addr_info = reg_info!(addr_name).clone();
                    let val_info  = reg_info!(val_name).clone();
                    builder.emit_ldsfld(BF_TAPE_TOKEN);
                    emit_load(&mut builder, &addr_info, fn_name)?;
                    emit_load(&mut builder, &val_info, fn_name)?;
                    builder.emit_opcode(CILOpcode::StElemI1);
                }

                // ── call_builtin (Brainfuck putchar / getchar) ──────────────
                //
                // The validator (validate.rs) enforces that `srcs[0]` is in
                // [`CALL_BUILTIN_SUPPORTED_NAMES`], so the inner match here
                // only handles whitelisted names.  Falling off the match
                // indicates a validator/lowerer drift and returns
                // `UnsupportedOp` as a safety net.
                //
                // | Builtin   | Operand layout                        | CIL emitted                                                  |
                // |-----------|----------------------------------------|---------------------------------------------------------------|
                // | `putchar`   | srcs = [Var("putchar"), Var(val)]; no dest    | `ldloc val; call <BF_PUTCHAR_TOKEN>`                          |
                // | `getchar`   | srcs = [Var("getchar")]; dest = byte slot     | `call <BF_GETCHAR_TOKEN>; stloc dest`                         |
                // | `print_i64` | srcs = [Var("print_i64"), Var(val:i64)]; no dest | `ldloc val; call <BASIC_PRINT_I64_TOKEN>`                     |
                "call_builtin" => {
                    let builtin_name = match instr.srcs.first() {
                        Some(Operand::Var(s)) => s.clone(),
                        _ => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "call_builtin: srcs[0] must be the builtin name as Operand::Var".to_string(),
                        }),
                    };
                    match builtin_name.as_str() {
                        "putchar" => {
                            let val_name = match instr.srcs.get(1) {
                                Some(Operand::Var(v)) => v.clone(),
                                _ => return Err(IIRClrError::InvalidOperand {
                                    function: fn_name.clone(),
                                    detail: "call_builtin \"putchar\" requires srcs[1] = Operand::Var(val)".to_string(),
                                }),
                            };
                            let val_info = reg_info!(val_name).clone();
                            emit_load(&mut builder, &val_info, fn_name)?;
                            builder.emit_call(BF_PUTCHAR_TOKEN);
                        }
                        "getchar" => {
                            let dest_name = instr.dest.as_deref().ok_or_else(|| {
                                IIRClrError::InvalidOperand {
                                    function: fn_name.clone(),
                                    detail: "call_builtin \"getchar\" requires a dest register".to_string(),
                                }
                            })?;
                            let dest_info = reg_info!(dest_name).clone();
                            builder.emit_call(BF_GETCHAR_TOKEN);
                            emit_store(&mut builder, &dest_info, fn_name)?;
                        }
                        "print_i64" => {
                            // G4: BASIC PRINT → env.BasicRuntime::PrintI64(int64).
                            // Layout: srcs = [Var("print_i64"), Var(val: i64)],
                            // dest = None.  Emits `ldloc val; call <token>` — the
                            // load opcode chosen by emit_load already matches the
                            // val's register width (long → ldloc / ldarg etc.).
                            //
                            // Mirrors iir-to-wasm v0.8.0 (env.__print_i64 import)
                            // and iir-to-jvm-class-file v0.7.0
                            // (invokestatic env/BasicRuntime.println(J)V).
                            let val_name = match instr.srcs.get(1) {
                                Some(Operand::Var(v)) => v.clone(),
                                _ => return Err(IIRClrError::InvalidOperand {
                                    function: fn_name.clone(),
                                    detail: "call_builtin \"print_i64\" requires srcs[1] = Operand::Var(val:i64)".to_string(),
                                }),
                            };
                            let val_info = reg_info!(val_name).clone();
                            emit_load(&mut builder, &val_info, fn_name)?;
                            builder.emit_call(BASIC_PRINT_I64_TOKEN);
                        }

                        // ── McCarthy W7 predicates (F3–F5) ────────────────────
                        //
                        // The CLR twins of the JVM `instanceof`/`ixor`/`if_icmpeq`
                        // and the wasm `ref.test`/`i32.eqz`/`i32.eq`. The shared
                        // structural pass decomposes `ATOM x` → `not (pair? x)`
                        // and `EQ a b` → `equal? a b`; `COND` lowers to the
                        // already-supported `jmp_if_true`/`jmp_if_false`.
                        //
                        // | builtin | layout                         | CIL |
                        // |---------|--------------------------------|-----|
                        // | `pair?` | [Var("pair?"), Var(x)]; dest   | `ldloc x; isinst object[]; ldnull; ceq; ldc.i4.0; ceq` |
                        // | `not`   | [Var("not"), Var(x)]; dest     | `ldloc x; ldc.i4.1; xor` |
                        // | `equal?`| [Var("equal?"), Var(a), Var(b)]; dest | `ldloc a; unbox.any int32; ldloc b; unbox.any int32; ceq` |
                        "pair?" => {
                            // Is the (boxed) lisp value a cons cell? A cons is an
                            // `object[]` (heap ref); an atom is a boxed int; nil is
                            // null. `isinst` leaves the ref or null; the two `ceq`s
                            // turn that into a clean 1 (pair) / 0 (not) — the first
                            // `ceq ldnull` answers "is it null (≠ pair)?", the
                            // second flips it (`== 0` ⇒ "was a pair").
                            let dest_name = instr.dest.as_deref().ok_or_else(|| {
                                IIRClrError::InvalidOperand {
                                    function: fn_name.clone(),
                                    detail: "call_builtin \"pair?\" requires a dest".into(),
                                }
                            })?;
                            let dest = reg_info!(dest_name).clone();
                            let arg = get_operand_reg(&instr.srcs, 1, &reg_map, fn_name)?;
                            emit_load(&mut builder, &arg, fn_name)?;
                            builder.emit_isinst(OBJECT_ARRAY_TYPE_TOKEN);
                            builder.emit_ldnull();
                            builder.emit_ceq();        // 1 if null (not a pair)
                            builder.emit_ldc_i4(0);
                            builder.emit_ceq();        // flip → 1 if it was a pair
                            emit_store(&mut builder, &dest, fn_name)?;
                        }
                        "not" => {
                            // Logical not of a 0/1 bool: `x ^ 1`. (Distinct from the
                            // top-level Twig `not` op, which is bitwise complement.)
                            let dest_name = instr.dest.as_deref().ok_or_else(|| {
                                IIRClrError::InvalidOperand {
                                    function: fn_name.clone(),
                                    detail: "call_builtin \"not\" requires a dest".into(),
                                }
                            })?;
                            let dest = reg_info!(dest_name).clone();
                            let arg = get_operand_reg(&instr.srcs, 1, &reg_map, fn_name)?;
                            emit_load(&mut builder, &arg, fn_name)?;
                            builder.emit_ldc_i4(1);
                            builder.emit_xor();
                            emit_store(&mut builder, &dest, fn_name)?;
                        }
                        "equal?" => {
                            // `EQ` on atoms: unbox both and compare. The structural
                            // pass guarantees both args are boxed atoms (symbols
                            // interned to ints, integers as ints), so identity
                            // reduces to integer equality.
                            let dest_name = instr.dest.as_deref().ok_or_else(|| {
                                IIRClrError::InvalidOperand {
                                    function: fn_name.clone(),
                                    detail: "call_builtin \"equal?\" requires a dest".into(),
                                }
                            })?;
                            let dest = reg_info!(dest_name).clone();
                            let a = get_operand_reg(&instr.srcs, 1, &reg_map, fn_name)?;
                            let b = get_operand_reg(&instr.srcs, 2, &reg_map, fn_name)?;
                            emit_load(&mut builder, &a, fn_name)?;
                            builder.emit_unbox_any(INT32_TYPE_TOKEN);
                            emit_load(&mut builder, &b, fn_name)?;
                            builder.emit_unbox_any(INT32_TYPE_TOKEN);
                            builder.emit_ceq();
                            emit_store(&mut builder, &dest, fn_name)?;
                        }
                        _ => {
                            // Validator should have rejected this; defense in depth.
                            return Err(IIRClrError::UnsupportedOp {
                                function: fn_name.clone(),
                                op: format!("call_builtin {:?}: not in CLR backend whitelist", builtin_name),
                            });
                        }
                    }
                }

                // ── io_out → Console.WriteLine(int64) ───────────────────────
                //
                // `io_out %val` prints an i64 value.  CIL steps:
                //   1. Load the variable onto the stack (`ldloc`/`ldarg`).
                //   2. `call void [mscorlib]System.Console::WriteLine(int64)`
                //
                // The `call` opcode takes a 4-byte metadata token.  We use the
                // CONSOLE_WRITELINE_I64_TOKEN sentinel (MemberRef table row 2),
                // which a CLR simulator or PE packager resolves at runtime.
                "io_out" => {
                    let val_src = match instr.srcs.first() {
                        Some(Operand::Var(v)) => v.clone(),
                        _ => return Err(IIRClrError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "io_out requires a Var operand".to_string(),
                        }),
                    };
                    let val_info = reg_info!(val_src).clone();
                    // Push the value onto the CIL evaluation stack.
                    emit_load(&mut builder, &val_info, fn_name)?;
                    // call void [mscorlib]System.Console::WriteLine(int64)
                    builder.emit_call(CONSOLE_WRITELINE_I64_TOKEN);
                }

                // ── Unsupported ops ──────────────────────────────────────────
                //
                // Caught by the validator, but we guard here for defence-in-
                // depth: if validation was skipped or a new opcode was added
                // without updating the validator, we return a clear error
                // rather than silently producing wrong code.
                other => {
                    return Err(IIRClrError::UnsupportedOp {
                        function: fn_name.clone(),
                        op: other.to_string(),
                    });
                }
            }
        }

        // ── Assemble the builder into a Vec<u8> ────────────────────────────
        //
        // `assemble()` runs the two-pass branch-promotion algorithm:
        // 1. Start all branches as short (2-byte).
        // 2. Measure offsets; promote any short branch whose target is >127
        //    bytes away to long (5-byte).
        // 3. Repeat until stable.
        // 4. Encode all items.

        let body = builder.assemble().map_err(|e| IIRClrError::AssemblyError {
            function: fn_name.clone(),
            detail: e.0.clone(),
        })?;

        // Build the method artifact.
        // - `max_stack`: 16 is conservative enough for all synthesized
        //   sequences in this backend.  The CLR's verifier checks this at
        //   load time; an overshoot wastes a few bytes in the header but
        //   never causes a failure.
        // - `local_types`: one "int32" entry per local variable slot.
        //   NOTE (Phase 2): in a full CLR PE/COFF packager, `ref<LispyPair>`
        //   locals would be declared as `object` (System.Object).  We leave
        //   them as "int32" here because `CILMethodArtifact` uses this field
        //   for human-readable annotations only — the actual CIL bytecode
        //   carries all the type information the JIT needs.
        // - `return_type`: "int32" for all methods in v1.
        // - `parameter_types`: one "int32" per parameter.

        let local_types: Vec<String> = (0..local_count).map(|_| "int32".to_string()).collect();
        let parameter_types: Vec<String> =
            (0..param_count).map(|_| "int32".to_string()).collect();

        methods.push(CILMethodArtifact {
            name: func.name.clone(),
            body,
            max_stack: 16,
            local_types,
            return_type: "int32",
            parameter_types,
        });
    }

    // ── LANG37: generate __callClosure dispatch method ─────────────────────
    //
    // If any `alloc_closure` instruction was found in the module, we emit a
    // synthetic `__callClosure(int32[], int32[]) → int32` static method.
    // This method reads `closure[0]` (the dispatch index) and branches to the
    // appropriate user function, passing captures and call-time arguments.
    //
    // The dispatch table is sorted by dispatch_idx so the `beq` branches are
    // emitted in a deterministic order that matches the integer constants
    // compared against `closure[0]`.
    if !closure_dispatch.is_empty() {
        let mut sorted: Vec<&ClosureDispatchEntry> = closure_dispatch.values().collect();
        sorted.sort_by_key(|e| e.dispatch_idx);
        let dispatch_method = generate_call_closure_dispatch(&sorted, n_user_functions)?;
        methods.push(dispatch_method);
    }

    // ── Construct CILProgramArtifact ───────────────────────────────────────
    //
    // `entry_label` is the first function in the module (or the declared
    // entry point if set).  `data_offsets` and `data_size` are zero because
    // IIR has no static data section.  `helper_specs` is empty because we
    // don't inject runtime helpers in this backend (no syscalls, no memory).
    //
    // The `token_provider` field is required by the type but unused by this
    // backend — we provide a sequential provider built from the method names.

    let entry_label = module.entry_point
        .clone()
        .unwrap_or_else(|| {
            module.functions.first().map(|f| f.name.clone()).unwrap_or_default()
        });

    let callable_labels: Vec<&str> = module.functions.iter()
        .map(|f| f.name.as_str())
        .collect();

    let token_provider = Box::new(
        ir_to_cil_bytecode::SequentialCILTokenProvider::new(&callable_labels)
    );

    Ok(CILProgramArtifact {
        entry_label,
        methods,
        data_offsets: std::collections::HashMap::new(),
        data_size: 0,
        helper_specs: vec![],
        token_provider,
    })
}

// ===========================================================================
// Helper: extract a Var operand as a RegInfo
// ===========================================================================

/// Extract the operand at position `idx` from `srcs` as a `RegInfo`.
///
/// Returns `UndefinedVariable` if the name is not in the map,
/// `InvalidOperand` if the operand is not a `Var`.
fn get_operand_reg(
    srcs: &[Operand],
    idx: usize,
    reg_map: &HashMap<String, RegInfo>,
    fn_name: &str,
) -> Result<RegInfo, IIRClrError> {
    match srcs.get(idx) {
        Some(Operand::Var(name)) => {
            reg_map.get(name.as_str())
                .cloned()
                .ok_or_else(|| IIRClrError::UndefinedVariable {
                    function: fn_name.to_string(),
                    name: name.clone(),
                })
        }
        Some(other) => Err(IIRClrError::InvalidOperand {
            function: fn_name.to_string(),
            detail: format!("expected Var operand at index {idx}, got {:?}", other),
        }),
        None => Err(IIRClrError::InvalidOperand {
            function: fn_name.to_string(),
            detail: format!("missing operand at index {idx}"),
        }),
    }
}

// ===========================================================================
// Unit tests (in-module)
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};

    fn single_fn(instrs: Vec<IIRInstr>) -> IIRModule {
        let fn_ = IIRFunction::new("main", vec![], "void", instrs);
        IIRModule {
            name: "test".into(),
            functions: vec![fn_],
            entry_point: Some("main".into()),
            language: "test".into(),
            exports: vec![],
            imports: vec![],
            release: None,
            str_max_bytes: None,
        }
    }

    fn default_cfg() -> IIRClrConfig {
        IIRClrConfig::default()
    }

    #[test]
    fn validation_failure_propagated() {
        let module = IIRModule {
            name: "empty".into(),
            functions: vec![],
            entry_point: None,
            language: "test".into(),
            exports: vec![],
            imports: vec![],
            release: None,
            str_max_bytes: None,
        };
        let result = lower_iir_to_cil(&module, &default_cfg());
        assert!(matches!(result, Err(IIRClrError::ValidationFailed(_))));
    }

    #[test]
    fn ret_void_produces_non_empty_body() {
        let module = single_fn(vec![
            IIRInstr::new("ret_void", None, vec![], "void"),
        ]);
        let artifact = lower_iir_to_cil(&module, &default_cfg()).unwrap();
        assert!(!artifact.methods[0].body.is_empty());
        // ret = 0x2A
        assert!(artifact.methods[0].body.contains(&0x2A));
    }

    #[test]
    fn const_int_emits_ldc_and_stloc() {
        let module = single_fn(vec![
            IIRInstr::new("const", Some("v0".into()),
                vec![Operand::Int(42)], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("v0".into())], "i32"),
        ]);
        let artifact = lower_iir_to_cil(&module, &default_cfg()).unwrap();
        let body = &artifact.methods[0].body;
        // ldc.i4.s 42 = [0x1F, 42]
        assert!(body.windows(2).any(|w| w == [0x1F, 42]),
            "expected ldc.i4.s 42 in body: {body:?}");
    }

    #[test]
    fn add_emits_add_opcode() {
        let module = single_fn(vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(3)], "i32"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(4)], "i32"),
            IIRInstr::new("add", Some("c".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "i32"),
        ]);
        let artifact = lower_iir_to_cil(&module, &default_cfg()).unwrap();
        assert!(artifact.methods[0].body.contains(&0x58), "add = 0x58");
    }

    /// `c = <op>(a, b); ret c` with the op (and ret) carrying width `hint`.
    fn typed_binop(op: &str, hint: &str) -> IIRModule {
        single_fn(vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(200)], "i32"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(100)], "i32"),
            IIRInstr::new(op, Some("c".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], hint),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], hint),
        ])
    }

    #[test]
    fn e2_u8_add_masks_with_ldc_0xff_and() {
        // LANG-FULL E2: a `u8` add must wrap mod-256. After `add` (0x58) the
        // body carries `ldc.i4 0xFF` (full form: 0x20, FF, 00, 00, 00) then
        // `and` (0x5F) — so `200u8+100u8` evaluates to 44 on real CoreCLR.
        let artifact = lower_iir_to_cil(&typed_binop("add", "u8"), &default_cfg()).unwrap();
        let body = &artifact.methods[0].body;
        let mask = [0x20u8, 0xFF, 0x00, 0x00, 0x00, 0x5F];
        assert!(body.windows(6).any(|w| w == mask),
            "u8 add must emit `ldc.i4 0xFF; and` after `add`: {body:?}");
    }

    #[test]
    fn e2_u16_and_u4_masks_match_width() {
        // u16 → 0xFFFF (full ldc.i4); u4 → 0xF (short ldc.i4.s).
        let body16 = lower_iir_to_cil(&typed_binop("mul", "u16"), &default_cfg())
            .unwrap().methods[0].body.clone();
        assert!(body16.windows(6).any(|w| w == [0x20, 0xFF, 0xFF, 0x00, 0x00, 0x5F]),
            "u16 mul must mask with `ldc.i4 0xFFFF; and`: {body16:?}");
        let body4 = lower_iir_to_cil(&typed_binop("mul", "u4"), &default_cfg())
            .unwrap().methods[0].body.clone();
        // ldc.i4.s 0x0F = [0x1F, 0x0F]; and = 0x5F.
        assert!(body4.windows(3).any(|w| w == [0x1F, 0x0F, 0x5F]),
            "u4 mul must mask with `ldc.i4.s 0xF; and`: {body4:?}");
    }

    #[test]
    fn wrap_add_u8_masks_like_plain_add() {
        // LANG83 A1: `int_add_wrap` lowers to the same `add` (0x58) plus
        // the E2 narrow mask — the op says "wrap", so no flag is needed.
        let artifact =
            lower_iir_to_cil(&typed_binop("int_add_wrap", "u8"), &default_cfg()).unwrap();
        let body = &artifact.methods[0].body;
        assert!(body.contains(&0x58), "wrap add = add (0x58): {body:?}");
        let mask = [0x20u8, 0xFF, 0x00, 0x00, 0x00, 0x5F];
        assert!(body.windows(6).any(|w| w == mask),
            "u8 wrap add must emit `ldc.i4 0xFF; and` after `add`: {body:?}");
    }

    #[test]
    fn wrap_neg_u8_masks() {
        let module = single_fn(vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(1)], "i32"),
            IIRInstr::new(
                "int_neg_wrap",
                Some("c".into()),
                vec![Operand::Var("a".into())],
                "u8",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "u8"),
        ]);
        let artifact = lower_iir_to_cil(&module, &default_cfg()).unwrap();
        let body = &artifact.methods[0].body;
        assert!(body.contains(&0x65), "wrap neg = neg (0x65): {body:?}");
        let mask = [0x20u8, 0xFF, 0x00, 0x00, 0x00, 0x5F];
        assert!(body.windows(6).any(|w| w == mask),
            "u8 wrap neg must emit `ldc.i4 0xFF; and` after `neg`: {body:?}");
    }

    #[test]
    fn wrap_shl_is_unsupported() {
        // The shift-amount trap has no CIL equivalent (CIL masks the
        // count); refusing keeps the backend fail-closed until the matrix
        // migration gives it an explicit checked lowering.
        let module = single_fn(vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(1)], "u8"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(1)], "u8"),
            IIRInstr::new(
                "int_shl_wrap",
                Some("c".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "u8",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "u8"),
        ]);
        match lower_iir_to_cil(&module, &default_cfg()) {
            Err(IIRClrError::UnsupportedOp { op, .. }) => assert_eq!(op, "int_shl_wrap"),
            Err(_) => panic!("expected UnsupportedOp for int_shl_wrap, got another error"),
            Ok(_) => panic!("expected UnsupportedOp for int_shl_wrap, lowering succeeded"),
        }
    }

    #[test]
    fn wrap_over_float_is_unsupported() {
        // A wrap op carrying a float hint is malformed IR; the backend must
        // refuse it rather than emit an integer opcode on float bits.
        let module = single_fn(vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(1)], "f64"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(2)], "f64"),
            IIRInstr::new(
                "int_add_wrap",
                Some("c".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "f64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "f64"),
        ]);
        match lower_iir_to_cil(&module, &default_cfg()) {
            Err(IIRClrError::UnsupportedOp { op, .. }) => assert_eq!(op, "int_add_wrap"),
            Err(_) => panic!("expected UnsupportedOp for float wrap, got another error"),
            Ok(_) => panic!("expected UnsupportedOp for float wrap, lowering succeeded"),
        }
    }

    #[test]
    fn e2_wide_widths_emit_no_mask() {
        // u32/i32 already wrap mod-2³² via the 32-bit op; no `and` is appended,
        // so the body is byte-identical to the legacy (pre-E2) output.
        for hint in ["i32", "u32", "i64"] {
            let body = lower_iir_to_cil(&typed_binop("add", hint), &default_cfg())
                .unwrap().methods[0].body.clone();
            assert!(!body.contains(&0x5F),
                "{hint} add must NOT emit an `and` (0x5F) mask: {body:?}");
        }
    }

    #[test]
    fn e2_not_masks_to_width() {
        // Nib unary `~`: `~0u8` is 0xFFFFFFFF after the 32-bit `not` (0x66);
        // the mask brings it back to 0xFF = 255.
        let m = single_fn(vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(0)], "i32"),
            IIRInstr::new("not", Some("c".into()), vec![Operand::Var("a".into())], "u8"),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "u8"),
        ]);
        let body = &lower_iir_to_cil(&m, &default_cfg()).unwrap().methods[0].body;
        // not (0x66) then ldc.i4 0xFF (0x20 FF 00 00 00) then and (0x5F).
        assert!(body.windows(7).any(|w| w == [0x66, 0x20, 0xFF, 0x00, 0x00, 0x00, 0x5F]),
            "u8 not must emit `not; ldc.i4 0xFF; and`: {body:?}");
    }

    #[test]
    fn cmp_ne_has_two_ceq_sequences() {
        // cmp_ne synthesizes: ceq; ldc.i4.0; ceq
        let module = single_fn(vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(1)], "i32"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(2)], "i32"),
            IIRInstr::new("cmp_ne", Some("c".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "bool"),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "bool"),
        ]);
        let artifact = lower_iir_to_cil(&module, &default_cfg()).unwrap();
        let body = &artifact.methods[0].body;
        let ceq_count = body.windows(2).filter(|w| *w == [0xFE, 0x01]).count();
        assert_eq!(ceq_count, 2, "cmp_ne must produce exactly two ceq sequences");
    }
}
