//! IIR → BEAM lowering pass.
//!
//! This module converts an [`interpreter_ir::IIRModule`] into a
//! [`ir_to_beam::BEAMModule`] that can then be serialized by
//! [`ir_to_beam::encode_beam`].
//!
//! # BEAM execution model (mini-primer)
//!
//! BEAM (Bogdan/Björn Erlang Abstract Machine) is a **register machine**.
//! Each function body has a set of **x-registers** (x0, x1, x2, …) used
//! for arguments and temporaries, plus a separate y-register stack for
//! callee-saved values (not used here).
//!
//! Unlike WASM or JVM (which are stack machines), BEAM instructions name
//! their source and destination registers explicitly:
//!
//! ```text
//! move   {i,42}   {x,0}          % load integer 42 into x0
//! gc_bif2 erlang:+/2 … {x,0} {x,1} {x,2}  % x2 = x0 + x1
//! return                         % return value is in x0
//! ```
//!
//! Arithmetic is performed via **BIFs** (Built-In Functions).  `gc_bif2`
//! calls a two-argument BIF and may trigger garbage collection
//! (hence the `live` operand that tells the GC how many x-registers are
//! live at the call site).
//!
//! # Function layout
//!
//! Every function in BEAM bytecode follows a fixed preamble:
//!
//! ```text
//! {label, L_fi}.                          ← func_info header label
//! {func_info, {a,Module}, {a,Name}, Arity}.
//! {label, L_entry}.                       ← this is what ExpT exports
//!   … translated IIR instructions …
//! ```
//!
//! The export table (`ExpT`) records `(function_atom, arity, L_entry)` so the
//! BEAM loader knows which label to jump to when calling the function.
//!
//! # Register allocation strategy
//!
//! IIR uses named SSA variables (`"a"`, `"result"`, …).  BEAM uses numbered
//! x-registers.  This pass uses the simplest possible allocation:
//!
//! 1. Function parameters are assigned x0, x1, x2, … in order.
//! 2. Every distinct variable name encountered (in `dest` or `Var` srcs) gets
//!    the next available register.  The same name always maps to the same
//!    register within one function.
//!
//! This is not optimal (it may allocate registers for variables that are
//! dead), but it is correct and simple enough for a v1 backend.  A register
//! allocator with liveness analysis can be added later without changing the
//! interface.
//!
//! # Label numbering
//!
//! A single global counter increments across all functions.  Each function
//! consumes two labels for its preamble (func_info label + entry label), then
//! one per `label` IIR instruction, plus one synthetic label per comparison
//! and per conditional branch instruction.
//!
//! Reserving a globally-unique counter is required by the BEAM loader:
//! label numbers must be unique across the entire code section, not just
//! within one function.
//!
//! # Comparison synthesis
//!
//! IIR comparison operators (`cmp_eq`, `cmp_lt`, …) produce a boolean result
//! stored in a register.  BEAM has no "compare and store boolean" instruction —
//! it only has conditional branch instructions (`is_eq_exact`, `is_lt`, …).
//!
//! We synthesize a boolean with three instructions + one synthetic label:
//!
//! ```text
//! move  {i,0}  {x,rd}          % assume false
//! is_eq_exact {f,synth}  {x,a}  {x,b}   % branch to synth if a != b (false)
//! move  {i,1}  {x,rd}          % actually equal: overwrite with true
//! label {u,synth}              % both paths converge here
//! ```
//!
//! This is the standard pattern in BEAM compilers for boolean-producing
//! comparisons.

use std::collections::HashMap;

use interpreter_ir::{IIRModule, Operand};
use ir_to_beam::encoder::{
    BEAMExport, BEAMImport, BEAMInstruction, BEAMModule, BEAMOperand,
    etf_new_float, literal_operand,
};

use crate::validate::validate_for_beam;

// ===========================================================================
// BEAM10: which substrate is this array handle on?
// ===========================================================================
//
// `array_get`/`array_set` decide this from their own `type_hint`, because for
// those ops the hint is the ELEMENT type (`"f64"`, `"str"`). `array_len`
// cannot: its hint is `"i64"`, the type of the length it *produces*, which
// says nothing about the handle it consumes. Copying the neighbouring
// dispatch would read `"i64"`, conclude "not f64/str, therefore atomics", and
// call `atomics:info/1` on an ets table.
//
// Nor can the choice be deferred to runtime: `atomics:new/2` and `ets:new/2`
// BOTH return references in OTP 21+, so `is_reference/1` cannot tell them
// apart (verified on real `erl`). The substrate has to be recovered
// statically.
//
// It can be, because the DEFINING instruction always carries the array type
// even though the use does not — `alloc_array` is typed `array<f64>`, so is
// the `global_load` that reads a global array back, and parameters carry
// their declared type in `IIRFunction::params`. See
// `code/specs/BEAM10-array-length.md`.

/// Which runtime object a given IIR array type lives in on BEAM.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ArraySubstrate {
    /// `atomics:new/2` — fixed-size 64-bit integer cells (BEAM's `array<i64>`).
    Atomics,
    /// `ets:new/2` — a term table (BEAM04 `array<f64>`, BEAM06 `array<str>`).
    Ets,
}

/// Map an IIR type to its substrate, or `None` if it is not an array type.
///
/// This mirrors the dispatch `alloc_array` already performs, deliberately
/// written as one function so the two cannot drift apart: `array<f64>` and
/// `array<str>` go to `:ets`, and every other array type goes to `:atomics`.
///
/// Note the ordering. A new element type added to the `:ets` branch of
/// `alloc_array` but not here would be silently classified as `:atomics` and
/// would emit `atomics:info/1` against an ets table — a runtime `badarg`
/// rather than a compile error. The `array<` prefix test is the catch-all,
/// and it defaults to the substrate `alloc_array` itself defaults to.
fn array_substrate_of(ty: &str) -> Option<ArraySubstrate> {
    match ty {
        "array<f64>" | "array<str>" => Some(ArraySubstrate::Ets),
        _ if ty.starts_with("array<") => Some(ArraySubstrate::Atomics),
        _ => None,
    }
}

/// Build the per-function `handle -> substrate` map consulted by `array_len`.
///
/// Seeded from the parameter list, then extended by every instruction that
/// defines an array-typed value.
///
/// A value of `None` means **conflicting** bindings were seen for that handle
/// — the same name defined once as an `:ets` array and once as an `:atomics`
/// one. Measurement across the ALGOL corpus found zero rebindings of any kind
/// (handles are freshly-named temporaries), so this is unreachable today; it
/// is represented explicitly anyway because the alternative, last-write-wins,
/// would resolve such a case *silently and arbitrarily* into one of the two
/// wrong-answer shapes this whole design exists to avoid. Refusing is the only
/// safe response to a handle whose substrate is genuinely ambiguous.
fn array_substrate_map(
    func: &interpreter_ir::IIRFunction,
) -> HashMap<&str, Option<ArraySubstrate>> {
    let mut map: HashMap<&str, Option<ArraySubstrate>> = HashMap::new();
    for (name, ty) in &func.params {
        if let Some(sub) = array_substrate_of(ty) {
            map.insert(name.as_str(), Some(sub));
        }
    }
    for instr in &func.instructions {
        let (Some(dest), Some(sub)) = (&instr.dest, array_substrate_of(&instr.type_hint)) else {
            continue;
        };
        match map.get(dest.as_str()) {
            Some(Some(prev)) if *prev != sub => { map.insert(dest.as_str(), None); }
            Some(_) => {}
            None => { map.insert(dest.as_str(), Some(sub)); }
        }
    }
    map
}

// ===========================================================================
// Call arguments are a PARALLEL move
// ===========================================================================
//
// A local `call f(a, b, c)` must leave `a` in x0, `b` in x1 and `c` in x2.
// Each argument already sits in its own x-register, so the call is preceded
// by a handful of `move {x,src} {x,i}`. Those moves are *parallel*: every
// source is meant to be read with the value it held BEFORE any of them ran.
// Emitting them one after another in argument order is only right when no
// move overwrites a register that a later move still has to read.
//
// LANG83 PR7c-py's `__py_write_float` is exactly the shape that breaks the
// naive order. Its first registers are `x` (x0, the parameter), `zero` (x1)
// and `one` (x2), and it calls `__py_write_digits(d, n, zero, e1)`:
//
// ```text
//   naive, in argument order            what real BEAM then holds
//   move {x,d}    {x,0}                 x0 = d
//   move {x,n}    {x,1}   ← clobbers    x1 = n        (zero is gone)
//   move {x,1}    {x,2}   ← reads x1    x2 = n        (should be 0)
//   move {x,e1}   {x,3}                 x3 = e1
// ```
//
// So `from` arrived as `n` instead of `0`, and every run of digits that
// starts at the leading digit printed nothing: `print(1.5)` wrote `.5`,
// `print(0.25)` wrote `0.`, `print(1e16)` wrote `e+16` (CI, real OTP, PR
// #18400). The call arm's comment had always claimed it "collects the pairs
// first to avoid aliasing issues"; it never did.
//
// The fix is the textbook sequentialisation of a parallel move:
//
// 1. Drop the moves that are already in place (`src == dst`).
// 2. Repeatedly emit a move whose destination no pending move still reads.
//    Writing it cannot destroy anything anyone needs. Taking the FIRST such
//    move each time means a call whose naive order was already safe keeps
//    exactly the same instruction stream (byte-identical modules).
// 3. When no move qualifies, what is left is a set of pure cycles (each
//    destination is distinct and is also some pending source, so sources and
//    destinations are the same set and nothing fans out). Break one by parking
//    a destination's current value in a `scratch` register and redirecting
//    its readers there, then go back to step 2.
//
// ```text
//   call f(b, a) with a in x0, b in x1     (a swap: one 2-cycle)
//   pending {x1→x0, x0→x1}: neither can go first
//   move {x,0} {x,scratch}   park a        pending {x1→x0, scratch→x1}
//   move {x,1} {x,0}         b → x0        pending {scratch→x1}
//   move {x,scratch} {x,1}   a → x1        done
// ```
//
// `scratch` must be a register no pending move reads AND no emitted move has
// written: the caller passes one at or above both `next_reg` (every
// variable's register lies below it) and the arity (every destination lies
// below it). It is needed only for a cycle, so `None` is fine until one
// appears; the function then returns `None` and the caller reports it.
fn sequence_parallel_moves(moves: &[(u8, u8)], scratch: Option<u8>) -> Option<Vec<(u8, u8)>> {
    let mut pending: Vec<(u8, u8)> = moves.iter().copied().filter(|(src, dst)| src != dst).collect();
    let mut ordered = Vec::with_capacity(pending.len() + 1);
    while !pending.is_empty() {
        let safe = pending
            .iter()
            .position(|&(_, dst)| !pending.iter().any(|&(src, _)| src == dst));
        if let Some(k) = safe {
            ordered.push(pending.remove(k));
            continue;
        }
        // Only cycles remain: park the first destination's value.
        let parked = scratch?;
        let (_, dst) = pending[0];
        ordered.push((dst, parked));
        for (src, _) in &mut pending {
            if *src == dst {
                *src = parked;
            }
        }
    }
    Some(ordered)
}

// ===========================================================================
// BEAM opcode constants
// ===========================================================================
//
// These are the single-byte opcode numbers defined in the BEAM instruction
// set (OTP beam_opcodes.h).  We only use a subset here.

/// `{label, {u,N}}` — defines label N at this position in the code stream.
const OP_LABEL: u8 = 1;

/// `{func_info, {a,Mod}, {a,Fun}, {u,Arity}}` — function entry metadata.
/// The BEAM loader uses this to build the function-info table for stack traces.
const OP_FUNC_INFO: u8 = 2;
/// `{int_code_end}` — end of the code section.
/// Must be the very last instruction in the entire code stream.
const OP_INT_CODE_END: u8 = 3;
/// `{call, {u,Arity}, {f,Label}}` — local function call.
/// Saves the return address on the call stack and jumps to Label.
const OP_CALL: u8 = 4;
/// `{return}` — return from the current function.
/// The return value must already be in x0.
const OP_RETURN: u8 = 19;
/// `{jump, {f,Label}}` — unconditional branch to Label.
/// OTP 28: opcode 61 (beam_opcodes:opcode(jump,1) -> 61).
const OP_JUMP: u8 = 61;
/// `{is_eq_exact, {f,Fail}, A, B}` — fall through if A == B; branch to Fail if not.
/// Note: the branch is taken on *failure* (when not equal), not on success.
/// OTP 28: opcode 43 (beam_opcodes:opcode(is_eq_exact,3) -> 43).
const OP_IS_EQ_EXACT: u8 = 43;
/// `{is_ne_exact, {f,Fail}, A, B}` — fall through if A != B; branch to Fail if not.
/// OTP 28: opcode 44 (beam_opcodes:opcode(is_ne_exact,3) -> 44).
const OP_IS_NE_EXACT: u8 = 44;
/// `{is_lt, {f,Fail}, A, B}` — fall through if A < B; branch to Fail if not.
/// That is: branch to Fail when A >= B.
/// OTP 28: opcode 39 (beam_opcodes:opcode(is_lt,3) -> 39).
const OP_IS_LT: u8 = 39;
/// `{is_ge, {f,Fail}, A, B}` — fall through if A >= B; branch to Fail if not.
/// That is: branch to Fail when A < B.
/// OTP 28: opcode 40 (beam_opcodes:opcode(is_ge,3) -> 40).
const OP_IS_GE: u8 = 40;
/// `{move, Src, Dst}` — copy one register or immediate into another.
const OP_MOVE: u8 = 64;
/// `{gc_bif1, {f,Fail}, {u,Live}, Bif, Arg, Dst}` — one-argument BIF call.
/// `{f,0}` as Fail means "no handler; raise exception on error".
const OP_GC_BIF1: u8 = 124;
/// `{gc_bif2, {f,Fail}, {u,Live}, Bif, Arg1, Arg2, Dst}` — two-argument BIF call.
const OP_GC_BIF2: u8 = 125;

/// `{call_ext, {u,Arity}, {u,ImportIdx}}` — external function call (LANG35).
///
/// Calls an imported function (from ImpT chunk) by 0-based import table index.
/// Before the call, arguments must be in `x0 .. x(Arity-1)`.  The return value
/// is placed in `x0` after the call.  Used for `erlang:'++'` / 2 and
/// `erlang:apply/3` in the closure lowering path.
///
/// OTP 28: opcode 7 (beam_opcodes:opcode(call_ext,2) -> 7).
/// **Not** 6, which is `call_only` (tail-call within the same module).
const OP_CALL_EXT: u8 = 7;

/// `{allocate, {u,StackNeed}, {u,Live}}` — allocate a stack frame.
///
/// Allocates `StackNeed` Y-register (stack) slots for the current activation.
/// `Live` is the number of live X-registers at this point (used by the GC to
/// know which X-registers contain heap pointers).
///
/// Must appear before any `call` in functions that need to preserve values
/// across calls.  Every function that executes `allocate` must execute the
/// matching `deallocate` on every path to `return`.
///
/// OTP 28: opcode 12 (beam_opcodes:opcode(allocate,2) -> 12).
const OP_ALLOCATE: u8 = 12;

/// test_heap/2 reserves words before constructing a character list.
const OP_TEST_HEAP: u8 = 16;

/// `{deallocate, {u,StackNeed}}` — deallocate the stack frame.
///
/// Tears down the stack frame allocated by `allocate`.  Must match the
/// `StackNeed` from the corresponding `allocate`.  Must be emitted on every
/// return path from a function that called `allocate`.
///
/// OTP 28: opcode 18 (beam_opcodes:opcode(deallocate,1) -> 18).
const OP_DEALLOCATE: u8 = 18;

// ===========================================================================
// BEAM heap/list opcodes (Phase 2 heap ops, LANG31)
// ===========================================================================
//
// Erlang's lists are represented natively as cons cells.  The BEAM instruction
// set has efficient opcodes for building and destructuring them without any NIF
// indirection.

/// `{put_list, Head, Tail, Dst}` — build a cons cell.
///
/// Equivalent to `Dst = [Head | Tail]` in Erlang.  This is the most efficient
/// way to allocate a cons cell in BEAM — the BEAM allocator has a fast path
/// specifically for put_list that avoids the full gc_bif overhead.
const OP_PUT_LIST: u8 = 69;

/// `{get_list, Src, Head, Tail}` — destructure a cons cell.
///
/// Equivalent to `Head = hd(Src), Tail = tl(Src)` in Erlang.
/// BEAM does NOT check that Src is a list — if Src is not a proper list cell,
/// behaviour is undefined (the frontend must guarantee Src is a cons).
const OP_GET_LIST: u8 = 65;

/// `{is_nil, {f,Fail}, Src}` — conditional branch if Src is not [].
///
/// Falls through if Src is `[]` (the empty list); jumps to Fail otherwise.
/// We use this in the is_null synthesis just like we use is_eq_exact for
/// boolean comparisons.
const OP_IS_NIL: u8 = 52;

/// `{is_nonempty_list, {f,Fail}, Src}` — McCarthy W10 `pair?`.
///
/// Falls through if Src is a non-empty list cell `[H|T]` (a McCarthy cons),
/// jumps to Fail otherwise (an integer atom, `[]` = nil, etc.). The native
/// Erlang-terms twin of the JVM `instanceof Object[]` / CLR `isinst object[]` /
/// wasm `ref.test` — but here the cons cell IS a list, so the test is a
/// primitive BEAM type-guard. OTP 28: opcode 56.
const OP_IS_NONEMPTY_LIST: u8 = 56;

/// `{is_integer, {f,Fail}, Src}` — fall through if Src is an integer; branch
/// to Fail otherwise. BEAM07 (host input): used to distinguish
/// `string:to_integer/1`'s success shape (`{Int, Rest}`, first element an
/// integer) from its failure shape (`{error, Reason}`, first element the
/// atom `error`) after `get_tuple_element` has pulled out element 0 — the
/// same "test the value, not the sentinel" idiom `is_nonempty_list` already
/// uses for `pair?`. Confirmed via `beam_opcodes:opcode(is_integer, 2)` on
/// this host's real `erl` (OTP 29, erts-17.0.5): `-> 45`.
const OP_IS_INTEGER: u8 = 45;

/// `{get_tuple_element, Src, {u,Index}, Dst}` — `Dst = element(Index+1, Src)`
/// (0-based here; BEAM's `element/2` BIF is 1-based). BEAM07: pulls the
/// integer-or-`error` first element out of `string:to_integer/1`'s result
/// tuple. Confirmed via `beam_opcodes:opcode(get_tuple_element, 3)` on this
/// host's real `erl` (OTP 29, erts-17.0.5): `-> 66`. Does not trigger GC (no
/// `test_heap` needed) — it only reads an existing tuple's storage.
const OP_GET_TUPLE_ELEMENT: u8 = 66;

// ===========================================================================
// IIRBeamConfig
// ===========================================================================

/// Configuration for the IIR → BEAM lowering pass.
///
/// Currently only the BEAM module name is configurable.  Erlang module names
/// are atoms — they must be lowercase identifiers, e.g. `"myapp"`, `"calc"`.
#[derive(Debug, Clone)]
pub struct IIRBeamConfig {
    /// The Erlang module name (atom).  Must not be empty.
    pub module_name: String,
}

impl Default for IIRBeamConfig {
    fn default() -> Self {
        Self { module_name: "iir_module".to_string() }
    }
}

impl IIRBeamConfig {
    /// Create a config with the given module name.
    ///
    /// # Example
    /// ```
    /// use iir_to_beam::IIRBeamConfig;
    /// let cfg = IIRBeamConfig::new("myapp");
    /// assert_eq!(cfg.module_name, "myapp");
    /// ```
    pub fn new(module_name: impl Into<String>) -> Self {
        Self { module_name: module_name.into() }
    }
}

// ===========================================================================
// IIRBeamError
// ===========================================================================

/// Errors that can occur during IIR → BEAM lowering.
#[derive(Debug)]
pub enum IIRBeamError {
    /// The module failed pre-flight validation (see [`validate_for_beam`]).
    ValidationFailed(Vec<String>),
    /// An IIR opcode that is not supported by this BEAM backend.
    UnsupportedOp { function: String, op: String },
    /// An instruction has a type that cannot be lowered.
    UnsupportedType { function: String, type_hint: String },
    /// A branch targets a label name that has no definition in the function.
    UndefinedLabel { function: String, label: String },
    /// A `Var` operand references a variable name that was never defined.
    UndefinedVariable { function: String, name: String },
    /// An operand has an unexpected shape (e.g. Bool where Int was expected).
    InvalidOperand { function: String, detail: String },
}

impl std::fmt::Display for IIRBeamError {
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
        }
    }
}

impl std::error::Error for IIRBeamError {}

// ===========================================================================
// _AtomTable — insertion-ordered, 1-based
// ===========================================================================

/// Maintains the BEAM atom table with insertion-order, 1-based indices.
///
/// BEAM atoms are 1-based: the first atom interned has index 1 (index 0 is
/// the atom `nil` in some OTP implementations, but in this file format the
/// first explicitly declared atom has index 1).  Interning the same string
/// twice always returns the same index.
///
/// The module name MUST be the first atom interned (index 1) — the BEAM
/// loader identifies a module by its first atom-table entry.
struct AtomTable {
    /// Ordered list of atom strings (0-indexed internally; 1-based in BEAM).
    atoms: Vec<String>,
    /// Map from atom string to its 1-based index.
    index: HashMap<String, u32>,
}

impl AtomTable {
    fn new() -> Self {
        Self { atoms: Vec::new(), index: HashMap::new() }
    }

    /// Intern `atom`, returning its 1-based BEAM index.
    /// If the atom is already present, returns the existing index.
    ///
    /// BEAM limits the atom table to 1,048,576 entries; we apply the same
    /// cap here so the emitted module is loadable.
    fn intern(&mut self, atom: &str) -> u32 {
        if let Some(&idx) = self.index.get(atom) {
            return idx;
        }
        // BEAM atom table limit.
        //
        // OTP enforces a hard limit of 1,048,576 atoms per node.  We check this
        // in both debug AND release builds (not debug_assert) so that untrusted
        // IIR modules with many distinct global names cannot exhaust the table
        // silently and cause a denial-of-service via memory exhaustion.
        const BEAM_MAX_ATOMS: usize = 1_048_576;
        assert!(
            self.atoms.len() < BEAM_MAX_ATOMS,
            "atom table overflow: BEAM supports at most 1,048,576 atoms \
             (current count {}); module has too many distinct global names or symbols",
            self.atoms.len()
        );
        self.atoms.push(atom.to_string());
        // 1-based index: first atom → 1, second → 2, …
        // u32::try_from is safe here because len() is bounded by BEAM_MAX_ATOMS.
        let idx = u32::try_from(self.atoms.len())
            .expect("atom table index overflows u32 (>4 billion atoms)");
        self.index.insert(atom.to_string(), idx);
        idx
    }

    /// Return all atoms in insertion order (used to build BEAMModule.atoms).
    fn all(&self) -> &[String] {
        &self.atoms
    }
}

// ===========================================================================
// _ImportTable — deduplicating, 0-based indices
// ===========================================================================

/// Maintains the BEAM import table (ImpT chunk) with deduplication.
///
/// Each import is a `(module_atom_idx, function_atom_idx, arity)` triple.
/// The gc_bif1/gc_bif2 instructions reference imports by their **0-based**
/// index into this table via an `{a, import_idx}` operand.
///
/// Why 0-based? The `gc_bif` operand tag is `A` (atom), but its value is
/// the import-table slot index, not an atom table index.  BEAM documentation
/// is inconsistent here; in practice, Erlang/OTP uses 0-based import indices
/// in `gc_bif` instructions.
struct ImportTable {
    imports: Vec<BEAMImport>,
    /// Map from (module_idx, fn_idx, arity) to 0-based slot index.
    index: HashMap<(u32, u32, u32), u32>,
}

impl ImportTable {
    fn new() -> Self {
        Self { imports: Vec::new(), index: HashMap::new() }
    }

    /// Intern an import, returning its 0-based slot index.
    fn intern(&mut self, module_idx: u32, fn_idx: u32, arity: u32) -> u32 {
        let key = (module_idx, fn_idx, arity);
        if let Some(&idx) = self.index.get(&key) {
            return idx;
        }
        // u32::try_from is safe in practice (the import table can't exceed
        // u32::MAX entries before OOM); panic with a clear message if it does.
        let idx = u32::try_from(self.imports.len())
            .expect("import table index overflows u32 (>4 billion imports)");
        self.imports.push(BEAMImport {
            module_atom_index: module_idx,
            function_atom_index: fn_idx,
            arity,
        });
        self.index.insert(key, idx);
        idx
    }
}

// ===========================================================================
// LiteralPool — BEAM03, deduplicating, 0-based indices
// ===========================================================================
//
// BEAM has no immediate encoding for a float (unlike a small integer, which
// the `I`/`U` compact-term tags carry directly): every float constant must
// live in the module's literal table (`LitT` chunk) and be referenced via
// `ir_to_beam::literal_operand`'s two-part `{tag_z,4}`+`{tag_u,index}`
// operand. This pool mirrors `AtomTable`/`ImportTable`'s dedup-by-key
// pattern so an `f64` constant used many times (e.g. `0.0`/`1.0`/`10.0` in
// the BASIC print-formatting helpers) gets exactly one literal-table entry,
// keyed by its exact bit pattern (`f64::to_bits`) — safe because we never
// need to treat two different bit patterns as "the same value" (e.g. `0.0`
// and `-0.0` stay distinct entries, which is correct: they're different
// literal-table terms even though Erlang's `==` would treat them as equal).
struct LiteralPool {
    literals: Vec<Vec<u8>>,
    index: HashMap<u64, u32>,
    /// LANG83 PR6a: non-float literal terms (character lists, `[short]`),
    /// keyed by their ETF bytes.
    terms: HashMap<Vec<u8>, u32>,
}

impl LiteralPool {
    fn new() -> Self {
        Self { literals: Vec::new(), index: HashMap::new(), terms: HashMap::new() }
    }

    /// Intern an `f64` literal, returning its 0-based literal-table index.
    fn intern_f64(&mut self, value: f64) -> u32 {
        let bits = value.to_bits();
        if let Some(&idx) = self.index.get(&bits) {
            return idx;
        }
        let idx = u32::try_from(self.literals.len())
            .expect("BEAM literal table index overflows u32 (>4 billion literals)");
        self.literals.push(etf_new_float(value));
        self.index.insert(bits, idx);
        idx
    }

    /// Intern an already ETF-encoded (`131`-prefixed) term, returning its
    /// 0-based literal-table index. LANG83 PR6a uses it for the float
    /// writer's character lists and its `[short]` option list.
    fn intern_term(&mut self, etf: Vec<u8>) -> u32 {
        if let Some(&idx) = self.terms.get(&etf) {
            return idx;
        }
        let idx = u32::try_from(self.literals.len())
            .expect("BEAM literal table index overflows u32 (>4 billion literals)");
        self.literals.push(etf.clone());
        self.terms.insert(etf, idx);
        idx
    }

    /// Return all literals in insertion order (used to build `BEAMModule.literals`).
    fn all(&self) -> &[Vec<u8>] {
        &self.literals
    }
}

// ===========================================================================
// lower_iir_to_beam
// ===========================================================================

/// Lower an `IIRModule` to a `BEAMModule` ready for encoding.
///
/// This is the main entry point for the IIR BEAM backend.
///
/// # Algorithm
///
/// 1. Validate the module; return `Err(ValidationFailed)` on errors.
/// 2. Build the atom table: module name first (index 1), then intern names
///    on demand as functions, parameters, and BIF names are encountered.
/// 3. For each function, run **Pass 1**: assign x-registers to all variable
///    names (params first, then dests/var-srcs in instruction order).  Also
///    scan for `label` instructions and assign globally-unique BEAM label
///    numbers.
/// 4. For each function, run **Pass 2**: emit the func_info preamble and
///    then translate each IIR instruction to BEAM instructions.
/// 5. Append `INT_CODE_END`.
/// 6. Build the `BEAMModule` with the assembled instruction stream, atom
///    table, import table, and export table.
///
/// # Errors
///
/// Returns [`IIRBeamError::ValidationFailed`] if validation fails.
/// Other error variants are returned for malformed instruction operands or
/// undefined variable/label references (which should not occur for well-
/// formed IIR produced by a correct frontend).
pub fn lower_iir_to_beam(
    module: &IIRModule,
    config: &IIRBeamConfig,
) -> Result<BEAMModule, IIRBeamError> {
    // ── Step 1: pre-flight validation ──────────────────────────────────────
    let mut errs = validate_for_beam(module);
    // `validate_for_beam` screens `module.name`, but the atom interned below as
    // BEAM atom #1 is `config.module_name` — a DIFFERENT string, supplied
    // separately by the embedder. They agree in both real drivers, which is
    // why the gap went unnoticed, but nothing enforces that, so screen the
    // string that is actually used. Found during security review of BEAM10.
    errs.extend(crate::validate::check_module_name(&config.module_name));
    if !errs.is_empty() {
        return Err(IIRBeamError::ValidationFailed(errs));
    }

    // ── Step 2: atom table ─────────────────────────────────────────────────
    //
    // The module name MUST be the very first atom (index 1).  The BEAM loader
    // identifies a module by its first atom-table entry.
    let mut atoms = AtomTable::new();
    let mod_atom = atoms.intern(&config.module_name);
    // "erlang" is the module that owns all arithmetic BIFs.
    let erlang_atom = atoms.intern("erlang");

    // Intern the BIF names.  We do this upfront so that even if no arithmetic
    // is used, the atoms are in the table (they cost nothing).
    let atom_plus   = atoms.intern("+");
    let atom_minus  = atoms.intern("-");
    let atom_times  = atoms.intern("*");
    let atom_div    = atoms.intern("div");
    let atom_rem    = atoms.intern("rem");
    // BEAM03: `erlang:div/2` (above) requires BOTH operands to be integers
    // and raises `badarith` if either is a float — discovered by a real-erl
    // probe (`erlang:div(10.0, 4.0)` traps). `f64`-typed division needs the
    // SEPARATE `erlang:'/'/2` operator instead, unlike add/sub/mul (whose
    // `erlang:'+'`/`'-'`/`'*'` BIFs are already polymorphic over int/float).
    let atom_fdiv   = atoms.intern("/");
    let atom_band   = atoms.intern("band");
    let atom_bor    = atoms.intern("bor");
    let atom_bxor   = atoms.intern("bxor");
    let atom_bnot   = atoms.intern("bnot");
    let atom_bsl    = atoms.intern("bsl");
    let atom_bsr    = atoms.intern("bsr");

    // ── Heap / list atoms (LANG31) ─────────────────────────────────────────
    //
    // `"[]"` is the Erlang atom for the empty list (nil).  BEAM represents
    // nil as `{a, nil_atom_index}` — an atom operand whose value is the
    // index of `"[]"` in the atom table.
    //
    // We intern it upfront (like the BIF names) so it gets a stable index
    // regardless of whether any make_nil instruction appears in the module.
    let _atom_nil = atoms.intern("[]");

    // ── Step 3: import table ───────────────────────────────────────────────
    let mut imports = ImportTable::new();

    // Pre-register all arithmetic BIFs so their import indices are stable.
    // Even if a specific BIF is never called, pre-registering is harmless —
    // it only adds entries to the ImpT chunk, which the loader silently ignores
    // if they are unreferenced.
    let import_add  = imports.intern(erlang_atom, atom_plus,  2); // erlang:+/2
    let import_sub  = imports.intern(erlang_atom, atom_minus, 2); // erlang:-/2
    let import_mul  = imports.intern(erlang_atom, atom_times, 2); // erlang:*/2
    let import_div  = imports.intern(erlang_atom, atom_div,   2); // erlang:div/2 (integer only)
    let import_fdiv = imports.intern(erlang_atom, atom_fdiv,  2); // erlang:'/'/2 (f64 division)
    let import_rem  = imports.intern(erlang_atom, atom_rem,   2); // erlang:rem/2
    let import_neg  = imports.intern(erlang_atom, atom_minus, 1); // erlang:-/1
    let import_and  = imports.intern(erlang_atom, atom_band,  2); // erlang:band/2
    let import_or   = imports.intern(erlang_atom, atom_bor,   2); // erlang:bor/2
    let import_xor  = imports.intern(erlang_atom, atom_bxor,  2); // erlang:bxor/2
    let import_not  = imports.intern(erlang_atom, atom_bnot,  1); // erlang:bnot/1
    let import_shl  = imports.intern(erlang_atom, atom_bsl,   2); // erlang:bsl/2
    let import_shr  = imports.intern(erlang_atom, atom_bsr,   2); // erlang:bsr/2

    // ── Global variable + I/O atoms and imports (LANG32) ──────────────────
    //
    // We use the BEAM process dictionary for module-level globals:
    //   erlang:put(Key, Value)  — global_store (write)
    //   erlang:get(Key)         — global_load (read)
    //
    // For I/O we use erlang:display/1 which prints any Erlang term followed
    // by a newline to standard output.  It is a built-in function (BIF)
    // available on every BEAM node without imports.
    let atom_display = atoms.intern("display");
    let atom_put     = atoms.intern("put");
    let atom_get     = atoms.intern("get");
    let io_atom = atoms.intern("io");
    let atom_put_chars = atoms.intern("put_chars");

    // Pre-register these imports so their indices are stable.
    let import_display = imports.intern(erlang_atom, atom_display, 1); // erlang:display/1
    let import_put     = imports.intern(erlang_atom, atom_put,     2); // erlang:put/2
    let import_get     = imports.intern(erlang_atom, atom_get,     1); // erlang:get/1
    let import_put_chars = imports.intern(io_atom, atom_put_chars, 1); // io:put_chars/1
    // LANG83 ordered output: `print_i64` goes through the same `io` server as
    // `putchar`/`print_str` (see the `print_i64` arm for why not erlang:display).
    let atom_format = atoms.intern("format");
    let import_format = imports.intern(io_atom, atom_format, 2); // io:format/2

    // ── BEAM07: host-input atoms and imports (`INPUT`/READ-ITEM EOF) ──────
    //
    // BASIC's `INPUT X`/`INPUT A$` and FlowMatic's `READ-ITEM` (peek-then-
    // read) share one primitive: read the next line from the *real* process
    // stdin (unlike WASM/VM/JIT, BEAM has no in-process host to call back
    // into — `erl` is a genuine subprocess, so this must be actual Erlang
    // I/O). Confirmed directly on real `erl` (OTP 29, erts-17.0.5, this
    // host — `code/specs/BEAM07-beam-host-input.md` has the full probe
    // transcript):
    //
    //   io:get_line('')       -> "5\n" | "5" (no trailing \n on the last,
    //                             newline-less line) | the atom `eof`
    //   string:to_integer(S)  -> {Int, Rest} on a leading integer,
    //                             {error, no_integer} otherwise (mirrors
    //                             the C `sscanf` "parse a leading int, 0 on
    //                             failure" contract every other backend's
    //                             `input_i64` already uses)
    //   string:trim(S, trailing, "\n") -> S with one trailing "\n" removed
    //                             if present, unchanged otherwise (matches
    //                             `drain_stdin_line`'s "consume the
    //                             delimiter, don't include it" contract for
    //                             `input_str`)
    //
    // All three are ordinary (non-guard) library functions — confirmed via
    // `erlc -S` disassembly showing `call_ext` against `io:get_line/1`,
    // `string:to_integer/1`, `string:trim/3` — never a `gc_bif`, the same
    // `math:pow/2`-family reasoning already used above.
    //
    // `input_more` (FlowMatic's EOF peek) has no native peek primitive:
    // `io:get_line` always consumes. The BEAM lowering below emulates a
    // peek with a one-line lookahead cached in the process dictionary under
    // a private key that can never collide with a user global (BASIC/
    // FlowMatic variable names are user identifiers; `$`-prefixed keys are
    // not lexer-reachable) — `input_more` reads-and-caches without
    // consuming the cache, `input_i64`/`input_str` atomically read-and-
    // clear it via `erlang:put/2`'s "returns the OLD value" contract so a
    // cached line is delivered exactly once. `erlang:put/2`/`erlang:get/1`
    // are already lowered via `gc_bif2`/`gc_bif1` for `global_store`/
    // `global_load` above and do NOT clobber other x-registers the way a
    // real `call_ext` does (LANG32 precedent, exercised by every
    // multi-variable BASIC program already on `Beam`) — only the three
    // `call_ext`s above need the `save_live_across_imported_call!` dance.
    let atom_get_line  = atoms.intern("get_line");
    let atom_hd = atoms.intern("hd");
    let import_hd = imports.intern(erlang_atom, atom_hd, 1);
    let atom_get_chars = atoms.intern("get_chars");
    let import_get_chars = imports.intern(io_atom, atom_get_chars, 2);
    let atom_eof       = atoms.intern("eof");
    let atom_undefined = atoms.intern("undefined");
    let atom_empty     = atoms.intern(""); // io:get_line('') — no prompt text
    let atom_input_peek_key = atoms.intern("$lang_vm_input_peek");
    let string_atom    = atoms.intern("string");
    let atom_to_integer = atoms.intern("to_integer");
    let atom_trim      = atoms.intern("trim");
    let atom_trailing  = atoms.intern("trailing");

    let import_get_line   = imports.intern(io_atom, atom_get_line, 1);      // io:get_line/1
    let import_to_integer = imports.intern(string_atom, atom_to_integer, 1); // string:to_integer/1
    let import_trim       = imports.intern(string_atom, atom_trim, 3);       // string:trim/3

    // ── BEAM03: f64 numeric-conversion atoms and imports ──────────────────
    //
    // `int_to_real`/`real_to_int_trunc` are ordinary (gc_bif-eligible) BIFs
    // — confirmed by disassembling real compiled Erlang using `float/1` and
    // `trunc/1` on runtime (non-constant-folded) values, which showed the
    // same single-argument gc_bif shape already used below for `neg`/`not`.
    let atom_float = atoms.intern("float");
    let atom_trunc = atoms.intern("trunc");
    let import_float = imports.intern(erlang_atom, atom_float, 1); // erlang:float/1
    let import_trunc = imports.intern(erlang_atom, atom_trunc, 1); // erlang:trunc/1

    // ── BEAM03 non-ALGOL continuation (VM-LOOP-24): real_to_int_floor ─────
    //
    // `erlang:floor/1` was confirmed, the same way `float`/`trunc` were for
    // the first BEAM03 slice, by disassembling a real compiled call with
    // `erlc -S`: it emits `{gc_bif,floor,{f,0},1,[{x,0}],{x,0}}` — the SAME
    // generic gc_bif1 shape as `float`/`trunc`, not a `call_ext`. So
    // `real_to_int_floor` joins the `int_to_real`/`real_to_int_trunc` match
    // arm below rather than the `math:*` call_ext family just below it.
    let atom_floor = atoms.intern("floor");
    let import_floor = imports.intern(erlang_atom, atom_floor, 1); // erlang:floor/1

    // ── BEAM03 continuation: f64_pow via math:pow/2 ────────────────────────
    //
    // `math:pow/2` is an ORDINARY Erlang function, not a loader-recognized
    // guard BIF (confirmed by reading `beam_asm.erl`'s guard-BIF table, which
    // lists only `erlang:*` names, and by disassembling a real compiled call
    // to `math:pow/2` with `erlc -S`, which emits `call_ext`/`call_ext_only`,
    // never `gc_bif2`). So — unlike `int_to_real`/`real_to_int_trunc` just
    // above, which ARE guard BIFs — `f64_pow` cannot use the gc_bif1/gc_bif2
    // opcodes at all; it goes through `call_ext` the same way `str_concat`
    // (`erlang:'++'/2`) and `str_index` (`lists:nth/2`) already do. See
    // BEAM03-float-lowering.md §8.2.
    let math_atom = atoms.intern("math");
    let atom_pow  = atoms.intern("pow");
    let import_pow = imports.intern(math_atom, atom_pow, 2); // math:pow/2

    // ── VM-LOOP-24: single-argument `math:*` transcendentals ──────────────
    //
    // `SQR`/`SIN`/`COS`/`LOG`/`EXP`/`ATN`/`TAN` each lower to a single-source
    // IIR op (`f64_sqrt`/`f64_sin`/`f64_cos`/`f64_ln`/`f64_exp`/`f64_atan`/
    // `f64_tan`). Each was confirmed, exactly like `math:pow/2` above, by
    // disassembling a real compiled call with `erlc -S`: every one of them
    // emits `call_ext`/`call_ext_only` against a `math:*` import, never a
    // `gc_bif1` — `math` functions are ordinary library code, not
    // loader-recognized guard BIFs (only `erlang:*` names are). So they all
    // share the exact `f64_pow` call_ext shape below, just with one operand
    // staged into `x0` instead of two staged into `x0`/`x1`.
    let atom_sqrt = atoms.intern("sqrt");
    let atom_sin  = atoms.intern("sin");
    let atom_cos  = atoms.intern("cos");
    let atom_log  = atoms.intern("log"); // math:log/1 is the NATURAL log (BASIC LOG / IIR f64_ln)
    let atom_exp  = atoms.intern("exp");
    let atom_atan = atoms.intern("atan");
    let atom_tan  = atoms.intern("tan");
    let import_sqrt = imports.intern(math_atom, atom_sqrt, 1); // math:sqrt/1
    let import_sin  = imports.intern(math_atom, atom_sin,  1); // math:sin/1
    let import_cos  = imports.intern(math_atom, atom_cos,  1); // math:cos/1
    let import_log  = imports.intern(math_atom, atom_log,  1); // math:log/1
    let import_exp  = imports.intern(math_atom, atom_exp,  1); // math:exp/1
    let import_atan = imports.intern(math_atom, atom_atan, 1); // math:atan/1
    let import_tan  = imports.intern(math_atom, atom_tan,  1); // math:tan/1

    // ── BEAM03: module literal table (float constants) ────────────────────
    let mut literal_pool = LiteralPool::new();

    // ── Mutable memory: the `:atomics` module ─────────────────────────────
    //
    // BEAM has no raw memory. There is no linear address space and every term
    // is immutable, so `alloc_bytes`/`alloc_array` cannot be "N bytes at an
    // address" the way they are on every other backend — they have to become a
    // runtime OBJECT.
    //
    // `atomics` is the right one. It is a fixed-size, off-heap array of 64-bit
    // integers with destructive O(1) `get`/`put` (OTP 21.2+; CI pins 27.3.4.11).
    // The alternatives all lose: `array` is persistent and O(log n) so every
    // write would have to be threaded back through the caller, ETS copies the
    // term into the process heap on every read, and a binary costs O(n) per
    // mid-array write — fatal for a Brainfuck tape, which writes constantly.
    //
    // TWO PROPERTIES OF `atomics` THAT FAIL SILENTLY IF IGNORED:
    //
    //   1. **It is 1-INDEXED.** IIR indices are 0-based, so every index gets
    //      +1 below. An off-by-one here does not raise — it reads or writes the
    //      neighbouring cell, which on a tape is a wrong answer, not an error.
    //   2. **BEAM integers are arbitrary-precision.** Nothing wraps at 8 bits,
    //      so `store_byte` masks with `band 255` explicitly. Without it a
    //      Brainfuck `+` past 255 keeps counting up instead of wrapping to 0.
    let atomics_atom = atoms.intern("atomics");
    let atom_new     = atoms.intern("new");
    let import_atomics_new = imports.intern(atomics_atom, atom_new, 2); // atomics:new/2
    let import_atomics_put = imports.intern(atomics_atom, atom_put, 3); // atomics:put/3
    let import_atomics_get = imports.intern(atomics_atom, atom_get, 2); // atomics:get/2

    // ── BEAM04/BEAM06: mutable memory for f64/str-typed arrays — `:ets` ────
    //
    // `:atomics` above cannot hold `f64` cells: it is a fixed-size array of
    // 64-bit INTEGERS only, so `atomics:put(Ref, I, 40.0)` raises `badarg`
    // — confirmed on real `erl` (see
    // `code/specs/BEAM04-float-array-representation.md`, which also
    // documents why the alternative (bit-reinterpreting the f64 as an
    // integer via new BEAM bit-syntax opcodes) was rejected: it needs
    // `bs_create_bin`/`bs_start_match4`/`bs_match`, an entirely new,
    // materially more complex operand-encoding subsystem this backend has
    // never needed, versus `ets`, which needs ZERO new BEAM opcodes — every
    // op below is an ordinary `call_ext`/`put_list`, the same shapes
    // `math:*`/`call_closure` already use).
    //
    // BASIC numeric arrays are `array<f64>` (BA7-1b routes every scalar
    // numeric value through the shared f64 track), so every `alloc_array`/
    // `array_set`/`array_get` with `type_hint == "array<f64>"`/`"f64"`
    // dispatches to this substrate instead of `:atomics`.
    //
    // BEAM06 extends the SAME substrate, completely unchanged, to
    // `type_hint == "array<str>"`/`"str"` (BASIC's `DIM A$(n)` string
    // arrays and its mixed numeric/string `DATA` pool's string pool —
    // `dartmouth-basic-iir-compiler`'s E4d-BA-arr lowering). This needed
    // ZERO new representation work: a `str` value is already an ordinary
    // Erlang character list (see the `"str_const"` arm below), and `:ets`
    // stores arbitrary Erlang terms natively — a string element is no
    // different from a float element as far as `ets:insert`/
    // `ets:lookup_element` are concerned. Confirmed directly on real `erl`
    // (round-trip, overwrite, concatenation of two round-tripped array
    // elements, and the empty-string edge case) — see
    // `code/specs/BEAM06-string-array-representation.md`.
    //
    // `ets:new/2` needs no size argument (unlike `atomics:new/2`) — ets
    // tables grow dynamically, so `alloc_array`'s length source is simply
    // unused on this path. The table-name atom is a fixed atom (`farray`);
    // we never pass `named_table`, so `ets:new/2` still returns a fresh,
    // private table identifier on every call regardless of the name given
    // (confirmed on real `erl`) — multiple DIMmed float arrays in the same
    // module never collide.
    //
    // `array_set` needs a `{Idx, Val}` tuple for `ets:insert/2`. There is
    // no tuple-construction BEAM opcode anywhere in this backend, so it is
    // built as a 2-element list (`put_list` — the same op `call_closure`'s
    // arg-list construction already uses) and converted with
    // `erlang:list_to_tuple/1` (an ordinary call_ext, confirmed via
    // `erlc -S`). Unlike `atomics`, the key is used AS GIVEN — ets is not
    // 1-indexed, so no `+1` adjustment is needed.
    //
    // BEAM11: `array_get` checks the declared length in the handle before
    // `ets:lookup_element/4`. That lookup supplies a typed default for an
    // unwritten in-range key; out-of-range reads still raise `badarg`.
    let ets_atom = atoms.intern("ets");
    let atom_insert = atoms.intern("insert");
    let atom_lookup_element = atoms.intern("lookup_element");
    let atom_list_to_tuple = atoms.intern("list_to_tuple");
    let atom_farray = atoms.intern("farray");
    let import_ets_new = imports.intern(ets_atom, atom_new, 2); // ets:new/2
    let import_ets_insert = imports.intern(ets_atom, atom_insert, 2); // ets:insert/2
    let import_ets_lookup_element_default = imports.intern(ets_atom, atom_lookup_element, 4); // ets:lookup_element/4
    let import_list_to_tuple = imports.intern(erlang_atom, atom_list_to_tuple, 1); // erlang:list_to_tuple/1

    // ── BEAM10: `array_len` — asking each substrate for its extent ─────────
    //
    // The two substrates above answer "how long are you?" differently, and
    // only one of them can answer at all:
    //
    //   `:atomics` KNOWS. `atomics:new(N, [])` is fixed-size, and
    //   `atomics:info/1` reports that N in a map — verified on real `erl`
    //   (OTP 27) to be the DECLARED size, unchanged by writes, not a count of
    //   cells touched. There is no `atomics:size/1`, so the map has to be
    //   projected; this backend has never emitted a map opcode, so the
    //   projection is `maps:get/2` — an ordinary `call_ext`, the same shape
    //   `math:sqrt/1` already uses, and no new opcode.
    //
    //   `:ets` DOES NOT. An ets table has no extent, only entries, and
    //   `ets:info(Tab, size)` returns the number INSERTED. Confirmed on real
    //   `erl`: a ten-element array with three cells written reports `3`. That
    //   is not a near-miss, it is the worst possible failure shape — a small
    //   plausible number instead of an error, on exactly the substrate ALGOL
    //   `real` arrays use. So `array_len` must never consult it.
    //
    // So the length has to be carried by the program, and the choice of WHERE
    // is the interesting part. The first version of this code stored it inside
    // the ets table under a reserved key, and that was wrong twice over:
    //
    //   1. Inserting an entry needs a TUPLE, and this backend has no
    //      tuple-construction opcode, so it needs `erlang:list_to_tuple/1` —
    //      a second `call_ext`. The table identifier had to survive that call
    //      in a scratch x-register above `live`, which is NOT a GC root. An
    //      ets tid is a heap-allocated magic reference, so a collection inside
    //      that call relocated the real term and left the parked copy
    //      dangling: `size_object: bad tag for 0x…`, intermittently, on macOS
    //      CI only.
    //   2. A reserved key inside a table the program can also write is
    //      forgeable. Security review demonstrated it: `alloc_closure` interns
    //      any source-supplied string as an atom and `field_load` lifts it back
    //      out as ordinary data, so `array_set` could be handed the reserved
    //      key as an index and overwrite the recorded length.
    //
    // The handle is instead the PAIR `[Tab | N]`, built with a single
    // `put_list` while the table is still in x0 and still a root. No second
    // call, so nothing is ever parked across one; no in-table key, so there is
    // nothing to forge. `array_len` becomes one `get_list` instead of a
    // `call_ext`, and `array_get`/`array_set` pay one `get_list` to recover
    // the table — cheaper than the version that was also broken.
    //
    // See `code/specs/BEAM10-array-length.md`.
    let maps_atom = atoms.intern("maps");
    let atom_info = atoms.intern("info");
    let atom_get = atoms.intern("get");
    let atom_size = atoms.intern("size");
    let import_atomics_info = imports.intern(atomics_atom, atom_info, 1); // atomics:info/1
    let import_maps_get = imports.intern(maps_atom, atom_get, 2); // maps:get/2

    // ── Closure dispatch atoms and imports (LANG35) ───────────────────────
    //
    // `alloc_closure` / `call_closure` lower to two call_ext calls:
    //
    //   1. erlang:'++'(Captures, Args)  →  Combined argument list
    //   2. erlang:apply(Module, FnAtom, Combined) → call function by name
    //
    // Both are imported so their import-table indices are fixed before any
    // instruction is emitted.  The atom names follow Erlang conventions:
    //   "++"    — the list-concatenation operator (not a BIF in the gc_bif
    //             sense, but callable via call_ext)
    //   "apply" — erlang:apply/3
    let atom_append = atoms.intern("++");       // erlang:'++'
    let atom_apply  = atoms.intern("apply");    // erlang:apply

    let import_append = imports.intern(erlang_atom, atom_append, 2); // erlang:'++'/2
    let import_apply  = imports.intern(erlang_atom, atom_apply,  3); // erlang:apply/3

    // ── String slicing: `lists:sublist/3` ─────────────────────────────────
    //
    // A v1 string is an Erlang character list (see `str_const` above), so
    // `str_slice`'s half-open `[start, end)` byte range is exactly
    // `lists:sublist/3`'s `(List, Start, Len)` — except `sublist` is
    // 1-INDEXED (like `:atomics` above) where IIR's `start` is 0-based, and
    // it takes a COUNT, not an end offset. Both conversions happen at the
    // call site: `Start1 = start + 1`, `Len = end - start`. Unlike the
    // arithmetic/bitwise BIFs above, `lists:sublist` is an ordinary exported
    // function, not a BIF the loader recognizes for `gc_bif2` — it must go
    // through `call_ext` like `str_concat`'s `erlang:'++'/2`.
    let lists_atom = atoms.intern("lists");
    let atom_sublist = atoms.intern("sublist");
    let import_sublist = imports.intern(lists_atom, atom_sublist, 3); // lists:sublist/3

    // ── Single-character indexing: `lists:nth/2` ───────────────────────────
    //
    // `str_index`'s documented contract (`vm-core::dispatch::handle_str_index`)
    // is: trap when `idx < 0 || idx >= length(source)`, else return the byte
    // at `idx`. Unlike `sublist` above, `lists:nth(N, List)` is NOT lenient —
    // its two clauses (`nth(1, [H|_]) -> H；` and `nth(N, [_|T]) when N > 1 ->
    // nth(N - 1, T)`) have no case for `N =< 0`, and recursing past the list's
    // end eventually calls `nth(K, [])` for some `K >= 1`, which also matches
    // neither clause. Both out-of-range directions already raise
    // `function_clause` on their own, so — unlike `str_slice`'s `sublist` gap
    // (VM-D032) — no separate explicit bounds check is needed here; the +1
    // conversion below (0-based IIR index → 1-based `nth`) is exactly what
    // makes the host's own failure mode line up with the documented contract.
    let atom_nth = atoms.intern("nth");
    let import_nth = imports.intern(lists_atom, atom_nth, 2); // lists:nth/2

    // ── String slicing bounds check: `erlang:length/1` + `erlang:error/1` ──
    //
    // `lists:sublist/3` is NOT a faithful implementation of `str_slice`'s
    // documented contract (every other backend's `str_slice` — see
    // `vm-core::dispatch::handle_str_slice` — traps when
    // `start < 0 || end < start || end > len`). `sublist` is far more
    // lenient: `sublist(List, Start, Len)` with `Start` in range but
    // `Start + Len - 1 > length(List)` silently returns a SHORT list
    // instead of raising — e.g. `sublist("ABCDE", 4, 5)` returns `"DE"`
    // (2 chars), not a bounds error, even though `end` (8) is past the
    // 5-character source. Only `Start =< 0` happens to raise on its own
    // (a `function_clause` error, since `sublist`'s guards require
    // `Start >= 1`), and only by accident of its clause structure — not by
    // contract. Explicit checks make all three predicates behave alike:
    // `erlang:length/1` is a recognized guard BIF (usable with `gc_bif1`,
    // like `neg`/`not` above); `erlang:error/1` unconditionally raises,
    // matching the fail-closed contract every other backend's `str_slice`
    // already proves (VM-040 COBOL BEAM reference-modification trap slice).
    let atom_length = atoms.intern("length");
    let import_length = imports.intern(erlang_atom, atom_length, 1); // erlang:length/1
    let atom_error = atoms.intern("error");
    let import_error = imports.intern(erlang_atom, atom_error, 1); // erlang:error/1
    let atom_badarg = atoms.intern("badarg");

    // ── Step 4: first pass over all functions ─────────────────────────────
    //
    // We need to know:
    //   a) Each function's entry label (so `call fn_name` can reference it).
    //   b) Each function's register map (so `call fn_name, args…` knows which
    //      registers the arguments are in).
    //
    // Both require a scan of the function before emitting any instructions.

    // Global label counter.  Starts at 1 and increments across all functions.
    // Each function reserves two labels for its preamble (func_info + entry),
    // then one per IIR `label` instruction + one per synthetic label.
    let mut label_counter: u32 = 0;

    // Per-function metadata collected in the first pass.
    struct FnMeta {
        fn_atom: u32,      // BEAM atom index for the function name
        arity: u32,        // number of parameters
        entry_label: u32,  // BEAM label to call/export
        reg_map: HashMap<String, u8>, // variable name → x-register index
        iir_label_map: HashMap<String, u32>, // IIR label name → BEAM label number
        next_reg: u8,      // first register after all assigned ones
        // ── Y-register (stack-slot) state for call-site save/restore ──────
        //
        // When a function makes internal `call` instructions, the callee can
        // clobber ALL x-registers.  To preserve values across calls, BEAM uses
        // a per-activation stack frame (Y-registers).
        //
        // `y_reg_map` maps an IIR variable name to its Y-register slot index.
        // Only variables that are "live across at least one call" (defined before
        // a call and used after that call) appear here.
        //
        // `live_across`: maps instruction index → sorted list of variable names
        // that are live across that call and must be saved/restored around it.
        //
        // `n_yregs`: liveness slots plus one transient slot when an expansion
        // must carry an intermediate term across an imported call.
        y_reg_map: HashMap<String, u8>,
        live_across: HashMap<usize, Vec<String>>,
        n_yregs: u8,
        transient_call_slot: Option<u8>,
        // LANG83 PR1b: the x-register holding the truncating remainder inside
        // an `i64_div_floor` / `i64_mod_floor` expansion, or `None` when the
        // function uses neither. It is an *anonymous* register: allocated
        // below `next_reg` but never entered in `reg_map`, so no IIR variable
        // name — not even one spelled like a compiler temporary — can map to
        // it and be clobbered by the expansion.
        floor_tmp: Option<u8>,
    }

    let mut fn_metas: Vec<FnMeta> = Vec::with_capacity(module.functions.len());

    for func in &module.functions {
        let fn_atom = atoms.intern(&func.name);

        // Assign the func_info label and entry label.
        // Use checked_add so a pathologically large module with billions of
        // functions produces a clean error instead of silent label aliasing.
        label_counter = label_counter.checked_add(1).ok_or_else(|| {
            IIRBeamError::UnsupportedOp {
                function: func.name.clone(),
                op: "label counter overflow — module has too many labels".into(),
            }
        })?;
        let _fi_label = label_counter; // used for {label, L_fi}
        label_counter = label_counter.checked_add(1).ok_or_else(|| {
            IIRBeamError::UnsupportedOp {
                function: func.name.clone(),
                op: "label counter overflow — module has too many labels".into(),
            }
        })?;
        let entry_label = label_counter; // used for {label, L_entry} and ExpT

        // Build the register map for this function.
        //
        // Erlang calling convention: the first `arity` x-registers hold the
        // function arguments when the function is entered.  We assign x0, x1,
        // … to the parameters first so that callers can move arguments into
        // the correct registers before calling.
        let mut reg_map: HashMap<String, u8> = HashMap::new();
        // Use u32 to track the next register index so we can detect overflow
        // before truncating to u8.  BEAM x-registers are 0..254 (255 is
        // technically reserved); we cap at 255 to produce a clean error.
        let mut next_reg: u32 = 0;

        // Helper: allocate the next register, returning an error if we exceed
        // the BEAM x-register limit (255 usable registers per function).
        macro_rules! alloc_reg {
            ($name:expr) => {{
                if next_reg >= 255 {
                    return Err(IIRBeamError::UnsupportedOp {
                        function: func.name.clone(),
                        op: format!(
                            "too many distinct variables (>255); BEAM x-registers are 0..254"
                        ),
                    });
                }
                let r = next_reg as u8;
                reg_map.insert($name, r);
                next_reg += 1;
            }};
        }

        // Parameters → x0, x1, …
        for (param_name, _param_type) in &func.params {
            alloc_reg!(param_name.clone());
        }

        // Walk instruction dests and Var sources to assign registers for all
        // SSA variables.  We do this in instruction order so that the register
        // number is predictable (useful for debugging).
        //
        // Note: we also need to allocate registers for variables referenced as
        // Var sources before they appear as dests (e.g. `load_reg v → rd`).
        for instr in &func.instructions {
            // Source Var operands
            for src in &instr.srcs {
                if let Operand::Var(name) = src {
                    if !reg_map.contains_key(name.as_str()) {
                        alloc_reg!(name.clone());
                    }
                }
            }
            // Destination
            if let Some(dest) = &instr.dest {
                if !reg_map.contains_key(dest.as_str()) {
                    alloc_reg!(dest.clone());
                }
            }
        }

        // LANG83 PR1b: `i64_div_floor` / `i64_mod_floor` need one register for
        // the truncating remainder. It is allocated like a variable (below
        // `next_reg`), so it is covered by every `gc_bif`'s `live` count and
        // initialised to `[]` by the prologue — a scratch register *above*
        // `live` would not survive a GC, and `div`/`rem` of an i64 near
        // `MIN`/`MAX` allocate a bignum, which can collect.
        //
        // The register is anonymous — it is *not* inserted into `reg_map`.
        // (An earlier version keyed it by a reserved-looking name,
        // `__lang83_floor_tmp`, and reused a user variable of that name if one
        // existed — so `__lang83_floor_tmp = 42; q = i64_div_floor(7, 2)`
        // silently overwrote the user's variable. A register no name can reach
        // cannot collide.)
        let floor_tmp = if func.instructions.iter()
            .any(|i| matches!(i.op.as_str(), "i64_div_floor" | "i64_mod_floor"))
        {
            if next_reg >= 255 {
                return Err(IIRBeamError::UnsupportedOp {
                    function: func.name.clone(),
                    op: "too many distinct variables (>255); BEAM x-registers are 0..254".to_string(),
                });
            }
            let r = next_reg as u8;
            next_reg += 1;
            Some(r)
        } else {
            None
        };

        // Build the label map: scan for `label` instructions and assign
        // globally-unique BEAM label numbers.
        let mut iir_label_map: HashMap<String, u32> = HashMap::new();
        for instr in &func.instructions {
            if instr.op == "label" {
                if let Some(Operand::Var(name)) = instr.srcs.first() {
                    if !iir_label_map.contains_key(name.as_str()) {
                        label_counter = label_counter.checked_add(1).ok_or_else(|| {
                            IIRBeamError::UnsupportedOp {
                                function: func.name.clone(),
                                op: "label counter overflow — module has too many labels".into(),
                            }
                        })?;
                        iir_label_map.insert(name.clone(), label_counter);
                    }
                }
            }
        }

        // ── Liveness analysis for Y-register save/restore ────────────────
        //
        // In BEAM, executing a `call` or `call_ext` instruction clobbers ALL
        // x-registers.  Values that must survive across a call must be saved
        // to Y-registers (stack slots) before the call and restored afterwards.
        //
        // We compute, for each call at instruction index `call_idx`, the set of
        // IIR variables that are:
        //   1. Defined (as a parameter or as a prior instruction's dest) before
        //      the call, AND
        //   2. Used as a source operand in some instruction AFTER the call.
        //
        // These variables must be spilled to Y-registers around the call.
        //
        // Algorithm:
        //   a) Build `def_before[v]` = true for params, and true for instr dest
        //      at position j if j < call_idx (strict, not equal).
        //   b) Build `last_use[v]` = max index where `v` appears as a Var source.
        //   c) For each call at `call_idx`, collect variables where
        //      def_before(v, call_idx) AND last_use[v] > call_idx.
        //
        // The union over all calls forms `all_live_vars`, each assigned a
        // Y-register slot.

        // Step (a)/(b): build def_pos and last_use maps.
        // def_pos[v] = index of the instruction that produces v.  Parameters get
        // usize::MAX so that `def_pos[v] < call_idx` is always true.
        let mut def_pos: HashMap<String, usize> = HashMap::new();
        let mut last_use: HashMap<String, usize> = HashMap::new();

        for (param_name, _) in &func.params {
            // Sentinel: parameters are "defined before any instruction" →
            // always satisfy def_pos < call_idx.
            def_pos.insert(param_name.clone(), usize::MAX);
        }

        for (idx, instr) in func.instructions.iter().enumerate() {
            // Source variables
            for src in &instr.srcs {
                if let Operand::Var(name) = src {
                    // Only track data variables — skip label-name variables
                    // (they appear as srcs of `label`, `jmp`, `jmp_if_*` but
                    // are looked up in `iir_label_map`, not in reg_map).
                    if reg_map.contains_key(name.as_str()) {
                        last_use.insert(name.clone(), idx);
                    }
                }
            }
            // Destination variable
            if let Some(dest) = &instr.dest {
                // Only record the first definition (SSA: each var is defined once).
                def_pos.entry(dest.clone()).or_insert(idx);
            }
        }

        // Step (b2): extend `last_use` across BACKWARD BRANCHES.
        //
        // `last_use` above is the maximum *textual* index at which a variable is
        // read, which is only correct for straight-line code. A loop reads its
        // variables again on the next iteration, so a variable whose last
        // textual use sits at the bottom of the loop is NOT dead there — and
        // treating it as dead means it is never spilled around a call inside
        // the loop, and the call clobbers it.
        //
        // That is not hypothetical: it is exactly the Brainfuck tape loop, the
        // motivating workload for the `:atomics` memory ops. `[-]` lowers to a
        // loop whose last textual use of the tape pointer is the `store_byte`
        // at the bottom, so the pointer was never preserved and the next
        // iteration called `atomics:get(1, 3)` on the leftover argument of the
        // previous `atomics:put`.
        //
        // For every backward branch at `j` targeting a label at `i <= j`, every
        // variable read anywhere in `[i, j]` is live at least until `j`. Iterate
        // to a fixpoint so nested loops converge.
        {
            let label_at: HashMap<&str, usize> = func
                .instructions
                .iter()
                .enumerate()
                .filter(|(_, ins)| ins.op == "label")
                .filter_map(|(idx, ins)| match ins.srcs.first() {
                    Some(Operand::Var(name)) => Some((name.as_str(), idx)),
                    _ => None,
                })
                .collect();

            loop {
                let mut changed = false;
                for (j, ins) in func.instructions.iter().enumerate() {
                    if !matches!(ins.op.as_str(), "jmp" | "jmp_if_true" | "jmp_if_false") {
                        continue;
                    }
                    // The branch target is the LAST source operand: `jmp %L`
                    // has one, `jmp_if_*` has `(cond, %L)`.
                    let target = match ins.srcs.last() {
                        Some(Operand::Var(name)) => label_at.get(name.as_str()).copied(),
                        _ => None,
                    };
                    let Some(i) = target else { continue };
                    if i > j {
                        continue; // forward branch — textual order already covers it
                    }
                    for body in &func.instructions[i..=j] {
                        for src in &body.srcs {
                            if let Operand::Var(name) = src {
                                if !reg_map.contains_key(name.as_str()) {
                                    continue; // a label name, not a data variable
                                }
                                let entry = last_use.entry(name.clone()).or_insert(j);
                                if *entry < j {
                                    *entry = j;
                                    changed = true;
                                }
                            }
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
        }

        // Step (c): for each call instruction, determine which variables
        // are live across it.
        let mut live_across: HashMap<usize, Vec<String>> = HashMap::new();

        for (call_idx, instr) in func.instructions.iter().enumerate() {
            // EVERY op that emits a `call_ext` must be listed here, not just
            // the ones that look like calls in the IIR. A call clobbers the
            // x-registers, so an op missing from this list has its live
            // variables silently destroyed — the failure is a wrong VALUE, not
            // a crash. The six `:atomics` memory ops each emit a `call_ext`;
            // omitting them made `atomics:get` receive `(1, 45)` instead of
            // `(Ref, 1)`, because the reference and index had been overwritten
            // by an earlier `atomics:put` return.
            if !matches!(
                instr.op.as_str(),
                "call" | "call_ext" | "str_concat" | "print_str"
                    | "alloc_bytes" | "alloc_array"
                    | "store_byte" | "array_set"
                    | "load_byte" | "array_get"
                    // `call_closure` emits TWO call_ext (erlang:'++'/2 then
                    // erlang:apply/3). It was missing here before the six
                    // memory ops were added, so a variable live across a
                    // closure call was silently destroyed.
                    | "call_closure"
                    // `str_slice` emits `lists:sublist/3` via call_ext (see
                    // `import_sublist` above) — the same reasoning applies.
                    | "str_slice"
                    // `str_index` emits `lists:nth/2` via call_ext (see
                    // `import_nth` above) — the same reasoning applies.
                    | "str_index"
                    // BEAM03 continuation: `f64_pow` emits `math:pow/2` via
                    // call_ext (see `import_pow` above) — `math:pow/2` is not
                    // a guard BIF, so it cannot use gc_bif2 like add/sub/mul.
                    | "f64_pow"
                    // VM-LOOP-24: the single-argument `math:*` transcendentals
                    // emit `call_ext` for the same reason `f64_pow` does —
                    // see the `import_sqrt`/… comment above.
                    | "f64_sqrt" | "f64_sin" | "f64_cos" | "f64_ln" | "f64_exp"
                    | "f64_atan" | "f64_tan"
                    // BEAM10: `array_len` emits `call_ext` on BOTH substrates
                    // -- `atomics:info/1` then `maps:get/2`, or
                    // `ets:lookup_element/3`. Omitting it here does NOT mean
                    // "no registers get saved and everything else still
                    // works": `restore_live_across_imported_call!` ends with
                    // `sanitize_normal_x_after_call!`, which nils every normal
                    // x-register it cannot prove is live or the result. With
                    // an empty `live_across` entry it can prove nothing, so it
                    // nils them ALL, and the next arithmetic op fails with
                    // `badarith` on `[]` instead of a number.
                    //
                    // That is exactly what happened: every one of the five
                    // end-to-end ALGOL array programs died with
                    // `{badarith,[{erlang,'-',[1,[]]}]}` until `array_len` was
                    // added to this list -- and it happened despite BEAM10
                    // carrying a section warning about this precise class,
                    // which is the fourth time this backend has been bitten by
                    // it (VM-D029, VM-D035, #15332).
                    //
                    // Note for anyone adding the next call-emitting op: a test
                    // asserting "the emitted sequence is wrapped in a
                    // save/restore bracket" would NOT have caught this. The
                    // bracket was present and correct. What was empty was the
                    // set of variables it had to save. Only running the code,
                    // or asserting against THIS list, catches it.
                    | "array_len"
                    // LANG83 PR7b: `f64_digits` / `f64_exp10` are a local
                    // `call` to '__iir_f64_digits'/1 / '__iir_f64_exp10'/1,
                    // which clobbers every X register like a call_ext.
                    | "f64_digits" | "f64_exp10"
                    // LANG83 A3: each host byte op is a local `call` too.
                    | "host_read_byte" | "host_write_byte"
                    // BEAM08/issue #15332: `global_store` emits `erlang:put/2`
                    // via `call_ext` (previously `gc_bif2` — see the
                    // `"global_store"` match arm below for the full
                    // real-`erl` evidence this was wrong). It was missing
                    // from this list the whole time `gc_bif2` was assumed
                    // non-clobbering; now that it is a genuine `call_ext`,
                    // any OTHER live variable must be Y-spilled across it
                    // exactly like every other imported call here.
                    | "global_store"
                    // `str_const` emits no call, but it now emits a
                    // `test_heap` before its `put_list` chain (see its arm
                    // below), and a `test_heap` that collects is the same
                    // hazard as a call for every X register above `live`.
                    | "str_const"
            ) && !(instr.op == "call_builtin" && matches!(instr.srcs.first(),
                // BEAM07: `input_more`/`input_i64`/`input_str` each emit a
                // real `call_ext` (`io:get_line/1`, and `input_i64`/
                // `input_str` additionally `string:to_integer/1` /
                // `string:trim/3`) somewhere in their expansion — the same
                // "every call_ext-emitting op must be listed" rule `putchar`
                // already follows just above.
                // LANG83: `print_i64` now emits `call_ext io:format/2`.
                Some(Operand::Var(name)) if matches!(
                    name.as_str(), "putchar" | "print_i64" | "write_i64" | "getchar" | "input_more"
                        | "input_i64" | "input_str"
                ))) {
                continue;
            }

            let call_dest: Option<&str> = instr.dest.as_deref();

            let live_vars: Vec<String> = def_pos.iter()
                .filter(|(var_name, &d_pos)| {
                    // Defined before this call:
                    // - parameters: d_pos == usize::MAX (always "before")
                    // - instruction results: d_pos < call_idx (strictly before)
                    let defined_before = d_pos == usize::MAX || d_pos < call_idx;
                    // Used after this call:
                    let used_after = last_use.get(var_name.as_str())
                        .map(|&u| u > call_idx)
                        .unwrap_or(false);
                    // Not the destination of this call (that's a new binding):
                    let not_call_dest = call_dest != Some(var_name.as_str());

                    defined_before && used_after && not_call_dest
                })
                .map(|(name, _)| name.clone())
                .collect::<std::collections::BTreeSet<_>>()  // sort for determinism
                .into_iter()
                .collect();

            if !live_vars.is_empty() {
                live_across.insert(call_idx, live_vars);
            }
        }

        // Assign a Y-register slot to every variable that is live across at
        // least one call.  We collect all such variables, sort for determinism,
        // and assign slots 0, 1, 2, …
        let mut all_live_vars: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for vars in live_across.values() {
            for v in vars {
                all_live_vars.insert(v.clone());
            }
        }

        // A Y slot roots one temporary across a call inside a single IIR
        // instruction. These expansions never overlap, so the length handoff,
        // ETS table handoff, and closure atom handoff share one slot. Count it
        // before the u8 cast; 256 slots cannot be represented by BEAM Y regs.
        let has_transient_call = func.instructions.iter().any(|instr| {
            (instr.op == "alloc_array"
                && matches!(instr.type_hint.as_str(), "array<f64>" | "array<str>"))
                || (instr.op == "array_set"
                    && matches!(instr.type_hint.as_str(), "f64" | "str"))
                || instr.op == "call_closure"
        });
        if all_live_vars.len() + usize::from(has_transient_call) > 255 {
            return Err(IIRBeamError::UnsupportedOp {
                function: func.name.clone(),
                op: format!(
                    "too many Y-register slots ({} live variables, {} transient call slot); \
                     BEAM Y-registers are limited to 255",
                    all_live_vars.len(), usize::from(has_transient_call)
                ),
            });
        }

        let mut y_reg_map: HashMap<String, u8> = HashMap::new();
        for (slot, var) in all_live_vars.iter().enumerate() {
            y_reg_map.insert(var.clone(), slot as u8);
        }

        let transient_call_slot = has_transient_call.then_some(y_reg_map.len() as u8);
        let n_yregs = (y_reg_map.len() + usize::from(has_transient_call)) as u8;

        fn_metas.push(FnMeta {
            fn_atom,
            arity: func.params.len() as u32,
            entry_label,
            reg_map,
            iir_label_map,
            next_reg: next_reg as u8, // safe: bounded to <255 by alloc_reg!
            y_reg_map,
            live_across,
            n_yregs,
            transient_call_slot,
            floor_tmp,
        });
    }

    // ── Step 4a: LANG83 A3 host byte helpers ───────────────────────────────
    //
    // Like the digit queries below: interned only when used, labels reserved
    // now, bodies appended after the last user function.
    let host_beam: Option<lang83_host::HostBeam> = {
        let uses = |op: &str| module.functions.iter().flat_map(|f| &f.instructions).any(|i| i.op == op);
        let (reads, writes) = (uses("host_read_byte"), uses("host_write_byte"));
        if !(reads || writes) {
            None
        } else {
            if let Some(f) = module.functions.iter().find(|f| lang83_host::HELPER_NAMES.contains(&f.name.as_str())) {
                return Err(IIRBeamError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "a module function may not take a synthetic host helper's name".into(),
                });
            }
            let mut helper = |name: &str| -> Result<lang83_f64::Helper, IIRBeamError> {
                let overflow = || IIRBeamError::UnsupportedOp {
                    function: name.to_string(),
                    op: "label counter overflow — module has too many labels".into(),
                };
                let fi_label = label_counter.checked_add(1).ok_or_else(overflow)?;
                let entry_label = fi_label.checked_add(1).ok_or_else(overflow)?;
                label_counter = entry_label;
                Ok(lang83_f64::Helper { atom: atoms.intern(name), arity: 1, fi_label, entry_label })
            };
            let read = if reads { Some(helper(lang83_host::HELPER_NAMES[0])?) } else { None };
            let write = if writes { Some(helper(lang83_host::HELPER_NAMES[1])?) } else { None };
            let setopts = atoms.intern("setopts");
            Some(lang83_host::HostBeam {
                read,
                write,
                lit_latin1: literal_pool.intern_term(lang83_host::etf_latin1_options()),
                imp_setopts: imports.intern(io_atom, setopts, 1),
                imp_get_chars: import_get_chars,
                imp_put_chars: import_put_chars,
                imp_hd: import_hd,
                imp_put: import_put,
                imp_get: import_get,
                imp_error: import_error,
                atom_empty,
                atom_eof,
                atom_true: atoms.intern("true"),
                atom_ok: atoms.intern("ok"),
                atom_ended_key: atoms.intern("$iir_host_input_ended"),
                atom_read_failed: atoms.intern("host: ReadFailed"),
                atom_overflow: atoms.intern(interpreter_ir::exception_kind::TRAP_OVERFLOW),
                atom_type: atoms.intern(interpreter_ir::exception_kind::TRAP_TYPE),
            })
        }
    };

    // ── Step 4b: LANG83 PR7b digit queries ─────────────────────────────────
    //
    // Interned here, after every function's labels are reserved, so a module
    // that asks for no digits keeps byte-identical atom/import/literal tables
    // and label numbering. Each helper's two preamble labels are reserved now
    // (the call sites below need the entry labels); the bodies are appended
    // after the last user function. The shared digit parse
    // '__iir_f64_shortest'/1 comes with either query.
    let uses_op = |op: &str| module.functions.iter().flat_map(|f| &f.instructions).any(|i| i.op == op);
    let (uses_digits, uses_exp10) = (uses_op("f64_digits"), uses_op("f64_exp10"));
    let f64_beam: Option<lang83_f64::F64Beam> = if uses_digits || uses_exp10 {
        if let Some(f) = module.functions.iter().find(|f| lang83_f64::HELPER_NAMES.contains(&f.name.as_str())) {
            return Err(IIRBeamError::InvalidOperand {
                function: f.name.clone(),
                detail: "a module function may not take a synthetic float helper's name".into(),
            });
        }
        let overflow = || IIRBeamError::UnsupportedOp {
            function: "__iir_f64_shortest".into(),
            op: "label counter overflow — module has too many labels".into(),
        };
        let mut helper = |name: &str, arity: u32| -> Result<lang83_f64::Helper, IIRBeamError> {
            let fi_label = label_counter.checked_add(1).ok_or_else(overflow)?;
            let entry_label = fi_label.checked_add(1).ok_or_else(overflow)?;
            label_counter = entry_label;
            Ok(lang83_f64::Helper { atom: atoms.intern(name), arity, fi_label, entry_label })
        };
        let shortest = helper("__iir_f64_shortest", 1)?;
        let digits = if uses_digits { Some(helper("__iir_f64_digits", 1)?) } else { None };
        let exp10 = if uses_exp10 { Some(helper("__iir_f64_exp10", 1)?) } else { None };
        let mut import = |m: u32, f: &str, arity: u32| {
            let fa = atoms.intern(f);
            imports.intern(m, fa, arity)
        };
        let imp_float_to_list = import(erlang_atom, "float_to_list", 2);
        let imp_split = import(string_atom, "split", 2);
        let imp_list_to_integer = import(erlang_atom, "list_to_integer", 1);
        let mut lits = HashMap::new();
        lits.insert("[short]", literal_pool.intern_term(lang83_f64::etf_short_option()));
        for text in lang83_f64::TEXT_LITERALS {
            lits.insert(*text, literal_pool.intern_term(lang83_f64::etf_string(text)));
        }
        Some(lang83_f64::F64Beam {
            shortest,
            digits,
            exp10,
            atom_leading: atoms.intern("leading"),
            atom_trailing,
            imp_float_to_list,
            imp_split,
            imp_list_to_integer,
            imp_append: import_append,
            imp_length: import_length,
            imp_sub: import_sub,
            imp_add: import_add,
            imp_trim: import_trim,
            lits,
        })
    } else {
        None
    };

    // ── Step 5: second pass — emit BEAM instructions ──────────────────────

    // Build a map from function name to entry label for `call` instructions.
    let fn_entry_map: HashMap<&str, u32> = module.functions.iter()
        .zip(fn_metas.iter())
        .map(|(f, meta)| (f.name.as_str(), meta.entry_label))
        .collect();

    let mut instrs: Vec<BEAMInstruction> = Vec::new();
    let mut exports: Vec<BEAMExport> = Vec::new();

    // Reset the label counter for the preamble labels (we already counted
    // them above; now we re-emit them in order).
    //
    // Implementation note: we stored the entry_label in fn_metas, so we
    // derive the fi_label as entry_label - 1.
    for (func, meta) in module.functions.iter().zip(fn_metas.iter()) {
        let fi_label = meta.entry_label - 1;

        // ── Preamble: {label, L_fi}; {func_info, Mod, Fun, Arity}; {label, L_entry}
        //
        // This triple is required by the BEAM loader.  `func_info` provides
        // the human-readable function signature used in stack traces and error
        // messages.  `L_fi` is not exported; `L_entry` is.
        instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(fi_label as u64)]));
        instrs.push(BEAMInstruction::new(OP_FUNC_INFO, vec![
            BEAMOperand::a(mod_atom),
            BEAMOperand::a(meta.fn_atom),
            BEAMOperand::u(meta.arity as u64),
        ]));
        instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(meta.entry_label as u64)]));

        // The function's entry label is what callers jump to and what the
        // export table points at.
        exports.push(BEAMExport {
            function_atom_index: meta.fn_atom,
            arity: meta.arity,
            label: meta.entry_label,
        });

        // ── Stack frame allocation (Y-registers for cross-call liveness) ─────
        //
        // If this function has live variables or an expansion temporary
        // crossing an imported call, we must allocate a stack frame.
        //
        // `{allocate, StackNeed, Live}`:
        //   - StackNeed = number of Y-register slots we will use.
        //   - Live      = number of live X-registers at this point (used by GC
        //                 to scan X-registers for heap pointers).  Conservatively
        //                 set to the function arity (only parameters are live
        //                 at function entry; we haven't read any locals yet).
        if meta.n_yregs > 0 {
            instrs.push(BEAMInstruction::new(OP_ALLOCATE, vec![
                BEAMOperand::u(meta.n_yregs as u64),  // StackNeed
                BEAMOperand::u(meta.arity as u64),    // Live (function arity)
            ]));

            // BEAM07 discovery: `allocate` reserves `n_yregs` stack slots but
            // does NOT initialize them — a real `erlc` always follows it with
            // `init_yregs` to zero every freshly-allocated slot before first
            // use, precisely because a GC that runs before a slot's first
            // write would otherwise scan whatever garbage word was already on
            // the stack (leftover from a prior call frame) as if it were a
            // live Erlang term. This backend never emitted the equivalent of
            // `init_yregs`, and every prior op happened to save its ONE live
            // variable into its ONE Y-slot before the first `call`/`gc_bif`
            // inside that same function could trigger a GC — so the gap was
            // latent. `input_str`/`input_i64` (BEAM07) is the first op to put
            // TWO independent call-sites in one straight-line function, each
            // introducing a NEW live variable into a NEW Y-slot only at its
            // OWN save point: `input_str A$` populates y0, then `input_str
            // B$`'s OWN `io:get_line`/`string:trim` calls can trigger a GC
            // while y1 (for B$, not written until after B$'s read
            // completes) is still uninitialized stack garbage — confirmed by
            // a real-`erl` round-trip that printed a corrupted, clearly-
            // garbage list for the FIRST read's result after the SECOND
            // read's own calls ran (see `code/specs/BEAM07-beam-host-input.md`
            // for the disassembly that pinned this down). Filed as a
            // pre-existing framework gap this slice fixes at the source
            // (every function that allocates a stack frame benefits, not
            // just the new host-input ops): initialize every slot to BEAM's
            // nil sentinel `{a,0}` (an immediate — always a completely safe
            // value for the GC to "scan", it has no referents) immediately
            // after `allocate`, exactly mirroring what `init_yregs` achieves
            // without needing a new operand-list encoding.
            for slot in 0..meta.n_yregs {
                instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                    BEAMOperand::a(0), BEAMOperand::y(slot),
                ]));
            }
        }

        // GC live operands describe a contiguous prefix, not just variables
        // used so far. Future locals must already contain valid immediate terms.
        // Allocate first: only incoming parameters are roots during allocation.
        for reg in meta.arity as u8..meta.next_reg {
            instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                BEAMOperand::a(0), BEAMOperand::x(reg),
            ]));
        }

        // ── Translate each IIR instruction ──────────────────────────────────

        // `live` = number of live x-registers at gc_bif call sites.
        // We conservatively use next_reg (all assigned registers may be live).
        let live = meta.next_reg as u64;

        // Synthetic label counter for comparisons and conditional branches.
        // These labels are generated on demand and must be globally unique.
        // We'll increment the outer label_counter inside the loop.
        // (We can't borrow `label_counter` mutably inside a closure here,
        //  so we use a raw counter variable.)
        let reg_map = &meta.reg_map;
        let y_reg_map = &meta.y_reg_map;
        let live_across = &meta.live_across;
        let n_yregs = meta.n_yregs;
        let iir_label_map = &meta.iir_label_map;
        let fn_name = &func.name;

        // BEAM10: `array_len` needs to know which substrate each handle lives
        // on, and its own `type_hint` cannot tell it. Built once for the whole
        // function rather than accumulated as the loop walks, so that a handle
        // defined on a later-numbered block but reached first through a back
        // edge still resolves -- a linear accumulation would see a use before
        // its definition and refuse a program that is perfectly well-formed.
        let substrates = array_substrate_map(func);

        // Helper closure: look up a variable register or return an error.
        // (We define this as a macro-like helper to avoid borrow issues.)
        macro_rules! var_reg {
            ($name:expr) => {{
                match reg_map.get($name.as_str()) {
                    Some(&r) => r,
                    None => return Err(IIRBeamError::UndefinedVariable {
                        function: fn_name.clone(),
                        name: $name.to_string(),
                    }),
                }
            }};
        }

        // Helper: resolve an operand to a BEAM x-register.
        macro_rules! operand_reg {
            ($op:expr) => {{
                match $op {
                    Operand::Var(name) => var_reg!(name),
                    _ => return Err(IIRBeamError::InvalidOperand {
                        function: fn_name.clone(),
                        detail: format!(
                            "expected variable operand, got {:?}", $op
                        ),
                    }),
                }
            }};
        }

        // Helper: safely get the Nth source operand of `$instr`, returning an
        // error instead of panicking when a malformed instruction has fewer
        // sources than needed.  We pass `$instr` explicitly because
        // `macro_rules!` hygiene requires outer variables to be passed as
        // arguments rather than captured by name.
        macro_rules! get_src {
            ($instr:expr, $n:expr) => {{
                let _instr = $instr;
                _instr.srcs.get($n).ok_or_else(|| IIRBeamError::InvalidOperand {
                    function: fn_name.clone(),
                    detail: format!(
                        "{}: expected at least {} source operand(s), got {}",
                        _instr.op, $n + 1, _instr.srcs.len()
                    ),
                })?
            }};
        }

        // Integer immediates need no scratch register in BIF/test operands.
        macro_rules! integer_operand {
            ($operand:expr) => {{
                match $operand {
                    Operand::Var(name) => BEAMOperand::x(var_reg!(name)),
                    Operand::Int(value) => BEAMOperand::i(*value as u64),
                    other => return Err(IIRBeamError::InvalidOperand {
                        function: fn_name.clone(),
                        detail: format!("expected integer or variable operand, got {:?}", other),
                    }),
                }
            }};
        }

        // Helper: resolve an IIR label name to a BEAM label number.
        // We use `&*$name` to coerce both `String` and `&str` to `&str`,
        // avoiding the unstable `str::as_str()` method (stabilized after 1.94).
        macro_rules! resolve_label {
            ($name:expr) => {{
                match iir_label_map.get(&*$name) {
                    Some(&lbl) => lbl,
                    None => return Err(IIRBeamError::UndefinedLabel {
                        function: fn_name.clone(),
                        label: $name.to_string(),
                    }),
                }
            }};
        }

        // Imported calls follow the same calling convention as local BEAM
        // calls: x-registers are clobbered. Runtime string concatenate and
        // output use imports, so preserve the computed liveness set around
        // those operations just as the `call` arm does below.
        macro_rules! save_live_across_imported_call {
            ($idx:expr) => {{
                if let Some(live_vars) = live_across.get(&$idx) {
                    for var in live_vars {
                        let x_reg = var_reg!(var);
                        let y_slot = match y_reg_map.get(var) {
                            Some(&slot) => slot,
                            None => return Err(IIRBeamError::UnsupportedOp {
                                function: fn_name.clone(),
                                op: format!("missing Y register for live variable {var:?}"),
                            }),
                        };
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(x_reg),
                            BEAMOperand::y(y_slot),
                        ]));
                    }
                }
            }};
        }

        // Call results have already been captured and live values restored.
        // All other normal X registers may be invalid after a call or compact
        // GC. Reinitialize them before a later GC scans the normal prefix.
        // Scratch registers belong to individual expansions and are excluded.
        macro_rules! sanitize_normal_x_after_call {
            ($idx:expr) => {{
                let dest = func.instructions[$idx].dest.as_ref();
                let live_vars = live_across.get(&$idx);
                for reg in 0..meta.next_reg {
                    let is_result = dest.and_then(|name| reg_map.get(name.as_str()))
                        .is_some_and(|&r| r == reg);
                    let is_restored = live_vars.is_some_and(|vars| vars.iter()
                        .any(|name| reg_map.get(name.as_str()) == Some(&reg)));
                    if !is_result && !is_restored {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::a(0), BEAMOperand::x(reg),
                        ]));
                    }
                }
            }};
        }

        macro_rules! restore_live_across_imported_call {
            ($idx:expr) => {{
                if let Some(live_vars) = live_across.get(&$idx) {
                    for var in live_vars {
                        let x_reg = var_reg!(var);
                        let y_slot = match y_reg_map.get(var) {
                            Some(&slot) => slot,
                            None => return Err(IIRBeamError::UnsupportedOp {
                                function: fn_name.clone(),
                                op: format!("missing Y register for live variable {var:?}"),
                            }),
                        };
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::y(y_slot),
                            BEAMOperand::x(x_reg),
                        ]));
                    }
                }
                sanitize_normal_x_after_call!($idx);
            }};
        }

        // BEAM07: allocate one fresh synthetic label, expanding the exact
        // `label_counter.checked_add(1).ok_or_else(...)` boilerplate every
        // other multi-label arm (e.g. `str_cmp` above) repeats by hand. The
        // host-input builtins need several labels each, so this macro is
        // pulled out rather than re-typed per label.
        macro_rules! alloc_synth_label {
            ($what:expr) => {{
                label_counter = label_counter.checked_add(1).ok_or_else(|| {
                    IIRBeamError::UnsupportedOp {
                        function: fn_name.clone(),
                        op: format!("label counter overflow — too many {}", $what),
                    }
                })?;
                label_counter
            }};
        }

        // ── Instruction loop (index-based for alloc+field_store look-ahead) ─
        //
        // The alloc+field_store+field_store → put_list fusion requires us to
        // peek two instructions ahead.  We use an explicit index loop rather
        // than a for-each so we can skip forward by 2 after consuming the
        // field_stores.
        let mut instr_idx = 0;
        while instr_idx < func.instructions.len() {
            let instr = &func.instructions[instr_idx];
            instr_idx += 1;  // advance by default; overridden for alloc fusion

            match instr.op.as_str() {

                // ── const Int / Bool / ref<LispyPair> (nil) ─────────────────
                //
                // Three cases:
                //
                // 1. Int literal: `move {i,value} {x,rd}`.
                // 2. Bool literal: false=0, true=1 — same move but with 0 or 1.
                // 3. `const 0 : ref<LispyPair>` = nil sentinel.
                //    Lowered to `move {a,nil_atom_index} {x,rd}` where
                //    nil_atom_index is the BEAM atom index for `"[]"`.
                //    This is what make_nil lowers to after Phase 2.
                "const" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "const instruction must have a dest".into(),
                        }),
                    };

                    // Special case: nil sentinel (make_nil → `const 0 : ref<LispyPair>`).
                    // The integer 0 is the cross-backend nil sentinel; we map it
                    // to BEAM's nil term `{a,0}` (NOT to the atom '[]').
                    //
                    // In BEAM's compact-term encoding, `{a,0}` is the special nil
                    // (empty list) value.  Atom indices start at 1; index 0 is
                    // reserved for nil.  Using atom_nil (e.g. index 14 = '[]')
                    // would put the ATOM '[]' in the register, which is not a list.
                    if instr.type_hint == "ref<LispyPair>" {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::a(0), // BEAM nil = {a,0} = empty-list []
                            BEAMOperand::x(rd),
                        ]));
                        continue;
                    }

                    // BEAM03: f64 float constant — no immediate encoding
                    // exists, so intern into the module literal table and
                    // move a {tag_z,4}+{tag_u,index} literal reference.
                    // (validate_for_beam already rejects any type_hint other
                    // than "f64" on a Float const, so no check needed here.)
                    if let Some(Operand::Float(v)) = instr.srcs.first() {
                        let idx = literal_pool.intern_f64(*v);
                        let mut operands = literal_operand(idx).to_vec();
                        operands.push(BEAMOperand::x(rd));
                        instrs.push(BEAMInstruction::new(OP_MOVE, operands));
                        continue;
                    }

                    let value: u64 = match instr.srcs.first() {
                        Some(Operand::Int(n)) => *n as u64,
                        Some(Operand::Bool(b)) => if *b { 1 } else { 0 },
                        Some(other) => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!(
                                "const operand must be Int or Bool, got {:?}", other
                            ),
                        }),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "const instruction has no source operand".into(),
                        }),
                    };
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(value),   // {i,val} — integer immediate
                        BEAMOperand::x(rd),      // {x,rd}  — destination register
                    ]));
                }

                // ── str_const → Erlang list of bytes ───────────────────────
                //
                // BEAM's compact encoder exposes list construction, not an
                // arbitrary binary literal term. Lower the literal's bytes
                // (any value, LANG83 PR5b) to `[byte, ...]` with `put_list`, building right to
                // left from BEAM nil (`{a,0}`). This is the representation
                // consumed by `erlang:'++'/2` and `io:put_chars/1` below.
                //
                // Each cons cell is two heap words, and `put_list` writes
                // them WITHOUT checking for room -- the reservation is the
                // compiler's job, via `test_heap`. This arm reserved nothing,
                // so every string literal wrote 2 x len words past whatever
                // the previous `test_heap` had left. Whether that ran into
                // the stack depended on how full the heap happened to be, so
                // it surfaced as an intermittent erl abort, "erl_gc.c, line
                // 775: Overrun stack and heap": deterministic on one main CI
                // shard (lang-aot beam_array_len `b11_str_3d`, Linux OTP
                // 27.3.4.11), never on macOS. The same omission `alloc_array`
                // and `array_set` were fixed for (see their arms).
                //
                // `test_heap` may collect, and only x0..x(live-1) survive a
                // collection, so the live variables are parked in their Y
                // slots around it (`str_const` is listed with the other GC
                // points in `live_across`) and `live` is 0.
                "str_const" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "str_const must have a destination".into(),
                        }),
                    };
                    // A `Str` or raw-byte `Bytes` literal (LANG83 PR5b): one
                    // list element per byte, any value 0–255.
                    let text: &[u8] = match instr.srcs.as_slice() {
                        [lit @ (Operand::Str(_) | Operand::Bytes(_))] => lit.as_lit_bytes().unwrap_or_default(),
                        _ => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "str_const must have one string literal source".into(),
                        }),
                    };
                    if !text.is_empty() {
                        let words = 2 * text.len() as u64;
                        let cur_idx = instr_idx - 1;
                        save_live_across_imported_call!(cur_idx);
                        instrs.push(BEAMInstruction::new(OP_TEST_HEAP, vec![
                            BEAMOperand::u(words), BEAMOperand::u(0),
                        ]));
                        restore_live_across_imported_call!(cur_idx);
                    }
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(0),
                        BEAMOperand::x(rd),
                    ]));
                    for &byte in text.iter().rev() {
                        instrs.push(BEAMInstruction::new(OP_PUT_LIST, vec![
                            BEAMOperand::i(byte as u64),
                            BEAMOperand::x(rd),
                            BEAMOperand::x(rd),
                        ]));
                    }
                }

                // ── str_concat → erlang:'++'/2 ─────────────────────────────
                "str_concat" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "str_concat must have a destination".into(),
                        }),
                    };
                    let (left, right) = match instr.srcs.as_slice() {
                        [Operand::Var(left), Operand::Var(right)] => {
                            (var_reg!(left), var_reg!(right))
                        }
                        _ => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "str_concat requires two variable sources".into(),
                        }),
                    };
                    let cur_idx = instr_idx - 1;

                    // ── LANG83 PR5a: the module's string ceiling ──────────────
                    //
                    //   gc_bif1 Live=live     length/1 left  -> s_la
                    //   gc_bif1 Live=s_la+1   length/1 right -> s_lb
                    //   gc_bif2 '+'/2 s_la s_lb -> s_la      ; an Erlang integer: no wrap
                    //   is_lt {f,OK} Ceiling s_la            ; fall through iff sum > ceiling
                    //   <erlang:error('Trap.Overflow')>
                    // OK:
                    //
                    // Checked before `++` builds anything. Both scratch registers
                    // sit above every variable register (`live`), so they clobber
                    // no variable.
                    //
                    // ### Why the second `length` has a bigger `Live`
                    //
                    // `length/1` is not an ordinary guard BIF on a real VM. A
                    // list can be a million cells long, so since OTP 22 the
                    // loader rewrites every `gc_bif1 ... erlang:length/1` into a
                    // pair that can yield half-way and resume later:
                    //
                    //   i_length_setup Live Src      ; x[Live]   = Src   (cursor)
                    //                                ; x[Live+1] = 0     (count)
                    //                                ; x[Live+2] = Src   (original)
                    //   i_length Fail Live Dst       ; walk, maybe trap, then Dst
                    //
                    // The three registers starting at x[Live] are its private
                    // save area, written BEFORE the result lands in Dst. So the
                    // `Live` operand is not just a hint for the garbage
                    // collector here: every register at or above it, up to
                    // Live+2, is overwritten.
                    //
                    // The first `length` writes s_la = x[live]. If the second
                    // one also said Live=live, its setup would store `right`
                    // (the string itself) straight over s_la, and the `'+'`
                    // below would compute `right + length(right)` -- exactly the
                    // `badarith` `erlang:'+'("K", 1)` real `erl` raised on
                    // every `str_concat` (CI, PR #18799). Declaring s_la live
                    // (Live = s_la+1) is the honest statement anyway -- it IS
                    // live -- and moves the save area to s_la+1..s_la+3, where
                    // only s_lb (written last, by `i_length` itself) lives.
                    //
                    // The save area therefore reaches next_reg+3, so the guard
                    // below reserves four registers, not two, the same budget
                    // `str_slice`/`str_index` already keep for their `length`.
                    let top = meta.next_reg.checked_add(3).filter(|t| *t < 255);
                    let Some(_) = top else {
                        return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: format!(
                                "str_concat: needs 4 scratch registers but only {} remain below x255",
                                255u16 - meta.next_reg as u16
                            ),
                        });
                    };
                    let (s_la, s_lb) = (meta.next_reg, meta.next_reg + 1);
                    let ok_lbl = alloc_synth_label!("str_concat ceiling checks");
                    let overflow_atom = atoms.intern(interpreter_ir::exception_kind::TRAP_OVERFLOW);
                    for (from, to, live_here) in [(left, s_la, live), (right, s_lb, u64::from(s_la) + 1)] {
                        instrs.push(BEAMInstruction::new(OP_GC_BIF1, vec![
                            BEAMOperand::f(0), BEAMOperand::u(live_here),
                            BEAMOperand::u(import_length as u64),
                            BEAMOperand::x(from), BEAMOperand::x(to),
                        ]));
                    }
                    instrs.push(BEAMInstruction::new(OP_GC_BIF2, vec![
                        BEAMOperand::f(0), BEAMOperand::u(live),
                        BEAMOperand::u(import_add as u64),
                        BEAMOperand::x(s_la), BEAMOperand::x(s_lb), BEAMOperand::x(s_la),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_IS_LT, vec![
                        BEAMOperand::f(ok_lbl),
                        BEAMOperand::i(u64::from(module.str_ceiling())),
                        BEAMOperand::x(s_la),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(overflow_atom), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(1), BEAMOperand::u(import_error as u64),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(ok_lbl as u64)]));

                    save_live_across_imported_call!(cur_idx);

                    // Move the two values into x0/x1 without destroying an
                    // operand needed for the other position.
                    if left == 1 && right == 0 {
                        let scratch = meta.next_reg;
                        if scratch == u8::MAX {
                            return Err(IIRBeamError::UnsupportedOp {
                                function: fn_name.clone(),
                                op: "str_concat has no scratch register".into(),
                            });
                        }
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(scratch),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(1), BEAMOperand::x(0),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(scratch), BEAMOperand::x(1),
                        ]));
                    } else if right == 0 && left != 0 {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(1),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(left), BEAMOperand::x(0),
                        ]));
                    } else {
                        if left != 0 {
                            instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                                BEAMOperand::x(left), BEAMOperand::x(0),
                            ]));
                        }
                        if right != 1 {
                            instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                                BEAMOperand::x(right), BEAMOperand::x(1),
                            ]));
                        }
                    }
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(2),
                        BEAMOperand::u(import_append as u64),
                    ]));
                    if rd != 0 {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(rd),
                        ]));
                    }
                    restore_live_across_imported_call!(cur_idx);
                }

                // ── str_slice → lists:sublist(List, Start+1, End-Start) ─────
                //
                // IIR's `[start, end)` is 0-based and half-open (see
                // `interpreter_ir::opcodes` and `vm-core`'s `handle_str_slice`).
                // `lists:sublist/3` is 1-indexed and takes a COUNT, so the call
                // site converts: `Start1 = start + 1`, `Len = end - start`.
                //
                // `lists:sublist` is a real function, not a loader-recognized
                // BIF, so it goes through `call_ext` — which clobbers every
                // x-register. Its three arguments are staged through scratch
                // registers ABOVE `next_reg` first (mirroring `store_byte` /
                // `array_set` above), because moving the operands straight
                // into x0/x1/x2 is a parallel-move hazard: writing x1 can
                // clobber a source register still needed for x2 (or vice
                // versa) when an operand already sits in one of those slots.
                "str_slice" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "str_slice must have a destination".into(),
                        }),
                    };
                    let (src_reg, start_reg, end_reg) = match instr.srcs.as_slice() {
                        [Operand::Var(s), Operand::Var(a), Operand::Var(b)] => {
                            (var_reg!(s), var_reg!(a), var_reg!(b))
                        }
                        _ => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "str_slice requires a string variable and two integer bound variables".into(),
                        }),
                    };
                    let cur_idx = instr_idx - 1;

                    // Scratch registers are u8 and the bank tops out at 255;
                    // guard the same way store_byte/array_set do above. Four
                    // scratch registers now: the three `sublist` args plus
                    // `s_width` for the bounds check below.
                    let top = meta.next_reg.checked_add(3).filter(|t| *t < 255);
                    let Some(_) = top else {
                        return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: format!(
                                "str_slice: needs 4 scratch registers but only {} remain below x255",
                                255u16 - meta.next_reg as u16
                            ),
                        });
                    };
                    let s_src = meta.next_reg;
                    let s_start1 = meta.next_reg + 1;
                    let s_len = meta.next_reg + 2;
                    let s_width = meta.next_reg + 3;

                    // ── Bounds check: trap when start<0 || end<start || end>length(src) ──
                    //
                    // `str_slice` is documented (see `cobol-iir-compiler::ref_mod_slice`
                    // and `vm-core::dispatch::handle_str_slice`) to trap at run time
                    // exactly on this predicate — the same contract the VM/WASM/native
                    // backends already enforce. `lists:sublist/3` alone does NOT
                    // implement it (it silently truncates when `end` runs past the
                    // source length instead of raising), so the check is explicit here,
                    // computed from the ORIGINAL (not yet staged/clobbered) registers,
                    // before the `call_ext` below discards them.
                    instrs.push(BEAMInstruction::new(OP_GC_BIF1, vec![
                        BEAMOperand::f(0), BEAMOperand::u(live),
                        BEAMOperand::u(import_length as u64),
                        BEAMOperand::x(src_reg), BEAMOperand::x(s_width),
                    ]));
                    label_counter = label_counter.checked_add(1).ok_or_else(|| {
                        IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: "label counter overflow — too many str_slice bounds checks".into(),
                        }
                    })?;
                    let trap_lbl = label_counter;
                    label_counter = label_counter.checked_add(1).ok_or_else(|| {
                        IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: "label counter overflow — too many str_slice bounds checks".into(),
                        }
                    })?;
                    let ok_lbl = label_counter;
                    // LANG83 PR5a: integers first. Erlang orders numbers across
                    // types, so a float such as 1.5 would pass the range compares
                    // below (lesson: "BEAM array indexes need an integer guard
                    // before numeric bounds checks").
                    for reg in [start_reg, end_reg] {
                        instrs.push(BEAMInstruction::new(OP_IS_INTEGER, vec![
                            BEAMOperand::f(trap_lbl), BEAMOperand::x(reg),
                        ]));
                    }
                    // Fall through when start >= 0.
                    instrs.push(BEAMInstruction::new(OP_IS_GE, vec![
                        BEAMOperand::f(trap_lbl), BEAMOperand::x(start_reg), BEAMOperand::i(0),
                    ]));
                    // Fall through when end >= start.
                    instrs.push(BEAMInstruction::new(OP_IS_GE, vec![
                        BEAMOperand::f(trap_lbl), BEAMOperand::x(end_reg), BEAMOperand::x(start_reg),
                    ]));
                    // Fall through when length(src) >= end (i.e. end <= width).
                    instrs.push(BEAMInstruction::new(OP_IS_GE, vec![
                        BEAMOperand::f(trap_lbl), BEAMOperand::x(s_width), BEAMOperand::x(end_reg),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(ok_lbl)]));
                    instrs.push(BEAMInstruction::new(
                        OP_LABEL, vec![BEAMOperand::u(trap_lbl as u64)],
                    ));
                    // LANG83 PR5a: erlang:error('Trap.Bounds') — the registered
                    // kind, as an atom, the reason every other BEAM trap uses
                    // (it was `badarg`, which named no kind).
                    let bounds_atom = atoms.intern(interpreter_ir::exception_kind::TRAP_BOUNDS);
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(bounds_atom), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(1), BEAMOperand::u(import_error as u64),
                    ]));
                    instrs.push(BEAMInstruction::new(
                        OP_LABEL, vec![BEAMOperand::u(ok_lbl as u64)],
                    ));

                    // Stage copies BEFORE any GC-capable instruction so every
                    // scratch register holds a valid term once `live` covers
                    // them (same discipline as store_byte/array_set above).
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(src_reg), BEAMOperand::x(s_src),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(start_reg), BEAMOperand::x(s_start1),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(end_reg), BEAMOperand::x(s_len),
                    ]));
                    let live_staged = (s_len as u64) + 1;

                    // s_start1 = start + 1 (0-based → 1-based).
                    instrs.push(BEAMInstruction::new(OP_GC_BIF2, vec![
                        BEAMOperand::f(0), BEAMOperand::u(live_staged),
                        BEAMOperand::u(import_add as u64),
                        BEAMOperand::x(s_start1), BEAMOperand::i(1), BEAMOperand::x(s_start1),
                    ]));
                    // s_len = end - start (original start_reg, untouched above).
                    instrs.push(BEAMInstruction::new(OP_GC_BIF2, vec![
                        BEAMOperand::f(0), BEAMOperand::u(live_staged),
                        BEAMOperand::u(import_sub as u64),
                        BEAMOperand::x(s_len), BEAMOperand::x(start_reg), BEAMOperand::x(s_len),
                    ]));

                    save_live_across_imported_call!(cur_idx);
                    for (from, to) in [(s_src, 0u8), (s_start1, 1u8), (s_len, 2u8)] {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(from), BEAMOperand::x(to),
                        ]));
                    }
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(3),
                        BEAMOperand::u(import_sublist as u64),
                    ]));
                    if rd != 0 {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(rd),
                        ]));
                    }
                    restore_live_across_imported_call!(cur_idx);
                }

                // ── str_len → erlang:length/1 ────────────────────────────────
                //
                // A v1 string is an Erlang character list, so its length is
                // exactly `erlang:length/1` — a recognized guard BIF, so this
                // reuses the same `gc_bif1` pattern as `neg`/`not` (and the
                // same `import_length` `str_slice`'s bounds check already
                // registered). No bounds concern: length has no failure mode.
                "str_len" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "str_len must have a dest".into(),
                        }),
                    };
                    let r = operand_reg!(get_src!(instr, 0));
                    instrs.push(BEAMInstruction::new(OP_GC_BIF1, vec![
                        BEAMOperand::f(0),
                        BEAMOperand::u(live),
                        BEAMOperand::u(import_length as u64),
                        BEAMOperand::x(r),
                        BEAMOperand::x(rd),
                    ]));
                }

                // ── str_index → lists:nth(idx+1, source) ─────────────────────
                //
                // `str_index`'s documented contract traps when `idx < 0` or
                // `idx >= length(source)` (see `vm-core::dispatch::
                // handle_str_index`). `lists:nth/2` is 1-indexed like
                // `sublist`/`atomics` above, so `idx + 1` is computed first —
                // `nth`'s own clauses do fail in both out-of-range directions
                // (see `import_nth`'s doc comment), but with `function_clause`,
                // which names no LANG83 kind, so since PR5a an explicit guard
                // raises `Trap.Bounds` first (below).
                "str_index" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "str_index must have a dest".into(),
                        }),
                    };
                    let (src_reg, idx_reg) = match instr.srcs.as_slice() {
                        [Operand::Var(s), Operand::Var(i)] => (var_reg!(s), var_reg!(i)),
                        _ => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "str_index requires a string variable and an integer index variable".into(),
                        }),
                    };
                    // Scratch registers are u8 and the bank tops out at 255;
                    // guard the same way store_byte/array_set/str_slice do.
                    let top = meta.next_reg.checked_add(3).filter(|t| *t < 255);
                    let Some(_) = top else {
                        return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: format!(
                                "str_index: needs 4 scratch registers but only {} remain below x255",
                                255u16 - meta.next_reg as u16
                            ),
                        });
                    };
                    let t_one = meta.next_reg;
                    let s_src = meta.next_reg + 1;
                    let s_idx = meta.next_reg + 2;
                    let s_width = meta.next_reg + 3;
                    let cur_idx = instr_idx - 1;

                    // ── LANG83 PR5a: Trap.Bounds unless 0 <= idx < length(src) ──
                    //
                    //   gc_bif1 length/1 src -> s_width
                    //   is_integer {f,TRAP} idx            ; a float would pass the
                    //   is_ge      {f,TRAP} idx 0          ;   compares (Erlang orders
                    //   is_lt      {f,TRAP} idx s_width    ;   numbers across types)
                    //   jump {f,OK}
                    // TRAP: <erlang:error('Trap.Bounds')>
                    // OK:
                    //
                    // `lists:nth` would fail too, but with `function_clause`,
                    // which names no kind.
                    instrs.push(BEAMInstruction::new(OP_GC_BIF1, vec![
                        BEAMOperand::f(0), BEAMOperand::u(live),
                        BEAMOperand::u(import_length as u64),
                        BEAMOperand::x(src_reg), BEAMOperand::x(s_width),
                    ]));
                    let trap_lbl = alloc_synth_label!("str_index bounds checks");
                    let ok_lbl = alloc_synth_label!("str_index bounds checks");
                    instrs.push(BEAMInstruction::new(OP_IS_INTEGER, vec![
                        BEAMOperand::f(trap_lbl), BEAMOperand::x(idx_reg),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_IS_GE, vec![
                        BEAMOperand::f(trap_lbl), BEAMOperand::x(idx_reg), BEAMOperand::i(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_IS_LT, vec![
                        BEAMOperand::f(trap_lbl), BEAMOperand::x(idx_reg), BEAMOperand::x(s_width),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(ok_lbl)]));
                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(trap_lbl as u64)]));
                    let bounds_atom = atoms.intern(interpreter_ir::exception_kind::TRAP_BOUNDS);
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(bounds_atom), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(1), BEAMOperand::u(import_error as u64),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(ok_lbl as u64)]));

                    // Stage before the GC-capable `add`, same discipline as
                    // load_byte/array_get above.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(src_reg), BEAMOperand::x(s_src),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(idx_reg), BEAMOperand::x(s_idx),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(1), BEAMOperand::x(t_one),
                    ]));
                    let live_staged = (s_idx as u64) + 1;

                    // s_idx = idx + 1 (0-based IIR index -> 1-based lists:nth).
                    instrs.push(BEAMInstruction::new(OP_GC_BIF2, vec![
                        BEAMOperand::f(0),
                        BEAMOperand::u(live_staged),
                        BEAMOperand::u(import_add as u64),
                        BEAMOperand::x(s_idx), BEAMOperand::x(t_one), BEAMOperand::x(s_idx),
                    ]));

                    save_live_across_imported_call!(cur_idx);
                    // lists:nth(N, List): the 1-based index comes FIRST.
                    for (from, to) in [(s_idx, 0u8), (s_src, 1u8)] {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(from), BEAMOperand::x(to),
                        ]));
                    }
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(2),
                        BEAMOperand::u(import_nth as u64),
                    ]));
                    if rd != 0 {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(rd),
                        ]));
                    }
                    restore_live_across_imported_call!(cur_idx);
                }

                // ── str_eq → exact list equality with a 0/1 result ─────────
                "str_eq" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "str_eq must have a destination".into(),
                        }),
                    };
                    let (left, right) = match instr.srcs.as_slice() {
                        [Operand::Var(left), Operand::Var(right)] => {
                            (var_reg!(left), var_reg!(right))
                        }
                        _ => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "str_eq requires two variable sources".into(),
                        }),
                    };
                    label_counter = label_counter.checked_add(1).ok_or_else(|| {
                        IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: "label counter overflow — too many string comparisons".into(),
                        }
                    })?;
                    let synth = label_counter;
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(0), BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                        BEAMOperand::f(synth), BEAMOperand::x(left), BEAMOperand::x(right),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(1), BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(
                        OP_LABEL, vec![BEAMOperand::u(synth as u64)],
                    ));
                }

                // ── str_cmp → lexical character-list ordering ──────────────
                //
                // Validated ALGOL strings are proper printable-ASCII Erlang
                // character lists. Erlang list term order is lexicographic for
                // these homogeneous lists, including the shorter-prefix rule,
                // so native `is_eq_exact` and `is_lt` yield the E4 ordering.
                // Materialize its conventional -1 / 0 / 1 result without a
                // runtime helper: equality stays 0; otherwise list order picks
                // -1 for left < right and 1 for left > right.
                "str_cmp" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "str_cmp must have a destination".into(),
                        }),
                    };
                    let (left, right) = match instr.srcs.as_slice() {
                        [Operand::Var(left), Operand::Var(right)] => {
                            (var_reg!(left), var_reg!(right))
                        }
                        _ => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "str_cmp requires two variable sources".into(),
                        }),
                    };

                    label_counter = label_counter.checked_add(1).ok_or_else(|| {
                        IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: "label counter overflow — too many string comparisons".into(),
                        }
                    })?;
                    let not_equal = label_counter;
                    label_counter = label_counter.checked_add(1).ok_or_else(|| {
                        IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: "label counter overflow — too many string comparisons".into(),
                        }
                    })?;
                    let greater = label_counter;
                    label_counter = label_counter.checked_add(1).ok_or_else(|| {
                        IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: "label counter overflow — too many string comparisons".into(),
                        }
                    })?;
                    let done = label_counter;

                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(0), BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                        BEAMOperand::f(not_equal), BEAMOperand::x(left), BEAMOperand::x(right),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_JUMP, vec![
                        BEAMOperand::f(done),
                    ]));
                    instrs.push(BEAMInstruction::new(
                        OP_LABEL, vec![BEAMOperand::u(not_equal as u64)],
                    ));
                    instrs.push(BEAMInstruction::new(OP_IS_LT, vec![
                        BEAMOperand::f(greater), BEAMOperand::x(left), BEAMOperand::x(right),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i((-1_i64) as u64), BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_JUMP, vec![
                        BEAMOperand::f(done),
                    ]));
                    instrs.push(BEAMInstruction::new(
                        OP_LABEL, vec![BEAMOperand::u(greater as u64)],
                    ));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(1), BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(
                        OP_LABEL, vec![BEAMOperand::u(done as u64)],
                    ));
                }

                // ── mov dest = src ───────────────────────────────────────────
                //
                // Universal IIR primitive emitted by `dartmouth-basic-iir-compiler`,
                // `oct-iir-compiler`, and any frontend that wants the simplest
                // "copy slot to slot" form.  Lowers directly to a BEAM `move`
                // from a register or integer literal into `{x,reg}` — no arithmetic.
                //
                // The matching `vm-core` dispatch arm (see
                // `vm-core/src/dispatch.rs::handle_mov`) is the JIT-path twin
                // of this lowering — both reduce `mov` to a single value copy.
                "mov" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "mov instruction must have a dest".into(),
                        }),
                    };
                    let source = integer_operand!(get_src!(instr, 0));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        source, // register or integer literal
                        BEAMOperand::x(rd),      // {x,rd}
                    ]));
                }

                // ── alloc ref<LispyPair> → put_list (look-ahead fusion) ──────
                //
                // The three-instruction cons pattern from iir-builtin-lowering:
                //
                //   alloc()                          : ref<LispyPair> → %cell
                //   field_store(%cell, Int(0), %head) : void
                //   field_store(%cell, Int(1), %tail) : void
                //
                // is fused into a single BEAM put_list:
                //
                //   put_list  {x,head_reg}  {x,tail_reg}  {x,cell_reg}
                //
                // We peek at instructions [idx] and [idx+1] (the two field_stores
                // that must immediately follow).  If they match, we consume all
                // three and emit put_list.  If they don't match (malformed input),
                // we emit a fallback move {i,0} and process the remaining instructions
                // individually.
                "alloc" if instr.type_hint == "ref<LispyPair>" => {
                    let cell_name: String = match &instr.dest {
                        Some(name) => name.clone(),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "alloc ref<LispyPair> must have a dest".into(),
                        }),
                    };
                    let cell_reg = var_reg!(cell_name);

                    // Peek at the next two instructions.
                    let next1 = func.instructions.get(instr_idx);
                    let next2 = func.instructions.get(instr_idx + 1);

                    // Check the look-ahead pattern: both must be field_store
                    // with this cell as srcs[0], Int(0) and Int(1) as indices.
                    let fused = match (next1, next2) {
                        (Some(fs0), Some(fs1))
                            if fs0.op == "field_store"
                            && fs1.op == "field_store"
                            && fs0.srcs.first() == Some(&Operand::Var(cell_name.to_string()))
                            && fs1.srcs.first() == Some(&Operand::Var(cell_name.to_string()))
                            && fs0.srcs.get(1) == Some(&Operand::Int(0))
                            && fs1.srcs.get(1) == Some(&Operand::Int(1))
                        => {
                            // Extract head and tail value operands.
                            let head_src = fs0.srcs.get(2).ok_or_else(|| IIRBeamError::InvalidOperand {
                                function: fn_name.clone(),
                                detail: "field_store (head): missing value operand (srcs[2])".into(),
                            })?;
                            let tail_src = fs1.srcs.get(2).ok_or_else(|| IIRBeamError::InvalidOperand {
                                function: fn_name.clone(),
                                detail: "field_store (tail): missing value operand (srcs[2])".into(),
                            })?;

                            let head_reg = operand_reg!(head_src);
                            let tail_reg = operand_reg!(tail_src);

                            // Emit put_list Head Tail Dst.
                            // put_list operand order: Head, Tail, Dst.
                            instrs.push(BEAMInstruction::new(OP_PUT_LIST, vec![
                                BEAMOperand::x(head_reg),  // Head = car of the new cell
                                BEAMOperand::x(tail_reg),  // Tail = cdr of the new cell
                                BEAMOperand::x(cell_reg),  // Dst  = the new cons cell pointer
                            ]));

                            true
                        }
                        _ => false,
                    };

                    if fused {
                        // Skip the two field_store instructions we just consumed.
                        instr_idx += 2;
                    } else {
                        // Fallback: isolated alloc without adjacent field_stores.
                        // Emit a placeholder move so the cell register has a value
                        // (we use the nil atom so that downstream code sees a valid
                        // BEAM term rather than an uninitialized register).
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::a(0), // BEAM nil: index 0 = empty-list [], NOT the atom '[]'
                            BEAMOperand::x(cell_reg),
                        ]));
                    }
                }

                // ── Binary arithmetic: add, sub, mul, div, mod ──────────────
                //
                // Pattern: gc_bif2 {f,0} {u,live} {u,import_idx} {x,r1} {x,r2} {x,rd}
                //
                // {f,0}         = no explicit failure label; let BEAM raise badarith.
                // {u,live}      = number of live registers (for GC root scanning).
                // {u,import_idx}= index into the import table (0-based), U-type not A-type.
                //                 OTP 25+ C-loader requires U tag for the BIF operand.
                //                 (The old A-tag encoding produces "bad tag" on load.)
                // {x,r1},{x,r2} = source registers.
                // {x,rd}        = destination register.
                // ── LANG83 PR1b: `trap "<kind>"` → erlang:error('<kind>') ─────
                //
                //   move      {atom,'Trap.User'} -> x0
                //   call_ext  1, erlang:error/1          (never returns)
                //
                // The reason is the kind atom itself. Uncaught, the emulator
                // reports it on stderr and the node halts non-zero; the `io`
                // server is synchronous, so every earlier `io:format` /
                // `io:put_chars` has already reached it.
                "trap" => {
                    let kind = match instr.srcs.as_slice() {
                        [Operand::Str(k)] if interpreter_ir::exception_kind::is_trap_kind(k) => k.clone(),
                        other => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("trap requires srcs = [Operand::Str(registered trap kind)], got {other:?}"),
                        }),
                    };
                    let kind_atom = atoms.intern(&kind);
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(kind_atom), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(1), BEAMOperand::u(import_error as u64),
                    ]));
                }

                // ── LANG83 PR1b: `i64_div_floor` / `i64_mod_floor` ──────────
                //
                // Erlang's `div`/`rem` truncate, raise `badarith` (no kind) on a
                // zero divisor, and never overflow — `MIN div -1` is the bignum
                // 2^63. So both edges are tested explicitly, then the floor
                // fix-up is done with branches (`tmp` is the function's
                // anonymous `floor_tmp` register, a GC root):
                //
                //   is_eq_exact {f,NZ} b 0        ; b == 0 → trap Trap.DivZero
                // NZ:
                //   is_eq_exact {f,OK} b -1
                //     div: is_eq_exact {f,OK} a MIN ; trap Trap.Overflow
                //     mod: move 0 -> rd ; jump DONE   (MIN mod -1 = 0)
                // OK:
                //   tmp = a rem b
                //   is_eq_exact {f,NZR} tmp 0     ; exact → no adjustment
                //   jump NOADJ
                // NZR:
                //   is_lt {f,RPOS} tmp 0          ; r < 0 …
                //   is_lt {f,ADJ} b 0             ; … and b > 0 → adjust
                //   jump NOADJ
                // RPOS:
                //   is_lt {f,NOADJ} b 0           ; r > 0 and b < 0 → adjust
                // ADJ:   div: rd = (a div b) - 1   mod: rd = tmp + b   ; jump DONE
                // NOADJ: div: rd = a div b         mod: rd = tmp
                // DONE:
                //
                // `a div b` is computed after the last read of `tmp`, so a dest
                // that aliases an operand (`x = x // 2`) is still correct.
                "i64_div_floor" | "i64_mod_floor" => {
                    use interpreter_ir::exception_kind::{TRAP_DIV_ZERO, TRAP_OVERFLOW};
                    let want_mod = instr.op == "i64_mod_floor";
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("{} must have a dest", instr.op),
                        }),
                    };
                    let a = integer_operand!(get_src!(instr, 0));
                    let b = integer_operand!(get_src!(instr, 1));
                    // Allocated in the first pass whenever the function
                    // contains this op, so `None` is an internal invariant
                    // violation — reported, never panicked on.
                    let tmp = meta.floor_tmp.ok_or_else(|| IIRBeamError::InvalidOperand {
                        function: fn_name.clone(),
                        detail: format!("{}: floor scratch register was not allocated", instr.op),
                    })?;
                    let l_nz = alloc_synth_label!("floor division labels");
                    let l_ok = alloc_synth_label!("floor division labels");
                    let l_nzr = alloc_synth_label!("floor division labels");
                    let l_rpos = alloc_synth_label!("floor division labels");
                    let l_adj = alloc_synth_label!("floor division labels");
                    let l_noadj = alloc_synth_label!("floor division labels");
                    let l_done = alloc_synth_label!("floor division labels");
                    let label = |l: u32| BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(l as u64)]);
                    let trap_atom_div_zero = atoms.intern(TRAP_DIV_ZERO);
                    let trap_atom_overflow = atoms.intern(TRAP_OVERFLOW);
                    let raise = |atom: u32| [
                        BEAMInstruction::new(OP_MOVE, vec![BEAMOperand::a(atom), BEAMOperand::x(0)]),
                        BEAMInstruction::new(OP_CALL_EXT, vec![
                            BEAMOperand::u(1), BEAMOperand::u(import_error as u64),
                        ]),
                    ];
                    let bif2 = |import: u32, x: BEAMOperand, y: BEAMOperand, d: u8| {
                        BEAMInstruction::new(OP_GC_BIF2, vec![
                            BEAMOperand::f(0), BEAMOperand::u(live), BEAMOperand::u(import as u64),
                            x, y, BEAMOperand::x(d),
                        ])
                    };
                    // b == 0
                    instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                        BEAMOperand::f(l_nz), b.clone(), BEAMOperand::i(0),
                    ]));
                    instrs.extend(raise(trap_atom_div_zero));
                    instrs.push(label(l_nz));
                    // b == -1
                    instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                        BEAMOperand::f(l_ok), b.clone(), BEAMOperand::i(-1i64 as u64),
                    ]));
                    if want_mod {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::i(0), BEAMOperand::x(rd),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(l_done)]));
                    } else {
                        instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                            BEAMOperand::f(l_ok), a.clone(), BEAMOperand::i(i64::MIN as u64),
                        ]));
                        instrs.extend(raise(trap_atom_overflow));
                    }
                    instrs.push(label(l_ok));
                    instrs.push(bif2(import_rem, a.clone(), b.clone(), tmp));
                    instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                        BEAMOperand::f(l_nzr), BEAMOperand::x(tmp), BEAMOperand::i(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(l_noadj)]));
                    instrs.push(label(l_nzr));
                    instrs.push(BEAMInstruction::new(OP_IS_LT, vec![
                        BEAMOperand::f(l_rpos), BEAMOperand::x(tmp), BEAMOperand::i(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_IS_LT, vec![
                        BEAMOperand::f(l_adj), b.clone(), BEAMOperand::i(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(l_noadj)]));
                    instrs.push(label(l_rpos));
                    instrs.push(BEAMInstruction::new(OP_IS_LT, vec![
                        BEAMOperand::f(l_noadj), b.clone(), BEAMOperand::i(0),
                    ]));
                    instrs.push(label(l_adj));
                    if want_mod {
                        instrs.push(bif2(import_add, BEAMOperand::x(tmp), b.clone(), rd));
                    } else {
                        instrs.push(bif2(import_div, a.clone(), b.clone(), rd));
                        instrs.push(bif2(import_sub, BEAMOperand::x(rd), BEAMOperand::i(1), rd));
                    }
                    instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(l_done)]));
                    instrs.push(label(l_noadj));
                    if want_mod {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(tmp), BEAMOperand::x(rd),
                        ]));
                    } else {
                        instrs.push(bif2(import_div, a.clone(), b.clone(), rd));
                    }
                    instrs.push(label(l_done));
                }

                // ── LANG83 PR4: overflow-checked arithmetic ─────────────────
                //
                // Erlang integers are unbounded: `+`, `-` and `*` never
                // overflow, they promote to a bignum. That makes the check
                // the simplest of any backend — compute the *exact* result,
                // then test it against the i64 range:
                //
                //   gc_bif2  '+'|'-'|'*'  a, b -> rd      (neg: '-' 0, a)
                //   is_lt    {f,LO_OK} rd MIN        ; rd < MIN  → raise
                //   <erlang:error('Trap.Overflow')>
                // LO_OK:
                //   is_lt    {f,DONE} MAX rd         ; MAX < rd  → raise
                //   <erlang:error('Trap.Overflow')>
                // DONE:
                //
                // A bignum in `rd` only ever reaches the raise, which ends the
                // program, so no out-of-range value is observable. `rd` is a
                // variable register (below `live`), so the bignum survives a
                // GC inside the comparison. A dest that aliases an operand is
                // fine: both operands are read by the one `gc_bif2`.
                "i64_add_ovf" | "i64_sub_ovf" | "i64_mul_ovf" | "i64_neg_ovf" => {
                    use interpreter_ir::exception_kind::TRAP_OVERFLOW;
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("{} must have a dest", instr.op),
                        }),
                    };
                    let (import_idx, x, y) = match instr.op.as_str() {
                        "i64_neg_ovf" => (import_sub, BEAMOperand::i(0), integer_operand!(get_src!(instr, 0))),
                        op => (
                            match op {
                                "i64_add_ovf" => import_add,
                                "i64_sub_ovf" => import_sub,
                                _ => import_mul,
                            },
                            integer_operand!(get_src!(instr, 0)),
                            integer_operand!(get_src!(instr, 1)),
                        ),
                    };
                    let l_lo_ok = alloc_synth_label!("overflow check labels");
                    let l_done = alloc_synth_label!("overflow check labels");
                    let overflow_atom = atoms.intern(TRAP_OVERFLOW);
                    let raise = || [
                        BEAMInstruction::new(OP_MOVE, vec![BEAMOperand::a(overflow_atom), BEAMOperand::x(0)]),
                        BEAMInstruction::new(OP_CALL_EXT, vec![
                            BEAMOperand::u(1), BEAMOperand::u(import_error as u64),
                        ]),
                    ];
                    instrs.push(BEAMInstruction::new(OP_GC_BIF2, vec![
                        BEAMOperand::f(0), BEAMOperand::u(live), BEAMOperand::u(import_idx as u64),
                        x, y, BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_IS_LT, vec![
                        BEAMOperand::f(l_lo_ok), BEAMOperand::x(rd), BEAMOperand::i(i64::MIN as u64),
                    ]));
                    instrs.extend(raise());
                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(l_lo_ok as u64)]));
                    instrs.push(BEAMInstruction::new(OP_IS_LT, vec![
                        BEAMOperand::f(l_done), BEAMOperand::i(i64::MAX as u64), BEAMOperand::x(rd),
                    ]));
                    instrs.extend(raise());
                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(l_done as u64)]));
                }

                "add" | "sub" | "mul" | "div" | "mod" => {
                    // VM-D034 (BEAM03): `div` needs a DIFFERENT BIF for f64
                    // than for i64 — `erlang:div/2` requires integer
                    // operands and traps (`badarith`) on a float (found by
                    // a real-erl probe: `erlang:div(10.0, 4.0)` trapped),
                    // unlike `+`/`-`/`*` (`erlang:'+'`/`'-'`/`'*'`), which
                    // are already polymorphic over int/float. `mod` is
                    // integer-only in current frontends. Its explicit zero
                    // guard below checks runtime operand kinds and branches
                    // non-integers into `rem/2`, preserving `badarith`.
                    let import_idx = match instr.op.as_str() {
                        "add" => import_add,
                        "sub" => import_sub,
                        "mul" => import_mul,
                        "div" if instr.type_hint == "f64" => import_fdiv,
                        "div" => import_div,
                        "mod" => import_rem,
                        _ => unreachable!(),
                    };
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("{} must have a dest", instr.op),
                        }),
                    };
                    // Use get_src! instead of direct indexing to produce a clean
                    // error rather than a panic when srcs is shorter than expected.
                    let r1 = integer_operand!(get_src!(instr, 0));
                    let r2 = integer_operand!(get_src!(instr, 1));
                    if instr.op == "mod" {
                        use interpreter_ir::exception_kind::TRAP_DIV_ZERO;
                        let use_rem_bif = alloc_synth_label!("remainder operand and divisor guard");
                        let trap_atom = atoms.intern(TRAP_DIV_ZERO);
                        // Erlang's `rem/2` reports `badarith` for a zero
                        // integer divisor. Preserve its non-integer behavior
                        // by branching to the BIF if either operand is not an
                        // integer; only the integer/zero case raises the
                        // language's registered trap.
                        for operand in [&r1, &r2] {
                            instrs.push(BEAMInstruction::new(OP_IS_INTEGER, vec![
                                BEAMOperand::f(use_rem_bif), operand.clone(),
                            ]));
                        }
                        instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                            BEAMOperand::f(use_rem_bif), r2.clone(), BEAMOperand::i(0),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::a(trap_atom), BEAMOperand::x(0),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                            BEAMOperand::u(1), BEAMOperand::u(import_error as u64),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_LABEL, vec![
                            BEAMOperand::u(use_rem_bif as u64),
                        ]));
                    }
                    instrs.push(BEAMInstruction::new(OP_GC_BIF2, vec![
                        BEAMOperand::f(0),
                        BEAMOperand::u(live),
                        BEAMOperand::u(import_idx as u64), // U-type, not A-type (OTP 25+ requirement)
                        r1,
                        r2,
                        BEAMOperand::x(rd),
                    ]));
                    // Erlang integers are unbounded; Nib/Oct narrow results wrap at
                    // the operation boundary, before later calls/comparisons.
                    if matches!(instr.type_hint.as_str(), "u4" | "u8") {
                        let mask = if instr.type_hint == "u4" { 15 } else { 255 };
                        instrs.push(BEAMInstruction::new(OP_GC_BIF2, vec![
                            BEAMOperand::f(0), BEAMOperand::u(live),
                            BEAMOperand::u(import_and as u64),
                            BEAMOperand::x(rd), BEAMOperand::i(mask), BEAMOperand::x(rd),
                        ]));
                    }
                }

                // ── BEAM03: numeric conversion — int_to_real, real_to_int_trunc
                //
                // Same single-argument gc_bif1 shape as neg/not just below:
                // `int_to_real` widens an i64 to f64 via `erlang:float/1`;
                // `real_to_int_trunc` truncates a real toward zero via
                // `erlang:trunc/1` (matches the `vm-core` oracle's "round
                // toward zero" contract — Rust/C `trunc` semantics). No
                // width masking: that block only ever fires for the Nib/Oct
                // u4/u8 integer result types, which these ops never produce.
                // VM-LOOP-24: `real_to_int_floor` joins this arm — confirmed
                // a guard BIF (`{gc_bif,floor,...}`) by real `erlc -S`
                // disassembly, exactly like `float`/`trunc` above it.
                //
                // `trunc/1` and `floor/1` return an *exact* Erlang integer,
                // a bignum when the real is ≥ 2⁶³ in magnitude (`trunc(1.0e30)`
                // is 10³⁰). So a narrowing then range-checks the result like
                // the PR4 overflow-checked ops, raising LANG83's typed
                // `Trap.ConvRange` instead of `Trap.Overflow`:
                //
                //   gc_bif1 trunc|floor r -> rd
                //   is_lt {f,LO_OK} rd MIN ; <erlang:error('Trap.ConvRange')>
                // LO_OK:
                //   is_lt {f,DONE} MAX rd  ; <erlang:error('Trap.ConvRange')>
                // DONE:
                //
                // An Erlang float is always finite and `validate_for_beam`
                // refuses a non-finite constant, so NaN and ±∞ — the other
                // two failures on IEEE backends — cannot reach this op.
                "int_to_real" | "real_to_int_trunc" | "real_to_int_floor" => {
                    let import_idx = match instr.op.as_str() {
                        "int_to_real" => import_float,
                        "real_to_int_trunc" => import_trunc,
                        "real_to_int_floor" => import_floor,
                        _ => unreachable!(),
                    };
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("{} must have a dest", instr.op),
                        }),
                    };
                    let r = operand_reg!(get_src!(instr, 0));
                    instrs.push(BEAMInstruction::new(OP_GC_BIF1, vec![
                        BEAMOperand::f(0),
                        BEAMOperand::u(live),
                        BEAMOperand::u(import_idx as u64), // U-type (OTP 25+)
                        BEAMOperand::x(r),
                        BEAMOperand::x(rd),
                    ]));
                    if instr.op != "int_to_real" {
                        use interpreter_ir::exception_kind::TRAP_CONV_RANGE;
                        let l_lo_ok = alloc_synth_label!("narrowing range labels");
                        let l_done = alloc_synth_label!("narrowing range labels");
                        let conv_range_atom = atoms.intern(TRAP_CONV_RANGE);
                        let raise = || [
                            BEAMInstruction::new(OP_MOVE, vec![BEAMOperand::a(conv_range_atom), BEAMOperand::x(0)]),
                            BEAMInstruction::new(OP_CALL_EXT, vec![
                                BEAMOperand::u(1), BEAMOperand::u(import_error as u64),
                            ]),
                        ];
                        instrs.push(BEAMInstruction::new(OP_IS_LT, vec![
                            BEAMOperand::f(l_lo_ok), BEAMOperand::x(rd), BEAMOperand::i(i64::MIN as u64),
                        ]));
                        instrs.extend(raise());
                        instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(l_lo_ok as u64)]));
                        instrs.push(BEAMInstruction::new(OP_IS_LT, vec![
                            BEAMOperand::f(l_done), BEAMOperand::i(i64::MAX as u64), BEAMOperand::x(rd),
                        ]));
                        instrs.extend(raise());
                        instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(l_done as u64)]));
                    }
                }

                // ── f64_pow → math:pow/2 (BEAM03 continuation) ──────────────
                //
                // `math:pow/2` is NOT a guard BIF (see the `import_pow`
                // comment above), so — unlike int_to_real/real_to_int_trunc
                // just above — this cannot be a gc_bif1/gc_bif2. It goes
                // through `call_ext` the same way str_index's `lists:nth/2`
                // call does: stage both operands into scratch registers ABOVE
                // `next_reg` first (the same parallel-move-hazard reasoning
                // as str_index/str_slice — moving straight into x0/x1 can
                // clobber a source register still needed for the other slot
                // when an operand already sits in x0 or x1), then move the
                // staged copies into x0/x1, call, and move the result to
                // `rd`. See BEAM03-float-lowering.md §8.2.
                "f64_pow" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "f64_pow must have a dest".into(),
                        }),
                    };
                    let base_reg = operand_reg!(get_src!(instr, 0));
                    let exp_reg = operand_reg!(get_src!(instr, 1));

                    // Scratch registers are u8 and the bank tops out at 255;
                    // guard the same way str_index/str_slice do.
                    let top = meta.next_reg.checked_add(1).filter(|t| *t < 255);
                    let Some(_) = top else {
                        return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: format!(
                                "f64_pow: needs 2 scratch registers but only {} remain below x255",
                                255u16 - meta.next_reg as u16
                            ),
                        });
                    };
                    let s_base = meta.next_reg;
                    let s_exp = meta.next_reg + 1;
                    let cur_idx = instr_idx - 1;

                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(base_reg), BEAMOperand::x(s_base),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(exp_reg), BEAMOperand::x(s_exp),
                    ]));

                    save_live_across_imported_call!(cur_idx);
                    for (from, to) in [(s_base, 0u8), (s_exp, 1u8)] {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(from), BEAMOperand::x(to),
                        ]));
                    }
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(2),
                        BEAMOperand::u(import_pow as u64),
                    ]));
                    if rd != 0 {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(rd),
                        ]));
                    }
                    restore_live_across_imported_call!(cur_idx);
                }

                // ── VM-LOOP-24: single-argument `math:*` transcendentals ────
                //
                // `f64_sqrt`/`f64_sin`/`f64_cos`/`f64_ln`/`f64_exp`/
                // `f64_atan`/`f64_tan` — the exact same `call_ext` shape as
                // `f64_pow` just above, but with ONE operand staged into
                // scratch/`x0` instead of two staged into `x0`/`x1`. See the
                // `import_sqrt`/… comment above for why these cannot be
                // `gc_bif1` (they are `math:*` library calls, not
                // `erlang:*` guard BIFs).
                "f64_sqrt" | "f64_sin" | "f64_cos" | "f64_ln" | "f64_exp"
                | "f64_atan" | "f64_tan" => {
                    let import_idx = match instr.op.as_str() {
                        "f64_sqrt" => import_sqrt,
                        "f64_sin" => import_sin,
                        "f64_cos" => import_cos,
                        "f64_ln" => import_log,
                        "f64_exp" => import_exp,
                        "f64_atan" => import_atan,
                        "f64_tan" => import_tan,
                        _ => unreachable!(),
                    };
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("{} must have a dest", instr.op),
                        }),
                    };
                    let arg_reg = operand_reg!(get_src!(instr, 0));

                    // Scratch register is a u8 and the bank tops out at 255;
                    // guard the same way f64_pow/str_index/str_slice do.
                    let top = meta.next_reg.checked_add(1).filter(|t| *t < 255);
                    let Some(_) = top else {
                        return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: format!(
                                "{}: needs 1 scratch register but only {} remain below x255",
                                instr.op, 255u16 - meta.next_reg as u16
                            ),
                        });
                    };
                    let s_arg = meta.next_reg;
                    let cur_idx = instr_idx - 1;

                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(arg_reg), BEAMOperand::x(s_arg),
                    ]));

                    save_live_across_imported_call!(cur_idx);
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(s_arg), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(1),
                        BEAMOperand::u(import_idx as u64),
                    ]));
                    if rd != 0 {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(rd),
                        ]));
                    }
                    restore_live_across_imported_call!(cur_idx);
                }

                // ── LANG83 PR6c: f64_signbit → two float comparisons ────────
                //
                // `f64_signbit x` is 1 when the sign bit of the binary64 `x`
                // is set, else 0. A BEAM float is always finite (no NaN, no
                // ±Infinity), so the sign bit is set exactly when
                //
                //     x < 0.0    or    x =:= -0.0
                //
                // | x      | is_lt x, 0.0 | is_eq_exact x, -0.0 | rd |
                // |--------|--------------|---------------------|----|
                // | -2.5   | true         | (not reached)       | 1  |
                // | -0.0   | false        | true                | 1  |
                // |  0.0   | false        | false (OTP 27+)     | 0  |
                // |  2.5   | false        | false               | 0  |
                //
                // The second test needs OTP 27, where `0.0 =:= -0.0` is false
                // (OTP 26 and earlier compared them equal, so `0.0` would read
                // as negative). Both literals go through the module literal
                // table, which interns by bit pattern, so `0.0` and `-0.0`
                // are two distinct entries.
                //
                //     is_lt       {f,L_not_neg} {x,src} lit(0.0)
                //     move        {i,1} {x,rd}
                //     jump        {f,L_done}
                //   L_not_neg:
                //     is_eq_exact {f,L_zero} {x,src} lit(-0.0)
                //     move        {i,1} {x,rd}
                //     jump        {f,L_done}
                //   L_zero:
                //     move        {i,0} {x,rd}
                //   L_done:
                //
                // `src` is read by both tests before any path writes `rd`, so
                // `rd == src` (an aliasing dest) is safe. Comparisons are not
                // GC points and call nothing, so no live set is saved.
                "f64_signbit" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "f64_signbit must have a dest".into(),
                        }),
                    };
                    let src = BEAMOperand::x(operand_reg!(get_src!(instr, 0)));
                    let l_not_neg = alloc_synth_label!("f64_signbit tests");
                    let l_zero = alloc_synth_label!("f64_signbit tests");
                    let l_done = alloc_synth_label!("f64_signbit tests");
                    let pos_zero = literal_pool.intern_f64(0.0);
                    let neg_zero = literal_pool.intern_f64(-0.0);

                    let mut lt = vec![BEAMOperand::f(l_not_neg), src.clone()];
                    lt.extend(literal_operand(pos_zero));
                    instrs.push(BEAMInstruction::new(OP_IS_LT, lt));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(1), BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(l_done)]));

                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(l_not_neg as u64)]));
                    let mut eq = vec![BEAMOperand::f(l_zero), src];
                    eq.extend(literal_operand(neg_zero));
                    instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, eq));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(1), BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(l_done)]));

                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(l_zero as u64)]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(0), BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(l_done as u64)]));
                }

                // ── LANG83 PR7b: the language-neutral float primitives ──────
                //
                // A BEAM float is always finite, so `f64_class` has only two
                // answers: 0 for ±0.0, 1 for anything else (classes 2 and 3
                // cannot occur; the validator already refuses a non-finite
                // constant). Two exact compares against the literal-table
                // zeros, like `f64_signbit` (OTP 27 keeps 0.0 and -0.0
                // distinct for =:=, so both are tested):
                //
                //     is_eq_exact {f,L_neg0} {x,src} lit(0.0)
                //     move        {i,0} {x,rd}
                //     jump        {f,L_done}
                //   L_neg0:
                //     is_eq_exact {f,L_one} {x,src} lit(-0.0)
                //     move        {i,0} {x,rd}
                //     jump        {f,L_done}
                //   L_one:
                //     move        {i,1} {x,rd}
                //   L_done:
                //
                // `src` is read by both tests before any path writes `rd`.
                "f64_class" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "f64_class must have a dest".into(),
                        }),
                    };
                    let src = BEAMOperand::x(operand_reg!(get_src!(instr, 0)));
                    let l_neg0 = alloc_synth_label!("f64_class tests");
                    let l_one = alloc_synth_label!("f64_class tests");
                    let l_done = alloc_synth_label!("f64_class tests");
                    for (zero, fail) in [(0.0f64, l_neg0), (-0.0f64, l_one)] {
                        let mut eq = vec![BEAMOperand::f(fail), src.clone()];
                        eq.extend(literal_operand(literal_pool.intern_f64(zero)));
                        instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, eq));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![BEAMOperand::i(0), BEAMOperand::x(rd)]));
                        instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(l_done)]));
                        instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(fail as u64)]));
                    }
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![BEAMOperand::i(1), BEAMOperand::x(rd)]));
                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(l_done as u64)]));
                }

                // `f64_digits` / `f64_exp10`: a local call to the module's own
                // '__iir_f64_digits'/1 / '__iir_f64_exp10'/1 (see `lang83_f64`),
                // which share the PR6a writer's `float_to_list(F, [short])`
                // parse:
                //
                //   move  X  -> x0
                //   call  1, '__iir_f64_digits'/1
                //   move  x0 -> rd
                "f64_digits" | "f64_exp10" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("{} must have a dest", instr.op),
                        }),
                    };
                    let source = operand_reg!(get_src!(instr, 0));
                    let helper = f64_beam.as_ref().and_then(|b| {
                        if instr.op == "f64_digits" { b.digits.as_ref() } else { b.exp10.as_ref() }
                    });
                    let entry = helper.map(|h| h.entry_label).ok_or_else(|| IIRBeamError::UnsupportedOp {
                        function: fn_name.clone(),
                        op: format!("{}: no digit helper (internal error)", instr.op),
                    })?;
                    let cur_idx = instr_idx - 1;
                    save_live_across_imported_call!(cur_idx);
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(source), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL, vec![
                        BEAMOperand::u(1), BEAMOperand::f(entry),
                    ]));
                    if rd != 0 {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(rd),
                        ]));
                    }
                    restore_live_across_imported_call!(cur_idx);
                }

                // ── LANG83 A3: the host byte ops ────────────────────────────
                //
                //   move  End | V  -> x0
                //   call  1, '__iir_host_read_byte'/1 | '__iir_host_write_byte'/1
                //   move  x0 -> rd                     (reads only)
                "host_read_byte" | "host_write_byte" => {
                    let reads = instr.op == "host_read_byte";
                    let bad = |fault: interpreter_ir::host_ops::HostOpFault| IIRBeamError::InvalidOperand {
                        function: fn_name.clone(),
                        detail: format!("{} {fault}", instr.op),
                    };
                    let argument = if reads {
                        BEAMOperand::i(
                            interpreter_ir::host_ops::read_byte_end_value(instr).map_err(bad)? as u64,
                        )
                    } else {
                        match interpreter_ir::host_ops::write_byte_operand(instr).map_err(bad)? {
                            Operand::Bool(b) => BEAMOperand::i(u64::from(*b)),
                            operand => integer_operand!(operand),
                        }
                    };
                    let rd = match (&instr.dest, reads) {
                        (Some(name), true) => Some(var_reg!(name)),
                        _ => None,
                    };
                    let helper = host_beam.as_ref().and_then(|b| {
                        if reads { b.read.as_ref() } else { b.write.as_ref() }
                    });
                    let entry = helper.map(|h| h.entry_label).ok_or_else(|| IIRBeamError::UnsupportedOp {
                        function: fn_name.clone(),
                        op: format!("{}: no host helper (internal error)", instr.op),
                    })?;
                    let cur_idx = instr_idx - 1;
                    save_live_across_imported_call!(cur_idx);
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![argument, BEAMOperand::x(0)]));
                    instrs.push(BEAMInstruction::new(OP_CALL, vec![
                        BEAMOperand::u(1), BEAMOperand::f(entry),
                    ]));
                    if let Some(rd) = rd.filter(|&rd| rd != 0) {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(rd),
                        ]));
                    }
                    restore_live_across_imported_call!(cur_idx);
                }

                // ── Unary arithmetic: neg, not ──────────────────────────────
                //
                // Pattern: gc_bif1 {f,0} {u,live} {u,import_idx} {x,r} {x,rd}
                //
                // gc_bif1 is the same as gc_bif2 but with only one source
                // register.  `erlang:-/1` is unary minus; `erlang:bnot/1` is
                // bitwise NOT.
                "neg" | "not" => {
                    let import_idx = match instr.op.as_str() {
                        "neg" => import_neg,
                        "not" => import_not,
                        _ => unreachable!(),
                    };
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("{} must have a dest", instr.op),
                        }),
                    };
                    let r = operand_reg!(get_src!(instr, 0));
                    instrs.push(BEAMInstruction::new(OP_GC_BIF1, vec![
                        BEAMOperand::f(0),
                        BEAMOperand::u(live),
                        BEAMOperand::u(import_idx as u64), // U-type (OTP 25+)
                        BEAMOperand::x(r),
                        BEAMOperand::x(rd),
                    ]));
                    // Erlang integers are unbounded; Nib/Oct narrow results wrap at
                    // the operation boundary, before later calls/comparisons.
                    if matches!(instr.type_hint.as_str(), "u4" | "u8") {
                        let mask = if instr.type_hint == "u4" { 15 } else { 255 };
                        instrs.push(BEAMInstruction::new(OP_GC_BIF2, vec![
                            BEAMOperand::f(0), BEAMOperand::u(live),
                            BEAMOperand::u(import_and as u64),
                            BEAMOperand::x(rd), BEAMOperand::i(mask), BEAMOperand::x(rd),
                        ]));
                    }
                }

                // ── Binary bitwise: and, or, xor, shl, shr ─────────────────
                "and" | "or" | "xor" | "shl" | "shr" => {
                    let import_idx = match instr.op.as_str() {
                        "and" => import_and,
                        "or"  => import_or,
                        "xor" => import_xor,
                        "shl" => import_shl,
                        "shr" => import_shr,
                        _ => unreachable!(),
                    };
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("{} must have a dest", instr.op),
                        }),
                    };
                    let r1 = operand_reg!(get_src!(instr, 0));
                    let r2 = operand_reg!(get_src!(instr, 1));
                    instrs.push(BEAMInstruction::new(OP_GC_BIF2, vec![
                        BEAMOperand::f(0),
                        BEAMOperand::u(live),
                        BEAMOperand::u(import_idx as u64), // U-type (OTP 25+)
                        BEAMOperand::x(r1),
                        BEAMOperand::x(r2),
                        BEAMOperand::x(rd),
                    ]));
                    // Erlang integers are unbounded; Nib/Oct narrow results wrap at
                    // the operation boundary, before later calls/comparisons.
                    if matches!(instr.type_hint.as_str(), "u4" | "u8") {
                        let mask = if instr.type_hint == "u4" { 15 } else { 255 };
                        instrs.push(BEAMInstruction::new(OP_GC_BIF2, vec![
                            BEAMOperand::f(0), BEAMOperand::u(live),
                            BEAMOperand::u(import_and as u64),
                            BEAMOperand::x(rd), BEAMOperand::i(mask), BEAMOperand::x(rd),
                        ]));
                    }
                }

                // ── Comparisons: cmp_eq, cmp_ne, cmp_lt, cmp_le, cmp_gt, cmp_ge
                //
                // BEAM has no "compare and produce boolean" instruction.  We
                // synthesize it with the three-instruction pattern:
                //
                //   move {i,0} {x,rd}                     ← assume false
                //   <conditional_branch> {f,synth} A B    ← branch if cond is FALSE
                //   move {i,1} {x,rd}                     ← condition was TRUE: set 1
                //   label {u,synth}                       ← both paths meet here
                //
                // The conditional branch has inverted semantics: it jumps to
                // `synth` when the condition FAILS.  Since we want `rd=1` when
                // the condition holds, we let the fall-through do the overwrite.
                //
                // For cmp_gt/cmp_le/cmp_ge, we swap operands to reuse is_lt/is_ge.
                "cmp_eq" | "cmp_ne" | "cmp_lt" | "cmp_le" | "cmp_gt" | "cmp_ge" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("{} must have a dest", instr.op),
                        }),
                    };
                    let r1 = integer_operand!(get_src!(instr, 0));
                    let r2 = integer_operand!(get_src!(instr, 1));

                    // Allocate a synthetic label for the false branch to converge.
                    label_counter = label_counter.checked_add(1).ok_or_else(|| {
                        IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: "label counter overflow — too many comparison instructions".into(),
                        }
                    })?;
                    let synth = label_counter;

                    // Step A: pre-load 0 (false) into rd.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(0),
                        BEAMOperand::x(rd),
                    ]));

                    // Step B: conditional branch.
                    //   The branch operand is {f,synth}: jump to synth when
                    //   the condition is NOT satisfied.
                    match instr.op.as_str() {
                        "cmp_eq" => {
                            // is_eq_exact {f,synth} {x,r1} {x,r2}
                            // → falls through if r1 == r2, branches if r1 != r2
                            instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                                BEAMOperand::f(synth),
                                r1,
                                r2,
                            ]));
                        }
                        "cmp_ne" => {
                            // is_ne_exact {f,synth} {x,r1} {x,r2}
                            // → falls through if r1 != r2, branches if r1 == r2
                            instrs.push(BEAMInstruction::new(OP_IS_NE_EXACT, vec![
                                BEAMOperand::f(synth),
                                r1,
                                r2,
                            ]));
                        }
                        "cmp_lt" => {
                            // is_lt {f,synth} {x,r1} {x,r2}
                            // → falls through if r1 < r2, branches if r1 >= r2
                            instrs.push(BEAMInstruction::new(OP_IS_LT, vec![
                                BEAMOperand::f(synth),
                                r1,
                                r2,
                            ]));
                        }
                        "cmp_le" => {
                            // We want: true when r1 <= r2, i.e. r2 >= r1.
                            // is_ge {f,synth} {x,r2} {x,r1}
                            // → falls through if r2 >= r1, branches if r2 < r1
                            instrs.push(BEAMInstruction::new(OP_IS_GE, vec![
                                BEAMOperand::f(synth),
                                r2,  // swapped: r2 >= r1 ⟺ r1 <= r2
                                r1,
                            ]));
                        }
                        "cmp_gt" => {
                            // We want: true when r1 > r2, i.e. r2 < r1.
                            // is_lt {f,synth} {x,r2} {x,r1}
                            // → falls through if r2 < r1, branches if r2 >= r1
                            instrs.push(BEAMInstruction::new(OP_IS_LT, vec![
                                BEAMOperand::f(synth),
                                r2,  // swapped: r2 < r1 ⟺ r1 > r2
                                r1,
                            ]));
                        }
                        "cmp_ge" => {
                            // is_ge {f,synth} {x,r1} {x,r2}
                            // → falls through if r1 >= r2, branches if r1 < r2
                            instrs.push(BEAMInstruction::new(OP_IS_GE, vec![
                                BEAMOperand::f(synth),
                                r1,
                                r2,
                            ]));
                        }
                        _ => unreachable!(),
                    }

                    // Step C: fall-through path — condition was satisfied.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(1),
                        BEAMOperand::x(rd),
                    ]));

                    // Step D: convergence label — both paths meet here.
                    instrs.push(BEAMInstruction::new(
                        OP_LABEL, vec![BEAMOperand::u(synth as u64)],
                    ));
                }

                // ── call_builtin: McCarthy predicates (W10, F3–F5) ───────────
                //
                // The structural decomposition `ATOM x` → `not (pair? x)` and
                // `EQ a b` → `equal? a b` arrives here as `call_builtin` with
                // `srcs[0] = Var(name)`; `COND` lowers to the already-handled
                // `jmp_if_*`. Each predicate produces a 0/1 boolean via the SAME
                // synthesis as the `cmp_*` ops — preload 0, run a BEAM type/equality
                // test that branches to a synth label on FALSE, move 1 on the
                // (true) fall-through, converge at the label:
                //   pair?  → is_nonempty_list {f,synth} {x,r}   (a cons IS [H|T])
                //   equal? → is_eq_exact      {f,synth} {x,a} {x,b}   (`=:=`)
                //   not    → is_eq_exact      {f,synth} {x,r} {i,0}   (x == 0)
                // These are the native-Erlang twins of the JVM instanceof/ixor/
                // if_icmpeq and the CLR isinst/xor/ceq.
                "call_builtin" if matches!(instr.srcs.first(),
                    Some(Operand::Var(name)) if name == "putchar") => {
                    let source = operand_reg!(get_src!(instr, 1));
                    let cur_idx = instr_idx - 1;
                    save_live_across_imported_call!(cur_idx);
                    // Saved Y slots preserve values needed after the call.
                    // Only the character is an X root here: the remaining
                    // preallocated registers may be uninitialized or clobbered
                    // by an earlier imported call. Compact before any GC.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(source), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_TEST_HEAP, vec![
                        BEAMOperand::u(2), BEAMOperand::u(1),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_PUT_LIST, vec![
                        BEAMOperand::x(0), BEAMOperand::a(0), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(1), BEAMOperand::u(import_put_chars as u64),
                    ]));
                    restore_live_across_imported_call!(cur_idx);
                }
                "call_builtin" if matches!(instr.srcs.first(),
                    Some(Operand::Var(name)) if name == "write_i64") => {
                    // LANG83 PR1b `write_i64`: `io:format("~w", [X])` — exactly
                    // the `print_i64` sequence below without the `~n`, through
                    // the same `io` server, so the stream stays ordered.
                    //
                    //   move       X      -> x0
                    //   test_heap  6, 1                   [X] + "~w" = 3 cells
                    //   put_list   x0, [] -> x1
                    //   move       []     -> x0
                    //   put_list   $w, x0 -> x0
                    //   put_list   $~, x0 -> x0
                    //   call_ext   2, io:format/2
                    let source = operand_reg!(get_src!(instr, 1));
                    let cur_idx = instr_idx - 1;
                    save_live_across_imported_call!(cur_idx);
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(source), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_TEST_HEAP, vec![
                        BEAMOperand::u(6), BEAMOperand::u(1),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_PUT_LIST, vec![
                        BEAMOperand::x(0), BEAMOperand::a(0), BEAMOperand::x(1),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(0), BEAMOperand::x(0),
                    ]));
                    for byte in b"~w".iter().rev() {
                        instrs.push(BEAMInstruction::new(OP_PUT_LIST, vec![
                            BEAMOperand::i(u64::from(*byte)),
                            BEAMOperand::x(0),
                            BEAMOperand::x(0),
                        ]));
                    }
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(2), BEAMOperand::u(import_format as u64),
                    ]));
                    restore_live_across_imported_call!(cur_idx);
                }
                "call_builtin" if matches!(instr.srcs.first(),
                    Some(Operand::Var(name)) if name == "print_i64") => {
                    // LANG83 ordered output: `io:format("~w~n", [X])`.
                    //
                    // This used to be `erlang:display/1` (the `io_out` BIF).
                    // For an integer the bytes are identical — `42\n` either
                    // way — but `erlang:display` writes straight from the
                    // emulator to fd 1, bypassing the `io` server that
                    // `putchar`/`print_str` (`io:put_chars/1`) go through. Two
                    // writers with two buffers means a program mixing them can
                    // see its output reordered. Routing every output builtin
                    // through the one `io` server gives the single ordered
                    // stream LANG83 requires.
                    //
                    //   move       X      -> x0          value is the only root
                    //   test_heap  10, 1                  [X] + "~w~n" = 5 cells
                    //   put_list   x0, [] -> x1          x1 = [X]
                    //   move       []     -> x0
                    //   put_list   $n, x0 -> x0          x0 = "\n" … "~w~n"
                    //   put_list   $~, x0 -> x0
                    //   put_list   $w, x0 -> x0
                    //   put_list   $~, x0 -> x0
                    //   call_ext   2, io:format/2
                    //
                    // `call_ext` clobbers every X register, so the op is listed
                    // with the other call-emitting builtins in the live-across
                    // analysis and brackets itself with save/restore.
                    let source = operand_reg!(get_src!(instr, 1));
                    let cur_idx = instr_idx - 1;
                    save_live_across_imported_call!(cur_idx);
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(source), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_TEST_HEAP, vec![
                        BEAMOperand::u(10), BEAMOperand::u(1),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_PUT_LIST, vec![
                        BEAMOperand::x(0), BEAMOperand::a(0), BEAMOperand::x(1),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(0), BEAMOperand::x(0),
                    ]));
                    for byte in b"~w~n".iter().rev() {
                        instrs.push(BEAMInstruction::new(OP_PUT_LIST, vec![
                            BEAMOperand::i(u64::from(*byte)),
                            BEAMOperand::x(0),
                            BEAMOperand::x(0),
                        ]));
                    }
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(2), BEAMOperand::u(import_format as u64),
                    ]));
                    restore_live_across_imported_call!(cur_idx);
                }
                // A byte-oriented host configures standard_io as latin1.
                // get_chars reads exactly one element, including NUL/newline;
                // only eof maps to zero. An I/O error is not an empty stream:
                // hd/1 traps on that non-list result rather than hiding it.
                "call_builtin" if matches!(instr.srcs.first(),
                    Some(Operand::Var(name)) if name == "getchar") => {
                    let rd = match &instr.dest {
                        Some(d) => var_reg!(d),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "call_builtin getchar must have a dest".into(),
                        }),
                    };
                    let cur_idx = instr_idx - 1;
                    let have_byte = alloc_synth_label!("byte input");
                    let done = alloc_synth_label!("byte input");
                    save_live_across_imported_call!(cur_idx);
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(atom_empty), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(1), BEAMOperand::x(1),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(2), BEAMOperand::u(import_get_chars as u64),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                        BEAMOperand::f(have_byte), BEAMOperand::x(0), BEAMOperand::a(atom_eof),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(0), BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(done)]));
                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(have_byte as u64)]));
                    instrs.push(BEAMInstruction::new(OP_GC_BIF1, vec![
                        BEAMOperand::f(0), BEAMOperand::u(1),
                        BEAMOperand::u(import_hd as u64), BEAMOperand::x(0), BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(done as u64)]));
                    restore_live_across_imported_call!(cur_idx);
                }
                // ── call_builtin "input_more" → FlowMatic READ-ITEM EOF peek ──
                //
                // BEAM07. No native "peek stdin" primitive exists on real
                // `erl` (unlike C's `ungetc`), so a one-line lookahead is
                // cached in the process dictionary under a private key
                // (`atom_input_peek_key`, `$`-prefixed so no BASIC/FlowMatic
                // user variable name can ever collide with it — those come
                // from the source's own identifiers). `input_more` reads
                // that cache (or populates it from a fresh `io:get_line` on
                // a miss) WITHOUT clearing it, so the very next
                // `input_i64`/`input_str` sees the same line.
                //
                // dest = 1 when a line remains, 0 at EOF — the same 0/1
                // BASIC/native/WASM/VM/JIT `input_more`/`__twig_input_more`
                // contract (see `MISC_IO_RUNTIME_C` and `lang_matrix.rs`'s
                // `drain_stdin_line` doc comment).
                "call_builtin" if matches!(instr.srcs.first(),
                    Some(Operand::Var(name)) if name == "input_more") => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "call_builtin \"input_more\" must have a dest".into(),
                        }),
                    };
                    let top = meta.next_reg.checked_add(1).filter(|t| *t < 255);
                    let Some(_) = top else {
                        return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: format!(
                                "call_builtin \"input_more\": needs 2 scratch registers but only {} remain below x255",
                                255u16 - meta.next_reg as u16
                            ),
                        });
                    };
                    let t_key = meta.next_reg;
                    let t_result = meta.next_reg + 1;
                    let cur_idx = instr_idx - 1;
                    save_live_across_imported_call!(cur_idx);

                    let have_cache = alloc_synth_label!("host-input peeks");
                    let converge = alloc_synth_label!("host-input peeks");
                    let is_line = alloc_synth_label!("host-input peeks");

                    // Peek the cache (do NOT clear it — `erlang:get/1`, not
                    // `put/2`): t_result = cached Result, or 'undefined' on
                    // a miss. `global_load` already proves this exact
                    // gc_bif1 shape doesn't clobber other x-registers.
                    //
                    // `live` is 0, not `meta.next_reg`: `next_reg` is the
                    // FUNCTION's total register count, computed once over
                    // EVERY instruction — including ones that haven't run
                    // yet. Passing it here told the GC that every
                    // not-yet-computed IIR variable's pre-allocated register
                    // (garbage at this point in the instruction stream) was
                    // a live heap reference to preserve/relocate, which a
                    // real GC pass then dutifully "followed" — an access
                    // violation crash on a real-`erl` round-trip test with
                    // several sequential `input_more`/`input_i64` calls
                    // pinned this down (see `code/specs/BEAM07-beam-host-
                    // input.md`). `erlang:get/1`'s own argument (`t_key`, an
                    // atom — an immediate, never a heap pointer) needs no
                    // protection at all, and nothing else is live yet at
                    // this point in the expansion, so 0 is correct.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(atom_input_peek_key), BEAMOperand::x(t_key),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_GC_BIF1, vec![
                        BEAMOperand::f(0), BEAMOperand::u(0),
                        BEAMOperand::u(import_get as u64),
                        BEAMOperand::x(t_key), BEAMOperand::x(t_result),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                        BEAMOperand::f(have_cache), BEAMOperand::x(t_result), BEAMOperand::a(atom_undefined),
                    ]));
                    // Miss: read one real line from stdin and cache it.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(atom_empty), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(1), BEAMOperand::u(import_get_line as u64),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(0), BEAMOperand::x(t_result),
                    ]));
                    // Cache <- t_result via `erlang:put/2`. Confirmed on
                    // real `erl` (`erlc -S`, matching `code/specs/BEAM07-
                    // beam-host-input.md`'s probe transcript): unlike
                    // `erlang:get/1` (a zero-GC `bif`, safe via `gc_bif1` —
                    // proven by every passing real-`erl` test above),
                    // `erlang:put/2` compiles to a genuine `call_ext`, NEVER
                    // `gc_bif2`, because growing the process dictionary's
                    // hash table can allocate. Lowering it as `gc_bif2`
                    // anyway (this arm's first cut, matching the existing
                    // — and, this slice discovered, equally wrong —
                    // `global_store` precedent) passed every test with only
                    // immediates or a single live value in play, then
                    // produced a genuine access violation the moment a
                    // SEPARATE heap-allocated value (a `str_const` list) was
                    // also live across the call: `gc_bif2`'s `Live` count
                    // cannot protect it correctly because `erlang:put/2`
                    // does not honor gc_bif's "only touch the declared Dest"
                    // contract — it is not a guard-safe BIF at all. `call_ext`
                    // clobbers every x-register, which is exactly the
                    // contract `save_live_across_imported_call!` above
                    // already exists to handle correctly.
                    //
                    // Args must be staged into x0/x1; `t_key`/`t_result`
                    // themselves get clobbered by the call, so afterward
                    // `t_result` is stale — but a plain `erlang:get/1`
                    // re-fetch (proven safe above) immediately hands back
                    // the SAME value we just stored, avoiding the need to
                    // preserve anything across the call at all.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(atom_input_peek_key), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(t_result), BEAMOperand::x(1),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(2), BEAMOperand::u(import_put as u64),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(atom_input_peek_key), BEAMOperand::x(t_key),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_GC_BIF1, vec![
                        BEAMOperand::f(0), BEAMOperand::u(0),
                        BEAMOperand::u(import_get as u64),
                        BEAMOperand::x(t_key), BEAMOperand::x(t_result),
                    ]));

                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(have_cache as u64)]));
                    // t_result = Result (a Line char-list, or the atom `eof`).
                    instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                        BEAMOperand::f(is_line), BEAMOperand::x(t_result), BEAMOperand::a(atom_eof),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(0), BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(converge)]));
                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(is_line as u64)]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(1), BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(converge as u64)]));

                    restore_live_across_imported_call!(cur_idx);
                }

                // ── call_builtin "input_i64"/"input_str" → BASIC `INPUT` ──────
                //
                // BEAM07. Both are a "consuming read": drain the one-line
                // `input_more` lookahead cache if `input_more` populated it,
                // otherwise read a fresh line directly — either way the line
                // is consumed exactly once. `erlang:put(key, undefined)`
                // does the check-and-clear atomically by exploiting its
                // "returns the OLD value" contract: the old value IS the
                // cached Result (or 'undefined' if `input_more` was never
                // called for this read, e.g. every BASIC `INPUT`, which has
                // no peek step at all).
                "call_builtin" if matches!(instr.srcs.first(),
                    Some(Operand::Var(name)) if name == "input_i64" || name == "input_str") => {
                    let is_str = matches!(instr.srcs.first(),
                        Some(Operand::Var(name)) if name == "input_str");
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "call_builtin \"input_i64\"/\"input_str\" must have a dest".into(),
                        }),
                    };
                    let top = meta.next_reg.checked_add(1).filter(|t| *t < 255);
                    let Some(_) = top else {
                        return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: format!(
                                "call_builtin \"input_i64\"/\"input_str\": needs 2 scratch registers but only {} remain below x255",
                                255u16 - meta.next_reg as u16
                            ),
                        });
                    };
                    let t_key = meta.next_reg;
                    let t_result = meta.next_reg + 1;
                    let cur_idx = instr_idx - 1;
                    save_live_across_imported_call!(cur_idx);

                    let have_result = alloc_synth_label!("host-input reads");
                    let is_eof = alloc_synth_label!("host-input reads");
                    let converge = alloc_synth_label!("host-input reads");

                    // Atomically check-and-clear the `input_more` lookahead:
                    // t_result = old cached value (or 'undefined' on a
                    // miss). `live=0`: `t_key`/`t_undef` are atoms (no
                    // protection needed) and `t_result` is this
                    // instruction's own Dest (not yet holding anything);
                    // nothing else is live at this point — see the peek
                    // `gc_bif1` comment above for why `meta.next_reg` is
                    // the wrong value here (it counts registers belonging
                    // to IIR variables that have not been computed yet at
                    // this point in the instruction stream).
                    // `erlang:put/2` is a genuine `call_ext` on real `erl`,
                    // never `gc_bif2` — see the matching comment on
                    // `input_more`'s populate step above for the full
                    // real-`erl` disassembly evidence and the access-
                    // violation this caused when lowered as `gc_bif2`.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(atom_input_peek_key), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(atom_undefined), BEAMOperand::x(1),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(2), BEAMOperand::u(import_put as u64),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(0), BEAMOperand::x(t_result),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                        BEAMOperand::f(have_result), BEAMOperand::x(t_result), BEAMOperand::a(atom_undefined),
                    ]));
                    // Miss: nothing was cached — read a fresh line directly.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(atom_empty), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(1), BEAMOperand::u(import_get_line as u64),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(0), BEAMOperand::x(t_result),
                    ]));

                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(have_result as u64)]));
                    // t_result = Result (a Line char-list, or the atom
                    // `eof`). `is_eq_exact` FALLS THROUGH when equal, so the
                    // EOF handling sits directly after it (fallthrough) and
                    // the line-processing code sits behind the jump target
                    // `is_line` (reached exactly when t_result != eof) —
                    // the same direction `input_more`'s own eof check above
                    // already uses correctly.
                    instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                        BEAMOperand::f(is_eof), BEAMOperand::x(t_result), BEAMOperand::a(atom_eof),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        if is_str { BEAMOperand::a(0) } else { BEAMOperand::i(0) },
                        BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(converge)]));

                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(is_eof as u64)]));
                    if is_str {
                        // Line case: `string:trim(Line, trailing, "\n")` —
                        // strip exactly one trailing newline, the same
                        // "consume the delimiter, don't include it" contract
                        // `drain_stdin_line`/`__twig_input_str` already use.
                        //
                        // `put_list` allocates a cons cell on the process
                        // heap and does NOT itself check/grow the heap — a
                        // preceding `test_heap` is required (mirrors the
                        // `call_builtin "putchar"` arm above, which reserves
                        // 2 words for its own single cons cell the same
                        // way). Without it this silently walked off the end
                        // of the heap and corrupted unrelated data.
                        //
                        // `live` for `test_heap` is a plain COUNT: registers
                        // `x0..x(live-1)` are the GC's root set, everything
                        // at or above `live` is ignored. `t_result` (the
                        // Line, real heap data) must be in that root set —
                        // but it sits at a HIGH scratch register (`next_reg
                        // + 2`), and a `live` wide enough to include it would
                        // ALSO include every OTHER register between 0 and
                        // there, including IIR variables' pre-allocated
                        // registers that have not been computed yet at this
                        // point in the instruction stream (`rd` itself,
                        // among others) — raw, uninitialized register
                        // content the GC would then "helpfully" try to
                        // preserve/relocate as if it were a real term. A
                        // real-`erl` round-trip test with two sequential
                        // `input_str` reads turned that into a genuine
                        // access violation (see `code/specs/BEAM07-beam-
                        // host-input.md`), the same root cause as the
                        // `live=0` fix on the `gc_bif1`/`gc_bif2` calls
                        // above. The fix here: move `t_result` down into x0
                        // FIRST — the one register a real compiler would
                        // also compact live data into before a GC point —
                        // so `live=1` is both correct AND minimal.
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(t_result), BEAMOperand::x(0),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_TEST_HEAP, vec![
                            BEAMOperand::u(2), BEAMOperand::u(1),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::a(0), BEAMOperand::x(t_key),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_PUT_LIST, vec![
                            BEAMOperand::i(b'\n' as u64), BEAMOperand::x(t_key), BEAMOperand::x(t_key),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(t_key), BEAMOperand::x(2),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::a(atom_trailing), BEAMOperand::x(1),
                        ]));
                        // x0 already holds the Line (moved there before
                        // `test_heap` above) — no need to move it again.
                        instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                            BEAMOperand::u(3), BEAMOperand::u(import_trim as u64),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(rd),
                        ]));
                    } else {
                        // Line case: `string:to_integer(Line)` -> {Int,Rest}
                        // on a leading integer, {error,Reason} otherwise —
                        // the same "parse a leading int, 0 on failure"
                        // contract every other backend's `input_i64` uses.
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(t_result), BEAMOperand::x(0),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                            BEAMOperand::u(1), BEAMOperand::u(import_to_integer as u64),
                        ]));
                        let parse_fail = alloc_synth_label!("host-input reads");
                        instrs.push(BEAMInstruction::new(OP_GET_TUPLE_ELEMENT, vec![
                            BEAMOperand::x(0), BEAMOperand::u(0), BEAMOperand::x(rd),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_IS_INTEGER, vec![
                            BEAMOperand::f(parse_fail), BEAMOperand::x(rd),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(converge)]));
                        instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(parse_fail as u64)]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::i(0), BEAMOperand::x(rd),
                        ]));
                    }

                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(converge as u64)]));
                    restore_live_across_imported_call!(cur_idx);
                }

                "call_builtin" => {
                    let builtin = match instr.srcs.first() {
                        Some(Operand::Var(n)) => n.clone(),
                        _ => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "call_builtin: srcs[0] must be the builtin name".into(),
                        }),
                    };
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("call_builtin {builtin:?} must have a dest"),
                        }),
                    };
                    // Allocate the synthetic convergence label.
                    label_counter = label_counter.checked_add(1).ok_or_else(|| {
                        IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: "label counter overflow — too many predicate instructions".into(),
                        }
                    })?;
                    let synth = label_counter;
                    // Build the per-predicate test operands (branch to synth on FALSE).
                    let test = match builtin.as_str() {
                        "pair?" => {
                            let r = operand_reg!(get_src!(instr, 1));
                            BEAMInstruction::new(OP_IS_NONEMPTY_LIST, vec![
                                BEAMOperand::f(synth), BEAMOperand::x(r),
                            ])
                        }
                        "equal?" => {
                            let a = operand_reg!(get_src!(instr, 1));
                            let b = operand_reg!(get_src!(instr, 2));
                            BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                                BEAMOperand::f(synth), BEAMOperand::x(a), BEAMOperand::x(b),
                            ])
                        }
                        "not" => {
                            // Logical not of a 0/1 boolean: `x == 0`.
                            let r = operand_reg!(get_src!(instr, 1));
                            BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                                BEAMOperand::f(synth), BEAMOperand::x(r), BEAMOperand::i(0),
                            ])
                        }
                        other => return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: format!("call_builtin {other:?}: not in the BEAM predicate set (pair?/equal?/not)"),
                        }),
                    };
                    // Step A: preload 0 (false). Step B: the test. Step C: move 1
                    // on fall-through (true). Step D: convergence label.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(0), BEAMOperand::x(rd),
                    ]));
                    instrs.push(test);
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(1), BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(
                        OP_LABEL, vec![BEAMOperand::u(synth as u64)],
                    ));
                }

                // ── label ───────────────────────────────────────────────────
                //
                // An IIR `label` instruction marks a target for branches.
                // We look up the pre-assigned BEAM label number and emit
                // {label, {u,N}}.
                "label" => {
                    if let Some(Operand::Var(name)) = instr.srcs.first() {
                        let lbl = resolve_label!(name);
                        instrs.push(BEAMInstruction::new(
                            OP_LABEL, vec![BEAMOperand::u(lbl as u64)],
                        ));
                    }
                }

                // ── jmp ─────────────────────────────────────────────────────
                //
                // Unconditional jump: `{jump, {f,Label}}`.
                "jmp" => {
                    if let Some(Operand::Var(name)) = instr.srcs.first() {
                        let lbl = resolve_label!(name);
                        instrs.push(BEAMInstruction::new(
                            OP_JUMP, vec![BEAMOperand::f(lbl)],
                        ));
                    }
                }

                // ── jmp_if_true ─────────────────────────────────────────────
                //
                // Branch to target if cond != 0 (truthy).
                //
                // Synthesis — single instruction:
                //
                //   is_eq_exact {f,target} {x,cond} {i,0}
                //
                // `is_eq_exact {f,Fail} A B` semantics:
                //   - If A == B: test passes, fall through (cond==0 → FALSE → don't branch)
                //   - If A != B: test fails, jump to Fail (cond!=0 → TRUE → take branch)
                //
                // This is correct: jump to target only when cond != 0.
                "jmp_if_true" => {
                    let cond_reg = operand_reg!(get_src!(instr, 0));
                    let target_name = match instr.srcs.last() {
                        Some(Operand::Var(name)) if instr.srcs.len() >= 2 => name.as_str(),
                        _ => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "jmp_if_true: expected (cond_var, label_var)".into(),
                        }),
                    };
                    let target_lbl = resolve_label!(target_name);

                    // is_eq_exact {f,target} cond 0:
                    //   cond == 0 (FALSE) → fall through (don't take branch, stay in current code)
                    //   cond != 0 (TRUE)  → jump to target (take the branch)
                    instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                        BEAMOperand::f(target_lbl),  // jump to target when cond != 0 (TRUE)
                        BEAMOperand::x(cond_reg),
                        BEAMOperand::i(0),
                    ]));
                }

                // ── jmp_if_false ─────────────────────────────────────────────
                //
                // Branch to target if cond == 0 (falsy).
                //
                // Synthesis — single instruction:
                //
                //   is_ne_exact {f,target} {x,cond} {i,0}
                //
                // `is_ne_exact {f,Fail} A B` semantics:
                //   - If A != B: test passes, fall through (cond!=0 → TRUE → don't branch to else)
                //   - If A == B: test fails, jump to Fail (cond==0 → FALSE → take else branch)
                //
                // This is correct: jump to target only when cond == 0.
                "jmp_if_false" => {
                    let cond_reg = operand_reg!(get_src!(instr, 0));
                    let target_name = match instr.srcs.last() {
                        Some(Operand::Var(name)) if instr.srcs.len() >= 2 => name.as_str(),
                        _ => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "jmp_if_false: expected (cond_var, label_var)".into(),
                        }),
                    };
                    let target_lbl = resolve_label!(target_name);

                    // is_ne_exact {f,target} cond 0:
                    //   cond != 0 (TRUE)  → fall through (condition is true, stay in then-branch)
                    //   cond == 0 (FALSE) → jump to target (condition is false, take else-branch)
                    instrs.push(BEAMInstruction::new(OP_IS_NE_EXACT, vec![
                        BEAMOperand::f(target_lbl),  // jump to target when cond == 0 (FALSE)
                        BEAMOperand::x(cond_reg),
                        BEAMOperand::i(0),
                    ]));
                }

                // ── ret ─────────────────────────────────────────────────────
                //
                // Return a value from the current function.
                //
                // Erlang calling convention: the return value must be in x0.
                // If the value is already in x0 (e.g. for single-arg functions),
                // the move is a no-op (same src = same dst), but we emit it
                // unconditionally for simplicity.
                //
                // If a stack frame was allocated (`n_yregs > 0`), we must
                // `deallocate` it before returning.  The return value is moved
                // into x0 BEFORE deallocating so it is not affected.
                "ret" => {
                    let r = operand_reg!(get_src!(instr, 0));
                    if r != 0 {
                        // Move the return value to x0 only if not already there.
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(r),
                            BEAMOperand::x(0),
                        ]));
                    }
                    // Tear down the stack frame before returning.
                    if n_yregs > 0 {
                        instrs.push(BEAMInstruction::new(OP_DEALLOCATE, vec![
                            BEAMOperand::u(n_yregs as u64),
                        ]));
                    }
                    instrs.push(BEAMInstruction::new(OP_RETURN, vec![]));
                }

                // ── ret_void ─────────────────────────────────────────────────
                //
                // Return without a value.  BEAM `return` always returns x0,
                // but the caller is expected to ignore it for void functions.
                "ret_void" => {
                    // Tear down the stack frame before returning.
                    if n_yregs > 0 {
                        instrs.push(BEAMInstruction::new(OP_DEALLOCATE, vec![
                            BEAMOperand::u(n_yregs as u64),
                        ]));
                    }
                    instrs.push(BEAMInstruction::new(OP_RETURN, vec![]));
                }

                // ── call ────────────────────────────────────────────────────
                //
                // Call a function within the same module.
                //
                // IIR `call` layout: op="call", dest=Some(result_var),
                //   srcs=[Var(fn_name), Var(arg0), Var(arg1), …]
                //
                // BEAM calling convention:
                //   1. Move args into x0, x1, …, x(arity-1).
                //   2. `call {u,arity} {f,entry_label}`.
                //   3. The return value is in x0; move it to the result register.
                "call" => {
                    // ── Save live-across-call variables to Y-registers ────────
                    //
                    // BEAM `call` clobbers ALL x-registers.  Any variable that
                    // was defined before this call and is used in instructions
                    // after it must be saved to a Y-register BEFORE we start
                    // moving arguments into x0, x1, … (which also clobbers
                    // x-registers).
                    //
                    // `instr_idx - 1` is the 0-based index of the current
                    // instruction (the loop incremented `instr_idx` at the top
                    // of the while-body, so the current instruction is at
                    // `instr_idx - 1`).
                    let cur_idx = instr_idx - 1;
                    if let Some(live_vars) = live_across.get(&cur_idx) {
                        for var in live_vars {
                            if let (Some(&x_reg), Some(&y_slot)) =
                                (reg_map.get(var.as_str()), y_reg_map.get(var.as_str()))
                            {
                                // move {x,x_reg} {y,y_slot}
                                instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                                    BEAMOperand::x(x_reg),
                                    BEAMOperand::y(y_slot),
                                ]));
                            }
                        }
                    }

                    // srcs[0] = function name, srcs[1..] = arguments
                    let callee_name = match instr.srcs.first() {
                        Some(Operand::Var(name)) => name.as_str(),
                        _ => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "call: first source must be Var(function_name)".into(),
                        }),
                    };

                    let entry_lbl = match fn_entry_map.get(callee_name) {
                        Some(&lbl) => lbl,
                        None => return Err(IIRBeamError::UndefinedLabel {
                            function: fn_name.clone(),
                            label: callee_name.to_string(),
                        }),
                    };

                    let arg_srcs = &instr.srcs[1..];
                    let arity = arg_srcs.len() as u32;

                    // Move each argument into x0, x1, … as ONE parallel move:
                    // collect every (arg_reg, target_x) pair first, then let
                    // `sequence_parallel_moves` order them so no move
                    // overwrites a register a later one still reads (the
                    // PR7c-py `__py_write_digits(d, n, zero, e1)` bug; see the
                    // comment on that function).
                    let mut arg_moves: Vec<(u8, u8)> = Vec::with_capacity(arg_srcs.len());
                    for (i, src) in arg_srcs.iter().enumerate() {
                        let arg_reg = operand_reg!(src);
                        // Bounds check: BEAM x-registers are 0..254; a call
                        // with 255+ arguments cannot be represented.
                        if i >= 255 {
                            return Err(IIRBeamError::InvalidOperand {
                                function: fn_name.clone(),
                                detail: format!(
                                    "call: too many arguments ({}); BEAM allows at most 255",
                                    arg_srcs.len()
                                ),
                            });
                        }
                        arg_moves.push((arg_reg, i as u8));
                    }
                    // The cycle-breaking scratch: above every variable's
                    // register and every argument slot, and below x255.
                    let scratch = meta.next_reg.max(arg_moves.len() as u8);
                    let scratch = (scratch < u8::MAX).then_some(scratch);
                    let ordered = sequence_parallel_moves(&arg_moves, scratch).ok_or_else(|| {
                        IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: "call: its arguments form a register cycle and no scratch \
                                 register remains below x255 to break it"
                                .into(),
                        }
                    })?;
                    for (from, to) in ordered {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(from),
                            BEAMOperand::x(to),
                        ]));
                    }

                    // Emit the call.
                    instrs.push(BEAMInstruction::new(OP_CALL, vec![
                        BEAMOperand::u(arity as u64),
                        BEAMOperand::f(entry_lbl),
                    ]));

                    // Move the return value (x0) into the destination register.
                    if let Some(dest) = &instr.dest {
                        let rd = var_reg!(dest);
                        if rd != 0 {
                            instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                                BEAMOperand::x(0),
                                BEAMOperand::x(rd),
                            ]));
                        }
                    }

                    // ── Restore live-across-call variables from Y-registers ───
                    //
                    // After the callee returns, x-registers other than x0 are
                    // garbage.  Reload the saved variables from their Y-slots
                    // back into their assigned x-registers so subsequent
                    // instructions can use them normally.
                    if let Some(live_vars) = live_across.get(&cur_idx) {
                        for var in live_vars {
                            if let (Some(&x_reg), Some(&y_slot)) =
                                (reg_map.get(var.as_str()), y_reg_map.get(var.as_str()))
                            {
                                // move {y,y_slot} {x,x_reg}
                                instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                                    BEAMOperand::y(y_slot),
                                    BEAMOperand::x(x_reg),
                                ]));
                            }
                        }
                    }
                    sanitize_normal_x_after_call!(cur_idx);
                }

                // ── load_reg ─────────────────────────────────────────────────
                //
                // `load_reg v → rd` copies variable v's register into rd.
                // In BEAM: `move {x,v_reg} {x,rd}`.
                "load_reg" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "load_reg must have a dest".into(),
                        }),
                    };
                    let v_reg = operand_reg!(&instr.srcs[0]);
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(v_reg),
                        BEAMOperand::x(rd),
                    ]));
                }

                // ── store_reg ────────────────────────────────────────────────
                //
                // `store_reg v, src` writes src's value into v's register.
                // In BEAM: `move {x,src_reg} {x,v_reg}`.
                "store_reg" => {
                    let v_reg = operand_reg!(&instr.srcs[0]);
                    let src_reg = operand_reg!(&instr.srcs[1]);
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(src_reg),
                        BEAMOperand::x(v_reg),
                    ]));
                }

                // ── type_assert ──────────────────────────────────────────────
                //
                // `type_assert` is a frontend hint that a variable has a given
                // type.  BEAM is dynamically typed at runtime (types are checked
                // by BIFs), so there is nothing to emit here.  We drop it.
                "type_assert" => {
                    // Intentionally empty — type assertions are checked at
                    // runtime by the BEAM BIFs, not by explicit instructions.
                }

                // ── alloc ref<LispyPair> ────────────────────────────────────
                //
                // `alloc` with type_hint `"ref<LispyPair>"` is the first
                // instruction of the 3-instruction cons expansion:
                //
                //   alloc           → %cell : ref<LispyPair>   may_alloc=true
                //   field_store     → (%cell, 0, %head) : void
                //   field_store     → (%cell, 1, %tail) : void
                //
                // We scan ahead: if the next two instructions are field_store
                // with the matching cell pointer, we fuse all three into a
                // single `put_list Head Tail %cell`.
                //
                // put_list operand order: Head, Tail, Dst
                //   (BEAM opcode 69: put_list Src1 Src2 Dst)
                //
                // If the alloc does not immediately precede two field_stores
                // (e.g. it is an isolated alloc at the end of the function),
                // we leave it as a no-op `move {i,0} {x,rd}` so that the
                // function at least compiles without crashing.  The frontend
                // should always emit the field_stores immediately after alloc.
                "alloc" if instr.type_hint == "ref<LispyPair>" => {
                    // We handle this inside the field_store look-ahead below.
                    // During the forward scan we will emit put_list when we
                    // see the alloc.  Skip here — the actual emission happens
                    // in the scan-ahead block at the instruction loop level.
                    //
                    // Implementation note: because we are iterating `func.instructions`
                    // in a simple for loop, the cleanest way to implement the look-ahead
                    // is to handle alloc at the *for-loop* level rather than here.
                    // However, since we cannot break out of a match arm, we use the
                    // adjacent_field_store helper closure instead.
                    //
                    // Strategy: at alloc time, peek at the *entire* remaining slice.
                    // We have an index `instr_idx` available through `enumerate`.
                    // But the current code uses `for instr in &func.instructions`.
                    //
                    // The simplest correct approach: emit the put_list eagerly here
                    // and then *skip* the two field_stores by a small state flag.
                    // We track this with `skip_next` (defined before the loop).
                    //
                    // See the skip_next mechanism explained above the instruction loop.
                    // This arm intentionally does nothing because the put_list has
                    // already been emitted by the alloc handler above it.
                    //
                    // This is unreachable when skip is active; fallthrough to the
                    // real emission code below.  We handle alloc specially via the
                    // skip_next mechanism — see the restructured loop below.
                    //
                    // NOTE: Due to the borrow checker, the scan-ahead is implemented
                    // at the outer loop level using a different approach.  This match
                    // arm is here for documentation but the actual emission is handled
                    // by the `_alloc_pending` state.
                    //
                    // In practice, the instruction loop is restructured to use
                    // index-based iteration so we can skip forward.  See the
                    // instruction loop below.
                    unreachable!("alloc should be handled by the index-based loop")
                }

                // ── field_store (part of put_list pattern) ───────────────────
                //
                // field_store instructions that follow an alloc ref<LispyPair>
                // are consumed by the alloc handler (put_list emission).
                // Standalone field_store instructions (not preceded by alloc)
                // are not supported and will produce an UnsupportedOp error.
                "field_store" => {
                    // This arm is reached only for field_stores that are NOT
                    // part of the alloc+field_store+field_store pattern — i.e.
                    // isolated stores.  That is a frontend bug, but we produce
                    // a descriptive error rather than panicking.
                    return Err(IIRBeamError::UnsupportedOp {
                        function: fn_name.clone(),
                        op: "field_store: found outside of alloc+field_store+field_store \
                             pattern — lower alloc+2×field_store into put_list before reaching the backend"
                            .to_string(),
                    });
                }

                // ── field_load → get_list ────────────────────────────────────
                //
                // `field_load` reads one field from a cons cell.  BEAM uses
                // `get_list Src Head Tail` to destructure a cons cell into its
                // head and tail at once.  Since we only read one field at a
                // time, we use a scratch register (beyond frame_size) for the
                // field we do not need.
                //
                // field_load srcs = [pair_ptr, Int(field_index)]
                //
                //   field_index == 0  →  get_list %pair, %dest, %scratch   (read head)
                //   field_index == 1  →  get_list %pair, %scratch, %dest   (read tail)
                //
                // The scratch register is `meta.next_reg` — the first register
                // beyond the ones assigned to function variables.  It is safe
                // to clobber because it has never been assigned a variable name
                // and therefore is never read elsewhere in the function.
                "field_load" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "field_load must have a dest".into(),
                        }),
                    };
                    let pair_reg = operand_reg!(get_src!(instr, 0));
                    let field_index = match instr.srcs.get(1) {
                        Some(Operand::Int(i)) => *i,
                        _ => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "field_load: srcs[1] must be Int(field_index)".into(),
                        }),
                    };

                    // The scratch register is the first beyond the frame.
                    // We use next_reg as u8; if next_reg >= 255 we wrap to 254
                    // (extremely unlikely — a function with 255+ variables can't
                    // compile at all due to the alloc_reg! cap).
                    let scratch = meta.next_reg;

                    match field_index {
                        0 => {
                            // Reading head (car): get_list pair, dest, scratch
                            instrs.push(BEAMInstruction::new(OP_GET_LIST, vec![
                                BEAMOperand::x(pair_reg),  // source cons cell
                                BEAMOperand::x(rd),        // destination for head
                                BEAMOperand::x(scratch),   // unused tail (throw away)
                            ]));
                        }
                        1 => {
                            // Reading tail (cdr): get_list pair, scratch, dest
                            instrs.push(BEAMInstruction::new(OP_GET_LIST, vec![
                                BEAMOperand::x(pair_reg),  // source cons cell
                                BEAMOperand::x(scratch),   // unused head (throw away)
                                BEAMOperand::x(rd),        // destination for tail
                            ]));
                        }
                        n => {
                            return Err(IIRBeamError::InvalidOperand {
                                function: fn_name.clone(),
                                detail: format!(
                                    "field_load: field index {n} is out of range for a \
                                     LispyPair (only 0=head and 1=tail are valid)"
                                ),
                            });
                        }
                    }
                }

                // ── is_null → is_nil synthesis ───────────────────────────────
                //
                // BEAM has no "compare with nil and store boolean" instruction.
                // We synthesize it with the same pattern used for comparisons:
                //
                //   move {i,1} {x,rd}           ← pre-load 1 (true: assume null)
                //   is_nil {f,fail_label} {x,r}  ← branch to fail if r is NOT []
                //   jump {f,done_label}           ← r IS []: result stays 1; skip false path
                //   fail_label:
                //   move {i,0} {x,rd}            ← r is NOT []: set false
                //   done_label:
                //   …
                //
                // Note: is_nil's branch semantics are: falls through if Src == [],
                // branches to {f,Fail} if Src != [].  So we invert the sense:
                // pre-load true, branch to the false path on failure.
                "is_null" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "is_null must have a dest".into(),
                        }),
                    };
                    let rx = operand_reg!(get_src!(instr, 0));

                    // Allocate two synthetic labels: one for the false path,
                    // one for the convergence point.
                    label_counter = label_counter.checked_add(1).ok_or_else(|| {
                        IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: "label counter overflow — too many is_null instructions".into(),
                        }
                    })?;
                    let fail_label = label_counter;

                    label_counter = label_counter.checked_add(1).ok_or_else(|| {
                        IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: "label counter overflow — too many is_null instructions".into(),
                        }
                    })?;
                    let done_label = label_counter;

                    // Step A: pre-load 1 (true) into rd — assume x is nil.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(1),
                        BEAMOperand::x(rd),
                    ]));

                    // Step B: is_nil {f,fail_label} {x,rx}
                    //   Falls through if rx == [] (nil).
                    //   Branches to fail_label if rx != [] (non-nil).
                    instrs.push(BEAMInstruction::new(OP_IS_NIL, vec![
                        BEAMOperand::f(fail_label),
                        BEAMOperand::x(rx),
                    ]));

                    // Step C: fall-through path — rx IS nil.
                    //   Jump past the false path to done_label.
                    instrs.push(BEAMInstruction::new(OP_JUMP, vec![
                        BEAMOperand::f(done_label),
                    ]));

                    // Step D: fail path — rx is NOT nil; overwrite with false.
                    instrs.push(BEAMInstruction::new(
                        OP_LABEL, vec![BEAMOperand::u(fail_label as u64)],
                    ));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(0),
                        BEAMOperand::x(rd),
                    ]));

                    // Step E: convergence label — both true and false paths land here.
                    instrs.push(BEAMInstruction::new(
                        OP_LABEL, vec![BEAMOperand::u(done_label as u64)],
                    ));
                }

                // ── global_store → erlang:put(atom_key, val) ─────────────────────────
                //
                // Module-level globals are stored in the BEAM process dictionary, which
                // is a per-process key-value store (`erlang:put/2`, `erlang:get/1`).
                // Each global name is interned as a BEAM atom so lookups are O(1).
                //
                // BEAM08/issue #15332: this used to lower `erlang:put/2` via
                // `gc_bif2`, the exact bug BEAM07's VM-D036 discovery flagged
                // as pre-existing here and deliberately deferred (see this
                // backlog's BEAM07 section and issue #15332's full writeup).
                // Real `erlc -S` disassembly confirms `erlang:put/2` always
                // compiles to a genuine `call_ext`, never `gc_bif2` — growing
                // the process dictionary's hash table can allocate, and
                // `put/2` does not honor a guard BIF's "only touch the
                // declared Dest" contract, so `gc_bif2`'s `Live` count cannot
                // correctly protect any OTHER live x-register across the
                // call. This was the confirmed root cause of `RND` trapping
                // with `{badarith,[{erlang,'*',[undefined,48271],...}]}`:
                // `main`'s `global_store` of the seed silently failed to
                // stick (or corrupted a co-live register) under `gc_bif2`,
                // so the helper's very first `global_load` read back
                // `undefined` instead of the seed. Fixed the same way
                // BEAM07 fixed its own new `put/2` usage (`input_more`/
                // `input_i64`/`input_str`): `call_ext`, protected by the
                // existing `save_live_across_imported_call!`/
                // `restore_live_across_imported_call!` Y-register machinery.
                //
                // IIR:  global_store Str("name"), Var("%v")
                // BEAM: move {x,rv} {x,s_val}          ; stage the value away
                //                                       ; first (parallel-move
                //                                       ; hazard: rv may already
                //                                       ; be x0 or x1)
                //       move {a,atom("name")} {x,0}
                //       move {x,s_val} {x,1}
                //       call_ext {u,2} {u,import_put}
                //
                // `s_val` uses `meta.next_reg` (the first register beyond all
                // SSA-variable assignments in this function) — the same
                // "stage every source into scratch BEFORE any call" discipline
                // `array_set`'s `:ets` path above follows for the identical
                // reason.  The call's return value (the OLD process-dictionary
                // value) lands in x0 and is discarded; `global_store` has no
                // dest.
                "global_store" => {
                    let global_name = match instr.srcs.first() {
                        Some(Operand::Str(s)) => s.clone(),
                        _ => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "global_store: srcs[0] must be Operand::Str(name)".into(),
                        }),
                    };
                    let rv = operand_reg!(get_src!(instr, 1));
                    let name_atom = atoms.intern(&global_name);
                    let top = meta.next_reg.checked_add(1).filter(|t| *t < 255);
                    let Some(_) = top else {
                        return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: "global_store: needs 1 scratch register but none remain below x255".to_string(),
                        });
                    };
                    let s_val = meta.next_reg;
                    let cur_idx = instr_idx - 1;

                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(rv), BEAMOperand::x(s_val),
                    ]));

                    save_live_across_imported_call!(cur_idx);

                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(name_atom), BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(s_val), BEAMOperand::x(1),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(2),
                        BEAMOperand::u(import_put as u64),
                    ]));

                    restore_live_across_imported_call!(cur_idx);
                }

                // -- BEAM10: array_len -> the substrate's own extent ---------
                //
                // Dispatch CANNOT come from `instr.type_hint` the way
                // `array_get`/`array_set` do: theirs is the element type,
                // this one's is "i64" -- the type of the length produced, not
                // of the handle consumed. Nor can it be deferred to runtime,
                // because `atomics:new/2` and `ets:new/2` both return
                // references. It comes from `substrates`, built once per
                // function from the DEFINING instruction of each handle.
                //
                // See `code/specs/BEAM10-array-length.md`.
                "array_len" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "array_len must have a dest".to_string(),
                        }),
                    };
                    let handle = match get_src!(instr, 0) {
                        Operand::Var(name) => name,
                        other => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!(
                                "array_len: srcs[0] must be a variable holding an \
                                 array handle, got {other:?}"
                            ),
                        }),
                    };
                    // Refuse rather than guess. Picking a substrate here when
                    // we do not know it does not fail loudly -- it emits a
                    // call that raises `badarg` at runtime on the other
                    // substrate, or worse, returns a plausible wrong number.
                    let substrate = match substrates.get(handle.as_str()) {
                        Some(Some(sub)) => *sub,
                        Some(None) => return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: format!(
                                "array_len: handle {handle:?} is defined with two \
                                 different array element types, so its runtime \
                                 substrate is ambiguous"
                            ),
                        }),
                        None => return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: format!(
                                "array_len: cannot determine the array substrate for \
                                 handle {handle:?} -- no parameter or defining \
                                 instruction gives it an array type"
                            ),
                        }),
                    };
                    let r_ref = var_reg!(handle);
                    let cur_idx = instr_idx - 1;

                    // One scratch register, staged above `live` BEFORE the
                    // first call, exactly as `array_get` stages its operands:
                    // moving `r_ref` straight into x0 is a parallel-move
                    // hazard, and after a `call_ext` the caller's register is
                    // clobbered anyway.
                    let top = meta.next_reg.checked_add(1).filter(|t| *t < 255);
                    if top.is_none() {
                        return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: format!(
                                "array_len: needs 1 scratch register but only {} \
                                 remain below x255",
                                255u16 - meta.next_reg as u16
                            ),
                        });
                    }
                    let s_ref = meta.next_reg;
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(r_ref), BEAMOperand::x(s_ref),
                    ]));

                    save_live_across_imported_call!(cur_idx);
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(s_ref), BEAMOperand::x(0),
                    ]));

                    match substrate {
                        ArraySubstrate::Atomics => {
                            // `atomics:new(N, [])` is fixed-size and
                            // `atomics:info/1` reports that N -- verified on
                            // real `erl` to be the DECLARED size, unchanged by
                            // writes. And no off-by-one correction belongs
                            // here: `alloc_array` passes the IIR length
                            // straight to `atomics:new/2`, and the 0-based to
                            // 1-based `+1` lives in `array_get`/`array_set`,
                            // not in the allocation. Stated because an
                            // off-by-one here would not raise -- it would
                            // quietly return a number one too large.
                            instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                                BEAMOperand::u(1),
                                BEAMOperand::u(import_atomics_info as u64),
                            ]));
                            // x0 now holds the info map. There is no
                            // `atomics:size/1`, and this backend has never
                            // emitted a map opcode, so project it with
                            // `maps:get/2` -- an ordinary call_ext.
                            //
                            // Move the map OUT of x0 before overwriting x0
                            // with the key, or the map is lost. Nothing is
                            // staged above `live` across this second call:
                            // both its arguments are produced after the first
                            // call returns.
                            instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                                BEAMOperand::x(0), BEAMOperand::x(1),
                            ]));
                            instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                                BEAMOperand::a(atom_size), BEAMOperand::x(0),
                            ]));
                            instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                                BEAMOperand::u(2),
                                BEAMOperand::u(import_maps_get as u64),
                            ]));
                        }
                        ArraySubstrate::Ets => {
                            // The handle IS `[Tab | N]`, so the length is its
                            // TAIL. One `get_list`, no call, nothing to spend.
                            //
                            // An ets table cannot report its own extent, and
                            // the alternative — asking it — is worse than
                            // useless: `ets:info(Tab, size)` returns the number
                            // of entries INSERTED, so a ten-element array with
                            // three cells written reports 3. That is the worst
                            // failure shape available: a small plausible number
                            // instead of an error, on exactly the substrate
                            // ALGOL `real` arrays use. Confirmed on real `erl`.
                            //
                            // Because there is no `call_ext` on this path, the
                            // `move` into x0 above was pure overhead for it;
                            // the head is discarded into a scratch register.
                            instrs.push(BEAMInstruction::new(OP_GET_LIST, vec![
                                BEAMOperand::x(0),      // Src  = the handle
                                BEAMOperand::x(1),      // Head = the table (unused here)
                                BEAMOperand::x(0),      // Tail = the length
                            ]));
                        }
                    }

                    if rd != 0 {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(rd),
                        ]));
                    }
                    restore_live_across_imported_call!(cur_idx);
                }

                // ── alloc_bytes / alloc_array → atomics:new(N, []) ──────────
                //
                // Both allocate a fixed-size mutable integer array; the only
                // difference upstream is what the elements mean. `[]` is the
                // options list (BEAM nil, an immediate — no allocation), giving
                // signed 64-bit cells.
                //
                //   x0 = N ; x1 = [] ; call_ext 2 atomics:new/2 ; dest = x0
                //
                // EXCEPT `alloc_array` with `type_hint == "array<f64>"` or
                // `"array<str>"` (BEAM04/BEAM06): that path allocates an
                // `:ets` table instead (see the module-setup comment above)
                // — `ets:new/2` takes no size argument, so the length source
                // `N` is not passed to `ets:new/2` -- but it is NOT discarded
                // either. BEAM10 pairs it with the table as `[Tab | N]`,
                // because an ets table has no extent of its own and this is
                // the only point at which the declared length is still known.
                "alloc_bytes" | "alloc_array" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("{} must have a dest", instr.op),
                        }),
                    };
                    if instr.op == "alloc_array"
                        && matches!(instr.type_hint.as_str(), "array<f64>" | "array<str>")
                    {
                        // BEAM04/BEAM06: ets-backed float/string array — see
                        // the `:ets` module-setup comment above.
                        //
                        // BEAM10: the length operand used to be discarded here
                        // (`let _ = get_src!(...)`, "size is unused"), because
                        // `ets:new/2` takes no size. It is no longer unused: an
                        // ets table has no extent of its own, so this is the
                        // only moment at which the declared length is still
                        // known, and `array_len` has nowhere else to read it
                        // from. It becomes the tail of the handle pair.
                        let r_len = operand_reg!(get_src!(instr, 0));
                        let cur_idx = instr_idx - 1;

                        // A call may clobber every X register, including a
                        // scratch register above the live prefix. Keep the
                        // declared length in this function's initialized Y
                        // slot across ets:new, then build [Tab | N].
                        let len_slot = meta.transient_call_slot.expect("ets allocation needs Y slot");
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(r_len), BEAMOperand::y(len_slot),
                        ]));

                        save_live_across_imported_call!(cur_idx);
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::a(atom_farray), BEAMOperand::x(0),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::a(0), BEAMOperand::x(1), // {a,0} = []
                        ]));
                        instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                            BEAMOperand::u(2),
                            BEAMOperand::u(import_ets_new as u64),
                        ]));

                        // -- BEAM10: ets:insert(Tab, {ReservedKey, N}) -------
                        //
                        // Built exactly the way `array_set` builds its
                        // `{Idx, Val}` tuple, and for the same reason: there is
                        // no tuple-construction opcode anywhere in this
                        // backend, so the pair is a 2-element list via
                        // `put_list` and then `erlang:list_to_tuple/1`.
                        //
                        // ── The handle IS the pair `[Tab | N]` ──────────
                        //
                        // An ets table cannot report its own extent, so the
                        // length has to be carried somewhere. The obvious
                        // place — an entry inside the table under a reserved
                        // key — is what this code did first, and it was
                        // wrong in a way worth recording.
                        //
                        // Inserting an entry needs a TUPLE, and this backend
                        // has no tuple-construction opcode, so it needs
                        // `erlang:list_to_tuple/1`: a second `call_ext`. The
                        // table identifier must survive that call, and the
                        // only place to keep it is a scratch x-register above
                        // `live` — which is NOT a GC root. An ets tid is a
                        // heap-allocated magic reference, so a collection
                        // inside `list_to_tuple/1` relocated the real term and
                        // left the parked copy dangling. The emulator reported
                        // it as `size_object: bad tag for 0x…` on macOS CI,
                        // intermittently, because whether a collection happens
                        // there depends on the heap's state.
                        //
                        // A cons cell needs NO call. `put_list` is one opcode,
                        // emitted while the table is still in x0 and still a
                        // root, so nothing is ever parked across anything:
                        //
                        //     x0 = Tab (from ets:new), x1 = N
                        //     test_heap 2, 2      ← Tab and N are the roots
                        //     put_list x0, x1 -> rd
                        //
                        // `array_len` then costs a single `get_list` instead
                        // of a `call_ext`, and `array_get`/`array_set` pay one
                        // `get_list` to recover the table. That is cheaper
                        // than the version that was also broken.
                        //
                        // `test_heap`'s `live` is a plain COUNT: `x0..x(live-1)`
                        // are the root set. Both values are moved down into
                        // x0/x1 first so `live = 2` is correct AND minimal — a
                        // wider count would sweep in uninitialised registers
                        // the GC would then try to read as live terms, the
                        // failure `call_builtin "input_str"` documents at
                        // length above.
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::y(len_slot), BEAMOperand::x(1),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_TEST_HEAP, vec![
                            BEAMOperand::u(2), BEAMOperand::u(2),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_PUT_LIST, vec![
                            BEAMOperand::x(0),   // Head = the ets table
                            BEAMOperand::x(1),   // Tail = the declared length
                            BEAMOperand::x(rd),
                        ]));
                        restore_live_across_imported_call!(cur_idx);
                        continue;
                    }
                    let rn = operand_reg!(get_src!(instr, 0));
                    let cur_idx = instr_idx - 1;
                    save_live_across_imported_call!(cur_idx);
                    if rn != 0 {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(rn), BEAMOperand::x(0),
                        ]));
                    }
                    // The options list is written AFTER x0, so a size arriving
                    // in x1 is already safely copied out.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(0), BEAMOperand::x(1), // {a,0} = []
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(2),
                        BEAMOperand::u(import_atomics_new as u64),
                    ]));
                    if rd != 0 {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(rd),
                        ]));
                    }
                    restore_live_across_imported_call!(cur_idx);
                }

                // ── store_byte / array_set → atomics:put(Ref, I+1, V) ───────
                //
                // `store_byte` additionally masks the value to 8 bits, because
                // BEAM integers are bignums and never wrap on their own.
                //
                // Arguments are staged through scratch registers ABOVE `live`
                // before being moved down into x0/x1/x2. Moving them directly
                // is a parallel-move hazard — writing x1 can clobber a source
                // still sitting in x1 — and `move` never triggers GC, so the
                // staging registers cannot be collected out from under us even
                // though they hold the `atomics` reference.
                "store_byte" | "array_set" => {
                    if instr.op == "array_set"
                        && matches!(instr.type_hint.as_str(), "f64" | "str")
                    {
                        // BEAM04/BEAM06: array_set on an ets-backed
                        // float/string array — see the `:ets` module-setup
                        // comment above. The instruction sequence is
                        // identical regardless of element type: `:ets`
                        // stores whatever term `Val` holds, a character
                        // list for `str` exactly as much as a boxed float
                        // for `f64`.
                        let r_handle = operand_reg!(get_src!(instr, 0));
                        let r_idx = operand_reg!(get_src!(instr, 1));
                        let r_val = operand_reg!(get_src!(instr, 2));

                        let top = meta.next_reg.checked_add(4).filter(|t| *t < 255);
                        let Some(_) = top else {
                            return Err(IIRBeamError::UnsupportedOp {
                                function: fn_name.clone(),
                                op: format!(
                                    "array_set (f64/str via ets): needs 4 scratch registers but \
                                     only {} remain below x255",
                                    255u16 - meta.next_reg as u16
                                ),
                            });
                        };
                        let s_ref  = meta.next_reg;
                        let s_idx  = meta.next_reg + 1;
                        let s_val  = meta.next_reg + 2;
                        let s_list = meta.next_reg + 3;
                        let cur_idx = instr_idx - 1;

                        // Stage every source into scratch BEFORE any call —
                        // same parallel-move-hazard/GC-safety discipline as
                        // the atomics staging just below.
                        // BEAM10: the handle is `[Tab | N]`. BEAM12 keeps N
                        // until the index has passed the same guards as
                        // array_get. `get_list` is a plain opcode, so no
                        // value crosses an imported call during this check.
                        instrs.push(BEAMInstruction::new(OP_GET_LIST, vec![
                            BEAMOperand::x(r_handle),  // Src  = [Tab | N]
                            BEAMOperand::x(s_ref),     // Head = Tab
                            BEAMOperand::x(s_list),    // Tail = N, then list/tuple scratch
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(r_idx), BEAMOperand::x(s_idx),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(r_val), BEAMOperand::x(s_val),
                        ]));

                        // ETS accepts any term as a key and has no declared
                        // extent. Reject malformed, negative, and upper-bound
                        // indexes before allocating the tuple or inserting it.
                        // In particular, numeric comparisons alone accept a
                        // fractional key, so is_integer must come first.
                        let trap_lbl = alloc_synth_label!("array_set bounds checks");
                        let ok_lbl = alloc_synth_label!("array_set bounds checks");
                        instrs.push(BEAMInstruction::new(OP_IS_INTEGER, vec![
                            BEAMOperand::f(trap_lbl), BEAMOperand::x(s_idx),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_IS_GE, vec![
                            BEAMOperand::f(trap_lbl), BEAMOperand::x(s_idx), BEAMOperand::i(0),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_IS_LT, vec![
                            BEAMOperand::f(trap_lbl), BEAMOperand::x(s_idx), BEAMOperand::x(s_list),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(ok_lbl)]));
                        instrs.push(BEAMInstruction::new(
                            OP_LABEL, vec![BEAMOperand::u(trap_lbl as u64)],
                        ));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::a(atom_badarg), BEAMOperand::x(0),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                            BEAMOperand::u(1), BEAMOperand::u(import_error as u64),
                        ]));
                        instrs.push(BEAMInstruction::new(
                            OP_LABEL, vec![BEAMOperand::u(ok_lbl as u64)],
                        ));

                        save_live_across_imported_call!(cur_idx);

                        // Build [Idx, Val] right-to-left — the same put_list
                        // pattern call_closure's arg-list construction uses.
                        // No index +1: ets keys are used as given (not
                        // 1-indexed, unlike atomics).
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::a(0), BEAMOperand::x(s_list), // nil
                        ]));
                        // ── RESERVE HEAP BEFORE BUILDING THE LIST ───────
                        //
                        // Same requirement as `alloc_array`'s ets path above,
                        // and the same omission: `put_list` allocates without
                        // checking the heap, so two cons cells need 4 words
                        // reserved first. This was missing here before BEAM10
                        // and had simply not been caught — no promoted row
                        // happened to overflow. The identical omission in
                        // `alloc_array` DID overflow, as `size_object: bad
                        // tag` on macOS and Windows CI, which is what sent
                        // anyone looking at this at all.
                        //
                        // The three values that must survive a collection are
                        // moved down into x0..x2 first, so `live = 3` is both
                        // correct and minimal. They are moved back out
                        // immediately afterwards, because the argument
                        // staging below expects them where they were.
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(s_ref), BEAMOperand::x(0),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(s_idx), BEAMOperand::x(1),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(s_val), BEAMOperand::x(2),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_TEST_HEAP, vec![
                            BEAMOperand::u(4), BEAMOperand::u(3),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(s_ref),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(1), BEAMOperand::x(s_idx),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(2), BEAMOperand::x(s_val),
                        ]));

                        instrs.push(BEAMInstruction::new(OP_PUT_LIST, vec![
                            BEAMOperand::x(s_val), BEAMOperand::x(s_list), BEAMOperand::x(s_list),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_PUT_LIST, vec![
                            BEAMOperand::x(s_idx), BEAMOperand::x(s_list), BEAMOperand::x(s_list),
                        ]));

                        // erlang:list_to_tuple([Idx, Val]) -> {Idx, Val}.
                        // A scratch X register is not a GC root for this call.
                        // Root the ETS table in the initialized transient Y
                        // slot and reload its relocated value for ets:insert.
                        let tab_slot = meta.transient_call_slot.expect("ets store needs Y slot");
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(s_ref), BEAMOperand::y(tab_slot),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(s_list), BEAMOperand::x(0),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                            BEAMOperand::u(1), BEAMOperand::u(import_list_to_tuple as u64),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(s_list), // now holds the tuple
                        ]));

                        // ets:insert(Tab, Tuple)
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::y(tab_slot), BEAMOperand::x(0),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(s_list), BEAMOperand::x(1),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                            BEAMOperand::u(2), BEAMOperand::u(import_ets_insert as u64),
                        ]));

                        restore_live_across_imported_call!(cur_idx);
                        continue;
                    }
                    let r_ref = operand_reg!(get_src!(instr, 0));
                    let r_idx = operand_reg!(get_src!(instr, 1));
                    let r_val = operand_reg!(get_src!(instr, 2));
                    // Scratch registers are u8 and the bank tops out at 255.
                    // Every other scratch-using arm guards this; without it a
                    // 252-variable function panics in debug and, far worse,
                    // WRAPS in release — `s_val` becomes x0, so the masked byte
                    // lands in a live variable's register and the emitted
                    // module runs with three wrong arguments.
                    let top = meta.next_reg.checked_add(4).filter(|t| *t < 255);
                    let Some(_) = top else {
                        return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: format!(
                                "{}: needs 5 scratch registers but only {} remain below x255",
                                instr.op,
                                255u16 - meta.next_reg as u16
                            ),
                        });
                    };
                    let t_one   = meta.next_reg;      // literal 1, then I+1
                    let t_mask  = meta.next_reg + 1;  // literal 255, then V band 255
                    let s_ref   = meta.next_reg + 2;
                    let s_idx   = meta.next_reg + 3;
                    let s_val   = meta.next_reg + 4;
                    let cur_idx = instr_idx - 1;

                    // Stage EVERY scratch register with a valid term BEFORE any
                    // GC-capable instruction, then raise `live` to cover them.
                    //
                    // `gc_bif2` can collect, and it scans only x[0..live-1]. A
                    // heap term parked above `live` across one is a stale
                    // pointer into the reclaimed heap the moment a collection
                    // happens — the `atomics` reference and, for `array_set`, a
                    // bignum value are both heap terms. Staging first means
                    // every scratch register holds something valid, so it is
                    // safe to include them in `live`; leaving one uninitialised
                    // below `live` would be its own bug.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(r_ref), BEAMOperand::x(s_ref),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(r_idx), BEAMOperand::x(s_idx),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(r_val), BEAMOperand::x(s_val),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(1), BEAMOperand::x(t_one),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(255), BEAMOperand::x(t_mask),
                    ]));
                    let live_staged = (s_val as u64) + 1;

                    // I + 1 — atomics is 1-indexed, IIR is 0-indexed.
                    instrs.push(BEAMInstruction::new(OP_GC_BIF2, vec![
                        BEAMOperand::f(0),
                        BEAMOperand::u(live_staged),
                        BEAMOperand::u(import_add as u64),
                        BEAMOperand::x(s_idx),
                        BEAMOperand::x(t_one),
                        BEAMOperand::x(s_idx),
                    ]));

                    // V band 255 — only for store_byte; array_set stores the
                    // value as given (pinned by test 68).
                    if instr.op == "store_byte" {
                        instrs.push(BEAMInstruction::new(OP_GC_BIF2, vec![
                            BEAMOperand::f(0),
                            BEAMOperand::u(live_staged),
                            BEAMOperand::u(import_and as u64),
                            BEAMOperand::x(s_val),
                            BEAMOperand::x(t_mask),
                            BEAMOperand::x(s_val),
                        ]));
                    }

                    save_live_across_imported_call!(cur_idx);
                    for (from, to) in [(s_ref, 0u8), (s_idx, 1u8), (s_val, 2u8)] {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(from), BEAMOperand::x(to),
                        ]));
                    }
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(3),
                        BEAMOperand::u(import_atomics_put as u64),
                    ]));
                    restore_live_across_imported_call!(cur_idx);
                }

                // ── load_byte / array_get → atomics:get(Ref, I+1) ───────────
                //
                // No mask on the way out: a cell only ever holds what a
                // matching store put there, and `store_byte` already masked.
                "load_byte" | "array_get" => {
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: format!("{} must have a dest", instr.op),
                        }),
                    };
                    if instr.op == "array_get"
                        && matches!(instr.type_hint.as_str(), "f64" | "str")
                    {
                        // BEAM11: absent in-range keys have a typed zero
                        // value; bounds are checked against BEAM10's declared
                        // length before `ets:lookup_element/4` supplies it.
                        let r_handle = operand_reg!(get_src!(instr, 0));
                        let r_idx = operand_reg!(get_src!(instr, 1));

                        let top = meta.next_reg.checked_add(3).filter(|t| *t < 255);
                        let Some(_) = top else {
                            return Err(IIRBeamError::UnsupportedOp {
                                function: fn_name.clone(),
                                op: format!(
                                    "array_get (f64/str via ets): needs 3 scratch registers but \
                                     only {} remain below x255",
                                    255u16 - meta.next_reg as u16
                                ),
                            });
                        };
                        let s_ref = meta.next_reg;
                        let s_idx = meta.next_reg + 1;
                        let s_pos = meta.next_reg + 2;
                        let cur_idx = instr_idx - 1;

                        // BEAM10: the handle is `[Tab | N]`. Retain both
                        // fields until the bounds checks have run.
                        instrs.push(BEAMInstruction::new(OP_GET_LIST, vec![
                            BEAMOperand::x(r_handle),  // Src  = [Tab | N]
                            BEAMOperand::x(s_ref),     // Head = Tab
                            BEAMOperand::x(s_pos),     // Tail = N
                        ]));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(r_idx), BEAMOperand::x(s_idx),
                        ]));

                        let trap_lbl = alloc_synth_label!("array_get bounds checks");
                        let ok_lbl = alloc_synth_label!("array_get bounds checks");
                        instrs.push(BEAMInstruction::new(OP_IS_INTEGER, vec![
                            BEAMOperand::f(trap_lbl), BEAMOperand::x(s_idx),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_IS_GE, vec![
                            BEAMOperand::f(trap_lbl), BEAMOperand::x(s_idx), BEAMOperand::i(0),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_IS_LT, vec![
                            BEAMOperand::f(trap_lbl), BEAMOperand::x(s_idx), BEAMOperand::x(s_pos),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_JUMP, vec![BEAMOperand::f(ok_lbl)]));
                        instrs.push(BEAMInstruction::new(
                            OP_LABEL, vec![BEAMOperand::u(trap_lbl as u64)],
                        ));
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::a(atom_badarg), BEAMOperand::x(0),
                        ]));
                        instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                            BEAMOperand::u(1), BEAMOperand::u(import_error as u64),
                        ]));
                        instrs.push(BEAMInstruction::new(
                            OP_LABEL, vec![BEAMOperand::u(ok_lbl as u64)],
                        ));

                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::i(2), BEAMOperand::x(s_pos), // tuple position 2 = Val
                        ]));

                        save_live_across_imported_call!(cur_idx);
                        for (from, to) in [(s_ref, 0u8), (s_idx, 1u8), (s_pos, 2u8)] {
                            instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                                BEAMOperand::x(from), BEAMOperand::x(to),
                            ]));
                        }
                        if instr.type_hint == "f64" {
                            let idx = literal_pool.intern_f64(0.0);
                            let mut args = literal_operand(idx).to_vec();
                            args.push(BEAMOperand::x(3));
                            instrs.push(BEAMInstruction::new(OP_MOVE, args));
                        } else {
                            instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                                BEAMOperand::a(0), BEAMOperand::x(3), // empty string = []
                            ]));
                        }
                        instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                            BEAMOperand::u(4), BEAMOperand::u(import_ets_lookup_element_default as u64),
                        ]));
                        if rd != 0 {
                            instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                                BEAMOperand::x(0), BEAMOperand::x(rd),
                            ]));
                        }
                        restore_live_across_imported_call!(cur_idx);
                        continue;
                    }
                    let r_ref = operand_reg!(get_src!(instr, 0));
                    let r_idx = operand_reg!(get_src!(instr, 1));
                    let top = meta.next_reg.checked_add(2).filter(|t| *t < 255);
                    let Some(_) = top else {
                        return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: format!(
                                "{}: needs 3 scratch registers but only {} remain below x255",
                                instr.op,
                                255u16 - meta.next_reg as u16
                            ),
                        });
                    };
                    let t_one = meta.next_reg;
                    let s_ref = meta.next_reg + 1;
                    let s_idx = meta.next_reg + 2;
                    let cur_idx = instr_idx - 1;

                    // Stage before the GC-capable `gc_bif2` and raise `live` to
                    // cover the scratch registers — see the store path above.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(r_ref), BEAMOperand::x(s_ref),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(r_idx), BEAMOperand::x(s_idx),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(1), BEAMOperand::x(t_one),
                    ]));
                    let live_staged = (s_idx as u64) + 1;
                    instrs.push(BEAMInstruction::new(OP_GC_BIF2, vec![
                        BEAMOperand::f(0),
                        BEAMOperand::u(live_staged),
                        BEAMOperand::u(import_add as u64),
                        BEAMOperand::x(s_idx),
                        BEAMOperand::x(t_one),
                        BEAMOperand::x(s_idx),
                    ]));

                    save_live_across_imported_call!(cur_idx);
                    for (from, to) in [(s_ref, 0u8), (s_idx, 1u8)] {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(from), BEAMOperand::x(to),
                        ]));
                    }
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(2),
                        BEAMOperand::u(import_atomics_get as u64),
                    ]));
                    if rd != 0 {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0), BEAMOperand::x(rd),
                        ]));
                    }
                    restore_live_across_imported_call!(cur_idx);
                }

                // ── global_load → erlang:get(atom_key) → dest ───────────────────────
                //
                // IIR:  %dest = global_load Str("name")
                // BEAM: move {a,atom("name")} {x,tmp}
                //       gc_bif1 {f,0} {u,live} {a,import_get} {x,tmp} {x,rd}
                "global_load" => {
                    // srcs[0] = Str("name")
                    let global_name = match instr.srcs.first() {
                        Some(Operand::Str(s)) => s.clone(),
                        _ => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "global_load: srcs[0] must be Operand::Str(name)".into(),
                        }),
                    };
                    let rd = match &instr.dest {
                        Some(name) => var_reg!(name),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "global_load must have a dest".into(),
                        }),
                    };
                    let name_atom = atoms.intern(&global_name);
                    let tmp = meta.next_reg;

                    // move {a, atom("name")} {x, tmp}
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(name_atom),
                        BEAMOperand::x(tmp),
                    ]));
                    // gc_bif1 {f,0} {u,live} {u,import_get} {x,tmp} {x,rd}
                    instrs.push(BEAMInstruction::new(OP_GC_BIF1, vec![
                        BEAMOperand::f(0),
                        BEAMOperand::u(meta.next_reg as u64),
                        BEAMOperand::u(import_get as u64), // U-type (OTP 25+)
                        BEAMOperand::x(tmp),
                        BEAMOperand::x(rd),
                    ]));
                    // A global read before any write is 0 on every other
                    // column (zeroed storage on the compiled ones, `Int(0)` in
                    // vm-core). `erlang:get/1` answers the atom `undefined`
                    // there, so turn that one value into 0. No IIR value is
                    // ever the atom `undefined`, so nothing stored is lost.
                    //
                    //     is_eq_exact L_set, rd, undefined   % else jump
                    //     move 0, rd
                    //   L_set:
                    let set = alloc_synth_label!("global_load default");
                    let atom_undefined = atoms.intern("undefined");
                    instrs.push(BEAMInstruction::new(OP_IS_EQ_EXACT, vec![
                        BEAMOperand::f(set), BEAMOperand::x(rd), BEAMOperand::a(atom_undefined),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::i(0), BEAMOperand::x(rd),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_LABEL, vec![BEAMOperand::u(set as u64)]));
                }

                // ── io_out → erlang:display(val) ─────────────────────────────────────
                //
                // `io_out %val` prints any Erlang term to stdout.
                //
                // IIR:  io_out Var("%val")
                // BEAM: gc_bif1 {f,0} {u,live} {a,import_display} {x,rv} {x,dummy}
                //
                // We use the scratch register (meta.next_reg) as dummy_dst because
                // erlang:display/1 returns `true` which we discard.
                "io_out" => {
                    let rx = operand_reg!(get_src!(instr, 0));
                    let dummy = meta.next_reg;

                    instrs.push(BEAMInstruction::new(OP_GC_BIF1, vec![
                        BEAMOperand::f(0),
                        BEAMOperand::u(meta.next_reg as u64),
                        BEAMOperand::u(import_display as u64), // U-type (OTP 25+)
                        BEAMOperand::x(rx),
                        BEAMOperand::x(dummy),
                    ]));
                }

                // ── print_str → io:put_chars/1 ─────────────────────────────
                //
                // Runtime ALGOL strings are validated printable-ASCII Erlang
                // character lists. `put_chars/1` prints the list without the
                // quotes and newline that `erlang:display/1` would add.
                "print_str" => {
                    let source = operand_reg!(get_src!(instr, 0));
                    let cur_idx = instr_idx - 1;
                    save_live_across_imported_call!(cur_idx);
                    if source != 0 {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(source), BEAMOperand::x(0),
                        ]));
                    }
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(1),
                        BEAMOperand::u(import_put_chars as u64),
                    ]));
                    restore_live_across_imported_call!(cur_idx);
                }

                // ── alloc_closure → BEAM cons-cell (LANG35) ──────────────────
                //
                // Encodes a closure as a BEAM cons cell:
                //   [fn_atom | [cap0, cap1, …, capN]]
                //
                // IIR layout:
                //   dest = alloc_closure(Str(fn_name), Var(cap0), …)  : "closure"
                //
                // BEAM emission:
                //   move {a, nil}              {x, r_scratch}      % start with []
                //   put_list {x, capN}   {x, r_scratch}  {x, r_scratch}  % [capN]
                //   put_list {x, cap{N-1}} {x, r_scratch} {x, r_scratch} % …
                //   …
                //   put_list {x, cap0}   {x, r_scratch}  {x, r_scratch}  % [cap0..capN]
                //   put_list {a, fn_atom} {x, r_scratch}  {x, r_dest}    % [fn | caps]
                //
                // Uses exactly one scratch register beyond the SSA variable set.
                "alloc_closure" => {
                    // srcs[0] must be Operand::Str(fn_name); rest are captures.
                    let fn_name_str = match instr.srcs.first() {
                        Some(Operand::Str(s)) => s.clone(),
                        _ => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "alloc_closure: srcs[0] must be Operand::Str(fn_name)".into(),
                        }),
                    };
                    let cap_srcs = &instr.srcs[1..];

                    // DoS guard: check scratch register budget.
                    // alloc_closure needs 1 scratch register (meta.next_reg).
                    // `next_reg` is a u8, so 255 is its maximum: at that point no
                    // further scratch register can be allocated without overflow.
                    if meta.next_reg == 255 {
                        return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: "alloc_closure: too many registers; no scratch available".into(),
                        });
                    }

                    let fn_atom_idx = atoms.intern(&fn_name_str);
                    let r_dest = match &instr.dest {
                        Some(d) => var_reg!(d),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "alloc_closure must have a dest".into(),
                        }),
                    };
                    let r_scratch = meta.next_reg;

                    // Initialise the list to nil ([]).
                    // BEAM atom index 0 is nil in Erlang's internal representation;
                    // `atoms.intern("[]")` gives the atom-table index for the nil atom.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(0), // BEAM nil: index 0 = empty-list [], NOT the atom '[]'
                        BEAMOperand::x(r_scratch),
                    ]));

                    // Prepend captures from right to left so the final list is
                    // [cap0, cap1, …, capN] (same order as the IIR operands).
                    for cap_src in cap_srcs.iter().rev() {
                        let r_cap = operand_reg!(cap_src);
                        instrs.push(BEAMInstruction::new(OP_PUT_LIST, vec![
                            BEAMOperand::x(r_cap),
                            BEAMOperand::x(r_scratch),
                            BEAMOperand::x(r_scratch),
                        ]));
                    }

                    // Prepend the function-name atom to form [fn_atom | caps_list].
                    instrs.push(BEAMInstruction::new(OP_PUT_LIST, vec![
                        BEAMOperand::a(fn_atom_idx),
                        BEAMOperand::x(r_scratch),
                        BEAMOperand::x(r_dest),
                    ]));
                }

                // ── call_closure → BEAM erlang:apply/3 (LANG35) ──────────────
                //
                // Extracts fn_atom and captures from the closure cons cell, builds
                // the user-args list, concatenates caps ++ args via erlang:'++'/2,
                // then dispatches via erlang:apply/3.
                //
                // IIR layout:
                //   dest = call_closure(Var(handle), Var(arg0), …) : "any"
                //
                // BEAM emission (r0..r3 = meta.next_reg + 0..3):
                //   get_list  {x, handle}  {x, r0}  {x, r1}   % r0=fn_atom, r1=caps
                //   move      {a, nil}     {x, r2}             % r2 = nil
                //   put_list  {x, argN}    {x, r2}  {x, r2}   % build args from right
                //   …
                //   move      {x, r1}      {x, 0}              % x0 = caps
                //   move      {x, r2}      {x, 1}              % x1 = args
                //   call_ext  2  {u, import_append}            % x0 = caps ++ args
                //   move      {x, 0}       {x, r3}             % r3 = combined
                //   move      {a, mod_atom} {x, 0}             % x0 = module atom
                //   move      {x, r0}      {x, 1}              % x1 = fn_atom
                //   move      {x, r3}      {x, 2}              % x2 = combined
                //   call_ext  3  {u, import_apply}             % x0 = result
                //   move      {x, 0}       {x, r_dest}         % save result
                //
                // Uses 4 scratch registers (meta.next_reg + 0..3).
                "call_closure" => {
                    // srcs[0] = Var(handle); srcs[1..] = user args
                    let r_handle = operand_reg!(get_src!(instr, 0));
                    // srcs has at least element 0 (the handle); 1.. gives the args
                    // (empty slice when arity == 0, which is fine — caps are all args).
                    let arg_srcs: &[Operand] = &instr.srcs[1..];

                    // Need 4 scratch registers: r0 (fn_atom), r1 (caps), r2 (args), r3 (combined).
                    let scratch_base = meta.next_reg;
                    let (r0, r1, r2, r3) = match (
                        scratch_base.checked_add(0),
                        scratch_base.checked_add(1),
                        scratch_base.checked_add(2),
                        scratch_base.checked_add(3),
                    ) {
                        (Some(a), Some(b), Some(c), Some(d)) if d < 255 => (a, b, c, d),
                        _ => return Err(IIRBeamError::UnsupportedOp {
                            function: fn_name.clone(),
                            op: "call_closure: function uses too many registers; \
                                 need 4 scratch registers beyond SSA set".into(),
                        }),
                    };

                    let r_dest = match &instr.dest {
                        Some(d) => var_reg!(d),
                        None => return Err(IIRBeamError::InvalidOperand {
                            function: fn_name.clone(),
                            detail: "call_closure must have a dest".into(),
                        }),
                    };

                    // Step 1: extract fn_atom (r0) and caps list (r1) from closure.
                    instrs.push(BEAMInstruction::new(OP_GET_LIST, vec![
                        BEAMOperand::x(r_handle),
                        BEAMOperand::x(r0),
                        BEAMOperand::x(r1),
                    ]));

                    // Step 2: build args list in r2, from right to left.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(0), // BEAM nil: index 0 = empty-list [], NOT the atom '[]'
                        BEAMOperand::x(r2),
                    ]));
                    for arg_src in arg_srcs.iter().rev() {
                        let r_arg = operand_reg!(arg_src);
                        instrs.push(BEAMInstruction::new(OP_PUT_LIST, vec![
                            BEAMOperand::x(r_arg),
                            BEAMOperand::x(r2),
                            BEAMOperand::x(r2),
                        ]));
                    }

                    // Step 3: call erlang:'++'/2 to compute caps ++ args.
                    // Move caps (r1) → x0, args (r2) → x1; result lands in x0.
                    // An imported call may clobber an X register outside its
                    // argument prefix. Root r0 in Y before append and reload
                    // that slot for the following apply call.
                    //
                    // This arm emits TWO call_ext instructions (erlang:'++'/2
                    // here, then erlang:apply/3 below). Any SSA variable live
                    // across THIS IIR `call_closure` instruction must be saved
                    // to its Y-register slot before either call clobbers the
                    // X-register bank, and restored only after both calls are
                    // done — one save/restore pair spanning both call_ext
                    // emissions, exactly like the `array_set` (f64/ets) arm's
                    // single pair spanning its `list_to_tuple`+`ets:insert`
                    // pair above. `cur_idx` indexes the single `live_across`
                    // entry computed for this instruction (see the "EVERY op
                    // that emits a call_ext must be listed here" comment at
                    // the `live_across` match, which already lists
                    // `call_closure` — this arm was the one place that never
                    // read it back out).
                    let cur_idx = instr_idx - 1;
                    save_live_across_imported_call!(cur_idx);
                    let fn_slot = meta.transient_call_slot.expect("closure call needs Y slot");
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(r0), BEAMOperand::y(fn_slot),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(r1),
                        BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(r2),
                        BEAMOperand::x(1),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(2),
                        BEAMOperand::u(import_append as u64),
                    ]));
                    // Save combined list from x0 into r3.
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(0),
                        BEAMOperand::x(r3),
                    ]));

                    // Step 4: call erlang:apply/3(Module, FnAtom, Combined).
                    // x0 = module atom, x1 = fn_atom (from r0), x2 = combined (from r3).
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::a(mod_atom),
                        BEAMOperand::x(0),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::y(fn_slot),
                        BEAMOperand::x(1),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                        BEAMOperand::x(r3),
                        BEAMOperand::x(2),
                    ]));
                    instrs.push(BEAMInstruction::new(OP_CALL_EXT, vec![
                        BEAMOperand::u(3),
                        BEAMOperand::u(import_apply as u64),
                    ]));

                    // Move result from x0 into dest register — BEFORE restoring
                    // saved live variables, mirroring the `alloc_array` arm's
                    // ordering: `restore_live_across_imported_call!` moves
                    // Y-slots back into their original X registers, which
                    // could include x0 itself, so the call result must be
                    // captured into `r_dest` first.
                    if r_dest != 0 {
                        instrs.push(BEAMInstruction::new(OP_MOVE, vec![
                            BEAMOperand::x(0),
                            BEAMOperand::x(r_dest),
                        ]));
                    }
                    restore_live_across_imported_call!(cur_idx);
                }

                // ── Unsupported ops ──────────────────────────────────────────
                //
                // These are caught by validate_for_beam but listed here for
                // exhaustiveness.  If validation was skipped somehow, we
                // return an error rather than silently ignoring them.
                other => {
                    return Err(IIRBeamError::UnsupportedOp {
                        function: fn_name.clone(),
                        op: other.to_string(),
                    });
                }
            }
        }
    }

    // ── Step 6: INT_CODE_END ───────────────────────────────────────────────
    //
    // Every BEAM code section must end with `int_code_end`.  The BEAM loader
    // uses this sentinel to know where the instruction stream stops.
    // LANG83 PR6a: the float writer, after the last user function.
    if let Some(b) = &f64_beam {
        lang83_f64::emit(b, mod_atom, &mut label_counter, &mut instrs).map_err(|op| {
            IIRBeamError::UnsupportedOp { function: "__iir_f64_shortest".into(), op }
        })?;
        // Exported like every function this backend emits: `ir-to-beam`
        // writes the Code chunk's function count as `exports.len()`, and the
        // loader rejects a module with more `func_info`s than that count.
        for h in b.helpers() {
            exports.push(BEAMExport { function_atom_index: h.atom, arity: h.arity, label: h.entry_label });
        }
    }

    // LANG83 A3: the host byte helpers.
    if let Some(b) = &host_beam {
        lang83_host::emit(b, mod_atom, &mut label_counter, &mut instrs).map_err(|op| {
            IIRBeamError::UnsupportedOp { function: "__iir_host".into(), op }
        })?;
        for h in b.helpers() {
            exports.push(BEAMExport { function_atom_index: h.atom, arity: h.arity, label: h.entry_label });
        }
    }

    instrs.push(BEAMInstruction::new(OP_INT_CODE_END, vec![]));

    // ── Step 7: assemble the BEAMModule ───────────────────────────────────

    // label_count = highest label used + 1 (the BEAM loader uses this to
    // pre-allocate its internal label table).
    let label_count = label_counter + 1;

    Ok(BEAMModule {
        name: config.module_name.clone(),
        atoms: atoms.all().to_vec(),
        instructions: instrs,
        imports: imports.imports,
        exports,
        locals: vec![],
        label_count,
        // OTP 25+ C-loader rejects modules whose max_opcode is lower than the
        // runtime's minimum threshold (first opcode introduced in OTP 25 ≈ 169).
        // erlc 28.4.1 emits 177 (bs_create_bin) for all modules regardless of
        // which opcodes are actually used — we match that behaviour.
        max_opcode: 177,
        instruction_set_version: 0,
        extra_chunks: vec![],
        literals: literal_pool.all().to_vec(),
    })
}

// ===========================================================================
// Unit tests (in-module)
// ===========================================================================

// ===========================================================================
// LANG83 PR6a / PR7b — the shortest round-trip digits
// ===========================================================================
//
// A module that uses `f64_digits` / `f64_exp10` gets extra functions. They are
// exported, like every function this backend emits, because the Code chunk's
// function count is the export count.
//
// OTP 25+'s `erlang:float_to_list(F, [short])` prints the SHORTEST decimal
// that reads back as `F` (Ryu, round-half-even ties; CI runs OTP 27). The
// shared parse reads that string's digits `D` and decimal exponent `E` back
// out, because Erlang's own layout (`1.0e16`, `0.1`, `1.0e-5`) is not the
// digits alone:
//
// ```erlang
// '__iir_f64_shortest'(F) ->
//     L0 = float_to_list(F, [short]),                 % "-1.5e-7", "100.0", "-0.0"
//     {Neg, L} = case L0 of [$- | T] -> {1, T}; _ -> {0, L0} end,
//     [M | R1] = string:split(L, "e"),
//     Exp = case R1 of [] -> 0; [X] -> list_to_integer(X) end,
//     [I | R2] = string:split(M, "."),
//     ILen = length(I),
//     All = case R2 of [] -> I; [Fr] -> I ++ Fr end,
//     D1 = string:trim(All, leading, "0"),
//     LZ = length(All) - length(D1),
//     D = string:trim(D1, trailing, "0"),             % the digits ([] for ±0.0)
//     E = ILen - 1 - LZ + Exp,                        % exponent of hd(D)
//     [Neg, E | D].
// '__iir_f64_digits'(X) -> case '__iir_f64_shortest'(X) of [_, _ | []] -> 0;
//                                                          [_, _ | D]  -> list_to_integer(D) end.
// '__iir_f64_exp10'(X)  -> case '__iir_f64_shortest'(X) of [_, _ | []] -> 0;
//                                                          [_, E | _]  -> E end.
// ```
//
// BEAM has no `inf` or `nan` float: the emulator raises `badarith` before one
// can exist, so there are no arms for them. `-0.0` is a distinct float since
// OTP 27 and `float_to_list` keeps its `-`. `f64_class` needs no helper (two
// compares inline).
//
// Registers: every value that must survive an imported call lives in a Y
// slot. The frame is `allocate`d and every slot is initialised to nil before
// the first call, so a GC never scans garbage (BEAM07). Every test and BIF
// reads X registers only. Each `gc_bif` names a Live count that covers
// exactly the X registers still needed. The unit tests execute these
// functions on an opcode-and-BIF model (`lang83_pr6a.rs`).
//
// History: PR6a wrote the parse inside the float writer
// `'__iir_write_f64'(F, Js)`, which then laid `D` out in Python's or
// JavaScript's style through `io:put_chars/1` for `write_f64_py` /
// `write_f64_js`. PR7b split it at the digits; LANG83 PR7e removed the
// writer, because a backend may not carry a language's layout. A compiler
// lays a float out itself, in its own module.
mod lang83_f64 {
    use super::*;

    /// One synthetic function: its name atom, arity and two preamble labels.
    pub(super) struct Helper {
        pub atom: u32,
        pub arity: u32,
        pub fi_label: u32,
        pub entry_label: u32,
    }

    /// The names a module function may not take (LANG83 PR7b).
    pub(super) const HELPER_NAMES: &[&str] = &["__iir_f64_shortest", "__iir_f64_digits", "__iir_f64_exp10"];

    /// The interned atoms, imports and literals the helpers use, and their
    /// preamble labels. Built only for a module that asks for a float's
    /// digits, so no other module's tables change. The shared parse
    /// '__iir_f64_shortest'/1 is always present; each query only when the
    /// module uses it.
    pub(super) struct F64Beam {
        pub shortest: Helper,
        pub digits: Option<Helper>,
        pub exp10: Option<Helper>,
        pub atom_leading: u32,
        pub atom_trailing: u32,
        pub imp_float_to_list: u32,
        pub imp_split: u32,
        pub imp_list_to_integer: u32,
        pub imp_append: u32,
        pub imp_length: u32,
        pub imp_sub: u32,
        pub imp_add: u32,
        pub imp_trim: u32,
        /// Literal-table indices, keyed by the literal's text (`"[short]"`
        /// for the option list, otherwise the character list itself).
        pub lits: HashMap<&'static str, u32>,
    }

    impl F64Beam {
        /// Every function emitted, in emission order.
        pub(super) fn helpers(&self) -> impl Iterator<Item = &Helper> {
            std::iter::once(&self.shortest).chain(self.digits.iter()).chain(self.exp10.iter())
        }
    }

    /// The character-list literals the parse splits on or trims.
    pub(super) const TEXT_LITERALS: &[&str] = &["e", ".", "0"];

    /// ETF (`131`-prefixed) encoding of the character list `s`
    /// (`STRING_EXT`: tag 107, u16 length, the bytes).
    pub(super) fn etf_string(s: &str) -> Vec<u8> {
        let mut out = vec![131, 107];
        out.extend_from_slice(&(s.len() as u16).to_be_bytes());
        out.extend_from_slice(s.as_bytes());
        out
    }

    /// ETF of `[short]`: `LIST_EXT` of one `SMALL_ATOM_UTF8_EXT`, then nil.
    pub(super) fn etf_short_option() -> Vec<u8> {
        let mut out = vec![131, 108, 0, 0, 0, 1, 119, 5];
        out.extend_from_slice(b"short");
        out.push(106);
        out
    }

    /// Y slots of `'__iir_f64_shortest'/1`.
    const NEG: u8 = 0;
    /// The sign-stripped string.
    const SCRATCH: u8 = 1;
    const EXP: u8 = 2;
    const MANT: u8 = 3;
    const ILEN: u8 = 4;
    const ALL: u8 = 5;
    const DIGITS: u8 = 6;
    const E: u8 = 7;
    /// Frame size.
    pub(super) const N_Y: u8 = 8;

    struct Asm<'a> {
        out: &'a mut Vec<BEAMInstruction>,
        labels: &'a mut u32,
        b: &'a F64Beam,
    }

    impl Asm<'_> {
        fn ins(&mut self, op: u8, operands: Vec<BEAMOperand>) {
            self.out.push(BEAMInstruction::new(op, operands));
        }
        fn label(&mut self) -> Result<u32, String> {
            *self.labels = self.labels.checked_add(1).ok_or("label counter overflow")?;
            Ok(*self.labels)
        }
        fn bind(&mut self, l: u32) {
            self.ins(OP_LABEL, vec![BEAMOperand::u(u64::from(l))]);
        }
        fn mv(&mut self, src: BEAMOperand, dst: BEAMOperand) {
            self.ins(OP_MOVE, vec![src, dst]);
        }
        fn lit(&mut self, text: &'static str, dst: BEAMOperand) {
            let mut ops = literal_operand(self.b.lits[text]).to_vec();
            ops.push(dst);
            self.ins(OP_MOVE, ops);
        }
        fn call_ext(&mut self, arity: u64, import: u32) {
            self.ins(OP_CALL_EXT, vec![BEAMOperand::u(arity), BEAMOperand::u(u64::from(import))]);
        }
        fn jump(&mut self, l: u32) {
            self.ins(OP_JUMP, vec![BEAMOperand::f(l)]);
        }
        /// `test Fail, A, B` — falls through when the test holds.
        fn test(&mut self, op: u8, fail: u32, a: BEAMOperand, b: BEAMOperand) {
            self.ins(op, vec![BEAMOperand::f(fail), a, b]);
        }
        fn bif1(&mut self, live: u64, import: u32, arg: BEAMOperand, dst: BEAMOperand) {
            self.ins(OP_GC_BIF1, vec![BEAMOperand::f(0), BEAMOperand::u(live), BEAMOperand::u(u64::from(import)), arg, dst]);
        }
        fn bif2(&mut self, live: u64, import: u32, a: BEAMOperand, b: BEAMOperand, dst: BEAMOperand) {
            self.ins(
                OP_GC_BIF2,
                vec![BEAMOperand::f(0), BEAMOperand::u(live), BEAMOperand::u(u64::from(import)), a, b, dst],
            );
        }
    }

    fn int(n: i64) -> BEAMOperand {
        BEAMOperand::i(n as u64)
    }

    /// Append every helper `b` names to `out`: the shared parse, then the
    /// two digit queries when present. `labels` is the
    /// module's label counter (the helpers' internal labels come from it).
    pub(super) fn emit(
        b: &F64Beam,
        mod_atom: u32,
        labels: &mut u32,
        out: &mut Vec<BEAMInstruction>,
    ) -> Result<(), String> {
        emit_shortest(b, mod_atom, labels, out)?;
        for (h, digits) in [(&b.digits, true), (&b.exp10, false)] {
            if let Some(h) = h {
                emit_query(b, h, digits, mod_atom, labels, out)?;
            }
        }
        Ok(())
    }

    /// `func_info` and the entry label of `h`.
    fn preamble(a: &mut Asm, h: &Helper, mod_atom: u32) {
        a.bind(h.fi_label);
        a.ins(OP_FUNC_INFO, vec![BEAMOperand::a(mod_atom), BEAMOperand::a(h.atom), BEAMOperand::u(u64::from(h.arity))]);
        a.bind(h.entry_label);
    }

    /// `'__iir_f64_shortest'(F) -> [Neg, E | D]` (LANG83 PR7b): the PR6a
    /// writer's digit parse, moved here so the two digit queries share it. `Neg` is 1 when `float_to_list` printed a
    /// `-`, `D` the shortest digits as a character list (`[]` for ±0.0) and
    /// `E` the exponent of `hd(D)`. The result is two cons cells, built after
    /// a `test_heap 4, 0` (every value is in a Y slot by then).
    fn emit_shortest(b: &F64Beam, mod_atom: u32, labels: &mut u32, out: &mut Vec<BEAMInstruction>) -> Result<(), String> {
        let (x, y) = (BEAMOperand::x, BEAMOperand::y);
        let mut a = Asm { out, labels, b };
        preamble(&mut a, &b.shortest, mod_atom);
        a.ins(OP_ALLOCATE, vec![BEAMOperand::u(u64::from(N_Y)), BEAMOperand::u(1)]);
        for slot in 0..N_Y {
            a.mv(BEAMOperand::a(0), y(slot));
        }

        // L0 = float_to_list(F, [short]); peel a leading '-'.
        a.lit("[short]", x(1));
        a.call_ext(2, b.imp_float_to_list);
        let (no_sign, signed) = (a.label()?, a.label()?);
        a.ins(OP_GET_LIST, vec![x(0), x(1), x(2)]);
        a.test(OP_IS_EQ_EXACT, no_sign, x(1), int(i64::from(b'-')));
        a.mv(int(1), y(NEG));
        a.mv(x(2), y(SCRATCH));
        a.jump(signed);
        a.bind(no_sign);
        a.mv(int(0), y(NEG));
        a.mv(x(0), y(SCRATCH));
        a.bind(signed);

        // [M | R1] = string:split(L, "e"); Exp = 0 or list_to_integer(X).
        a.mv(y(SCRATCH), x(0));
        a.lit("e", x(1));
        a.call_ext(2, b.imp_split);
        a.ins(OP_GET_LIST, vec![x(0), x(1), x(2)]);
        a.mv(x(1), y(MANT));
        let (has_exp, exp_done) = (a.label()?, a.label()?);
        a.ins(OP_IS_NIL, vec![BEAMOperand::f(has_exp), x(2)]);
        a.mv(int(0), y(EXP));
        a.jump(exp_done);
        a.bind(has_exp);
        a.ins(OP_GET_LIST, vec![x(2), x(0), x(3)]);
        a.call_ext(1, b.imp_list_to_integer);
        a.mv(x(0), y(EXP));
        a.bind(exp_done);

        // [I | R2] = string:split(M, "."); ILen = length(I); All = I ++ Fr.
        a.mv(y(MANT), x(0));
        a.lit(".", x(1));
        a.call_ext(2, b.imp_split);
        a.ins(OP_GET_LIST, vec![x(0), x(1), x(2)]);
        a.bif1(3, b.imp_length, x(1), x(3));
        a.mv(x(3), y(ILEN));
        let (has_frac, all_done) = (a.label()?, a.label()?);
        a.ins(OP_IS_NIL, vec![BEAMOperand::f(has_frac), x(2)]);
        a.mv(x(1), y(ALL));
        a.jump(all_done);
        a.bind(has_frac);
        a.ins(OP_GET_LIST, vec![x(2), x(3), x(4)]);
        a.mv(x(1), x(0));
        a.mv(x(3), x(1));
        a.call_ext(2, b.imp_append);
        a.mv(x(0), y(ALL));
        a.bind(all_done);

        // D1 = trim(All, leading, "0"); LZ = length(All) - length(D1).
        a.mv(y(ALL), x(0));
        a.mv(BEAMOperand::a(b.atom_leading), x(1));
        a.lit("0", x(2));
        a.call_ext(3, b.imp_trim);
        a.mv(x(0), y(DIGITS));
        a.mv(y(ALL), x(1));
        a.bif1(2, b.imp_length, x(1), x(2));
        a.bif1(3, b.imp_length, x(0), x(3));
        a.bif2(4, b.imp_sub, x(2), x(3), x(4));
        // E = ILen - 1 - LZ + Exp
        a.mv(x(4), x(0));
        a.mv(y(ILEN), x(1));
        a.mv(int(1), x(2));
        a.bif2(3, b.imp_sub, x(1), x(2), x(1));
        a.bif2(2, b.imp_sub, x(1), x(0), x(1));
        a.mv(y(EXP), x(0));
        a.bif2(2, b.imp_add, x(1), x(0), x(1));
        a.mv(x(1), y(E));
        // D = trim(D1, trailing, "0").
        a.mv(y(DIGITS), x(0));
        a.mv(BEAMOperand::a(b.atom_trailing), x(1));
        a.lit("0", x(2));
        a.call_ext(3, b.imp_trim);
        a.mv(x(0), y(DIGITS));

        // [Neg, E | D]
        a.ins(OP_TEST_HEAP, vec![BEAMOperand::u(4), BEAMOperand::u(0)]);
        a.mv(y(E), x(1));
        a.mv(y(DIGITS), x(2));
        a.ins(OP_PUT_LIST, vec![x(1), x(2), x(0)]);
        a.mv(y(NEG), x(1));
        a.ins(OP_PUT_LIST, vec![x(1), x(0), x(0)]);
        a.ins(OP_DEALLOCATE, vec![BEAMOperand::u(u64::from(N_Y))]);
        a.ins(OP_RETURN, vec![]);
        Ok(())
    }

    /// `'__iir_f64_digits'(X)` / `'__iir_f64_exp10'(X)` (LANG83 PR7b): call
    /// the shared parse; `0` when it found no digits (±0.0 — BEAM has no
    /// infinities or NaN), otherwise `list_to_integer(D)` or `E`.
    fn emit_query(
        b: &F64Beam,
        h: &Helper,
        digits: bool,
        mod_atom: u32,
        labels: &mut u32,
        out: &mut Vec<BEAMInstruction>,
    ) -> Result<(), String> {
        let x = BEAMOperand::x;
        let mut a = Asm { out, labels, b };
        preamble(&mut a, h, mod_atom);
        // A zero-slot frame: it saves the continuation pointer for the call.
        a.ins(OP_ALLOCATE, vec![BEAMOperand::u(0), BEAMOperand::u(1)]);
        a.ins(OP_CALL, vec![BEAMOperand::u(1), BEAMOperand::f(b.shortest.entry_label)]);
        a.ins(OP_GET_LIST, vec![x(0), x(1), x(2)]);
        a.ins(OP_GET_LIST, vec![x(2), x(3), x(4)]);
        let has_digits = a.label()?;
        a.ins(OP_IS_NIL, vec![BEAMOperand::f(has_digits), x(4)]);
        a.mv(int(0), x(0));
        a.ins(OP_DEALLOCATE, vec![BEAMOperand::u(0)]);
        a.ins(OP_RETURN, vec![]);
        a.bind(has_digits);
        if digits {
            a.mv(x(4), x(0));
            a.call_ext(1, b.imp_list_to_integer);
        } else {
            a.mv(x(3), x(0));
        }
        a.ins(OP_DEALLOCATE, vec![BEAMOperand::u(0)]);
        a.ins(OP_RETURN, vec![]);
        Ok(())
    }
}

/// LANG83 A3 — the two synthetic functions behind the host byte ops.
///
/// ```erlang
/// '__iir_host_read_byte'(End) ->
///     case get('$iir_host_input_ended') of
///         true -> End;                              % end of input is sticky
///         _ ->
///             io:setopts([{encoding, latin1}]),     % bytes, never UTF-8
///             case io:get_chars('', 1) of
///                 eof -> put('$iir_host_input_ended', true), End;
///                 [Byte] -> Byte;
///                 _ -> error('host: ReadFailed')
///             end
///     end.
///
/// '__iir_host_write_byte'(V) when is_integer(V), V >= 0, 255 >= V ->
///     io:setopts([{encoding, latin1}]), io:put_chars([V]), ok;
/// '__iir_host_write_byte'(V) -> error('Trap.Overflow' | 'Trap.Type').
/// ```
mod lang83_host {
    use super::lang83_f64::Helper;
    use super::*;

    /// The names a module function may not take: read, then write.
    pub(super) const HELPER_NAMES: &[&str] = &["__iir_host_read_byte", "__iir_host_write_byte"];

    pub(super) struct HostBeam {
        pub read: Option<Helper>,
        pub write: Option<Helper>,
        pub lit_latin1: u32,
        pub imp_setopts: u32,
        pub imp_get_chars: u32,
        pub imp_put_chars: u32,
        pub imp_hd: u32,
        pub imp_put: u32,
        pub imp_get: u32,
        pub imp_error: u32,
        pub atom_empty: u32,
        pub atom_eof: u32,
        pub atom_true: u32,
        pub atom_ok: u32,
        pub atom_ended_key: u32,
        pub atom_read_failed: u32,
        pub atom_overflow: u32,
        pub atom_type: u32,
    }

    impl HostBeam {
        pub(super) fn helpers(&self) -> impl Iterator<Item = &Helper> {
            self.read.iter().chain(self.write.iter())
        }
    }

    /// ETF of `[{encoding, latin1}]`.
    pub(super) fn etf_latin1_options() -> Vec<u8> {
        let mut out = vec![131, 108, 0, 0, 0, 1, 104, 2];
        for atom in ["encoding", "latin1"] {
            out.extend_from_slice(&[119, atom.len() as u8]);
            out.extend_from_slice(atom.as_bytes());
        }
        out.push(106);
        out
    }

    pub(super) fn emit(
        b: &HostBeam,
        mod_atom: u32,
        labels: &mut u32,
        out: &mut Vec<BEAMInstruction>,
    ) -> Result<(), String> {
        let (x, y, atom) = (BEAMOperand::x, BEAMOperand::y, BEAMOperand::a);
        let mut label = || -> Result<u32, String> {
            *labels = labels.checked_add(1).ok_or("label counter overflow")?;
            Ok(*labels)
        };
        let mut ins = |op: u8, operands: Vec<BEAMOperand>| out.push(BEAMInstruction::new(op, operands));
        let u = |n: u32| BEAMOperand::u(u64::from(n));
        let call_ext = |arity: u32, import: u32| vec![u(arity), u(import)];
        let set_latin1 = || {
            let mut operands = literal_operand(b.lit_latin1).to_vec();
            operands.push(x(0));
            operands
        };

        if let Some(h) = &b.read {
            let (have_byte, at_end, failed) = (label()?, label()?, label()?);
            let read = label()?;
            ins(OP_LABEL, vec![u(h.fi_label)]);
            ins(OP_FUNC_INFO, vec![atom(mod_atom), atom(h.atom), u(h.arity)]);
            ins(OP_LABEL, vec![u(h.entry_label)]);
            ins(OP_ALLOCATE, vec![u(1), u(1)]);
            ins(OP_MOVE, vec![x(0), y(0)]);
            ins(OP_MOVE, vec![atom(b.atom_ended_key), x(0)]);
            ins(OP_CALL_EXT, call_ext(1, b.imp_get));
            // A test falls through when it holds, else jumps.
            ins(OP_IS_EQ_EXACT, vec![BEAMOperand::f(read), x(0), atom(b.atom_true)]);
            ins(OP_JUMP, vec![BEAMOperand::f(at_end)]);
            ins(OP_LABEL, vec![u(read)]);
            ins(OP_MOVE, set_latin1());
            ins(OP_CALL_EXT, call_ext(1, b.imp_setopts));
            ins(OP_MOVE, vec![atom(b.atom_empty), x(0)]);
            ins(OP_MOVE, vec![BEAMOperand::i(1), x(1)]);
            ins(OP_CALL_EXT, call_ext(2, b.imp_get_chars));
            ins(OP_IS_EQ_EXACT, vec![BEAMOperand::f(have_byte), x(0), atom(b.atom_eof)]);
            ins(OP_MOVE, vec![atom(b.atom_ended_key), x(0)]);
            ins(OP_MOVE, vec![atom(b.atom_true), x(1)]);
            ins(OP_CALL_EXT, call_ext(2, b.imp_put));
            ins(OP_JUMP, vec![BEAMOperand::f(at_end)]);
            ins(OP_LABEL, vec![u(have_byte)]);
            ins(OP_IS_NONEMPTY_LIST, vec![BEAMOperand::f(failed), x(0)]);
            ins(OP_GC_BIF1, vec![BEAMOperand::f(0), u(1), u(b.imp_hd), x(0), x(0)]);
            ins(OP_DEALLOCATE, vec![u(1)]);
            ins(OP_RETURN, vec![]);
            ins(OP_LABEL, vec![u(at_end)]);
            ins(OP_MOVE, vec![y(0), x(0)]);
            ins(OP_DEALLOCATE, vec![u(1)]);
            ins(OP_RETURN, vec![]);
            ins(OP_LABEL, vec![u(failed)]);
            ins(OP_MOVE, vec![atom(b.atom_read_failed), x(0)]);
            ins(OP_CALL_EXT, call_ext(1, b.imp_error));
        }

        if let Some(h) = &b.write {
            let (not_integer, out_of_range) = (label()?, label()?);
            ins(OP_LABEL, vec![u(h.fi_label)]);
            ins(OP_FUNC_INFO, vec![atom(mod_atom), atom(h.atom), u(h.arity)]);
            ins(OP_LABEL, vec![u(h.entry_label)]);
            ins(OP_ALLOCATE, vec![u(1), u(1)]);
            ins(OP_MOVE, vec![x(0), y(0)]);
            ins(OP_IS_INTEGER, vec![BEAMOperand::f(not_integer), x(0)]);
            ins(OP_IS_GE, vec![BEAMOperand::f(out_of_range), x(0), BEAMOperand::i(0)]);
            ins(OP_IS_GE, vec![BEAMOperand::f(out_of_range), BEAMOperand::i(255), x(0)]);
            ins(OP_MOVE, set_latin1());
            ins(OP_CALL_EXT, call_ext(1, b.imp_setopts));
            ins(OP_TEST_HEAP, vec![u(2), u(0)]);
            ins(OP_PUT_LIST, vec![y(0), atom(0), x(0)]);
            ins(OP_CALL_EXT, call_ext(1, b.imp_put_chars));
            ins(OP_MOVE, vec![atom(b.atom_ok), x(0)]);
            ins(OP_DEALLOCATE, vec![u(1)]);
            ins(OP_RETURN, vec![]);
            for (at, kind) in [(not_integer, b.atom_type), (out_of_range, b.atom_overflow)] {
                ins(OP_LABEL, vec![u(at)]);
                ins(OP_MOVE, vec![atom(kind), x(0)]);
                ins(OP_CALL_EXT, call_ext(1, b.imp_error));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use interpreter_ir::{IIRFunction, IIRInstr, IIRModule};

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

    fn default_cfg() -> IIRBeamConfig {
        IIRBeamConfig::new("testmod")
    }

    #[test]
    fn module_name_set_in_atoms() {
        let m = single_fn(vec![IIRInstr::new("ret_void", None, vec![], "void")]);
        let beam = lower_iir_to_beam(&m, &default_cfg()).unwrap();
        assert_eq!(beam.atoms[0], "testmod");
    }

    #[test]
    fn exports_entry() {
        let m = single_fn(vec![IIRInstr::new("ret_void", None, vec![], "void")]);
        let beam = lower_iir_to_beam(&m, &default_cfg()).unwrap();
        assert_eq!(beam.exports.len(), 1);
        assert_eq!(beam.exports[0].arity, 0);
    }

    #[test]
    fn last_instr_is_int_code_end() {
        let m = single_fn(vec![IIRInstr::new("ret_void", None, vec![], "void")]);
        let beam = lower_iir_to_beam(&m, &default_cfg()).unwrap();
        assert_eq!(beam.instructions.last().unwrap().opcode, OP_INT_CODE_END);
    }

    #[test]
    fn preamble_is_label_funcinfo_label() {
        let m = single_fn(vec![IIRInstr::new("ret_void", None, vec![], "void")]);
        let beam = lower_iir_to_beam(&m, &default_cfg()).unwrap();
        assert_eq!(beam.instructions[0].opcode, OP_LABEL);
        assert_eq!(beam.instructions[1].opcode, OP_FUNC_INFO);
        assert_eq!(beam.instructions[2].opcode, OP_LABEL);
    }

    /// Cross-backend probe: `mov dest = src` must lower to a single
    /// BEAM `move {x,src_reg}, {x,dest_reg}` instruction.  Without this
    /// fix the codegen panicked on any frontend that emitted `mov`
    /// (Dartmouth BASIC, Oct).
    #[test]
    fn mov_lowers_to_beam_move_between_registers() {
        // const a = 42;  mov b = a;  ret b
        let m = IIRModule {
            name: "mov_test".into(),
            functions: vec![IIRFunction::new(
                "main",
                vec![],
                "i64",
                vec![
                    IIRInstr::new("const", Some("a".into()),
                                  vec![Operand::Int(42)], "i64"),
                    IIRInstr::new("mov", Some("b".into()),
                                  vec![Operand::Var("a".into())], "i64"),
                    IIRInstr::new("ret", None,
                                  vec![Operand::Var("b".into())], "i64"),
                ],
            )],
            entry_point: Some("main".into()),
            language: "test".into(),
            exports: vec![],
            imports: vec![],
            release: None,
            str_max_bytes: None,
        };
        let beam = lower_iir_to_beam(&m, &default_cfg())
            .expect("module with `mov` must lower without errors");

        // Count `move` instructions.  We expect at least two:
        // 1. `const 42 → a`   lowers to `move {i,42}, {x,a_reg}`
        // 2. `mov b = a`      lowers to `move {x,a_reg}, {x,b_reg}`
        //
        // Before this fix, codegen panicked with
        //   `IIRBeamCodeGenerator::generate called on invalid IIRModule:
        //    function "main": unsupported op "mov"`
        // so just reaching the assertion is half the proof.
        let move_count = beam.instructions.iter()
            .filter(|i| i.opcode == OP_MOVE)
            .count();
        assert!(move_count >= 2,
                "expected ≥ 2 move instructions (one per `const`/`mov`); got {move_count}");
    }
}
