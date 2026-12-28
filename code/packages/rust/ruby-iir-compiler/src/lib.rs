//! # Ruby → InterpreterIR, straight from the release's parse tree
//!
//! This crate is the Ruby frontend of LANG84 ("grammar-driven,
//! release-versioned frontends") and the Ruby half of LANG83 PR2. It compiles
//! the `rb-int-puts` subset — `puts` of decimal integer arithmetic — for one
//! exact Ruby release:
//!
//! ```text
//!   source ──► resolve_release ──► GrammarLexer(ruby<release>.tokens)
//!          ──► GrammarParser(ruby<release>.grammar) ──► GrammarASTNode
//!          ──► lower.rs (walks the tree in place; reads a ReleaseProfile)
//!          ──► IIRModule of LANG83 registry ops ──► any of the nine backends
//! ```
//!
//! The first three stages are generic and table-driven and live in
//! `ruby-parser`. The hand-written `ruby-lexer` state machine is **not** on
//! this path (LANG84 C2 forbids hand-written lexers): `tests/iir_path.rs`
//! scans this crate's source to keep it that way.
//!
//! ## The subset
//!
//! One or more `puts` calls, separated by newlines or `;`:
//!
//! ```ruby
//! puts(1 + 2)          # 3
//! puts 7 / -2, 7 % -2  # -4, -1   (Ruby rounds toward negative infinity)
//! puts()               # an empty line
//! puts(1_000 * (2 - 5))
//! ```
//!
//! Arguments are decimal integer literals (with `_` separators and a folded
//! `+`), parentheses, unary `-`, and binary `+ - * / %` at Ruby's precedence.
//! Every value must fit in `i64`; the compiler proves that while it lowers,
//! because Ruby would silently switch to a Bignum where IIR cannot follow.
//! A zero divisor is *not* refused: like Ruby's `ZeroDivisionError`, it
//! stops the program at run time after the earlier output — LANG83's
//! `i64_div_floor` traps with `Trap.DivZero`.
//!
//! Narrower than Ruby on purpose: `puts -7` (whether that `-` is unary
//! depends on the space before it, which needs LANG84's E6 adjacency
//! predicates — write `puts(-7)`), bare `puts` with no argument, strings,
//! variables and everything else.
//!
//! ## Releases
//!
//! [`compile_source_at`] takes an exact inventory ID from
//! `code/grammars/ruby/releases.csv` (or `None` for
//! [`DEFAULT_RELEASE`], `3.3.6`). Only releases with a
//! [`profiles::ReleaseProfile`] compile; today that is `3.3.5`–`3.3.7`. The
//! 1994 releases `0.49` and `0.50` parse the subset but cannot run it
//! (`puts` was an IO method then and `/` truncated), so they are a typed
//! `ReleaseNotAvailable` error rather than 3.3 semantics under the wrong
//! name. See `profiles.rs`.

use std::sync::{Arc, Mutex};

use coding_adventures_ruby_parser::{parse_ruby_at, resolve_release};
use interpreter_ir::{IIRFunction, IIRModule};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};
use vm_core::{ByteOutput, HostError};
use vm_core::{errors::VMError, frame::VMFrame, VMCore};

mod error;
mod lower;
pub mod profiles;

pub use coding_adventures_ruby_parser::{
    supported_releases, FrontendBudgets, DEFAULT_MAX_SOURCE_BYTES, DEFAULT_RELEASE,
};
pub use error::FrontendError;
pub use lower::{DISPATCHED_RULES, DISPATCHED_TOKENS, MAX_IIR_INSTRUCTIONS, MAX_REGISTERS_PER_FUNCTION};

/// Source bytes the untrusted default budget accepts (64 KiB).
pub const MAX_SOURCE_BYTES: usize = DEFAULT_MAX_SOURCE_BYTES;

/// The subset this compiler lowers, as `code/grammars/ruby/subsets.csv`
/// names it.
pub const SUBSET: &str = "rb-int-puts";

// Budgets for a caller-supplied tree (LANG84 C5). A tree that came from
// source is already bounded by the parser's token and depth budgets; one
// handed in directly is not, so `compile_cst` measures it first.
const MAX_AST_ITEMS: usize = 16_384;
const MAX_AST_DEPTH: usize = 256;
const MAX_AST_TEXT_BYTES: usize = 1024 * 1024;
const MAX_AST_FIELD_BYTES: usize = 64 * 1024;
/// Bytes of output the VM runner keeps before refusing to write more.
const MAX_OUTPUT_BYTES: usize = 1_000_000;

/// Lex, parse and compile `source` against exactly one Ruby release.
///
/// `release` is `None` for [`DEFAULT_RELEASE`] or an exact inventory ID such
/// as `Some("3.3.7")`. An unknown ID, a row with no grammar pair, or a row
/// with no IIR profile is a typed error: nothing falls back to a
/// neighbouring release (LANG84 C4).
pub fn compile_source_at(
    source: &str,
    release: Option<&str>,
    module_name: &str,
    budgets: &FrontendBudgets,
) -> Result<IIRModule, FrontendError> {
    let (release, profile) = release_and_profile(release)?;
    check_module_name(release, module_name)?;
    let parsed = parse_ruby_at(source, Some(release), budgets)?;
    finish(release, profile, module_name, &parsed.ast)
}

/// [`compile_source_at`] on the default release with the untrusted budgets.
pub fn compile_source(source: &str, module_name: &str) -> Result<IIRModule, FrontendError> {
    compile_source_at(source, None, module_name, &FrontendBudgets::default())
}

/// Compile a parse tree the caller already has, as if `release` produced it.
///
/// The tree is measured against the caller-supplied-tree budgets (items,
/// depth, text) before anything walks it, because unlike a tree from
/// [`compile_source_at`] nothing upstream bounded it.
pub fn compile_cst(
    ast: &GrammarASTNode,
    release: Option<&str>,
    module_name: &str,
) -> Result<IIRModule, FrontendError> {
    let (release, profile) = release_and_profile(release)?;
    check_module_name(release, module_name)?;
    check_ast_budget(release, ast)?;
    finish(release, profile, module_name, ast)
}

/// [`compile_cst`] on the default release.
pub fn compile_ast(ast: &GrammarASTNode, module_name: &str) -> Result<IIRModule, FrontendError> {
    compile_cst(ast, None, module_name)
}

fn release_and_profile(
    release: Option<&str>,
) -> Result<(&'static str, &'static profiles::ReleaseProfile), FrontendError> {
    let release = resolve_release(release)?;
    let profile = profiles::profile_for(release).ok_or_else(|| FrontendError::ReleaseNotAvailable {
        release: release.to_string(),
        stage: format!("no IIR profile: its {SUBSET} programs do not run as Ruby 3.3's do (iir_status is -)"),
    })?;
    Ok((release, profile))
}

fn check_module_name(release: &str, module_name: &str) -> Result<(), FrontendError> {
    if module_name.len() > MAX_AST_FIELD_BYTES {
        return Err(FrontendError::Budget {
            release: release.to_string(),
            which: "module name bytes",
            limit: MAX_AST_FIELD_BYTES,
            function: None,
            start: None,
        });
    }
    Ok(())
}

/// Lower the tree into `main` and check the result is valid IIR.
fn finish(
    release: &'static str,
    profile: &profiles::ReleaseProfile,
    module_name: &str,
    ast: &GrammarASTNode,
) -> Result<IIRModule, FrontendError> {
    let instructions = lower::Lowering::new(release, profile).lower_program(ast)?;
    let mut module = IIRModule::new(module_name, "ruby");
    module.entry_point = Some("main".into());
    // LANG84 "Selection API": the module names the one release whose grammar
    // produced it, so a backend, a cache key or a test can tell a 3.3.5
    // module from a 3.3.7 one even when their instructions are identical.
    module.release = Some(release.to_string());
    module.add_or_replace(IIRFunction::new("main", vec![], "i64", instructions));
    let errors = module.validate();
    if !errors.is_empty() {
        // Unreachable for trees the walker accepted; reported, not panicked.
        return Err(FrontendError::Unsupported {
            release: release.to_string(),
            rule: lower::shown_rule(&ast.rule_name),
            start: None,
            end: None,
            message: format!("the lowered module is not valid IIR: {}", errors.join("; ")),
        });
    }
    check_frames(release, &module)?;
    Ok(module)
}

/// Put every function of the finished module through vm-core's own
/// load-time check, `VMFrame::check_register_limit` (#18419).
///
/// The walker already refused a `main` that does not fit, at the statement
/// that went over (`lower.rs`, "Registers"); this backstop makes "compiles"
/// imply "vm-core will load it" by construction rather than by two counts
/// agreeing. Unreachable for any tree the walker accepted; a refusal still
/// names the function, as a `Budget` with no position.
fn check_frames(release: &str, module: &IIRModule) -> Result<(), FrontendError> {
    for function in &module.functions {
        if let Err(error) = VMFrame::check_register_limit(function) {
            debug_assert!(matches!(error, VMError::RegisterLimitExceeded { .. }), "{error:?}");
            return Err(FrontendError::Budget {
                release: release.to_string(),
                which: "registers per function",
                limit: MAX_REGISTERS_PER_FUNCTION,
                function: Some(function.name.clone()),
                start: None,
            });
        }
    }
    Ok(())
}

/// Walk a caller-supplied tree once, iteratively, and refuse it if it is too
/// large, too deep or carries too much text. The item count is checked
/// before a node's children are queued, so a hostile tree costs at most the
/// budget's worth of work.
fn check_ast_budget(release: &str, root: &GrammarASTNode) -> Result<(), FrontendError> {
    let budget = |which: &'static str, limit: usize| FrontendError::Budget {
        release: release.to_string(),
        which,
        limit,
        function: None,
        start: None,
    };
    let mut pending = vec![(root, 1_usize)];
    let mut visited = 1_usize;
    let mut text_bytes = 0_usize;
    while let Some((node, depth)) = pending.pop() {
        count_text(&node.rule_name, &mut text_bytes).map_err(|(w, l)| budget(w, l))?;
        for child in &node.children {
            if visited == MAX_AST_ITEMS {
                return Err(budget("CST items", MAX_AST_ITEMS));
            }
            visited += 1;
            match child {
                ASTNodeOrToken::Node(inner) => {
                    if depth == MAX_AST_DEPTH {
                        return Err(budget("CST depth", MAX_AST_DEPTH));
                    }
                    pending.push((inner, depth + 1));
                }
                ASTNodeOrToken::Token(token) => {
                    count_text(&token.value, &mut text_bytes).map_err(|(w, l)| budget(w, l))?;
                    if let Some(name) = &token.type_name {
                        count_text(name, &mut text_bytes).map_err(|(w, l)| budget(w, l))?;
                    }
                    if let Some(cv) = &token.cv {
                        count_text(cv, &mut text_bytes).map_err(|(w, l)| budget(w, l))?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn count_text(field: &str, total: &mut usize) -> Result<(), (&'static str, usize)> {
    if field.len() > MAX_AST_FIELD_BYTES {
        return Err(("CST field bytes", MAX_AST_FIELD_BYTES));
    }
    match total.checked_add(field.len()) {
        Some(next) if next <= MAX_AST_TEXT_BYTES => {
            *total = next;
            Ok(())
        }
        _ => Err(("CST text bytes", MAX_AST_TEXT_BYTES)),
    }
}

// ---------------------------------------------------------------------------
// Running a module on the repository's own VM
// ---------------------------------------------------------------------------

/// What a program did on `vm-core`: its output, and the LANG83 trap kind if
/// it stopped on one (after that output, as Ruby prints before raising).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOutput {
    /// Everything `puts` wrote, in order.
    pub stdout: String,
    /// `Some("Trap.DivZero")` when the program trapped.
    pub trap: Option<String>,
}

/// Why a run produced no [`RunOutput`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// The source did not compile.
    Frontend(FrontendError),
    /// The VM stopped for a reason other than a LANG83 trap (a budget).
    Vm(String),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::Frontend(error) => write!(f, "{error}"),
            RunError::Vm(message) => write!(f, "VM error: {message}"),
        }
    }
}

impl std::error::Error for RunError {}

/// Compile `source` for `release` and run it on `vm-core`.
pub fn run_source_at(source: &str, release: Option<&str>) -> Result<RunOutput, RunError> {
    let module = compile_source_at(source, release, "ruby-script", &FrontendBudgets::default())
        .map_err(RunError::Frontend)?;
    run_module(module)
}

/// The most steps [`run_module`] ever grants (see [`step_budget`]):
///
/// ```text
///   MAX_IIR_INSTRUCTIONS × (1 + MAX_STEPS_PER_OUTPUT_FORM)
///     = 1,000,000 × 1,025 = 1,025,000,000
/// ```
///
/// Every instruction of the largest admitted `main` runs once, and at worst
/// every one of them is an output form with its own allowance. A lower cap
/// (it was `MAX_IIR_INSTRUCTIONS + 1`) would take the allowance back again:
/// about 3,270 nineteen-digit `puts` arguments fit in 64 KiB and need some
/// 1.17 million steps.
const MAX_VM_STEPS: u64 = MAX_IIR_INSTRUCTIONS as u64 * (1 + MAX_STEPS_PER_OUTPUT_FORM);

/// The most steps one output form (`print_i64`, `putchar`) takes once it is a
/// core prelude call: the digit loop of any `i64` is under 400.
const MAX_STEPS_PER_OUTPUT_FORM: u64 = 1_024;

/// The output forms `main` holds, counted before lowering.
fn output_forms(main: &interpreter_ir::IIRFunction) -> u64 {
    main.instructions.iter().filter(|i| i.op == "call_builtin").count() as u64
}

/// The VM step budget [`run_module`] gives `module`, derived from the
/// module itself (#18475), as Python's runner derives its own.
///
/// Every module this compiler writes is one straight-line `main`: no
/// jumps, no calls of its own, no helper functions. Each instruction
/// executes at most once. Each output form is lowered to a call of a core
/// prelude function, which gets a fixed allowance, so
///
/// ```text
///   steps ≤ len(main) + 1 + forms × MAX_STEPS_PER_OUTPUT_FORM
///           (the +1 is the budget check after `ret`)
/// ```
///
/// and that is the whole budget. Until #18475 it was a flat
/// [`MAX_IIR_INSTRUCTIONS`] (1,000,000) for every module, so a hand-built
/// module handed to this public function — `label L; jmp L` — spun a
/// million steps before stopping. Now it stops after three, while the
/// compiler's own output, which never loops, still gets exactly enough.
/// A `main` longer than the instruction budget (only possible by hand) is
/// capped at [`MAX_VM_STEPS`].
fn step_budget(module: &IIRModule) -> u64 {
    let Some(main) = module.get_function("main") else {
        // `execute` refuses a module with no `main` before running anything.
        return 1;
    };
    (main.instructions.len() as u64)
        .saturating_add(1)
        .saturating_add(output_forms(main).saturating_mul(MAX_STEPS_PER_OUTPUT_FORM))
        .min(MAX_VM_STEPS)
}

/// Run a compiled module on `vm-core`, capturing `print_i64` and `putchar`
/// into one ordered, bounded buffer (LANG83 "ordered output stream").
///
/// The run gets [`step_budget`]`(&module)` steps: one per instruction of
/// `main`, plus one.
pub fn run_module(mut module: IIRModule) -> Result<RunOutput, RunError> {
    let output = Arc::new(Mutex::new(Vec::<u8>::new()));
    let mut vm = VMCore::new();
    // Budgeted on the module as compiled, then lowered: `print_i64` and
    // `putchar` become core prelude functions over `host_write_byte`.
    vm.max_instructions = Some(step_budget(&module));
    iir_builtin_lowering::lower_core_io(&mut module).map_err(|e| RunError::Vm(e.to_string()))?;
    vm.set_byte_output(BoundedOutput(Arc::clone(&output)));
    let outcome = vm.execute(&mut module, "main", &[]);
    let stdout = String::from_utf8_lossy(
        &output
            .lock()
            .map_err(|_| RunError::Vm("Ruby output lock poisoned".into()))?,
    )
    .into_owned();
    match outcome {
        Ok(_) => Ok(RunOutput { stdout, trap: None }),
        Err(VMError::Trap { kind }) => Ok(RunOutput {
            stdout,
            trap: Some(kind),
        }),
        Err(error) => Err(RunError::Vm(error.to_string())),
    }
}

/// The one capability a run is granted: its own ordered, bounded output
/// buffer. No input, and never the process's streams.
struct BoundedOutput(Arc<Mutex<Vec<u8>>>);

impl ByteOutput for BoundedOutput {
    fn write_byte(&mut self, byte: u8) -> Result<(), HostError> {
        let mut buffer = self
            .0
            .lock()
            .map_err(|_| HostError::WriteFailed("Ruby output lock poisoned".into()))?;
        if buffer.len() >= MAX_OUTPUT_BYTES {
            return Err(HostError::WriteFailed("Ruby output limit exceeded".into()));
        }
        buffer.push(byte);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), HostError> {
        Ok(())
    }
}

/// Compile and run on the default release; a trap is an error here.
///
/// Kept for the LANG80 pilot's callers. [`run_source_at`] keeps the output
/// a trapping program wrote before it stopped.
pub fn run_source(source: &str) -> Result<String, String> {
    match run_source_at(source, None) {
        Ok(RunOutput { stdout, trap: None }) => Ok(stdout),
        Ok(RunOutput { trap: Some(kind), .. }) => Err(format!("trap: {kind}")),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests;
