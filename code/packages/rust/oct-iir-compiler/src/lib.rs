//! # `oct-iir-compiler` — Oct source → `IIRModule` (OCT02 phase 3).
//!
//! Bridges parsed and type-checked Oct programs into the LANG VM AOT
//! chain by emitting [`interpreter_ir::IIRModule`].  Sits between
//! [`coding_adventures_oct_parser`] + [`oct_type_checker`] and the
//! shared backend that powers Twig, Nib, Brainfuck, and Dartmouth BASIC.
//!
//! ```text
//! Oct source
//!     │
//!     ▼ oct-lexer + oct-parser            (OCT02 phase 1)
//! GrammarASTNode
//!     │
//!     ▼ oct-type-checker                  (OCT02 phase 2)
//! verified AST
//!     │
//!     ▼ oct-iir-compiler                  ← THIS CRATE (phase 3)
//! IIRModule
//!     │
//!     ▼ lang-aot                          (phase 4)
//! native executable
//! ```
//!
//! ## V1 scope
//!
//! What lowers (matches the Oct grammar):
//!
//! - Integer / bool / hex / binary literals.
//! - Arithmetic `+` `-`, bitwise `&` `|` `^`, comparisons (`==` `!=` `<` `>` `<=` `>=`),
//!   logical `&&` `||`, unary `!` `~`.
//! - `if expr block [else block]`, `while expr block`, `loop block`, `break`.
//! - User-defined `fn`s with parameters and return values.
//! - Recursion (uses the cross-function `call` reloc landed in LANG43).
//! - Local variables and `static` decls (lowered to `mov`/load-store).
//!
//! What doesn't (each fails with a clean `OctError` variant):
//!
//! - **8008 intrinsics** (`in`, `adc`, `sbb`, `rlc`, `rrc`, `ral`, `rar`,
//!   `carry`, `parity`) under the default [`OctProfile::Host`] profile →
//!   `OctError::Unsupported8008Intrinsic`.  The LANG VM has no port-I/O
//!   abstraction.  (`out` is the one exception: on the host it prints.)
//!   Select [`OctProfile::Ingot8`] to lower *every* intrinsic to a
//!   `call_builtin` (see below).
//! - **Strings** → `OctError::StringsNotYetSupported`.  The Oct grammar
//!   has no string literals today, but if a future revision adds them
//!   we'll reject them until LANG77 lands.
//!
//! ## Profiles (ING07 I8-07)
//!
//! The same Oct source can be lowered for two different machines, and the
//! choice is an explicit argument, never something sniffed from the source:
//!
//! | Profile | `out(p, v)` | other intrinsics | recursion / depth |
//! |---------|-------------|------------------|-------------------|
//! | [`OctProfile::Host`] (default) | `call_builtin "print_i64"` (port ignored) | `Unsupported8008Intrinsic` | allowed |
//! | [`OctProfile::Ingot8`] | `call_builtin "ingot8_out_<p>"` | `call_builtin` with an `ingot8_*` name | refused (F17) |
//!
//! ### The Ingot-8 builtin names
//!
//! A `call_builtin` instruction keeps its builtin name in `srcs[0]` as an
//! `Operand::Var`, followed by the runtime arguments (each an `Operand::Var`
//! naming a register).  IIR *can* carry an `Operand::Int` immediate, but the
//! existing backends resolve every builtin argument through the register
//! file, so a port number smuggled in as an immediate would be the one
//! argument that is not a register.  The cleanest encoding is therefore to
//! put the **port in the builtin's name**: a port is a hardware pin
//! selector, not a runtime value, and the opcode it becomes (`IN p`,
//! `OUT p`) bakes the port into the instruction bytes in exactly the same
//! way.  The backend slice matches on the name and reads the port from it.
//!
//! | Oct | builtin name | register args | `dest` |
//! |-----|--------------|---------------|--------|
//! | `in(P)`, `P` in 0..=7 | `ingot8_in_<P>` | none | the byte read |
//! | `out(P, v)`, `P` in {17, 21} | `ingot8_out_<P>` | `v` | none |
//! | `adc(a, b)` | `ingot8_adc` | `a`, `b` | sum + carry-in |
//! | `sbb(a, b)` | `ingot8_sbb` | `a`, `b` | difference - borrow |
//! | `rlc(a)` / `rrc(a)` | `ingot8_rlc` / `ingot8_rrc` | `a` | rotated byte |
//! | `ral(a)` / `rar(a)` | `ingot8_ral` / `ingot8_rar` | `a` | rotated byte |
//! | `carry()` | `ingot8_carry` | none | carry flag as 0/1 |
//! | `parity(a)` | `ingot8_parity` | `a` | parity flag of `a` as 0/1 |
//!
//! `out` has no result, so its `call_builtin` has `dest = None`; the usual
//! discarded `const 0` slot is still returned to the expression context,
//! exactly as the host path does.
//!
//! ### Refusals under [`OctProfile::Ingot8`]
//!
//! Every one is a typed [`OctError`], never a panic.  Where the AST carries a
//! position the error carries its 1-based `line`.
//!
//! - `in`/`out` whose port is not an integer literal
//!   (`NonConstantPort`), an `in` port outside 0..=7 (`InPortOutOfRange`),
//!   an `out` port outside {17, 21} (`OutPortNotEncodable`; ING07 F4 and
//!   decision Q1: only those two `OUT` encodings are reachable).
//! - direct or mutual recursion (`RecursiveCall`; F17), including recursion
//!   that passes through `main` via a top-level `static` initialiser (those
//!   run at the top of `main`, so their calls are `main`'s calls).  The host
//!   profile keeps allowing recursion.
//! - call nesting over the hardware stack (`CallDepthExceeded`; F17).  The
//!   8-level stack holds the current PC in one slot, leaving
//!   [`MAX_CALL_DEPTH`] = 7 for nested `CAL`s, and the `_start` stub's
//!   `CAL main` is the first of them.  So `main` may have a chain of at most
//!   **6** further nested calls (`main -> f1 -> ... -> f6` is legal,
//!   `-> f7` is refused), exactly as `intel-8008-ir-validator` counts it.  A
//!   function not reachable from `main` is a root of its own and may nest 7.
//! - a `static` declared inside a function body (`BodyStaticUnsupported`;
//!   the host lowering silently drops it, which would hide any bad port in
//!   its initialiser).
//! - `out(..)` used as a value (`OutUsedAsValue`), a void-valued intrinsic
//!   operand (`VoidOperand`), and an integer literal that does not fit in
//!   `i64` (`LiteralOutOfRange`).  The type checker does not look at
//!   intrinsic operands, so these are checked here.  (Passing a `bool` where
//!   a `u8` is expected, e.g. `adc(true, false)` or `out(17, carry())`, is
//!   legal Oct: OCT00 lets a `bool` coerce to `u8`.)
//! - hostile text.  Sources over [`MAX_SOURCE_BYTES`] are refused before
//!   lexing (`SourceTooLarge`).  Nesting is bounded by the shared grammar
//!   parser's own guard of [`PARSER_RULE_DEPTH_LIMIT`] rule frames, which
//!   the parser reports with a structured flag and which becomes
//!   `NestingTooDeep`.  That limit counts *grammar rule frames*, not source
//!   brackets: about 20 nested parentheses already reach it, and every
//!   prefix `!`/`~` costs a frame too.
//!
//! ### Both profiles: lexical errors
//!
//! A character Oct has no token for (`@`, `"`, `*`, `/`, `[`, `.`, NUL,
//! non-ASCII, ...) is `OctError::Lex { message, line, column }` on **both**
//! profiles.  Before I8-07 it panicked inside the lexer; this is the one
//! intended change to host behaviour.
//!
//! ## Entry-point convention
//!
//! Oct programs declare `fn main()` with void return.  The LANG VM AOT
//! chain expects `main` to return `i64` (the value becomes the process
//! exit code via the C runtime's `exit()` truncation to `& 0xFF`).  This
//! crate rewrites Oct's void `main` to return `i64 0` so the chain's
//! convention holds.

#![warn(missing_docs)]
#![warn(rust_2018_idioms)]

use coding_adventures_oct_lexer::try_tokenize_oct;
use coding_adventures_oct_parser::create_oct_parser_from_tokens;
use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use interpreter_ir::source_loc::SourceLoc;
use oct_type_checker::check_ast;
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};

/// Extract a `SourceLoc` from a `GrammarASTNode`, falling back to
/// `SYNTHETIC` when the parser couldn't attach position info.
///
/// Used to tag every emitted IIR instruction with the source position
/// of the AST node that produced it.  The resulting `source_map`
/// powers line-based breakpoints in the debugger and source-line
/// reporting in stack traces.
fn node_loc(node: &GrammarASTNode) -> SourceLoc {
    match (node.start_line, node.start_column) {
        (Some(line), Some(col)) => SourceLoc::new(line, col),
        _ => SourceLoc::SYNTHETIC,
    }
}

// ===========================================================================
// Public API
// ===========================================================================

/// Errors that can surface from the compile pipeline.
#[derive(Debug, Clone)]
pub enum OctError {
    /// Parser rejected the source (unmatched braces, malformed expr, …).
    Parse(String),
    /// Type checker rejected the program.  Carries one human-readable
    /// message per diagnostic.
    Type(Vec<String>),
    /// The program calls an 8008 hardware intrinsic that has no LANG VM
    /// equivalent.  Carries the intrinsic name (`in`, `out`, …).
    Unsupported8008Intrinsic(String),
    /// V1 doesn't compile string-literal expressions; LANG77 will add
    /// `.rodata` packaging.  (Currently unreachable — the Oct grammar
    /// has no string literals — but reserved for forwards compatibility.)
    StringsNotYetSupported,
    /// AST shape didn't match our expectations.  A parser change
    /// probably requires updating this crate.
    Malformed(String),
    /// The lexer met a character Oct has no token for (both profiles).
    Lex {
        /// The lexer's description.
        message: String,
        /// 1-based line.
        line: usize,
        /// 1-based column.
        column: usize,
    },
    /// (`Ingot8` profile) `in`/`out` was given a port that is not an integer
    /// literal.  The port becomes part of the `IN`/`OUT` opcode, so it must
    /// be known at compile time.
    NonConstantPort {
        /// `"in"` or `"out"`.
        intrinsic: String,
        /// 1-based source line (0 if the AST has no position).
        line: usize,
    },
    /// (`Ingot8` profile) `in(port)` with `port` outside `0..=7`.
    InPortOutOfRange {
        /// The offending literal (saturated at `i64::MAX` if it overflows).
        port: i64,
        /// 1-based source line (0 if unknown).
        line: usize,
    },
    /// (`Ingot8` profile) `out(port, ..)` with `port` outside `{17, 21}`
    /// (ING07 F4 / Q1: the only `OUT` encodings the oracles decode).
    OutPortNotEncodable {
        /// The offending literal (saturated at `i64::MAX` if it overflows).
        port: i64,
        /// 1-based source line (0 if unknown).
        line: usize,
    },
    /// (`Ingot8` profile) the call graph contains a cycle (F17).  `cycle`
    /// lists the functions around it with the first repeated at the end,
    /// e.g. `["a", "b", "a"]`; direct recursion is `["f", "f"]`.
    RecursiveCall {
        /// The cycle, first function repeated last.
        cycle: Vec<String>,
        /// Line of the first function in the cycle (0 if unknown).
        line: usize,
    },
    /// (`Ingot8` profile) the longest call chain needs more than
    /// [`MAX_CALL_DEPTH`] stack slots (F17).  `chain` names the functions
    /// along it, outermost first; when it starts with `_start` the stub's
    /// `CAL main` is counted as one of the nested calls.
    CallDepthExceeded {
        /// Number of nested calls on the chain (the stub's included).
        depth: usize,
        /// The limit that was exceeded.
        limit: usize,
        /// The functions on the chain, `_start` first when it is counted.
        chain: Vec<String>,
        /// Line of the first real function on the chain (0 if unknown).
        line: usize,
    },
    /// (`Ingot8` profile) the source is longer than [`MAX_SOURCE_BYTES`].
    SourceTooLarge {
        /// Source length in bytes.
        bytes: usize,
        /// The limit.
        limit: usize,
    },
    /// (`Ingot8` profile) the shared parser's recursion guard
    /// ([`PARSER_RULE_DEPTH_LIMIT`] grammar rule frames) fired.
    NestingTooDeep {
        /// The parser's limit, in grammar rule frames.
        limit: usize,
        /// 1-based line where the parser gave up.  The parser backtracks before
        /// reporting, so this is the line of the *enclosing top-level
        /// declaration*, not of the deepest bracket.
        line: usize,
    },
    /// (`Ingot8` profile) a `static` declared inside a function body.
    BodyStaticUnsupported {
        /// 1-based source line (0 if unknown).
        line: usize,
    },
    /// (`Ingot8` profile) `out(..)` appears where a value is needed.
    OutUsedAsValue {
        /// 1-based source line (0 if unknown).
        line: usize,
    },
    /// (`Ingot8` profile) an intrinsic operand has no value (a void call).
    VoidOperand {
        /// The intrinsic whose operand is void.
        intrinsic: String,
        /// 1-based source line (0 if unknown).
        line: usize,
    },
    /// (`Ingot8` profile) a top-level `static` whose initialiser is not a
    /// literal: OCT00 says the initial value "must be a literal (0-255)", and
    /// the grammar notes that no code runs before `main` to evaluate more.
    BadStaticInitialiser {
        /// The static's name.
        name: String,
        /// What is wrong.
        reason: String,
        /// 1-based source line (0 if unknown).
        line: usize,
    },
    /// (`Ingot8` profile) a call to a function that returns nothing is used
    /// where a value is needed (`let`, assignment, `return`, argument,
    /// condition, ...).
    VoidValue {
        /// 1-based source line of the statement (0 if unknown).
        line: usize,
    },
    /// (`Ingot8` profile) an integer literal that does not fit in `i64`.
    LiteralOutOfRange {
        /// The literal as written.
        literal: String,
        /// 1-based source line.
        line: usize,
    },
}

impl std::fmt::Display for OctError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OctError::Parse(s) => write!(f, "oct parse: {s}"),
            OctError::Type(errs) => {
                write!(f, "oct type-check failed:\n{}", errs.join("\n"))
            }
            OctError::Unsupported8008Intrinsic(name) => write!(f,
                "oct: 8008 intrinsic '{name}' is not supported on the LANG VM \
                 AOT chain — use the dedicated Intel-8008 simulator backend"),
            OctError::StringsNotYetSupported => write!(f,
                "oct: string literals require LANG77 (.rodata packaging); \
                 not yet supported"),
            OctError::Malformed(s) => write!(f, "oct AST malformed: {s}"),
            OctError::Lex {
                message,
                line,
                column,
            } => write!(f, "oct lex: {message} (line {line}, column {column})"),
            OctError::NonConstantPort { intrinsic, line } => write!(
                f,
                "oct: line {line}: `{intrinsic}` port must be an integer literal \
                 under the Ingot-8 profile (the port is part of the opcode)"
            ),
            OctError::InPortOutOfRange { port, line } => write!(
                f,
                "oct: line {line}: `in({port})`: Ingot-8 input ports are 0..=7"
            ),
            OctError::OutPortNotEncodable { port, line } => write!(
                f,
                "oct: line {line}: `out({port}, ..)`: the Ingot-8 profile can \
                 only encode output ports 17 and 21"
            ),
            OctError::RecursiveCall { cycle, line } => write!(
                f,
                "oct: line {line}: recursion is not allowed under the Ingot-8 \
                 profile (hardware call stack has no overflow check): {}",
                cycle.join(" -> ")
            ),
            OctError::CallDepthExceeded {
                depth,
                limit,
                chain,
                line,
            } => write!(
                f,
                "oct: line {line}: call nesting {depth} exceeds the Ingot-8 \
                 limit of {limit} nested calls (the `_start` stub's call to \
                 `main` counts as one when `_start` leads the chain): {}",
                chain.join(" -> ")
            ),
            OctError::SourceTooLarge { bytes, limit } => write!(
                f,
                "oct: source is {bytes} bytes; the Ingot-8 profile accepts \
                 at most {limit}"
            ),
            OctError::NestingTooDeep { limit, line } => write!(
                f,
                "oct: line {line}: input nests deeper than the parser's limit \
                 of {limit} grammar rule frames"
            ),
            OctError::BodyStaticUnsupported { line } => write!(
                f,
                "oct: line {line}: `static` inside a function body is not \
                 supported under the Ingot-8 profile (declare it at top level)"
            ),
            OctError::OutUsedAsValue { line } => write!(
                f,
                "oct: line {line}: `out(..)` has no value and can only be a \
                 statement"
            ),
            OctError::VoidOperand { intrinsic, line } => write!(
                f,
                "oct: line {line}: an operand of `{intrinsic}` has no value \
                 (it is a call to a function that returns nothing)"
            ),
            OctError::BadStaticInitialiser { name, reason, line } => {
                write!(f, "oct: line {line}: static `{name}`: {reason}")
            }
            OctError::VoidValue { line } => write!(
                f,
                "oct: line {line}: a call to a function that returns nothing \
                 is used as a value"
            ),
            OctError::LiteralOutOfRange { literal, line } => write!(
                f,
                "oct: line {line}: integer literal `{literal}` does not fit in \
                 64 bits"
            ),
        }
    }
}

impl std::error::Error for OctError {}

/// Which machine an Oct program is being lowered for (ING07 I8-07).
///
/// The default, [`OctProfile::Host`], is the behaviour this crate has always
/// had and is byte-for-byte unchanged.  [`OctProfile::Ingot8`] targets the
/// 8008-class core: every intrinsic becomes a `call_builtin` and the
/// hardware's static limits (no recursion, 7 nested calls) are enforced.
/// See the crate documentation for the builtin names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OctProfile {
    /// The LANG VM host: `out` prints, other intrinsics are unsupported,
    /// recursion is allowed.
    #[default]
    Host,
    /// The Ingot-8 (8008-class) profile.
    Ingot8,
}

/// Stack slots available to nested calls: the 8008's 8-level hardware stack
/// always holds the current PC in one slot, leaving 7.  The `_start` stub's
/// `CAL main` is the first nested call, so the deepest chain a program may
/// have *below* `main` is `MAX_CALL_DEPTH - 1`.  Matches
/// `intel-8008-ir-validator`.
pub const MAX_CALL_DEPTH: usize = 7;

/// Largest source (bytes) the Ingot-8 profile accepts; a source of exactly
/// this length is accepted, one byte more is `SourceTooLarge`.  The target
/// has an 8 KiB ROM, so 64 KiB of source is already generous; the cap exists
/// so a hostile input is refused cheaply, before it reaches the lexer.
pub const MAX_SOURCE_BYTES: usize = 64 * 1024;

/// The shared grammar parser's recursion guard, in grammar *rule frames*
/// (mirrors `MAX_RULE_DEPTH` in `oct-parser`, which is private there).  The
/// parser reports hitting it through a structured flag, which this crate maps
/// to [`OctError::NestingTooDeep`]; it is not a bracket count.
pub const PARSER_RULE_DEPTH_LIMIT: usize = 200;

/// Builtin-name prefix shared by every Ingot-8 intrinsic lowering.
pub const INGOT8_PREFIX: &str = "ingot8_";

/// Highest legal Ingot-8 input port.
pub const MAX_IN_PORT: i64 = 7;

/// The only output ports the Ingot-8 profile can encode (ING07 F4 / Q1).
pub const OUT_PORTS: [i64; 2] = [17, 21];

/// Builtin name for `in(port)` under the Ingot-8 profile.
pub fn ingot8_in_builtin(port: u8) -> String {
    format!("{INGOT8_PREFIX}in_{port}")
}

/// Builtin name for `out(port, v)` under the Ingot-8 profile.
pub fn ingot8_out_builtin(port: u8) -> String {
    format!("{INGOT8_PREFIX}out_{port}")
}

/// Compile an Oct source string to an [`IIRModule`] (host profile).
///
/// The pipeline runs:
///
/// 1. `oct-lexer` + `oct-parser` — produce the AST.
/// 2. `oct-type-checker` — verifies invariants.
/// 3. This crate — walks the typed AST emitting IIR.
///
/// On success the returned module has `entry_point = Some("main")` and
/// `main` returns `i64`.  See the crate doc for the entry-point
/// convention.
pub fn compile_source(source: &str, module_name: &str)
    -> Result<IIRModule, OctError>
{
    compile_source_with_profile(source, module_name, OctProfile::Host)
}

/// [`compile_source`] for an explicit [`OctProfile`].
///
/// Under [`OctProfile::Ingot8`] the source is first checked against
/// [`MAX_SOURCE_BYTES`] *before* it is lexed.
pub fn compile_source_with_profile(
    source: &str,
    module_name: &str,
    profile: OctProfile,
) -> Result<IIRModule, OctError> {
    if profile == OctProfile::Ingot8 && source.len() > MAX_SOURCE_BYTES {
        return Err(OctError::SourceTooLarge {
            bytes: source.len(),
            limit: MAX_SOURCE_BYTES,
        });
    }
    let ast = parse_source(source, profile)?;
    let type_result = check_ast(&ast);
    if !type_result.ok {
        return Err(OctError::Type(
            type_result.errors.into_iter().map(|e| e.message).collect()
        ));
    }
    compile_ast_with_profile(&ast, module_name, profile)
}

/// Lex and parse without ever panicking.
///
/// `parse_oct` would call the panicking `tokenize_oct`, so this goes through
/// the fallible lexer entry point and hands the tokens to the same parser
/// (`create_oct_parser_from_tokens` carries the same recursion guard).  The
/// parser's depth refusal is recognised by its structured flag, never by its
/// message text, and becomes `NestingTooDeep` under the Ingot-8 profile; the
/// host keeps its historical `Parse(..)` shape for it.
fn parse_source(source: &str, profile: OctProfile) -> Result<GrammarASTNode, OctError> {
    let tokens = try_tokenize_oct(source).map_err(|e| OctError::Lex {
        message: e.message,
        line: e.line,
        column: e.column,
    })?;
    create_oct_parser_from_tokens(tokens).parse().map_err(|e| {
        if profile == OctProfile::Ingot8 && e.is_depth_exceeded() {
            OctError::NestingTooDeep {
                limit: PARSER_RULE_DEPTH_LIMIT,
                line: e.token.line,
            }
        } else {
            OctError::Parse(format!("{e}"))
        }
    })
}

/// Compile a pre-parsed (but not necessarily type-checked) AST
/// (host profile).
///
/// Most callers want [`compile_source`]; this is exposed for testing
/// and for callers that have already invoked the parser.
pub fn compile_ast(ast: &GrammarASTNode, module_name: &str)
    -> Result<IIRModule, OctError>
{
    compile_ast_with_profile(ast, module_name, OctProfile::Host)
}

/// [`compile_ast`] for an explicit [`OctProfile`].
pub fn compile_ast_with_profile(
    ast: &GrammarASTNode,
    module_name: &str,
    profile: OctProfile,
) -> Result<IIRModule, OctError> {
    let mut comp = Compiler {
        profile,
        ..Compiler::default()
    };
    if profile == OctProfile::Ingot8 {
        check_ingot8_statements(ast)?;
        check_call_graph(ast)?;
    }
    comp.compile_program(ast)?;
    if profile == OctProfile::Ingot8 {
        check_no_void_values(&comp.functions)?;
    }
    let mut module = IIRModule::new(module_name, "oct");
    module.functions = comp.functions;
    module.entry_point = Some("main".to_string());
    Ok(module)
}

/// A call to a void function lowers to the *empty* register name (the value
/// "does not exist").  Every site that consumes a value (`let`, assignment,
/// `return`, call argument, condition, intrinsic operand, ...) therefore
/// shows up in the emitted IIR as an operand `Var("")`, so one scan of the
/// finished functions refuses them all, soundly: a consumer that read the
/// missing value cannot be emitted without naming it.  The error carries the
/// source line of the offending instruction from the function's `source_map`.
fn check_no_void_values(functions: &[IIRFunction]) -> Result<(), OctError> {
    for f in functions {
        for (i, instr) in f.instructions.iter().enumerate() {
            if instr
                .srcs
                .iter()
                .any(|o| matches!(o, Operand::Var(v) if v.is_empty()))
            {
                let line = f.source_map.get(i).map_or(0, |l| l.line as usize);
                return Err(OctError::VoidValue { line });
            }
        }
    }
    Ok(())
}

/// 1-based line of a node, or 0 when the parser attached no position.
fn line_of(node: &GrammarASTNode) -> usize {
    node.start_line.unwrap_or(0)
}

/// The intrinsic a `intrinsic_call` node invokes, if any.
fn intrinsic_name(node: &GrammarASTNode) -> Option<String> {
    node.children.iter().find_map(|c| match c {
        ASTNodeOrToken::Token(t)
            if matches!(
                t.value.as_str(),
                "in" | "out" | "adc" | "sbb" | "rlc" | "rrc" | "ral" | "rar" | "carry" | "parity"
            ) =>
        {
            Some(t.value.clone())
        }
        _ => None,
    })
}

/// OCT00 ("Static Variable Declaration"): a static's initial value "must be a
/// literal (0-255)", and `oct.grammar` repeats that expressions are not allowed
/// in static initialisers because nothing can run code before `main`.  The
/// type checker records only a static's name and type and never looks at the
/// initialiser, so the Ingot-8 profile enforces it here:
///
/// - `u8` static: a bare decimal / hex / binary literal in `0..=255`;
/// - `bool` static: a bare `true` or `false`.
///
/// A parenthesised literal such as `(3)` is refused (conservative, like ports).
fn check_static_initialiser(decl: &GrammarASTNode) -> Result<(), OctError> {
    let line = line_of(decl);
    let name = first_name_token(decl).unwrap_or_default();
    let bad = |reason: &str| OctError::BadStaticInitialiser {
        name: name.clone(),
        reason: reason.to_string(),
        line,
    };
    let ty = child_nodes(decl)
        .into_iter()
        .find(|n| n.rule_name == "type")
        .and_then(|t| {
            t.children.iter().find_map(|c| match c {
                ASTNodeOrToken::Token(tok) => Some(tok.value.clone()),
                _ => None,
            })
        })
        .unwrap_or_default();
    let init = child_nodes(decl)
        .into_iter()
        .find(|n| n.rule_name != "type")
        .ok_or_else(|| OctError::Malformed("static_decl missing initialiser".into()))?;
    let mut cur = init;
    let tok = loop {
        if cur.children.len() != 1 {
            return Err(bad("the initial value must be a literal"));
        }
        match &cur.children[0] {
            ASTNodeOrToken::Node(n) => cur = n,
            ASTNodeOrToken::Token(t) => break t,
        }
    };
    let value = match token_kind(tok).as_str() {
        "INT_LIT" => tok.value.parse::<i64>().ok(),
        "HEX_LIT" => i64::from_str_radix(tok.value.trim_start_matches("0x"), 16).ok(),
        "BIN_LIT" => i64::from_str_radix(tok.value.trim_start_matches("0b"), 2).ok(),
        "true" | "false" if ty == "bool" => return Ok(()),
        "true" | "false" => return Err(bad("a `true`/`false` initialiser needs a `bool` static")),
        _ => return Err(bad("the initial value must be a literal")),
    };
    if ty == "bool" {
        return Err(bad(
            "a `bool` static must be initialised with `true` or `false`",
        ));
    }
    match value {
        Some(v) if (0..=255).contains(&v) => Ok(()),
        _ => Err(bad("the initial value must be in 0..=255")),
    }
}

/// Statement-shape checks the type checker does not make (Ingot-8 only).
///
/// Walks the whole tree with an explicit stack (so it cannot overflow) and
/// refuses:
///
/// - a `static_decl` that is not a direct child of `top_decl`: the host
///   lowering drops it silently, which would hide e.g. a bad `in` port in its
///   initialiser;
/// - an `out(..)` call that is not the whole expression of an expression
///   statement: `out` produces no value;
/// - a top-level `static` whose initialiser is not a literal (see
///   [`check_static_initialiser`]).
fn check_ingot8_statements(ast: &GrammarASTNode) -> Result<(), OctError> {
    use std::collections::HashSet;
    // Pointers are only compared, never dereferenced.
    let mut top_statics: HashSet<*const GrammarASTNode> = HashSet::new();
    let mut statement_outs: HashSet<*const GrammarASTNode> = HashSet::new();
    let mut stack = vec![ast];
    let mut all: Vec<&GrammarASTNode> = Vec::new();
    while let Some(n) = stack.pop() {
        all.push(n);
        if n.rule_name == "top_decl" {
            for c in child_nodes(n) {
                if c.rule_name == "static_decl" {
                    check_static_initialiser(c)?;
                    top_statics.insert(c as *const _);
                }
            }
        }
        if n.rule_name == "expr_stmt" {
            // Descend through single-child wrappers to the expression's root.
            if let Some(mut cur) = child_nodes(n).into_iter().next() {
                while cur.children.len() == 1 {
                    match &cur.children[0] {
                        ASTNodeOrToken::Node(inner) => cur = inner,
                        ASTNodeOrToken::Token(_) => break,
                    }
                }
                statement_outs.insert(cur as *const _);
            }
        }
        for c in child_nodes(n).into_iter().rev() {
            stack.push(c);
        }
    }
    for n in all {
        if n.rule_name == "static_decl" && !top_statics.contains(&(n as *const _)) {
            return Err(OctError::BodyStaticUnsupported { line: line_of(n) });
        }
        if n.rule_name == "intrinsic_call"
            && intrinsic_name(n).as_deref() == Some("out")
            && !statement_outs.contains(&(n as *const _))
        {
            return Err(OctError::OutUsedAsValue { line: line_of(n) });
        }
    }
    Ok(())
}

/// Collect the name of every function called inside `node`, iteratively
/// (an explicit stack, so the walk cannot overflow on deep trees).
fn collect_callees(node: &GrammarASTNode, into: &mut Vec<String>) {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if n.rule_name == "call_expr" {
            if let Some(name) = first_name_token(n) {
                into.push(name);
            }
        }
        // Reverse so the pop order is source order.
        for c in child_nodes(n).into_iter().rev() {
            stack.push(c);
        }
    }
}

/// Longest call chain (in edges) below every node, with the next hop on it.
///
/// Returns `None` if the graph has a cycle.  An explicit on-stack mark makes
/// the walk fail closed: reaching a node that is still being explored means a
/// back edge, so it stops instead of looping.  Ties between equally deep
/// callees go to the first one in source order.
fn longest_chains(edges: &[Vec<usize>]) -> Option<(Vec<usize>, Vec<Option<usize>>)> {
    let n = edges.len();
    let mut depth = vec![0usize; n];
    let mut next_on_chain: Vec<Option<usize>> = vec![None; n];
    let mut done = vec![false; n];
    let mut on_stack = vec![false; n];
    for root in 0..n {
        if done[root] {
            continue;
        }
        let mut frames: Vec<(usize, usize)> = vec![(root, 0)];
        on_stack[root] = true;
        while let Some(&(node, ei)) = frames.last() {
            if ei < edges[node].len() {
                frames.last_mut().unwrap().1 += 1;
                let next = edges[node][ei];
                if on_stack[next] {
                    return None;
                }
                if !done[next] {
                    on_stack[next] = true;
                    frames.push((next, 0));
                }
            } else {
                for &t in &edges[node] {
                    if depth[t] + 1 > depth[node] {
                        depth[node] = depth[t] + 1;
                        next_on_chain[node] = Some(t);
                    }
                }
                done[node] = true;
                on_stack[node] = false;
                frames.pop();
            }
        }
    }
    Some((depth, next_on_chain))
}

/// F17: refuse recursion and call chains deeper than the hardware stack.
///
/// Builds the static call graph (declaration order, so errors are
/// deterministic), looks for a cycle with an iterative three-colour DFS,
/// then computes the longest chain on the (now acyclic) graph.
///
/// Two details matter:
///
/// - Top-level `static` initialisers run at the top of `main`
///   (`compile_fn`), so any call inside one is a call *from `main`*.  The
///   Ingot-8 profile already requires initialisers to be literals
///   ([`check_static_initialiser`]), so none can contain a call; the
///   attribution stays as defence in depth.
/// - The `_start` stub is `CAL main; HLT`, one nested call.  Like
///   `intel-8008-ir-validator`, which sees `_start` as a root, a chain that
///   starts at `main` therefore has at most `MAX_CALL_DEPTH - 1` calls below
///   it.  Every other function is also a root (dead code still occupies ROM)
///   and may nest [`MAX_CALL_DEPTH`] calls.
///
/// Calls to names that are not declared are ignored here: for function bodies
/// the type checker reports them, and static initialisers cannot contain calls
/// (see above).  If two non-`main` roots are over the limit the deepest is
/// reported, and between equally deep ones the first declared.
fn check_call_graph(ast: &GrammarASTNode) -> Result<(), OctError> {
    use std::collections::{HashMap, HashSet};
    let mut names: Vec<String> = Vec::new();
    let mut lines: Vec<usize> = Vec::new();
    // callee names per function, in source order (statics are added to main).
    let mut called: Vec<Vec<String>> = Vec::new();
    let mut static_calls: Vec<String> = Vec::new();
    for top in child_nodes(ast) {
        if top.rule_name != "top_decl" {
            continue;
        }
        for inner in child_nodes(top) {
            if inner.rule_name == "fn_decl" {
                if let Some(name) = first_name_token(inner) {
                    names.push(name);
                    lines.push(line_of(inner));
                    let mut c = Vec::new();
                    collect_callees(inner, &mut c);
                    called.push(c);
                }
            } else if inner.rule_name == "static_decl" {
                collect_callees(inner, &mut static_calls);
            }
        }
    }
    let index: HashMap<&str, usize> = {
        let mut m = HashMap::new();
        for (i, n) in names.iter().enumerate() {
            m.entry(n.as_str()).or_insert(i);
        }
        m
    };
    let main_idx = index.get("main").copied();
    if let Some(m) = main_idx {
        called[m].extend(static_calls);
    }
    let edges: Vec<Vec<usize>> = called
        .iter()
        .map(|callees| {
            let mut seen = HashSet::new();
            callees
                .iter()
                .filter_map(|c| index.get(c.as_str()).copied())
                .filter(|t| seen.insert(*t))
                .collect()
        })
        .collect();

    // Cycle detection: 0 = white, 1 = gray (on the current path), 2 = black.
    let n = names.len();
    let mut color = vec![0u8; n];
    for root in 0..n {
        if color[root] != 0 {
            continue;
        }
        // Each frame: (node, next edge index); the frames are the path.
        let mut frames: Vec<(usize, usize)> = vec![(root, 0)];
        color[root] = 1;
        while let Some(&(node, ei)) = frames.last() {
            if ei < edges[node].len() {
                frames.last_mut().unwrap().1 += 1;
                let next = edges[node][ei];
                match color[next] {
                    0 => {
                        color[next] = 1;
                        frames.push((next, 0));
                    }
                    1 => {
                        let start = frames.iter().position(|f| f.0 == next).unwrap_or(0);
                        let mut cycle: Vec<String> =
                            frames[start..].iter().map(|f| names[f.0].clone()).collect();
                        cycle.push(names[next].clone());
                        return Err(OctError::RecursiveCall {
                            cycle,
                            line: lines[next],
                        });
                    }
                    _ => {}
                }
            } else {
                color[node] = 2;
                frames.pop();
            }
        }
    }

    // Longest chain (in call edges) from each function, on the DAG.  The walk
    // fails closed: should a cycle somehow survive the pass above it is an
    // error, never an unbounded walk.
    let (depth, next_on_chain) = longest_chains(&edges)
        .ok_or_else(|| OctError::Malformed("call graph is cyclic after the cycle check".into()))?;
    let chain_from = |start: usize| -> Vec<String> {
        let mut chain = vec![names[start].clone()];
        let mut cur = start;
        while let Some(nx) = next_on_chain[cur] {
            chain.push(names[nx].clone());
            cur = nx;
        }
        chain
    };

    // The `_start` stub's `CAL main` counts as one nested call.
    if let Some(m) = main_idx {
        let total = depth[m] + 1;
        if total > MAX_CALL_DEPTH {
            let mut chain = vec!["_start".to_string()];
            chain.extend(chain_from(m));
            return Err(OctError::CallDepthExceeded {
                depth: total,
                limit: MAX_CALL_DEPTH,
                chain,
                line: lines[m],
            });
        }
    }
    // Every other function is its own root.
    let mut worst: Option<usize> = None;
    for i in 0..n {
        if depth[i] > MAX_CALL_DEPTH && worst.is_none_or(|w| depth[i] > depth[w]) {
            worst = Some(i);
        }
    }
    if let Some(w) = worst {
        return Err(OctError::CallDepthExceeded {
            depth: depth[w],
            limit: MAX_CALL_DEPTH,
            chain: chain_from(w),
            line: lines[w],
        });
    }
    Ok(())
}

// ===========================================================================
// Compiler
// ===========================================================================

struct Compiler {
    functions: Vec<IIRFunction>,
    /// Loop-end labels for `break` to jump to (innermost on top).
    break_stack: Vec<String>,
    /// Per-function: counter for temp register names.
    tmp_counter: usize,
    /// Per-function: counter for synthesised label families.
    label_counter: usize,
    /// Per-function: per-instruction source positions, built in
    /// lockstep with the function body.  Reset at the start of each
    /// `compile_function` call.
    source_map: Vec<SourceLoc>,
    /// "Currently compiling" source position.  Updated by every
    /// `compile_stmt` / `compile_expr` entry point and read by
    /// [`emit`] when it appends to the instruction stream.  Using a
    /// `Cell` so `emit(&self, ...)` can stay non-mutable for the
    /// callers that already pass `&self`.
    current_loc: std::cell::Cell<SourceLoc>,
    /// Names of top-level `static` declarations (LANG-FULL O3).
    ///
    /// Oct keeps locals in registers keyed by their source name (a
    /// `let x` lowers to a register literally called `x`).  A `static`
    /// must instead outlive the frame that touches it and be visible to
    /// *every* function, so it lowers to a **module global** — the IIR
    /// `global_load "x"` / `global_store "x"` ops (LANG32, the same path
    /// ALGOL's enclosing-block scalars use).  This set lets the read site
    /// (`compile_token_primary`) and the write site (`compile_assign`)
    /// recognise a name as a static and emit the global op instead of a
    /// register move.  Populated by a pre-pass in `compile_program`
    /// before any function body is lowered.
    statics: std::collections::HashSet<String>,
    /// Names of user functions declared with **no return type** (`void`).
    ///
    /// A call to a void function must NOT bind a result register: the IIR
    /// `call` instruction's `dest` has to be `None`, otherwise a strict
    /// backend rejects it (LLVM: "instructions returning void cannot have a
    /// name" — `%t = call void @f()` is malformed).  `compile_call_expr`
    /// consults this set to decide whether to bind a `dest`.  Populated by the
    /// same pre-pass that collects [`statics`], so a call can be classified
    /// even when the callee is declared *after* the call site.  (`main` is
    /// materialised as `i64` for the AOT exit-code convention and is never
    /// user-called, so its membership here is harmless.)
    void_fns: std::collections::HashSet<String>,
    /// Which machine is being targeted (see [`OctProfile`]).
    profile: OctProfile,
}

impl Default for Compiler {
    fn default() -> Self {
        Compiler {
            functions: Vec::new(),
            break_stack: Vec::new(),
            tmp_counter: 0,
            label_counter: 0,
            source_map: Vec::new(),
            current_loc: std::cell::Cell::new(SourceLoc::SYNTHETIC),
            statics: std::collections::HashSet::new(),
            void_fns: std::collections::HashSet::new(),
            profile: OctProfile::Host,
        }
    }
}

impl Compiler {
    fn fresh_tmp(&mut self) -> String {
        let i = self.tmp_counter;
        self.tmp_counter += 1;
        format!("_t{i}")
    }

    fn fresh_label(&mut self, prefix: &str) -> String {
        let i = self.label_counter;
        self.label_counter += 1;
        format!("{prefix}_{i}")
    }

    fn emit(&mut self, out: &mut Vec<IIRInstr>, op: &str, dest: Option<&str>,
            srcs: Vec<Operand>, ty: &str)
    {
        out.push(IIRInstr::new(op, dest.map(|s| s.to_string()), srcs, ty));
        // Tag this instruction with the "currently compiling" source
        // position.  Statement-level compile_* entry points set
        // self.current_loc on entry, so every instruction emitted
        // while compiling that statement (including from sub-
        // expressions) inherits the statement's source line.
        //
        // Line-based debuggers care about which line a breakpoint
        // sits on, not the per-expression column.  Statement-level
        // granularity is both sufficient and cheaper than per-
        // expression threading.
        self.source_map.push(self.current_loc.get());
    }

    /// Update the "currently compiling" source position.  Subsequent
    /// `emit` calls tag their instructions with this position via the
    /// `source_map` field.
    fn set_loc(&self, loc: SourceLoc) {
        self.current_loc.set(loc);
    }

    fn compile_program(&mut self, ast: &GrammarASTNode) -> Result<(), OctError> {
        if ast.rule_name != "program" {
            return Err(OctError::Malformed(format!(
                "expected root `program`, got `{}`", ast.rule_name)));
        }
        // ── Pass 1 — statics (LANG-FULL O3) ────────────────────────────────
        //
        // A top-level `static counter: u8 = 40;` becomes a **module global**,
        // not a register: it must be readable and writable from *every*
        // function and must survive across calls.  We collect the static
        // names here (so the per-function read/write sites recognise them and
        // emit `global_load`/`global_store`) and remember each one's
        // initialiser expression so `main` can run it once at start-up.
        //
        // Why initialise in `main` rather than at "module load"?  The AOT
        // backends have no module-init hook; `main` is the single entry every
        // backend runs first, so emitting `global_store "name", <init>` at the
        // top of `main` gives the static its declared value before any other
        // code observes it.  (`global_load` of an unwritten global already
        // reads 0 on every backend, so a static with a literal-0 initialiser
        // would even be correct without this — but we always emit the store so
        // non-zero initialisers like `= 40` work.)
        //
        // `static_inits` borrows the initialiser nodes out of `ast`, which
        // outlives this whole function, so the references stay valid until the
        // second pass consumes them.
        let mut static_inits: Vec<(String, &GrammarASTNode)> = Vec::new();
        for top in child_nodes(ast) {
            if top.rule_name != "top_decl" { continue; }
            for inner in child_nodes(top) {
                // Record void-returning functions so calls to them omit a
                // result register (see `void_fns`).  Forward references work
                // because this pre-pass sees every declaration first.
                if inner.rule_name == "fn_decl" {
                    if let Some(fname) = first_name_token(inner) {
                        if extract_return_type(inner).is_none() {
                            self.void_fns.insert(fname);
                        }
                    }
                    continue;
                }
                if inner.rule_name != "static_decl" { continue; }
                let name = first_name_token(inner).ok_or_else(|| {
                    OctError::Malformed("static_decl missing NAME".into())
                })?;
                // `static_decl = "static" NAME COLON type EQ expr SEMICOLON`.
                // The single non-`type` child node is the initialiser expr.
                let init = child_nodes(inner)
                    .into_iter()
                    .find(|n| n.rule_name != "type")
                    .ok_or_else(|| {
                        OctError::Malformed(
                            "static_decl missing initialiser".into(),
                        )
                    })?;
                self.statics.insert(name.clone());
                static_inits.push((name, init));
            }
        }

        // ── Pass 2 — lower every function ──────────────────────────────────
        //
        // `main` receives the static initialiser list so it can emit the
        // start-up stores; every other function ignores it.
        for top in child_nodes(ast) {
            if top.rule_name != "top_decl" { continue; }
            for inner in child_nodes(top) {
                if inner.rule_name == "fn_decl" {
                    self.compile_fn(inner, &static_inits)?;
                }
            }
        }
        Ok(())
    }

    fn compile_fn(
        &mut self,
        fn_decl: &GrammarASTNode,
        static_inits: &[(String, &GrammarASTNode)],
    ) -> Result<(), OctError> {
        // Reset per-function counters for stable register naming.
        self.tmp_counter = 0;
        self.label_counter = 0;
        self.break_stack.clear();
        // Reset per-function source-map state.  The vec accumulates
        // one `SourceLoc` per emitted instruction so the resulting
        // `IIRFunction.source_map` stays in lockstep with
        // `instructions` — the lockstep invariant the IIR consumers
        // (debugger, stack traces, AOT debug info) require.
        self.source_map.clear();
        // Default position for instructions emitted before any
        // statement (e.g. the synthesised main epilogue): the fn
        // declaration's own line.
        self.set_loc(node_loc(fn_decl));

        let name = first_name_token(fn_decl)
            .ok_or_else(|| OctError::Malformed("fn_decl missing NAME".into()))?;
        let params = extract_params(fn_decl);
        let return_type = extract_return_type(fn_decl);

        let mut body: Vec<IIRInstr> = Vec::new();

        // Static initialisers run once, at the very top of `main`, before any
        // user statement (LANG-FULL O3 — see `compile_program` for the
        // rationale).  Each `static counter: u8 = <expr>;` lowers to
        // "evaluate <expr>, then `global_store "counter", <value>`".
        if name == "main" {
            for (sname, init_node) in static_inits {
                let v = self.compile_expr(init_node, &mut body)?;
                self.emit(
                    &mut body,
                    "global_store",
                    None,
                    vec![Operand::Str(sname.clone()), Operand::Var(v)],
                    "i64",
                );
            }
        }

        if let Some(block) = child_nodes(fn_decl).into_iter()
            .find(|n| n.rule_name == "block")
        {
            self.compile_block(block, &mut body)?;
        }

        // Synthesize an i64 ret on `main` so the AOT chain's exit-code
        // convention works.  Oct's `main` is declared void; we materialise
        // it as `i64` returning 0.
        //
        // A non-void return type must materialise as `i64` too — every Oct value
        // flows through 64-bit slots (params are widened to `i64` below, and the
        // body's arithmetic/`ret` emit `i64`), so a function signature declaring the
        // narrow source type (`u8` → LLVM `i8`) would mismatch the `i64` value the
        // body returns ("value doesn't match function result type 'i8'").  Matches
        // how Nib materialises its function types.
        let actual_return_type = if name == "main" {
            "i64".to_string()
        } else {
            match return_type.as_deref() {
                None | Some("void") => "void".to_string(),
                Some(_) => "i64".to_string(), // u8 / bool / … all flow as i64
            }
        };

        if name == "main" {
            // Ensure main ends with `const 0; ret 0`.  If user wrote an
            // explicit `return;` we already emitted `ret_void`, but the
            // AOT chain needs `ret i64`.  Replace any trailing `ret_void`
            // with `const r=0; ret r`, and append the same if missing.
            if let Some(last) = body.last() {
                if last.op == "ret_void" {
                    body.pop();
                }
            }
            if body.last().is_none_or(|i| i.op != "ret") {
                let r = self.fresh_tmp();
                self.emit(&mut body, "const", Some(&r),
                          vec![Operand::Int(0)], "i64");
                self.emit(&mut body, "ret", None,
                          vec![Operand::Var(r)], "i64");
            }
        } else if !body.iter().any(|i| i.op.starts_with("ret")) {
            // Defensive epilogue: void → `ret_void`; typed → `const 0; ret 0`.
            match return_type.as_deref() {
                Some(_) => {
                    let r = self.fresh_tmp();
                    self.emit(&mut body, "const", Some(&r),
                              vec![Operand::Int(0)], "i64");
                    self.emit(&mut body, "ret", None,
                              vec![Operand::Var(r)], "i64");
                }
                None => {
                    self.emit(&mut body, "ret_void", None, vec![], "void");
                }
            }
        }

        let mut iir_fn = IIRFunction::new(
            &name,
            params.into_iter().map(|(n, _ty)| (n, "i64".to_string())).collect(),
            &actual_return_type,
            body,
        );
        // Override `IIRFunction::new`'s automatic `infer_type_status` —
        // it returns `PartiallyTyped` for Oct because control-flow ops
        // (`label`, `jmp`, `jmp_if_false`, `ret_void`) use `"void"`
        // type hints and `"void"` is NOT in
        // `interpreter_ir::opcodes::CONCRETE_TYPES`.  Every Oct
        // instruction is in fact statically known (no `"any"` hints
        // anywhere), so the function is genuinely fully typed for the
        // JIT's threshold-zero compile path.  Mirrors Brainfuck +
        // Dartmouth BASIC.
        iir_fn.type_status = interpreter_ir::function::FunctionTypeStatus::FullyTyped;
        // Move the accumulated source positions onto the function.
        // The lockstep invariant (one entry per instruction) is
        // enforced by [`emit`]: every push to `body` pairs with a
        // push to `source_map`.  We defensively pad with the fn
        // declaration's own location in case any pre-source_map code
        // path slipped through (this branch is dead today but cheap).
        let body_len = iir_fn.instructions.len();
        while self.source_map.len() < body_len {
            self.source_map.push(node_loc(fn_decl));
        }
        if self.source_map.len() > body_len {
            self.source_map.truncate(body_len);
        }
        iir_fn.source_map = std::mem::take(&mut self.source_map);
        self.functions.push(iir_fn);
        Ok(())
    }

    // ── Statement lowering ─────────────────────────────────────────────────

    fn compile_block(&mut self, block: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<(), OctError>
    {
        for stmt in child_nodes(block) {
            if stmt.rule_name == "stmt" {
                self.compile_stmt(stmt, out)?;
            }
        }
        Ok(())
    }

    fn compile_stmt(&mut self, stmt: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<(), OctError>
    {
        // Tag every instruction emitted while compiling this statement
        // (including from sub-expressions) with the statement's source
        // position.  See `emit`'s documentation for why statement-level
        // granularity is correct for line-based breakpoints.
        self.set_loc(node_loc(stmt));
        // `stmt` wraps exactly one of the *_stmt rules.
        let inner = child_nodes(stmt).into_iter().next()
            .ok_or_else(|| OctError::Malformed("empty stmt".into()))?;
        match inner.rule_name.as_str() {
            "let_stmt"     => self.compile_let(inner, out),
            // Global-level; ignored inside a body on the host.  (Under the
            // Ingot-8 profile `check_ingot8_statements` has already refused it.)
            "static_decl" => Ok(()),
            "assign_stmt" => self.compile_assign(inner, out),
            "return_stmt" => self.compile_return(inner, out),
            "if_stmt" => self.compile_if(inner, out),
            "while_stmt" => self.compile_while(inner, out),
            "loop_stmt" => self.compile_loop(inner, out),
            "break_stmt" => self.compile_break(inner, out),
            "expr_stmt" => self.compile_expr_stmt(inner, out),
            other => Err(OctError::Malformed(format!("unknown stmt `{other}`"))),
        }
    }

    fn compile_let(&mut self, node: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<(), OctError>
    {
        let name = first_name_token(node)
            .ok_or_else(|| OctError::Malformed("let_stmt missing NAME".into()))?;
        let expr = child_nodes(node).into_iter()
            .find(|n| n.rule_name != "type")
            .ok_or_else(|| OctError::Malformed("let_stmt missing initialiser".into()))?;
        let v = self.compile_expr(expr, out)?;
        self.emit(out, "mov", Some(&name), vec![Operand::Var(v)], "i64");
        Ok(())
    }

    fn compile_assign(&mut self, node: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<(), OctError>
    {
        let name = first_name_token(node)
            .ok_or_else(|| OctError::Malformed("assign_stmt missing NAME".into()))?;
        let expr = child_nodes(node).into_iter().next()
            .ok_or_else(|| OctError::Malformed("assign_stmt missing expr".into()))?;
        let v = self.compile_expr(expr, out)?;
        if self.statics.contains(&name) {
            // Assigning a `static` (LANG-FULL O3) — write the module global,
            // not a register, so the new value is visible to other functions
            // and the next call.
            self.emit(out, "global_store", None,
                      vec![Operand::Str(name), Operand::Var(v)], "i64");
        } else {
            self.emit(out, "mov", Some(&name), vec![Operand::Var(v)], "i64");
        }
        Ok(())
    }

    fn compile_return(&mut self, node: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<(), OctError>
    {
        match child_nodes(node).into_iter().next() {
            Some(expr) => {
                let v = self.compile_expr(expr, out)?;
                self.emit(out, "ret", None, vec![Operand::Var(v)], "i64");
            }
            None => {
                self.emit(out, "ret_void", None, vec![], "void");
            }
        }
        Ok(())
    }

    fn compile_if(&mut self, node: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<(), OctError>
    {
        let mut cond: Option<&GrammarASTNode> = None;
        let mut blocks: Vec<&GrammarASTNode> = Vec::new();
        for c in child_nodes(node) {
            if c.rule_name == "block" { blocks.push(c); }
            else if cond.is_none() { cond = Some(c); }
        }
        let cond = cond.ok_or_else(|| OctError::Malformed("if missing cond".into()))?;
        let then_block = blocks.first().copied()
            .ok_or_else(|| OctError::Malformed("if missing then-block".into()))?;
        let else_block = blocks.get(1).copied();

        let cond_v = self.compile_expr(cond, out)?;
        let else_lbl = self.fresh_label("if_else");
        let end_lbl  = self.fresh_label("if_end");

        self.emit(out, "jmp_if_false", None,
            vec![Operand::Var(cond_v), Operand::Var(else_lbl.clone())], "void");
        self.compile_block(then_block, out)?;
        self.emit(out, "jmp", None, vec![Operand::Var(end_lbl.clone())], "void");
        self.emit(out, "label", None, vec![Operand::Var(else_lbl)], "void");
        if let Some(eb) = else_block {
            self.compile_block(eb, out)?;
        }
        self.emit(out, "label", None, vec![Operand::Var(end_lbl)], "void");
        Ok(())
    }

    fn compile_while(&mut self, node: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<(), OctError>
    {
        let mut cond: Option<&GrammarASTNode> = None;
        let mut block: Option<&GrammarASTNode> = None;
        for c in child_nodes(node) {
            if c.rule_name == "block" { block = Some(c); }
            else if cond.is_none() { cond = Some(c); }
        }
        let cond = cond.ok_or_else(|| OctError::Malformed("while missing cond".into()))?;
        let block = block.ok_or_else(|| OctError::Malformed("while missing body".into()))?;

        let top = self.fresh_label("while_top");
        let end = self.fresh_label("while_end");
        self.break_stack.push(end.clone());

        self.emit(out, "label", None, vec![Operand::Var(top.clone())], "void");
        let cond_v = self.compile_expr(cond, out)?;
        self.emit(out, "jmp_if_false", None,
            vec![Operand::Var(cond_v), Operand::Var(end.clone())], "void");
        self.compile_block(block, out)?;
        self.emit(out, "jmp", None, vec![Operand::Var(top)], "void");
        self.emit(out, "label", None, vec![Operand::Var(end)], "void");

        self.break_stack.pop();
        Ok(())
    }

    fn compile_loop(&mut self, node: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<(), OctError>
    {
        let block = child_nodes(node).into_iter()
            .find(|n| n.rule_name == "block")
            .ok_or_else(|| OctError::Malformed("loop missing body".into()))?;
        let top = self.fresh_label("loop_top");
        let end = self.fresh_label("loop_end");
        self.break_stack.push(end.clone());

        self.emit(out, "label", None, vec![Operand::Var(top.clone())], "void");
        self.compile_block(block, out)?;
        self.emit(out, "jmp", None, vec![Operand::Var(top)], "void");
        self.emit(out, "label", None, vec![Operand::Var(end)], "void");

        self.break_stack.pop();
        Ok(())
    }

    fn compile_break(&mut self, _node: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<(), OctError>
    {
        // The type checker doesn't verify break-in-loop today, but a
        // structurally well-formed source can't reach here otherwise
        // (the parser requires `break` to appear inside a block).
        let end = self.break_stack.last().cloned()
            .ok_or_else(|| OctError::Malformed("`break` outside of a loop".into()))?;
        self.emit(out, "jmp", None, vec![Operand::Var(end)], "void");
        Ok(())
    }

    fn compile_expr_stmt(&mut self, node: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<(), OctError>
    {
        let inner = child_nodes(node).into_iter().next()
            .ok_or_else(|| OctError::Malformed("expr_stmt missing expr".into()))?;
        let _ = self.compile_expr(inner, out)?;
        Ok(())
    }

    // ── Expression lowering ───────────────────────────────────────────────

    fn compile_expr(&mut self, node: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<String, OctError>
    {
        match node.rule_name.as_str() {
            "expr" => {
                let inner = child_nodes(node).into_iter().next()
                    .ok_or_else(|| OctError::Malformed("empty expr".into()))?;
                self.compile_expr(inner, out)
            }
            // `&&` / `||` must SHORT-CIRCUIT (LANG-FULL O1): the right operand is
            // evaluated only when the left doesn't already decide the result. They
            // cannot go through `compile_binary` (which eagerly evaluates both sides).
            "or_expr"  => self.compile_short_circuit(node, false, out),
            "and_expr" => self.compile_short_circuit(node, true, out),
            "eq_expr" | "cmp_expr"
            | "add_expr" | "bitwise_expr" => self.compile_binary(node, out),
            "unary_expr" => self.compile_unary(node, out),
            "primary"    => self.compile_primary(node, out),
            _ => {
                // Unknown wrapper — recurse into first child.
                let inner = child_nodes(node).into_iter().next()
                    .ok_or_else(|| OctError::Malformed(format!(
                        "unknown expr rule `{}`", node.rule_name)))?;
                self.compile_expr(inner, out)
            }
        }
    }

    // Explicit loop with an internal break reads clearer than while-let (allow 1.97 while_let_loop).
    #[allow(clippy::while_let_loop)]
    fn compile_binary(&mut self, node: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<String, OctError>
    {
        // Pass-through detection: if there's only one operand child the
        // higher-precedence rule will handle it; recurse.
        let operand_count = node.children.iter().filter(|c| match c {
            ASTNodeOrToken::Node(_) => true,
            ASTNodeOrToken::Token(t) => !is_binary_op_token(&token_kind(t)),
        }).count();
        if operand_count == 1 {
            let first = node.children.iter().find_map(|c| match c {
                ASTNodeOrToken::Node(n) => Some(n),
                _ => None,
            }).ok_or_else(|| OctError::Malformed(format!(
                "{} has no node child", node.rule_name)))?;
            return self.compile_expr(first, out);
        }

        // Walk pairwise: left, op, right, op, right, …
        let mut iter = node.children.iter();
        let first = iter.next().ok_or_else(|| OctError::Malformed(
            format!("empty {}", node.rule_name)))?;
        let mut acc = self.compile_child(first, out)?;

        loop {
            let Some(op_child) = iter.next() else { break; };
            let op_kind = match op_child {
                ASTNodeOrToken::Token(t) => token_kind(t),
                _ => break,
            };
            let Some(rhs_child) = iter.next() else { break; };
            let rhs = self.compile_child(rhs_child, out)?;
            let cir_op = match op_kind.as_str() {
                "PLUS" => "add",
                "MINUS" => "sub",
                "AMP" => "and",
                "PIPE" => "or",
                "CARET" => "xor",
                "EQ_EQ" => "cmp_eq",
                "NEQ" => "cmp_ne",
                "LT" => "cmp_lt",
                "GT" => "cmp_gt",
                "LEQ" => "cmp_le",
                "GEQ" => "cmp_ge",
                // `LAND` / `LOR` no longer reach here — `compile_expr` routes
                // `and_expr` / `or_expr` to `compile_short_circuit` (LANG-FULL O1).
                other => return Err(OctError::Malformed(format!(
                    "unknown operator token `{other}`"))),
            };
            let dest = self.fresh_tmp();
            // LANG-FULL O2 — u8 width & wrap. Oct's only integer type is `u8` (the
            // 8008's byte; see the grammar — `bool` is the only other type), and the
            // language spec says arithmetic "wraps modulo 256". So an arithmetic /
            // bitwise op carries the `u8` type_hint and every backend masks its result
            // mod-2⁸ (the E2 value-mask): `200 + 100 = 44`, not 300. A **comparison**
            // (`cmp_*`) yields a 0/1 `bool` that must NOT be masked (and its operands
            // ride i64 slots), so it stays `i64` — emitting `u8` would mis-type the
            // LLVM `icmp`. (There is no width to *track* here the way Nib does: Oct has
            // exactly one integer width, so every integer op is u8 by construction.)
            let hint = if cir_op.starts_with("cmp_") { "i64" } else { "u8" };
            self.emit(out, cir_op, Some(&dest),
                vec![Operand::Var(acc), Operand::Var(rhs)], hint);
            acc = dest;
        }
        Ok(acc)
    }

    /// Compile a short-circuiting `&&` (`is_and = true`) or `||` chain (LANG-FULL O1).
    ///
    /// `&&` / `||` evaluate the right operand only when the left does not already
    /// decide the result.  This matters once an operand has a side effect — in Oct,
    /// a comparison whose side is a function call that `out`-puts (`f() == 1`): under
    /// the old eager bitwise lowering that call ran unconditionally.  We lower to a
    /// result slot guarded by branches, using only `jmp_if_false` / `jmp` / `label`
    /// (the portable subset every backend lowers — the CLR textual `.il` path has no
    /// `jmp_if_true`).  Single-operand `and_expr`/`or_expr` (no real operator) fall
    /// through to `compile_binary`.
    fn compile_short_circuit(&mut self, node: &GrammarASTNode, is_and: bool,
        out: &mut Vec<IIRInstr>) -> Result<String, OctError>
    {
        let operands: Vec<&GrammarASTNode> = node.children.iter().filter_map(|c| match c {
            ASTNodeOrToken::Node(n) => Some(n),
            _ => None,
        }).collect();
        if operands.len() < 2 {
            // No real `&&`/`||` operator at this level — pass through.
            return self.compile_binary(node, out);
        }

        let result = self.fresh_tmp();
        let end_lbl = self.fresh_label("sc_end");

        // result = first operand
        let v0 = self.compile_expr(operands[0], out)?;
        self.emit(out, "mov", Some(&result), vec![Operand::Var(v0)], "i64");

        for operand in &operands[1..] {
            if is_and {
                // If the accumulator is already false, short-circuit (stays false).
                self.emit(out, "jmp_if_false", None,
                    vec![Operand::Var(result.clone()), Operand::Var(end_lbl.clone())], "void");
                let v = self.compile_expr(operand, out)?;
                self.emit(out, "mov", Some(&result), vec![Operand::Var(v)], "i64");
            } else {
                // `||`: with only `jmp_if_false`, false → evaluate next; true → jump end.
                let eval_lbl = self.fresh_label("sc_eval");
                self.emit(out, "jmp_if_false", None,
                    vec![Operand::Var(result.clone()), Operand::Var(eval_lbl.clone())], "void");
                self.emit(out, "jmp", None, vec![Operand::Var(end_lbl.clone())], "void");
                self.emit(out, "label", None, vec![Operand::Var(eval_lbl)], "void");
                let v = self.compile_expr(operand, out)?;
                self.emit(out, "mov", Some(&result), vec![Operand::Var(v)], "i64");
            }
        }

        self.emit(out, "label", None, vec![Operand::Var(end_lbl)], "void");
        Ok(result)
    }

    fn compile_unary(&mut self, node: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<String, OctError>
    {
        // `unary = (BANG | TILDE) unary | primary`
        let kids: Vec<&ASTNodeOrToken> = node.children.iter().collect();
        let first = kids.first().ok_or_else(|| OctError::Malformed("empty unary".into()))?;
        if let ASTNodeOrToken::Token(t) = first {
            let kind = token_kind(t);
            if kind == "BANG" || kind == "TILDE" {
                let operand = kids.get(1).ok_or_else(|| OctError::Malformed(
                    "unary missing operand".into()))?;
                let v = self.compile_child(operand, out)?;
                let dest = self.fresh_tmp();
                if kind == "TILDE" {
                    // LANG-FULL O2: `~u8` is bitwise complement at the byte width, so
                    // every backend must mask the shared IIR `not` result to 8 bits.
                    self.emit(out, "not", Some(&dest),
                        vec![Operand::Var(v)], "u8");
                    return Ok(dest);
                }

                // LANG-FULL O-!: `!bool` is logical negation, not bitwise complement.
                // Oct booleans are materialised as 0/1 i64 values; lowering through
                // branches keeps the result a portable clean 0/1 instead of `not 0`
                // -> -1 or `not 1` -> -2.
                let false_lbl = self.fresh_label("not_false");
                let end_lbl = self.fresh_label("not_end");
                self.emit(out, "jmp_if_false", None,
                    vec![Operand::Var(v), Operand::Var(false_lbl.clone())], "void");
                self.emit(out, "const", Some(&dest), vec![Operand::Int(0)], "i64");
                self.emit(out, "jmp", None, vec![Operand::Var(end_lbl.clone())], "void");
                self.emit(out, "label", None, vec![Operand::Var(false_lbl)], "void");
                self.emit(out, "const", Some(&dest), vec![Operand::Int(1)], "i64");
                self.emit(out, "label", None, vec![Operand::Var(end_lbl)], "void");
                return Ok(dest);
            }
        }
        // Pass-through.
        self.compile_child(first, out)
    }

    fn compile_primary(&mut self, node: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<String, OctError>
    {
        for child in &node.children {
            match child {
                ASTNodeOrToken::Node(n) => match n.rule_name.as_str() {
                    "intrinsic_call" => return self.compile_intrinsic(n, out),
                    "call_expr"      => return self.compile_call_expr(n, out),
                    "expr"           => return self.compile_expr(n, out),
                    _ => return self.compile_expr(n, out),
                },
                ASTNodeOrToken::Token(t) => {
                    let kind = token_kind(t);
                    if kind == "LPAREN" || kind == "RPAREN" { continue; }
                    return self.compile_token_primary(t, out);
                }
            }
        }
        Err(OctError::Malformed(format!(
            "empty primary node (kids={})", node.children.len())))
    }

    fn compile_token_primary(&mut self, tok: &lexer::token::Token, out: &mut Vec<IIRInstr>)
        -> Result<String, OctError>
    {
        let kind = token_kind(tok);
        // The host lowers a literal that overflows `i64` as `0` (historical
        // behaviour, kept); the Ingot-8 profile refuses it instead.
        let ingot8 = self.profile == OctProfile::Ingot8;
        let lit = |parsed: Result<i64, std::num::ParseIntError>| match parsed {
            Ok(v) => Ok(v),
            Err(_) if ingot8 => Err(OctError::LiteralOutOfRange {
                literal: tok.value.clone(),
                line: tok.line,
            }),
            Err(_) => Ok(0),
        };
        let v = match kind.as_str() {
            "INT_LIT" => lit(tok.value.parse::<i64>())?,
            "HEX_LIT" => lit(i64::from_str_radix(tok.value.trim_start_matches("0x"), 16))?,
            "BIN_LIT" => lit(i64::from_str_radix(tok.value.trim_start_matches("0b"), 2))?,
            "true" => 1,
            "false" => 0,
            "NAME" => {
                // A `static` (LANG-FULL O3) lives in a module global, not a
                // register, so reading it means `global_load "name" -> tmp`.
                if self.statics.contains(&tok.value) {
                    let dest = self.fresh_tmp();
                    self.emit(out, "global_load", Some(&dest),
                              vec![Operand::Str(tok.value.clone())], "i64");
                    return Ok(dest);
                }
                // Bare local identifier — already in a register slot keyed
                // by name (see compile_let / compile_assign / fn param).
                return Ok(tok.value.clone());
            }
            _ => return Err(OctError::Malformed(format!(
                "unknown primary token kind `{kind}`"))),
        };
        let dest = self.fresh_tmp();
        self.emit(out, "const", Some(&dest), vec![Operand::Int(v)], "i64");
        Ok(dest)
    }

    fn compile_child(&mut self, child: &ASTNodeOrToken, out: &mut Vec<IIRInstr>)
        -> Result<String, OctError>
    {
        match child {
            ASTNodeOrToken::Node(n) => self.compile_expr(n, out),
            ASTNodeOrToken::Token(t) => self.compile_token_primary(t, out),
        }
    }

    fn compile_call_expr(&mut self, node: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<String, OctError>
    {
        let name = first_name_token(node)
            .ok_or_else(|| OctError::Malformed("call_expr missing NAME".into()))?;
        let is_void = self.void_fns.contains(&name);
        let mut srcs = vec![Operand::Var(name)];
        if let Some(arg_list) = child_nodes(node).into_iter()
            .find(|n| n.rule_name == "arg_list")
        {
            for c in child_nodes(arg_list) {
                let v = self.compile_expr(c, out)?;
                srcs.push(Operand::Var(v));
            }
        }
        if is_void {
            // A void function call binds NO result — the IIR `call`'s `dest`
            // must be `None` (LLVM rejects `%t = call void @f()`).  The value
            // is never read (the type checker forbids using a void call as an
            // operand), so we return an empty placeholder for the discarding
            // statement context.
            self.emit(out, "call", None, srcs, "void");
            Ok(String::new())
        } else {
            let dest = self.fresh_tmp();
            self.emit(out, "call", Some(&dest), srcs, "i64");
            Ok(dest)
        }
    }

    fn compile_intrinsic(&mut self, node: &GrammarASTNode, out: &mut Vec<IIRInstr>)
        -> Result<String, OctError>
    {
        let name = intrinsic_name(node).unwrap_or_else(|| "?".to_string());

        if self.profile == OctProfile::Ingot8 {
            return self.compile_ingot8_intrinsic(&name, node, out);
        }

        // `out(port, value)` — the 8008 writes `value` to I/O `port` (LANG-FULL
        // O-OUT).  Real hardware has 24 output ports; on the general LANG backends
        // they all collapse to **stdout**, lowered as `call_builtin "print_i64"` —
        // the same print builtin Dartmouth BASIC's `PRINT` uses, already wired on
        // every backend (VM/JIT register it; LLVM `@__print_i64`, JVM `System.out`,
        // CLR `Console.WriteLine`, WASM `env.__print_i64`).  This gives Oct its first
        // *observable* output, so its behaviour can be verified by running — Oct's
        // `main` is void (always exits 0), so the exit code can never witness a
        // computed result.  The `port` argument is a compile-time-constant hardware
        // port selector; with all ports mapped to stdout it has no effect, so we
        // don't evaluate it.
        if name == "out" {
            let arg_nodes = child_nodes(node); // [port_expr, value_expr]
            let value_node = arg_nodes.get(1).ok_or_else(|| {
                OctError::Malformed("out() expects (port, value)".into())
            })?;
            let value = self.compile_expr(value_node, out)?;
            self.emit(out, "call_builtin", None,
                vec![Operand::Var("print_i64".to_string()), Operand::Var(value)], "void");
            // `out` is statement-shaped with no value; return a fresh `0` for the
            // (discarded) expression slot so callers get a valid name.
            let dummy = self.fresh_tmp();
            self.emit(out, "const", Some(&dummy), vec![Operand::Int(0)], "i64");
            return Ok(dummy);
        }

        // The remaining 8008 intrinsics (`in`, `adc`, `sbb`, the rotations,
        // `carry`, `parity`) have no host-backend model and stay rejected on
        // the host profile; the Ingot-8 profile lowers them (see below).
        Err(OctError::Unsupported8008Intrinsic(name))
    }

    /// Lower one intrinsic under [`OctProfile::Ingot8`].
    ///
    /// Every intrinsic becomes `call_builtin <name> <args...>`.  Port
    /// intrinsics validate their port first, then evaluate the value
    /// operand(s) left to right.  A missing operand (only possible for a
    /// hand-built AST; the grammar fixes every arity) is `Malformed`.
    fn compile_ingot8_intrinsic(
        &mut self,
        name: &str,
        node: &GrammarASTNode,
        out: &mut Vec<IIRInstr>,
    ) -> Result<String, OctError> {
        let args = child_nodes(node);
        let line = line_of(node);
        let missing = || OctError::Malformed(format!("{name}() is missing an operand"));
        match name {
            "in" => {
                let port = constant_port("in", args.first().ok_or_else(missing)?)?;
                if !(0..=MAX_IN_PORT).contains(&port) {
                    return Err(OctError::InPortOutOfRange { port, line });
                }
                let dest = self.fresh_tmp();
                self.emit(
                    out,
                    "call_builtin",
                    Some(&dest),
                    vec![Operand::Var(ingot8_in_builtin(port as u8))],
                    "u8",
                );
                Ok(dest)
            }
            "out" => {
                let port = constant_port("out", args.first().ok_or_else(missing)?)?;
                if !OUT_PORTS.contains(&port) {
                    return Err(OctError::OutPortNotEncodable { port, line });
                }
                let value = self.operand(name, args.get(1).ok_or_else(missing)?, out)?;
                self.emit(
                    out,
                    "call_builtin",
                    None,
                    vec![
                        Operand::Var(ingot8_out_builtin(port as u8)),
                        Operand::Var(value),
                    ],
                    "void",
                );
                let dummy = self.fresh_tmp();
                self.emit(out, "const", Some(&dummy), vec![Operand::Int(0)], "i64");
                Ok(dummy)
            }
            "adc" | "sbb" | "rlc" | "rrc" | "ral" | "rar" | "carry" | "parity" => {
                let arity = match name {
                    "adc" | "sbb" => 2,
                    "carry" => 0,
                    _ => 1,
                };
                let mut srcs = vec![Operand::Var(format!("{INGOT8_PREFIX}{name}"))];
                for i in 0..arity {
                    let v = self.operand(name, args.get(i).ok_or_else(missing)?, out)?;
                    srcs.push(Operand::Var(v));
                }
                // Flag results are 0/1 bools; everything else is a byte.
                let hint = if matches!(name, "carry" | "parity") {
                    "i64"
                } else {
                    "u8"
                };
                let dest = self.fresh_tmp();
                self.emit(out, "call_builtin", Some(&dest), srcs, hint);
                Ok(dest)
            }
            other => Err(OctError::Malformed(format!("unknown intrinsic `{other}`"))),
        }
    }

    /// Evaluate one intrinsic operand; a void call (which lowers to the empty
    /// register name) is refused rather than emitted as malformed IIR.
    fn operand(
        &mut self,
        intrinsic: &str,
        node: &GrammarASTNode,
        out: &mut Vec<IIRInstr>,
    ) -> Result<String, OctError> {
        let v = self.compile_expr(node, out)?;
        if v.is_empty() {
            return Err(OctError::VoidOperand {
                intrinsic: intrinsic.to_string(),
                line: line_of(node),
            });
        }
        Ok(v)
    }
}

/// Read a port argument as a compile-time constant.
///
/// A port must be a *bare* integer literal (decimal, `0x..` or `0b..`): the
/// walk descends only through nodes with a single child, so `(3)` or `1 + 2`
/// are refused as non-constant rather than folded.  Values that overflow
/// `i64` saturate to `i64::MAX`, which the range checks then reject.
fn constant_port(intrinsic: &str, node: &GrammarASTNode) -> Result<i64, OctError> {
    let line = line_of(node);
    let mut cur = node;
    loop {
        if cur.children.len() != 1 {
            break;
        }
        match &cur.children[0] {
            ASTNodeOrToken::Node(n) => cur = n,
            ASTNodeOrToken::Token(t) => {
                let v = match token_kind(t).as_str() {
                    "INT_LIT" => t.value.parse::<i64>().ok(),
                    "HEX_LIT" => i64::from_str_radix(t.value.trim_start_matches("0x"), 16).ok(),
                    "BIN_LIT" => i64::from_str_radix(t.value.trim_start_matches("0b"), 2).ok(),
                    _ => {
                        return Err(OctError::NonConstantPort {
                            intrinsic: intrinsic.to_string(),
                            line,
                        })
                    }
                };
                return Ok(v.unwrap_or(i64::MAX));
            }
        }
    }
    Err(OctError::NonConstantPort {
        intrinsic: intrinsic.to_string(),
        line,
    })
}

// ===========================================================================
// AST helpers
// ===========================================================================

fn child_nodes(node: &GrammarASTNode) -> Vec<&GrammarASTNode> {
    node.children.iter().filter_map(|c| match c {
        ASTNodeOrToken::Node(n) => Some(n),
        _ => None,
    }).collect()
}

fn first_name_token(node: &GrammarASTNode) -> Option<String> {
    for c in &node.children {
        if let ASTNodeOrToken::Token(t) = c {
            if token_kind(t) == "NAME" {
                return Some(t.value.clone());
            }
        }
    }
    None
}

fn token_kind(t: &lexer::token::Token) -> String {
    t.effective_type_name().to_string()
}

fn is_binary_op_token(kind: &str) -> bool {
    matches!(kind,
        "LOR" | "LAND" | "EQ_EQ" | "NEQ" | "LT" | "GT" | "LEQ" | "GEQ"
        | "PLUS" | "MINUS" | "AMP" | "PIPE" | "CARET"
    )
}

fn extract_params(fn_decl: &GrammarASTNode) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some(plist) = child_nodes(fn_decl).into_iter()
        .find(|n| n.rule_name == "param_list") else { return out; };
    for p in child_nodes(plist) {
        if p.rule_name != "param" { continue; }
        let Some(name) = first_name_token(p) else { continue; };
        // V1 represents every Oct type as `i64` at the IIR level (u8 and
        // bool both fit; type-check has already verified usage).
        out.push((name, "i64".to_string()));
    }
    out
}

fn extract_return_type(fn_decl: &GrammarASTNode) -> Option<String> {
    let mut saw_arrow = false;
    for c in &fn_decl.children {
        match c {
            ASTNodeOrToken::Token(t) if token_kind(t) == "ARROW" => saw_arrow = true,
            ASTNodeOrToken::Node(n) if saw_arrow && n.rule_name == "type" => {
                return first_name_token(n);
            }
            _ => {}
        }
    }
    None
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn ops(m: &IIRModule, fn_name: &str) -> Vec<String> {
        m.functions.iter().find(|f| f.name == fn_name).unwrap()
            .instructions.iter().map(|i| i.op.clone()).collect()
    }

    #[test]
    fn compiles_minimal_main() {
        let m = compile_source("fn main() { }", "test").expect("ok");
        assert_eq!(m.entry_point.as_deref(), Some("main"));
        let main = m.functions.iter().find(|f| f.name == "main").expect("main");
        assert_eq!(main.return_type, "i64",
                   "main must be rewritten to i64 for AOT");
        // body must end in `ret`.
        assert_eq!(main.instructions.last().unwrap().op, "ret");
    }

    #[test]
    fn compiles_let_and_arithmetic() {
        let src = "fn main() { let x: u8 = 30; let y: u8 = x + 12; }";
        let m = compile_source(src, "test").expect("ok");
        let o = ops(&m, "main");
        assert!(o.contains(&"const".to_string()));
        assert!(o.contains(&"add".to_string()));
        assert!(o.contains(&"mov".to_string()));
    }

    /// The `(op, type_hint)` pairs of a function's body — for asserting the O2 widths.
    fn op_hints(m: &IIRModule, fn_name: &str) -> Vec<(String, String)> {
        m.functions.iter().find(|f| f.name == fn_name).unwrap()
            .instructions.iter().map(|i| (i.op.clone(), i.type_hint.clone())).collect()
    }

    #[test]
    fn o2_arithmetic_carries_u8_hint_so_it_wraps() {
        // LANG-FULL O2: Oct's only integer type is u8, and arithmetic wraps mod-256, so
        // an `add`/`sub`/bitwise op must carry the `u8` type_hint (the backends then mask
        // the result). A `cmp_*` stays `i64` (its 0/1 bool result must not be masked).
        let m = compile_source(
            "fn main() { let x: u8 = 200 + 100; if x == 44 { let y: u8 = 1; } }",
            "test",
        ).expect("ok");
        let oh = op_hints(&m, "main");
        assert!(oh.iter().any(|(op, h)| op == "add" && h == "u8"),
            "Oct `add` must carry the u8 hint so it wraps; got: {oh:?}");
        assert!(oh.iter().any(|(op, h)| op == "cmp_eq" && h == "i64"),
            "Oct `cmp_eq` must stay i64 (its bool result is unmasked); got: {oh:?}");
    }

    #[test]
    fn o2_bitwise_not_carries_u8_hint() {
        // LANG-FULL O2: `~` lowers to the IIR `not` op with the `u8` hint so the
        // complement masks to 8 bits (`~0u8 = 255`), not the i64 all-ones (`-1`).
        let m = compile_source("fn main() { let x: u8 = ~0; }", "test").expect("ok");
        let oh = op_hints(&m, "main");
        assert!(oh.iter().any(|(op, h)| op == "not" && h == "u8"),
            "Oct `~` must lower to a u8-hinted `not`; got: {oh:?}");
    }

    #[test]
    fn o3_static_read_lowers_to_global_load() {
        // LANG-FULL O3: reading a top-level `static` must emit `global_load`
        // (a module global), never a bare register reference.
        let src = "static counter: u8 = 40; \
                   fn main() { out(1, counter); }";
        let m = compile_source(src, "test").expect("ok");
        let o = ops(&m, "main");
        assert!(o.contains(&"global_load".to_string()),
            "reading a static must lower to global_load; got: {o:?}");
    }

    #[test]
    fn o3_static_write_lowers_to_global_store() {
        // LANG-FULL O3: assigning a `static` must emit `global_store`, not a
        // register `mov` (which would be invisible to other functions).
        let src = "static counter: u8 = 0; \
                   fn bump() { counter = counter + 1; } \
                   fn main() { }";
        let m = compile_source(src, "test").expect("ok");
        let o = ops(&m, "bump");
        assert!(o.contains(&"global_store".to_string()),
            "assigning a static must lower to global_store; got: {o:?}");
        // The read inside `counter + 1` is also a global_load.
        assert!(o.contains(&"global_load".to_string()),
            "reading a static inside bump must lower to global_load; got: {o:?}");
    }

    #[test]
    fn o3_main_initialises_statics_first() {
        // The static's declared initialiser runs once at the top of `main`,
        // before any user statement — so `main`'s FIRST emitted op for a
        // `static counter: u8 = 40;` program is the const, immediately
        // followed by the `global_store` that seeds the global.
        let src = "static counter: u8 = 40; \
                   fn main() { out(1, counter); }";
        let m = compile_source(src, "test").expect("ok");
        let o = ops(&m, "main");
        assert_eq!(o.first().map(String::as_str), Some("const"),
            "main must start by materialising the static initialiser; got: {o:?}");
        // The init store precedes the first read of the static.
        let store_idx = o.iter().position(|op| op == "global_store");
        let load_idx = o.iter().position(|op| op == "global_load");
        assert!(store_idx.is_some() && load_idx.is_some(),
            "main must both seed (store) and read (load) the static; got: {o:?}");
        assert!(store_idx < load_idx,
            "the initialiser store must precede any read of the static; got: {o:?}");
    }

    #[test]
    fn void_call_binds_no_result_register() {
        // A call to a void-returning user function must emit a `call` whose
        // `dest` is `None`.  Binding a result (`%t = call void @f()`) is
        // malformed LLVM ("instructions returning void cannot have a name");
        // this was a latent bug the O3 proof's `bump()` surfaced — every prior
        // Oct program only ever called the non-void `side()`.
        let src = "fn act() { let x: u8 = 1; } \
                   fn main() { act(); }";
        let m = compile_source(src, "test").expect("ok");
        let call = m.functions.iter().find(|f| f.name == "main").unwrap()
            .instructions.iter().find(|i| i.op == "call")
            .expect("main must contain a call to act()");
        assert!(call.dest.is_none(),
            "a void call must not bind a result register; got dest={:?}", call.dest);
        assert_eq!(call.type_hint, "void");
    }

    #[test]
    fn non_void_call_still_binds_result() {
        // The void fix must not regress value-returning calls: `side()`
        // returns u8, so its call keeps a `dest` (its result feeds `let v`).
        let src = "fn side() -> u8 { return 5; } \
                   fn main() { let v: u8 = side(); }";
        let m = compile_source(src, "test").expect("ok");
        let call = m.functions.iter().find(|f| f.name == "main").unwrap()
            .instructions.iter().find(|i| i.op == "call")
            .expect("main must contain a call to side()");
        assert!(call.dest.is_some(),
            "a value-returning call must bind a result register; got dest=None");
    }

    #[test]
    fn o3_locals_are_unaffected_by_statics() {
        // A `let` local must still lower to a register `mov` — only declared
        // statics route through globals. (Guards against the read site
        // mis-classifying every NAME as a global.)
        let src = "static s: u8 = 1; \
                   fn main() { let x: u8 = 5; x = x + 1; }";
        let m = compile_source(src, "test").expect("ok");
        let o = ops(&m, "main");
        assert!(o.contains(&"mov".to_string()),
            "a plain local `let`/assign must still use mov; got: {o:?}");
    }

    #[test]
    fn compiles_if_else() {
        let src = "fn main() { let x: u8 = 0; if x == 0 { x = 1; } else { x = 2; } }";
        let m = compile_source(src, "test").expect("ok");
        let o = ops(&m, "main");
        assert!(o.contains(&"cmp_eq".to_string()));
        assert!(o.contains(&"jmp_if_false".to_string()));
        assert!(o.contains(&"jmp".to_string()));
        assert!(o.iter().filter(|op| *op == "label").count() >= 2);
    }

    #[test]
    fn compiles_while_loop() {
        let src = "fn main() { let n: u8 = 0; while n < 10 { n = n + 1; } }";
        let m = compile_source(src, "test").expect("ok");
        let o = ops(&m, "main");
        assert!(o.contains(&"cmp_lt".to_string()));
        assert!(o.contains(&"jmp_if_false".to_string()));
    }

    #[test]
    fn compiles_loop_break() {
        let src = "fn main() { loop { break; } }";
        let m = compile_source(src, "test").expect("ok");
        let o = ops(&m, "main");
        // loop_top label + loop_end label + body jmp + epilogue.
        assert!(o.iter().filter(|op| *op == "label").count() >= 2);
        assert!(o.contains(&"jmp".to_string()));
    }

    #[test]
    fn compiles_cross_function_call() {
        let src = "fn add(a: u8, b: u8) -> u8 { return a + b; } \
                   fn main() { let x: u8 = add(1, 2); }";
        let m = compile_source(src, "test").expect("ok");
        let main_o = ops(&m, "main");
        assert!(main_o.contains(&"call".to_string()),
                "main must contain a call instruction; got {main_o:?}");
        let add_o = ops(&m, "add");
        assert!(add_o.contains(&"add".to_string()));
        assert!(add_o.contains(&"ret".to_string()));
    }

    #[test]
    fn rejects_8008_intrinsic() {
        let src = "fn main() { let x: u8 = in(1); }";
        let err = compile_source(src, "test").unwrap_err();
        match err {
            OctError::Unsupported8008Intrinsic(name) => assert_eq!(name, "in"),
            other => panic!("expected Unsupported8008Intrinsic, got {other:?}"),
        }
    }

    #[test]
    fn rejects_carry_intrinsic() {
        let src = "fn main() { let b: bool = carry(); }";
        let err = compile_source(src, "test").unwrap_err();
        assert!(matches!(err, OctError::Unsupported8008Intrinsic(_)));
    }

    #[test]
    fn rejects_type_error() {
        // u8 → bool not allowed.
        let src = "fn main() { let x: u8 = 5; let y: bool = x; }";
        let err = compile_source(src, "test").unwrap_err();
        assert!(matches!(err, OctError::Type(_)),
                "expected Type error, got {err:?}");
    }

    #[test]
    fn rejects_parse_error() {
        let err = compile_source("fn main(", "test").unwrap_err();
        assert!(matches!(err, OctError::Parse(_)));
    }

    /// Recursion: type checker accepts it, and the IIR compiler emits the
    /// `call` opcode normally — the AOT chain's cross-function reloc patch
    /// from PR #3331 handles self-calls.
    #[test]
    fn compiles_recursive_function() {
        let src = "fn fact(n: u8) -> u8 { \
                     if n == 0 { return 1; } \
                     return n + fact(n); \
                   } \
                   fn main() { let x: u8 = fact(5); }";
        let m = compile_source(src, "test").expect("ok");
        // fact must contain at least one `call` to itself.
        let fact_o = ops(&m, "fact");
        assert!(fact_o.contains(&"call".to_string()),
                "fact must self-call; got {fact_o:?}");
    }

    // ── Source-map invariants (OCT05 — debugger prerequisite) ──────────

    #[test]
    fn source_map_lockstep_with_instructions() {
        // Every function's source_map must have exactly one entry per
        // instruction.  Without this invariant, the debugger's
        // sidecar can't map a paused IIR PC back to a source line.
        let m = compile_source(
            "fn main() { let x: u8 = 30; let y: u8 = 12; }",
            "test",
        ).expect("ok");
        for f in &m.functions {
            assert_eq!(
                f.source_map.len(),
                f.instructions.len(),
                "fn {} source_map ({}) must be lockstep with instructions ({})",
                f.name, f.source_map.len(), f.instructions.len(),
            );
        }
    }

    #[test]
    fn source_map_carries_real_line_numbers() {
        // The compiler should thread real source positions through the
        // emitted IIR, not just SYNTHETIC (line=0, col=0).  Without
        // real positions, line-based breakpoints cannot resolve.
        //
        // We construct a 3-line program and assert that at least one
        // instruction is tagged with each non-empty line.
        let src = "fn main() {\n\
                   let x: u8 = 30;\n\
                   let y: u8 = 12;\n\
                   }\n";
        let m = compile_source(src, "test").expect("ok");
        let main = m.functions.iter().find(|f| f.name == "main").unwrap();
        let lines_seen: std::collections::BTreeSet<u32> = main.source_map.iter()
            .filter(|l| **l != SourceLoc::SYNTHETIC)
            .map(|l| l.line)
            .collect();
        // We expect at least lines 2 and 3 to be tagged (the two let
        // statements).  The synthesised main epilogue may carry line 1
        // (the fn declaration) or be SYNTHETIC — either is acceptable.
        assert!(lines_seen.contains(&2),
            "expected line 2 (first let stmt) to appear in source_map; got: {lines_seen:?}");
        assert!(lines_seen.contains(&3),
            "expected line 3 (second let stmt) to appear in source_map; got: {lines_seen:?}");
    }

    #[test]
    fn out_intrinsic_lowers_to_print_i64() {
        // LANG-FULL O-OUT: `out(port, value)` prints `value` to stdout via
        // `call_builtin "print_i64"` (the value, not the port).
        let m = compile_source("fn main() { out(1, 200); }", "test").expect("ok");
        let body = &m.functions[0].instructions;
        let has_print = body.iter().any(|i| i.op == "call_builtin"
            && matches!(i.srcs.first(), Some(Operand::Var(n)) if n == "print_i64"));
        assert!(has_print, "out() must emit call_builtin print_i64; got {body:?}");
        // The printed value 200 is materialised.
        assert!(body.iter().any(|i| i.op == "const"
            && matches!(i.srcs.first(), Some(Operand::Int(200)))),
            "the printed value 200 must be a const; got {body:?}");
    }

    #[test]
    fn out_of_computed_value() {
        // `out(1, 100 + 100)` computes the value first (an `add`), then prints it.
        let m = compile_source("fn main() { out(1, 100 + 100); }", "test").expect("ok");
        let body = &m.functions[0].instructions;
        assert!(body.iter().any(|i| i.op == "add"), "out() arg must compute via add; got {body:?}");
        assert!(body.iter().any(|i| i.op == "call_builtin"
            && matches!(i.srcs.first(), Some(Operand::Var(n)) if n == "print_i64")),
            "out() must print the computed value; got {body:?}");
    }

    #[test]
    fn other_intrinsics_still_rejected() {
        // Only `out` is wired (it's the output port). `in` and the arithmetic/rotation
        // intrinsics have no general-backend model yet and stay cleanly rejected.
        for src in [
            "fn main() { let x: u8 = in(1); }",
            "fn main() { let x: u8 = adc(1, 2); }",
            "fn main() { let x: u8 = rlc(1); }",
        ] {
            let err = compile_source(src, "test").unwrap_err();
            assert!(matches!(err, OctError::Unsupported8008Intrinsic(_)),
                "expected Unsupported8008Intrinsic for {src:?}; got {err:?}");
        }
    }

    #[test]
    fn logical_and_short_circuits() {
        // LANG-FULL O1: `a && b` lowers to a result slot guarded by a `jmp_if_false`
        // BEFORE the right operand — so the right side runs only when the left is true.
        // The two operands are comparisons (`cmp_eq`); the second must be emitted AFTER
        // the short-circuit guard.
        let m = compile_source(
            "fn main() { if 1 == 2 && 3 == 4 { out(1, 1); } else { out(1, 0); } }", "test",
        ).expect("ok");
        let ops: Vec<&str> = m.functions.iter().find(|f| f.name == "main").unwrap()
            .instructions.iter().map(|i| i.op.as_str()).collect();
        let first_guard = ops.iter().position(|o| *o == "jmp_if_false").expect("a jmp_if_false");
        let cmps: Vec<usize> =
            ops.iter().enumerate().filter(|(_, o)| **o == "cmp_eq").map(|(i, _)| i).collect();
        assert_eq!(cmps.len(), 2, "both operands compiled; got {ops:?}");
        assert!(cmps[1] > first_guard,
            "right operand must be guarded by the short-circuit jmp_if_false; got {ops:?}");
        // The old eager lowering used a bitwise `and` on the two bools — must be gone.
        assert!(!ops.contains(&"and"),
            "&& must not lower to an eager bitwise `and`; got {ops:?}");
    }

    #[test]
    fn logical_or_short_circuits() {
        let m = compile_source(
            "fn main() { if 1 == 1 || 3 == 4 { out(1, 1); } else { out(1, 0); } }", "test",
        ).expect("ok");
        let ops: Vec<&str> = m.functions.iter().find(|f| f.name == "main").unwrap()
            .instructions.iter().map(|i| i.op.as_str()).collect();
        assert!(ops.contains(&"jmp_if_false"), "|| must emit a short-circuit guard; got {ops:?}");
        assert!(ops.contains(&"jmp"), "|| must emit the short-circuit jump; got {ops:?}");
        assert!(!ops.contains(&"or"), "|| must not lower to an eager bitwise `or`; got {ops:?}");
    }

    #[test]
    fn logical_not_lowers_to_truthiness_branch() {
        let m = compile_source(
            "fn main() { if !(1 == 2) { out(1, 42); } else { out(1, 0); } }", "test",
        ).expect("ok");
        let body = &m.functions.iter().find(|f| f.name == "main").unwrap().instructions;
        let ops: Vec<&str> = body.iter().map(|i| i.op.as_str()).collect();
        assert!(ops.contains(&"jmp_if_false"), "! must test truthiness via branch; got {ops:?}");
        assert!(ops.contains(&"jmp"), "! must skip the false arm after emitting 0; got {ops:?}");
        assert!(ops.contains(&"label"), "! must join the branch result; got {ops:?}");
        assert!(!ops.contains(&"not"),
            "! must not lower to bitwise not (`not 0` = -1, `not 1` = -2); got {ops:?}");
        let const_values: Vec<i64> = body.iter().filter_map(|i| {
            if i.op == "const" {
                match i.srcs.first() {
                    Some(Operand::Int(v)) => Some(*v),
                    _ => None,
                }
            } else {
                None
            }
        }).collect();
        assert!(const_values.contains(&0), "! lowering must materialise false as 0");
        assert!(const_values.contains(&1), "! lowering must materialise true as 1");
    }

    #[test]
    fn typed_function_return_materialises_as_i64() {
        // A non-void user function's signature must be `i64` (not the narrow source
        // `u8`), matching the i64 value its body returns — else the IIR-to-LLVM backend
        // emits `define i8 @f()` and the `ret` mismatches (LANG-FULL O1 fix).
        let m = compile_source("fn answer() -> u8 { return 42; } fn main() { out(1, answer()); }", "test")
            .expect("ok");
        let f = m.functions.iter().find(|f| f.name == "answer").expect("answer fn");
        assert_eq!(f.return_type, "i64", "a typed return must materialise as i64; got {:?}", f.return_type);
    }

    // ------------------------------------------------------------------
    // Ingot-8 profile (ING07 I8-07)
    // ------------------------------------------------------------------

    use coding_adventures_oct_parser::parse_oct;

    fn i8(src: &str) -> Result<IIRModule, OctError> {
        compile_source_with_profile(src, "t", OctProfile::Ingot8)
    }

    /// `(builtin name, register args, dest, type_hint)` of every
    /// `call_builtin` in `main`.
    fn builtins(m: &IIRModule) -> Vec<(String, Vec<String>, Option<String>, String)> {
        let main = m.functions.iter().find(|f| f.name == "main").unwrap();
        main.instructions
            .iter()
            .filter(|i| i.op == "call_builtin")
            .map(|i| {
                let name = match i.srcs.first() {
                    Some(Operand::Var(n)) => n.clone(),
                    other => panic!("builtin name must be a Var, got {other:?}"),
                };
                let args = i.srcs[1..]
                    .iter()
                    .map(|o| match o {
                        Operand::Var(v) => v.clone(),
                        other => panic!("builtin args must be registers, got {other:?}"),
                    })
                    .collect();
                (name, args, i.dest.clone(), i.type_hint.clone())
            })
            .collect()
    }

    /// The value the register `name` holds, when `main` defines it with a
    /// `const` (follows one `mov`).
    fn const_of(m: &IIRModule, name: &str) -> Option<i64> {
        let main = m.functions.iter().find(|f| f.name == "main").unwrap();
        let mut name = name.to_string();
        // At most a few hops: `mov b, _t1` then `const _t1, 9`.
        for _ in 0..4 {
            let def = main
                .instructions
                .iter()
                .find(|i| i.dest.as_deref() == Some(name.as_str()))?;
            match (def.op.as_str(), def.srcs.first()) {
                ("const", Some(Operand::Int(v))) => return Some(*v),
                ("mov", Some(Operand::Var(v))) => name = v.clone(),
                _ => return None,
            }
        }
        None
    }

    fn chain_src(calls: usize) -> String {
        // main -> f1 -> f2 -> ... -> f<calls>  (exactly `calls` calls below main)
        let mut s = String::new();
        for i in 1..=calls {
            if i < calls {
                s += &format!("fn f{i}() {{ f{}(); }}\n", i + 1);
            } else {
                s += &format!("fn f{i}() {{ }}\n");
            }
        }
        s += if calls == 0 {
            "fn main() { }"
        } else {
            "fn main() { f1(); }"
        };
        s
    }

    #[test]
    fn default_profile_is_host() {
        assert_eq!(OctProfile::default(), OctProfile::Host);
    }

    #[test]
    fn host_profile_explicit_matches_default_byte_for_byte() {
        let src = "fn main() { out(1, 200); let a: u8 = 3; out(3, a + 1); }";
        let a = compile_source(src, "t").unwrap();
        let b = compile_source_with_profile(src, "t", OctProfile::Host).unwrap();
        assert_eq!(format!("{a:?}"), format!("{b:?}"));
    }

    #[test]
    fn host_profile_still_refuses_other_intrinsics_and_allows_recursion() {
        let err =
            compile_source_with_profile("fn main() { let x: u8 = in(1); }", "t", OctProfile::Host)
                .unwrap_err();
        assert!(matches!(err, OctError::Unsupported8008Intrinsic(ref n) if n == "in"));
        compile_source_with_profile(
            "fn f(n: u8) -> u8 { if n == 0 { return 0; } return f(n - 1); } fn main() { let x: u8 = f(3); }",
            "t", OctProfile::Host).expect("host allows recursion");
    }

    #[test]
    fn host_profile_keeps_its_lax_behaviours() {
        // Host leaves these as they were; only the Ingot-8 profile refuses them.
        compile_source("fn f() { static q: u8 = 1; } fn main() { }", "t")
            .expect("host drops a body-level static");
        let m = compile_source("fn main() { let x: u8 = 99999999999999999999; }", "t")
            .expect("host lowers an overflowing literal");
        assert!(m.functions[0]
            .instructions
            .iter()
            .any(|i| i.op == "const" && matches!(i.srcs.first(), Some(Operand::Int(0)))));
        // Chains longer than the 8008 stack, and a source over the Ingot-8 cap.
        compile_source(&chain_src(20), "t").expect("host has no call-depth limit");
        let big = format!("fn main() {{ }}{}", " ".repeat(MAX_SOURCE_BYTES + 10));
        compile_source(&big, "t").expect("host has no source-size cap");
    }

    #[test]
    fn ingot8_lowers_every_intrinsic_with_exact_operands_and_hints() {
        let src = "fn main() {
            let a: u8 = in(3);
            let b: u8 = 9;
            let c: u8 = adc(a, b);
            let d: u8 = sbb(a, b);
            let e: u8 = rlc(a);
            let f: u8 = rrc(a);
            let g: u8 = ral(a);
            let h: u8 = rar(a);
            let i: bool = carry();
            let j: bool = parity(b);
            out(17, c);
            out(21, d);
        }";
        let m = i8(src).expect("lowers");
        let got = builtins(&m);
        let names: Vec<&str> = got.iter().map(|b| b.0.as_str()).collect();
        assert_eq!(
            names,
            [
                "ingot8_in_3",
                "ingot8_adc",
                "ingot8_sbb",
                "ingot8_rlc",
                "ingot8_rrc",
                "ingot8_ral",
                "ingot8_rar",
                "ingot8_carry",
                "ingot8_parity",
                "ingot8_out_17",
                "ingot8_out_21",
            ]
        );
        // `in` has a result register and no args, and is a byte.
        assert!(got[0].2.is_some());
        let a_reg = "a".to_string(); // `let a` lives in a register named `a`
        assert!(got[0].1.is_empty());
        assert_eq!(got[0].3, "u8");
        // adc/sbb: operands are (a, b) in that order; `b` is the const 9.
        for k in [1usize, 2] {
            assert_eq!(got[k].1.len(), 2);
            assert_eq!(got[k].1[0], a_reg, "first operand is `a`");
            assert_eq!(const_of(&m, &got[k].1[1]), Some(9), "second operand is `b`");
            assert_eq!(got[k].3, "u8");
        }
        // Rotates take `a` and produce bytes.
        for rotate in &got[3..=6] {
            assert_eq!(rotate.1, std::slice::from_ref(&a_reg));
            assert!(rotate.2.is_some());
            assert_eq!(rotate.3, "u8");
        }
        // carry(): no args, 0/1 result; parity(b): one arg, 0/1 result.
        assert!(got[7].1.is_empty() && got[7].2.is_some() && got[7].3 == "i64");
        assert_eq!(const_of(&m, &got[8].1[0]), Some(9));
        assert!(got[8].2.is_some() && got[8].3 == "i64");
        // out: exactly the value register, no dest, void.  The values are the
        // results of adc (c) and sbb (d), whose registers are the dests above.
        assert_eq!(got[9].1, ["c"]);
        assert_eq!(got[10].1, ["d"]);
        let main = &m.functions[0];
        for (local, src) in [("c", &got[1]), ("d", &got[2])] {
            assert!(main.instructions.iter().any(|i| i.op == "mov"
                && i.dest.as_deref() == Some(local)
                && matches!(i.srcs.first(), Some(Operand::Var(v)) if Some(v) == src.2.as_ref())),
                "`{local}` must hold the builtin's result");
        }
        assert!(got[9].2.is_none() && got[10].2.is_none());
        assert_eq!(got[9].3, "void");
    }

    #[test]
    fn ingot8_out_value_is_a_real_register_never_empty() {
        let m = i8("fn main() { out(17, 5 + 6); }").unwrap();
        let got = builtins(&m);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].1.len(), 1);
        assert!(!got[0].1[0].is_empty());
        let main = &m.functions[0];
        assert!(main
            .instructions
            .iter()
            .any(|i| i.op == "add" && i.dest.as_deref() == Some(got[0].1[0].as_str())));
        assert!(!main
            .instructions
            .iter()
            .any(|i| matches!(i.srcs.first(), Some(Operand::Var(n)) if n == "print_i64")));
    }

    #[test]
    fn ingot8_bool_operands_are_legal_oct() {
        // OCT00: a bool may be used wherever a u8 is expected.
        let m = i8(
            "fn main() { let a: u8 = adc(true, false); out(17, carry()); \
                    let p: bool = parity(true); }",
        )
        .expect("bool coerces to u8");
        let names: Vec<String> = builtins(&m).into_iter().map(|b| b.0).collect();
        assert_eq!(
            names,
            [
                "ingot8_adc",
                "ingot8_carry",
                "ingot8_out_17",
                "ingot8_parity"
            ]
        );
    }

    #[test]
    fn ingot8_ports_accept_hex_binary_and_leading_zero_literals() {
        let m = i8("fn main() { let a: u8 = in(0b101); out(0x11, a); out(0x15, a); }").unwrap();
        let names: Vec<String> = builtins(&m).into_iter().map(|b| b.0).collect();
        assert_eq!(names, ["ingot8_in_5", "ingot8_out_17", "ingot8_out_21"]);
        for lit in ["007", "0x07", "7"] {
            let m = i8(&format!("fn main() {{ let a: u8 = in({lit}); }}")).unwrap();
            assert_eq!(builtins(&m)[0].0, "ingot8_in_7", "{lit}");
        }
    }

    #[test]
    fn ingot8_uppercase_hex_prefix_is_not_a_literal() {
        // `0X7` is not an Oct hex literal: it lexes as `0` then the name `X7`.
        let err = i8("fn main() { let a: u8 = in(0X7); }").unwrap_err();
        assert!(
            matches!(
                err,
                OctError::Parse(_) | OctError::Lex { .. } | OctError::Type(_)
            ),
            "{err:?}"
        );
    }

    #[test]
    fn ingot8_all_in_ports_zero_to_seven() {
        for p in 0..=7u8 {
            let m = i8(&format!("fn main() {{ let a: u8 = in({p}); }}")).unwrap();
            assert_eq!(builtins(&m)[0].0, ingot8_in_builtin(p));
        }
    }

    #[test]
    fn ingot8_non_constant_port_is_typed_error_with_line() {
        for src in [
            "fn main() {\n let p: u8 = 1;\n let a: u8 = in(p);\n}",
            "fn main() {\n let p: u8 = 17;\n out(p, 1);\n}",
            "fn main() {\n\n out(16 + 1, 1);\n}",
            "fn main() {\n\n let a: u8 = in((3));\n}",
            "fn main() {\n\n out(true, 1);\n}",
        ] {
            let err = i8(src).unwrap_err();
            match &err {
                OctError::NonConstantPort { line, .. } => assert_eq!(*line, 3, "{src}"),
                other => panic!("{src}: {other:?}"),
            }
            assert!(format!("{err}").contains("integer literal"));
            assert!(format!("{err}").contains("line 3"));
        }
    }

    #[test]
    fn ingot8_in_port_out_of_range() {
        for (p, shown) in [("8", 8), ("255", 255), ("0x10", 16)] {
            let err = i8(&format!("fn main() {{\n let a: u8 = in({p});\n}}")).unwrap_err();
            assert!(
                matches!(err, OctError::InPortOutOfRange { port, line: 2 } if port == shown),
                "{p}: {err:?}"
            );
        }
        assert!(format!("{}", OctError::InPortOutOfRange { port: 9, line: 4 }).contains("0..=7"));
    }

    #[test]
    fn ingot8_out_port_outside_17_and_21() {
        for p in [
            "0", "1", "3", "8", "16", "18", "20", "22", "25", "29", "255",
        ] {
            let err = i8(&format!("fn main() {{\n out({p}, 1);\n}}")).unwrap_err();
            assert!(
                matches!(err, OctError::OutPortNotEncodable { line: 2, .. }),
                "{p}: {err:?}"
            );
        }
        assert!(
            format!("{}", OctError::OutPortNotEncodable { port: 3, line: 1 }).contains("17 and 21")
        );
    }

    #[test]
    fn ingot8_huge_port_literal_is_the_specific_range_error() {
        // The literal saturates to i64::MAX, which is out of range for both.
        for src in [
            "fn main() { let a: u8 = in(0xFFFFFFFFFFFFFFFFFFFF); }",
            "fn main() { let a: u8 = in(99999999999999999999999); }",
        ] {
            assert!(
                matches!(
                    i8(src).unwrap_err(),
                    OctError::InPortOutOfRange { port: i64::MAX, .. }
                ),
                "{src}"
            );
        }
        assert!(matches!(
            i8("fn main() { out(99999999999999999999999, 1); }").unwrap_err(),
            OctError::OutPortNotEncodable { port: i64::MAX, .. }
        ));
    }

    #[test]
    fn ingot8_out_as_a_value_is_refused() {
        for src in [
            "fn main() {\n\n out(17, out(21, 1));\n}",
            "fn main() {\n\n let x: u8 = out(17, 1);\n}",
            "fn main() {\n\n if out(17, 1) { }\n}",
        ] {
            let err = i8(src).unwrap_err();
            assert!(
                matches!(err, OctError::OutUsedAsValue { line: 3 }),
                "{src}: {err:?}"
            );
            assert!(format!("{err}").contains("no value"));
        }
        // The statement form stays legal.
        i8("fn main() { out(17, 1); out(21, 2); }").unwrap();
    }

    #[test]
    fn ingot8_void_operand_is_refused() {
        let err = i8("fn v() { } fn main() {\n\n out(17, v());\n}").unwrap_err();
        assert!(
            matches!(&err, OctError::VoidOperand { intrinsic, line: 3 } if intrinsic == "out"),
            "{err:?}"
        );
        let err = i8("fn v() { } fn main() { let a: u8 = adc(v(), 1); }").unwrap_err();
        assert!(matches!(&err, OctError::VoidOperand { intrinsic, .. } if intrinsic == "adc"));
        assert!(format!("{err}").contains("returns nothing"));
    }

    #[test]
    fn ingot8_overflowing_literal_is_refused() {
        let err = i8("fn main() {\n let x: u8 = 99999999999999999999;\n}").unwrap_err();
        assert!(
            matches!(&err, OctError::LiteralOutOfRange { literal, line: 2 }
            if literal == "99999999999999999999"),
            "{err:?}"
        );
        for lit in [
            "0xFFFFFFFFFFFFFFFFFF",
            "0b1111111111111111111111111111111111111111111111111111111111111111",
        ] {
            assert!(
                matches!(
                    i8(&format!("fn main() {{ let x: u8 = {lit}; }}")).unwrap_err(),
                    OctError::LiteralOutOfRange { .. }
                ),
                "{lit}"
            );
        }
        i8("fn main() { let x: u8 = 255; }").unwrap();
    }

    #[test]
    fn ingot8_body_level_static_is_refused_and_top_level_still_works() {
        let err = i8("fn f() {\n static q: u8 = in(9);\n}\nfn main() { }").unwrap_err();
        assert!(
            matches!(err, OctError::BodyStaticUnsupported { line: 2 }),
            "{err:?}"
        );
        assert!(format!("{err}").contains("top level"));
        // Top-level statics are lowered, and their initialisers are checked.
        i8("static s: u8 = 3; fn main() { out(17, s); }").unwrap();
        let err = i8("static s: u8 = in(9); fn main() { }").unwrap_err();
        assert!(
            matches!(err, OctError::BadStaticInitialiser { .. }),
            "{err:?}"
        );
    }

    #[test]
    fn ingot8_missing_operand_in_a_hand_built_ast_is_malformed() {
        // The grammar fixes every arity, so only a hand-built AST can lack an
        // operand; the public `compile_ast_with_profile` must not panic on it.
        fn strip(node: &mut GrammarASTNode) {
            if node.rule_name == "intrinsic_call" {
                node.children
                    .retain(|c| matches!(c, ASTNodeOrToken::Token(_)));
            }
            for c in node.children.iter_mut() {
                if let ASTNodeOrToken::Node(n) = c {
                    strip(n);
                }
            }
        }
        for src in [
            "fn main() { let a: u8 = in(1); }",
            "fn main() { out(17, 1); }",
            "fn main() { let a: u8 = adc(1, 2); }",
            "fn main() { let a: u8 = rlc(1); }",
        ] {
            let mut ast = parse_oct(src).unwrap();
            strip(&mut ast);
            let err = compile_ast_with_profile(&ast, "t", OctProfile::Ingot8).unwrap_err();
            assert!(
                matches!(err, OctError::Malformed(ref m) if m.contains("missing an operand")),
                "{src}: {err:?}"
            );
        }
    }

    #[test]
    fn ingot8_intrinsic_node_without_a_name_token_is_malformed() {
        fn drop_name(node: &mut GrammarASTNode) {
            if node.rule_name == "intrinsic_call" && !node.children.is_empty() {
                node.children.remove(0); // the `in` keyword token
            }
            for c in node.children.iter_mut() {
                if let ASTNodeOrToken::Node(n) = c {
                    drop_name(n);
                }
            }
        }
        let mut ast = parse_oct("fn main() { let a: u8 = in(1); }").unwrap();
        drop_name(&mut ast);
        let err = compile_ast_with_profile(&ast, "t", OctProfile::Ingot8).unwrap_err();
        assert!(
            matches!(err, OctError::Malformed(ref m) if m.contains("unknown intrinsic")),
            "{err:?}"
        );
    }

    // ---- recursion and depth (F17) --------------------------------------

    #[test]
    fn ingot8_direct_recursion_refused() {
        let err = i8("fn f(n: u8) -> u8 {\n return f(n);\n}\nfn main() { let x: u8 = f(1); }")
            .unwrap_err();
        match err {
            OctError::RecursiveCall { cycle, line } => {
                assert_eq!(cycle, ["f", "f"]);
                assert_eq!(line, 1);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn ingot8_mutual_recursion_refused() {
        let err =
            i8("fn a() { b(); } fn b() { c(); } fn c() { a(); } fn main() { a(); }").unwrap_err();
        match &err {
            OctError::RecursiveCall { cycle, .. } => assert_eq!(cycle, &["a", "b", "c", "a"]),
            other => panic!("{other:?}"),
        }
        assert!(format!("{err}").contains("a -> b -> c -> a"));
    }

    #[test]
    fn ingot8_cycle_on_a_later_call_site_is_found() {
        // The cycle is on the SECOND callee of `a`, not the first.
        let err = i8("fn leaf() { } fn b() { a(); } fn a() { leaf(); b(); } fn main() { a(); }")
            .unwrap_err();
        assert!(
            matches!(&err, OctError::RecursiveCall { cycle, .. }
            if cycle.first() == cycle.last() && cycle.contains(&"a".to_string())
               && cycle.contains(&"b".to_string())),
            "{err:?}"
        );
        // And on the second of several calls inside one body.
        let err =
            i8("fn leaf() { } fn f() { leaf(); leaf(); f(); } fn main() { f(); }").unwrap_err();
        assert!(matches!(err, OctError::RecursiveCall { .. }));
    }

    #[test]
    fn ingot8_unreachable_recursion_still_refused() {
        // Dead code still occupies ROM; the validator treats every label as a root.
        let err = i8("fn dead() { dead(); } fn main() { }").unwrap_err();
        assert!(matches!(err, OctError::RecursiveCall { .. }));
    }

    #[test]
    fn call_graph_attributes_static_initialiser_calls_to_main() {
        // Defence in depth: the literal rule keeps calls out of initialisers,
        // but `check_call_graph` still treats them as calls from `main`.
        // s -> f -> main -> s is a cycle through main.
        let src = "static s: u8 = f();\nfn f() -> u8 { main(); return 1; }\nfn main() { }";
        let ast = parse_oct(src).unwrap();
        match check_call_graph(&ast).unwrap_err() {
            OctError::RecursiveCall { cycle, .. } => {
                assert_eq!(cycle.first(), cycle.last());
                assert!(cycle.contains(&"main".to_string()) && cycle.contains(&"f".to_string()));
            }
            other => panic!("{other:?}"),
        }
        // Host still accepts the same program.
        compile_source(src, "t").expect("host allows it");
    }

    #[test]
    fn ingot8_call_depth_counts_the_start_stub() {
        // `_start` CALs main, so main may have 6 nested calls below it, not 7.
        i8(&chain_src(6)).expect("main -> f1 .. f6 is legal (7 slots with the stub)");
        i8(&chain_src(0)).expect("no calls");
        let err = i8(&chain_src(7)).unwrap_err();
        match &err {
            OctError::CallDepthExceeded {
                depth,
                limit,
                chain,
                line,
            } => {
                assert_eq!((*depth, *limit), (8, 7));
                assert_eq!(chain.len(), 9);
                assert_eq!(chain[0], "_start");
                assert_eq!(chain[1], "main");
                assert_eq!(chain.last().map(String::as_str), Some("f7"));
                assert!(*line >= 1);
            }
            other => panic!("{other:?}"),
        }
        let msg = format!("{err}");
        assert!(
            msg.contains("`_start` stub") && msg.contains("exceeds"),
            "{msg}"
        );
    }

    #[test]
    fn ingot8_non_main_roots_may_nest_seven_calls() {
        // A function not under `main` is its own root: 7 calls legal, 8 refused.
        fn dead_chain(n: usize) -> String {
            let mut s = String::from("fn main() { }\n");
            for i in 0..n {
                s += &format!("fn d{i}() {{ d{}(); }}\n", i + 1);
            }
            s += &format!("fn d{n}() {{ }}\n");
            s
        }
        i8(&dead_chain(7)).expect("7 nested calls from a dead root");
        let err = i8(&dead_chain(8)).unwrap_err();
        match &err {
            OctError::CallDepthExceeded { depth, chain, .. } => {
                assert_eq!(*depth, 8);
                assert_eq!(chain.first().map(String::as_str), Some("d0"));
                assert_ne!(chain[0], "_start");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn ingot8_depth_follows_the_deepest_callee_not_the_first() {
        // main calls `short` first and `deep` second; the deep path is the
        // second edge and is 6 below main (legal), so one more is refused.
        fn two_paths(deep_len: usize) -> String {
            let mut s = String::from("fn short() { }\n");
            for i in 1..=deep_len {
                if i < deep_len {
                    s += &format!("fn g{i}() {{ g{}(); }}\n", i + 1);
                } else {
                    s += &format!("fn g{i}() {{ }}\n");
                }
            }
            s += "fn main() { short(); g1(); }";
            s
        }
        i8(&two_paths(6)).expect("six below main is legal");
        let err = i8(&two_paths(7)).unwrap_err();
        assert!(
            matches!(&err, OctError::CallDepthExceeded { depth: 8, chain, .. }
            if chain.last().map(String::as_str) == Some("g7")),
            "{err:?}"
        );
    }

    #[test]
    fn ingot8_depth_is_a_max_not_a_sum() {
        // A diamond: main calls a and b, both call c.  Depth is 2, not 4.
        i8("fn c() { } fn a() { c(); } fn b() { c(); } fn main() { a(); b(); }").unwrap();
    }

    #[test]
    fn call_graph_counts_static_initialiser_calls_as_main_calls() {
        // `static s = f1()` runs in main: f1 .. f6 is legal, f7 is not.
        fn src(len: usize) -> String {
            let mut s = String::from("static s: u8 = f1();\n");
            for i in 1..=len {
                if i < len {
                    s += &format!("fn f{i}() -> u8 {{ return f{}(); }}\n", i + 1);
                } else {
                    s += &format!("fn f{i}() -> u8 {{ return 1; }}\n");
                }
            }
            s + "fn main() { }"
        }
        let check = |n: usize| check_call_graph(&parse_oct(&src(n)).unwrap());
        check(6).expect("6 below main");
        assert!(matches!(
            check(7).unwrap_err(),
            OctError::CallDepthExceeded { depth: 8, .. }
        ));
        assert!(matches!(
            check(8).unwrap_err(),
            OctError::CallDepthExceeded { depth: 9, .. }
        ));
        compile_source(&src(8), "t").expect("host: no limit");
    }

    #[test]
    fn ingot8_big_call_graphs_are_handled_without_trouble() {
        // A 2000-function cycle and a 2000-function chain (iterative walks).
        let mut cyc = String::new();
        for i in 0..2000 {
            cyc += &format!("fn c{i}() {{ c{}(); }}\n", (i + 1) % 2000);
        }
        cyc += "fn main() { c0(); }";
        assert!(cyc.len() < MAX_SOURCE_BYTES);
        match i8(&cyc).unwrap_err() {
            OctError::RecursiveCall { cycle, .. } => assert_eq!(cycle.len(), 2001),
            other => panic!("{other:?}"),
        }
        let mut chain = String::new();
        for i in 0..2000 {
            chain += &format!("fn c{i}() {{ c{}(); }}\n", i + 1);
        }
        chain += "fn c2000() { }\nfn main() { c0(); }";
        assert!(matches!(
            i8(&chain).unwrap_err(),
            OctError::CallDepthExceeded { .. }
        ));
    }

    // ---- static initialisers (SF1) --------------------------------------

    #[test]
    fn ingot8_static_initialiser_must_be_a_literal_in_range() {
        // OCT00: "Initial value must be a literal (0-255)".
        for ok in [
            "static a: u8 = 0; fn main() { }",
            "static a: u8 = 255; fn main() { }",
            "static a: u8 = 0xFF; fn main() { }",
            "static a: u8 = 0b101; fn main() { }",
            "static a: bool = true; fn main() { }",
            "static a: bool = false; fn main() { }",
        ] {
            i8(ok).unwrap_or_else(|e| panic!("{ok}: {e}"));
        }
        for bad in [
            "static Y: u8 = nope(1); fn main() { }",
            "static Z: u8 = Q; fn main() { }",
            "static W: u8 = 999; fn main() { }",
            "static W: u8 = 256; fn main() { }",
            "static W: u8 = 1 + 2; fn main() { }",
            "static W: u8 = (3); fn main() { }",
            "static W: u8 = true; fn main() { }",
            "static W: bool = 1; fn main() { }",
            "static W: u8 = in(1); fn main() { }",
            "fn v() { } static Y: u8 = v(); fn main() { }",
            "static W: u8 = 99999999999999999999; fn main() { }",
        ] {
            let err = i8(&format!("\n{bad}")).unwrap_err();
            assert!(
                matches!(&err, OctError::BadStaticInitialiser { line: 2, .. })
                    || matches!(&err, OctError::Type(_)),
                "{bad}: {err:?}"
            );
        }
        let err = i8("fn main() { }\nstatic k: u8 = 300;").unwrap_err();
        match &err {
            OctError::BadStaticInitialiser { name, line, reason } => {
                assert_eq!((name.as_str(), *line), ("k", 2));
                assert!(reason.contains("0..=255"), "{reason}");
            }
            other => panic!("{other:?}"),
        }
        assert!(format!("{err}").contains("static `k`"));
        // Host: unchanged.
        compile_source("static W: u8 = 999; fn main() { }", "t").expect("host accepts it");
    }

    // ---- void values (SF2) -----------------------------------------------

    #[test]
    fn ingot8_void_value_is_refused_at_every_consuming_site() {
        let cases = [
            (
                "let",
                "fn v() { } fn main() {\n let a: u8 = v();\n out(17, a);\n}",
                2,
            ),
            (
                "assign",
                "fn v() { } fn main() {\n let a: u8 = 1;\n a = v();\n}",
                3,
            ),
            (
                "return",
                "fn v() { } fn g() -> u8 {\n return v();\n} fn main() { }",
                2,
            ),
            (
                "call arg",
                "fn v() { } fn f(x: u8) { } fn main() {\n f(v());\n}",
                2,
            ),
            ("condition", "fn v() { } fn main() {\n if v() { }\n}", 2),
            ("while", "fn v() { } fn main() {\n while v() { }\n}", 2),
            (
                "out operand",
                "fn v() { } fn main() {\n out(17, v());\n}",
                3,
            ),
            (
                "adc operand",
                "fn v() { } fn main() {\n let a: u8 = adc(1, v());\n}",
                2,
            ),
            (
                "operator",
                "fn v() { } fn main() {\n let a: u8 = 1 + v();\n}",
                2,
            ),
        ];
        for (site, src, line) in cases {
            let err = i8(src).unwrap_err();
            match &err {
                // The type checker or the intrinsic check may report first; the
                // point is that it is refused with a typed error, and the plain
                // consuming sites reach `VoidValue`.
                OctError::VoidValue { line: l } => assert_eq!(*l, line, "{site}"),
                OctError::VoidOperand { .. } | OctError::Type(_) => {}
                other => panic!("{site}: {other:?}"),
            }
        }
        // The plain sites must be VoidValue specifically.
        for src in [
            "fn v() { } fn main() { let a: u8 = v(); }",
            "fn v() { } fn main() { let a: u8 = 1; a = v(); }",
            "fn v() { } fn g() -> u8 { return v(); } fn main() { }",
            "fn v() { } fn f(x: u8) { } fn main() { f(v()); }",
            "fn v() { } fn main() { if v() { } }",
            "fn v() { } fn main() { while v() { } }",
        ] {
            assert!(
                matches!(i8(src).unwrap_err(), OctError::VoidValue { .. }),
                "{src}"
            );
        }
        // A void call as a statement is fine, and so is a void return.
        i8("fn v() { } fn w() { return; } fn main() { v(); w(); }").unwrap();
        // Host: unchanged (the gaps are tracked separately).
        assert!(compile_source("fn v() { } fn main() { let a: u8 = v(); }", "t").is_ok());
        assert!(format!("{}", OctError::VoidValue { line: 4 }).contains("line 4"));
    }

    // ---- diagnostics pinned (round-2 nits) -------------------------------

    #[test]
    fn ingot8_recursive_call_reports_the_cycle_head_exactly() {
        // main -> a -> b -> a: the cycle is [a, b, a] (not starting at main),
        // and the line is the cycle head `a`'s, not the DFS root `main`'s.
        let src = "fn main() {\n a();\n}\nfn a() {\n b();\n}\nfn b() {\n a();\n}";
        match i8(src).unwrap_err() {
            OctError::RecursiveCall { cycle, line } => {
                assert_eq!(cycle, ["a", "b", "a"]);
                assert_eq!(line, 4, "line of `a`, the cycle head");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn ingot8_over_limit_root_choice_is_deepest_then_first_declared() {
        // Two dead roots over the limit: `p` (8 calls) is declared before `q`
        // (9 calls); the deeper one wins.  Between equals, the first declared.
        fn chain(prefix: &str, n: usize) -> String {
            let mut s = String::new();
            for i in 0..n {
                s += &format!("fn {prefix}{i}() {{ {prefix}{}(); }}\n", i + 1);
            }
            s + &format!("fn {prefix}{n}() {{ }}\n")
        }
        let deeper = format!("fn main() {{ }}\n{}{}", chain("p", 8), chain("q", 9));
        assert!(matches!(i8(&deeper).unwrap_err(),
            OctError::CallDepthExceeded { depth: 9, chain, .. } if chain[0] == "q0"));
        let equal = format!("fn main() {{ }}\n{}{}", chain("q", 8), chain("p", 8));
        assert!(matches!(i8(&equal).unwrap_err(),
            OctError::CallDepthExceeded { depth: 8, chain, .. } if chain[0] == "q0"));
    }

    #[test]
    fn longest_chains_fails_closed_on_a_cycle() {
        // 0 -> 1 -> 0 and a self loop: no answer instead of an endless walk.
        assert!(longest_chains(&[vec![1], vec![0]]).is_none());
        assert!(longest_chains(&[vec![0]]).is_none());
        let (depth, next) = longest_chains(&[vec![1, 2], vec![2], vec![]]).unwrap();
        assert_eq!(depth, [2, 1, 0]);
        assert_eq!(next, [Some(1), Some(2), None]);
    }

    #[test]
    fn ingot8_nesting_error_line_is_the_enclosing_declaration() {
        // The parser backtracks before it reports, so the line is that of the
        // enclosing top-level declaration (here line 3), not of the deepest
        // bracket (line 5).
        let src = format!(
            "fn ok() {{ }}\n\nfn main() {{\n let x: u8 =\n {}1{};\n}}",
            "(".repeat(30),
            ")".repeat(30)
        );
        match i8(&src).unwrap_err() {
            OctError::NestingTooDeep { limit, line } => {
                assert_eq!(limit, PARSER_RULE_DEPTH_LIMIT);
                assert_eq!(line, 3);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn ingot8_conservative_refusals_are_pinned() {
        assert!(matches!(
            i8("fn main() { (out(17, 1)); }").unwrap_err(),
            OctError::OutUsedAsValue { .. }
        ));
        assert!(matches!(
            i8("fn main() { out((17), 1); }").unwrap_err(),
            OctError::NonConstantPort { .. }
        ));
        // `017` is decimal 17, not octal.
        let m = i8("fn main() { out(017, 1); }").unwrap();
        assert_eq!(builtins(&m)[0].0, "ingot8_out_17");
    }

    // ---- hostile inputs (ING00 G2) --------------------------------------

    #[test]
    fn unlexable_characters_are_typed_errors_on_both_profiles() {
        for bad in [
            "@", "\0", "\"a\"", "4 * 2", "4 / 2", "a[0]", "x.y()", "\u{e9}",
        ] {
            let src = format!("fn main() {{\n {bad}\n}}");
            for profile in [OctProfile::Host, OctProfile::Ingot8] {
                let err = compile_source_with_profile(&src, "t", profile).unwrap_err();
                match &err {
                    OctError::Lex { line, .. } => assert_eq!(*line, 2, "{bad:?} {profile:?}"),
                    other => panic!("{bad:?} {profile:?}: {other:?}"),
                }
                assert!(format!("{err}").contains("line 2"));
            }
        }
    }

    #[test]
    fn ingot8_source_size_boundary_is_exact() {
        let base = "fn main() { }";
        let at = format!("{base}{}", " ".repeat(MAX_SOURCE_BYTES - base.len()));
        assert_eq!(at.len(), MAX_SOURCE_BYTES);
        i8(&at).expect("exactly the cap is accepted");
        let over = format!("{at} ");
        let err = i8(&over).unwrap_err();
        assert!(matches!(err, OctError::SourceTooLarge { bytes, limit }
            if bytes == MAX_SOURCE_BYTES + 1 && limit == MAX_SOURCE_BYTES));
        assert!(format!("{err}").contains("at most"));
        // Host: both are accepted, exactly as before.
        compile_source(&at, "t").unwrap();
        compile_source(&over, "t").unwrap();
    }

    /// Largest `n` for which `make(n)` parses under the Ingot-8 profile, found
    /// by scanning; also checks the next size is `NestingTooDeep`.
    fn nesting_boundary(make: &dyn Fn(usize) -> String) -> usize {
        let mut last_ok = 0;
        for n in 1..400 {
            match i8(&make(n)) {
                Ok(_) => last_ok = n,
                Err(OctError::NestingTooDeep { limit, line }) => {
                    assert_eq!(limit, PARSER_RULE_DEPTH_LIMIT);
                    assert_eq!(line, 1);
                    return last_ok;
                }
                Err(other) => panic!("n={n}: {other:?}"),
            }
        }
        panic!("never hit the parser's limit");
    }

    #[test]
    fn ingot8_nesting_is_bounded_by_the_parsers_rule_frame_guard() {
        let parens = |n: usize| {
            format!(
                "fn main() {{ let x: u8 = {}1{}; }}",
                "(".repeat(n),
                ")".repeat(n)
            )
        };
        assert_eq!(
            nesting_boundary(&parens),
            20,
            "20 nested parentheses parse, 21 do not"
        );
        let bangs = |n: usize| format!("fn main() {{ let x: bool = {}true; }}", "!".repeat(n));
        assert_eq!(
            nesting_boundary(&bangs),
            185,
            "prefix `!` costs one frame each"
        );
        let tildes = |n: usize| format!("fn main() {{ let x: u8 = {}1; }}", "~".repeat(n));
        assert_eq!(nesting_boundary(&tildes), 185);
        let blocks = |n: usize| {
            format!(
                "fn main() {{ {}{} }}",
                "if true { ".repeat(n),
                "}".repeat(n)
            )
        };
        assert_eq!(nesting_boundary(&blocks), 62);
    }

    #[test]
    fn ingot8_mixed_bracket_and_prefix_nesting_cannot_slip_past() {
        // `(` then 31 `!`, repeated 32 times: ~1000 real unary levels, which a
        // per-bracket counter would miss.  The parser's frame count does not.
        let unit = format!("({}", "!".repeat(31));
        let src = format!(
            "fn main() {{ let x: bool = {}true{}; }}",
            unit.repeat(32),
            ")".repeat(32)
        );
        assert!(matches!(
            i8(&src).unwrap_err(),
            OctError::NestingTooDeep { .. }
        ));
        // Hundreds of thousands of brackets: same answer, no stack overflow.
        let n = MAX_SOURCE_BYTES / 2 - 40;
        let src = format!(
            "fn main() {{ let x: u8 = {}1{}; }}",
            "(".repeat(n),
            ")".repeat(n)
        );
        let err = i8(&src).unwrap_err();
        assert!(matches!(err, OctError::NestingTooDeep { .. }), "{err:?}");
        assert!(format!("{err}").contains("rule frames"));
    }

    #[test]
    fn host_depth_refusal_keeps_its_parse_error_shape() {
        let src = format!(
            "fn main() {{ let x: u8 = {}1{}; }}",
            "(".repeat(30),
            ")".repeat(30)
        );
        let err = compile_source(&src, "t").unwrap_err();
        assert!(
            matches!(&err, OctError::Parse(m) if m.contains("nests deeper")),
            "{err:?}"
        );
    }

    #[test]
    fn ingot8_comments_and_stray_closers_are_ordinary_parse_territory() {
        let comment = format!("// {}\nfn main() {{ }}", "(".repeat(500));
        i8(&comment).expect("brackets in comments are comments");
        let err = i8("fn main() { ))) }").unwrap_err();
        assert!(matches!(err, OctError::Parse(_)), "{err:?}");
    }

    #[test]
    fn ingot8_large_legal_source_compiles() {
        let mut s = String::new();
        for i in 0..400 {
            s += &format!("fn g{i}() {{ let a: u8 = {}; }}\n", i % 256);
        }
        s += "fn main() { }";
        assert!(s.len() < MAX_SOURCE_BYTES);
        i8(&s).expect("compiles");
    }

    #[test]
    fn ingot8_long_flat_expression_compiles() {
        // 8000 operands, left-associative: parsed iteratively, so it is not
        // a nesting problem.  (`1 + 1 + ...` wraps in u8; only the shape matters.)
        let body = vec!["1"; 8000].join(" + ");
        let src = format!("fn main() {{ let x: u8 = {body}; }}");
        assert!(src.len() < MAX_SOURCE_BYTES);
        let m = i8(&src).expect("flat chains are not nesting");
        let adds = m.functions[0]
            .instructions
            .iter()
            .filter(|i| i.op == "add")
            .count();
        assert_eq!(adds, 7999);
    }

    #[test]
    fn ingot8_type_and_parse_errors_still_typed() {
        assert!(matches!(i8("fn main( {").unwrap_err(), OctError::Parse(_)));
        assert!(matches!(
            i8("fn main() { let x: u8 = 5; let y: bool = x; }").unwrap_err(),
            OctError::Type(_)
        ));
    }

    #[test]
    fn ingot8_builtin_name_helpers() {
        assert_eq!(ingot8_in_builtin(7), "ingot8_in_7");
        assert_eq!(ingot8_out_builtin(21), "ingot8_out_21");
    }

    #[test]
    fn profile_error_displays_are_precise() {
        let e = OctError::NonConstantPort {
            intrinsic: "in".into(),
            line: 5,
        };
        assert!(format!("{e}").contains("`in`") && format!("{e}").contains("line 5"));
        let e = OctError::SourceTooLarge { bytes: 9, limit: 4 };
        assert!(format!("{e}").contains("9 bytes"));
        let e = OctError::NestingTooDeep {
            limit: 200,
            line: 3,
        };
        assert!(format!("{e}").contains("line 3") && format!("{e}").contains("200"));
        let e = OctError::LiteralOutOfRange {
            literal: "9".into(),
            line: 2,
        };
        assert!(format!("{e}").contains("64 bits"));
    }

    #[test]
    fn compile_ast_entry_points_honour_the_profile() {
        let ast = parse_oct("fn f() { f(); } fn main() { }").unwrap();
        assert!(compile_ast(&ast, "t").is_ok());
        assert!(matches!(
            compile_ast_with_profile(&ast, "t", OctProfile::Ingot8),
            Err(OctError::RecursiveCall { .. })
        ));
    }
}
