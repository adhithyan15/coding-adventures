//! # The LANG84 release path: `py-int-print`/`py-float-print` (or `py2-int-print`) for one exact CPython release
//!
//! ```text
//!   source ──► resolve_release ──► GrammarLexer(python<release>.tokens)
//!          ──► GrammarParser(python<release>.grammar) ──► GrammarASTNode
//!          ──► int_lower.rs (walks the tree in place; reads a ReleaseProfile)
//!          ──► IIRModule of LANG83 registry ops ──► any of the nine backends
//! ```
//!
//! The first three stages are generic and table-driven, in `python-parser`'s
//! release API. This module only resolves the release's profile, bounds a
//! caller-supplied tree, runs the walker and validates the result.
//!
//! LANG79's float pilot ([`crate::compile_source`]) is a separate path over
//! the legacy minor-line grammar `"3.12"`; nothing here calls it, and it
//! does not call this. `tests/iir_path.rs` keeps the two apart.

use std::sync::{Arc, Mutex};

use coding_adventures_python_parser::{parse_python_at, resolve_release, FrontendBudgets};
use interpreter_ir::{IIRFunction, IIRModule, Operand};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};
use vm_core::{ByteOutput, HostError};
use vm_core::{errors::VMError, frame::VMFrame, VMCore};

use crate::float_repr::{self, MAX_STEPS_PER_FLOAT_PRINT};
use crate::frontend_error::FrontendError;
use crate::int_lower::{shown_rule, Lowering, MAX_IIR_INSTRUCTIONS, MAX_REGISTERS_PER_FUNCTION};
use crate::profiles::{profile_for, ReleaseProfile};

/// The integer subset every Python 3 release lowers, the default release
/// (`DEFAULT_RELEASE`) included, as `code/grammars/python/subsets.csv` names
/// it. Each release's own subsets are its profile's
/// (`profiles::profile_for(release).subsets`); [`SUBSETS`] lists them all.
pub const SUBSET: &str = "py-int-print";

/// Every subset the release path lowers (LANG84 phase 7c slice 1 added
/// `py2-int-print`, slice 3 `py-float-print`).
pub const SUBSETS: &[&str] = &["py-int-print", "py2-int-print", "py-float-print"];

// Budgets for a caller-supplied tree (LANG84 C5). A tree that came from
// source is already bounded by the parser's token and depth budgets; one
// handed in directly is not, so `compile_cst` measures it first.
const MAX_AST_ITEMS: usize = 16_384;
const MAX_AST_DEPTH: usize = 256;
const MAX_AST_TEXT_BYTES: usize = 1024 * 1024;
const MAX_AST_FIELD_BYTES: usize = 64 * 1024;
/// Bytes of output the VM runner keeps before refusing to write more.
const MAX_OUTPUT_BYTES: usize = 1_000_000;

/// The fewest instructions `main` spends on one float `print` of its own:
/// the instruction that computes the value (at least a `const`), the `call`
/// of `__py_write_float`, and the newline's `const` and `putchar`.
const MIN_MAIN_INSTRUCTIONS_PER_FLOAT_PRINT: u64 = 4;

/// The ceiling on any module's step budget (see [`step_budget`]): what the
/// largest module the instruction limit admits could need,
///
/// ```text
///   MAX_IIR_INSTRUCTIONS × (1 + 1,024 + 1,024 / 4)  = 1,281,000,000
/// ```
///
/// one step for each instruction, an output form's allowance for each, and
/// the float allowance, since a float print costs `main` at least
/// [`MIN_MAIN_INSTRUCTIONS_PER_FLOAT_PRINT`] instructions. A module only
/// gets this much when its own size says it needs it.
const MAX_VM_STEPS: u64 = MAX_IIR_INSTRUCTIONS as u64
    * (1 + MAX_STEPS_PER_OUTPUT_FORM + MAX_STEPS_PER_FLOAT_PRINT / MIN_MAIN_INSTRUCTIONS_PER_FLOAT_PRINT);

/// The most steps one output form (`print_i64`, `putchar`) takes once it is a
/// core prelude call: the digit loop of any `i64` is under 400.
const MAX_STEPS_PER_OUTPUT_FORM: u64 = 1_024;

/// The output forms `main` holds, counted before lowering.
fn output_forms(main: &interpreter_ir::IIRFunction) -> u64 {
    main.instructions.iter().filter(|i| i.op == "call_builtin").count() as u64
}

/// The VM step budget [`run_module`] gives `module`, derived from the
/// module itself.
///
/// The compiler's `main` is straight-line (the subsets have no loops and no
/// user functions), so it executes each of its instructions at most once.
/// Until LANG83 PR7c-py that was the whole budget, because a float print was
/// one `call_builtin write_f64_py` step. Now each float print is one
/// `call __py_write_float` in `main`, and its run takes at most
/// [`MAX_STEPS_PER_FLOAT_PRINT`] steps, so
///
/// ```text
///   steps ≤ len(main) + calls of __py_write_float × 1,024   (+1 for the
///                                                          check after `ret`)
/// ```
///
/// That bound is exact enough to stop a hand-built looping module in a few
/// steps (`label L; jmp L` gets its own length plus one), where the flat
/// ceiling [`MAX_VM_STEPS`] would let it spin for 1.28 billion (minutes even in
/// a release build; security review of PR7c-py).
/// The flat 1,000,000 that preceded PR7c-py refused valid programs: the
/// 2,048-line, 64 KiB `print(-1.2345678901234567e-308)` program, which the
/// default frontend budgets accept, needs about 1.4 million steps.
fn step_budget(module: &IIRModule) -> u64 {
    let Some(main) = module.get_function("main") else {
        // `execute` refuses a module with no `main` before running anything.
        return 1;
    };
    let prints = main
        .instructions
        .iter()
        .filter(|instruction| {
            instruction.op == "call"
                && instruction.srcs.first().and_then(Operand::as_var) == Some(float_repr::WRITE_FLOAT)
        })
        .count() as u64;
    (main.instructions.len() as u64)
        .saturating_add(1)
        .saturating_add(prints.saturating_mul(MAX_STEPS_PER_FLOAT_PRINT))
        .saturating_add(output_forms(main).saturating_mul(MAX_STEPS_PER_OUTPUT_FORM))
        .min(MAX_VM_STEPS)
}

/// Lex, parse and compile `source` against exactly one CPython release.
///
/// `release` is `None` for `DEFAULT_RELEASE` (`3.13.16`) or an exact
/// inventory ID such as `Some("3.0a1")`. An unknown ID, a row with no grammar
/// pair, or a row with no IIR profile is a typed error: nothing falls back to
/// a neighbouring release or to a legacy minor-line grammar (LANG84 C4).
pub fn compile_source_at(
    source: &str,
    release: Option<&str>,
    module_name: &str,
    budgets: &FrontendBudgets,
) -> Result<IIRModule, FrontendError> {
    let (release, profile) = release_and_profile(release)?;
    check_module_name(release, module_name)?;
    let parsed = parse_python_at(source, Some(release), budgets)?;
    finish(release, profile, module_name, &parsed.ast)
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

fn release_and_profile(release: Option<&str>) -> Result<(&'static str, &'static ReleaseProfile), FrontendError> {
    let release = resolve_release(release)?;
    let profile = profile_for(release).ok_or_else(|| FrontendError::ReleaseNotAvailable {
        release: release.to_string(),
        stage: format!("no IIR profile for any of {} (iir_status is -)", SUBSETS.join(", ")),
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
    profile: &ReleaseProfile,
    module_name: &str,
    ast: &GrammarASTNode,
) -> Result<IIRModule, FrontendError> {
    let instructions = Lowering::new(release, profile).lower_file(ast)?;
    let mut module = IIRModule::new(module_name, "python");
    module.entry_point = Some("main".into());
    // LANG84 "Selection API": the module names the one release whose grammar
    // produced it, so a backend, a cache key or a test can tell a 3.0a1
    // module from a 3.13.16 one even when their instructions are identical.
    module.release = Some(release.to_string());
    // LANG83 PR7c-py: `repr(float)` is this compiler's own code. The helpers
    // go only into a module whose `main` holds a float print, so every
    // `py-int-print` and `py2-int-print` module is exactly `main`, as before.
    // (A print after a certain trap is still lowered, dead, so a module that
    // traps first still carries them.)
    let prints_a_float = instructions.iter().any(|instruction| {
        instruction.op == "call"
            && instruction.srcs.first().and_then(Operand::as_var) == Some(float_repr::WRITE_FLOAT)
    });
    module.add_or_replace(IIRFunction::new("main", vec![], "i64", instructions));
    if prints_a_float {
        for helper in float_repr::float_repr_helpers() {
            module.add_or_replace(helper);
        }
    }
    let errors = module.validate();
    if !errors.is_empty() {
        // Unreachable for trees the walker accepted; reported, not panicked.
        return Err(FrontendError::Unsupported {
            release: release.to_string(),
            rule: shown_rule(&ast.rule_name),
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
/// that went over (`int_lower`'s module docs, "Registers"); this is the
/// backstop that makes "compiles" imply "vm-core will load it" by
/// construction rather than by two counts agreeing. It also covers the
/// float helpers, which have parameters and are written by
/// `float_repr`, not counted by the walker. vm-core's check is linear, and
/// allocation-free for a function well below the limit, which every
/// helper is.
///
/// Unreachable for any tree the walker accepted; a refusal still names the
/// function, as a `Budget` with no position (the code is the compiler's).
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
/// it stopped on one (after that output, as CPython prints before raising).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOutput {
    /// Everything `print` wrote, in order.
    pub stdout: String,
    /// `Some("Trap.DivZero")` or `Some("Trap.Overflow")` when it trapped.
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
    let module = compile_source_at(source, release, "python-script", &FrontendBudgets::default())
        .map_err(RunError::Frontend)?;
    run_module(module)
}

/// Run a compiled module on `vm-core`, capturing `print_i64` and `putchar`
/// into one ordered, bounded buffer (LANG83 "ordered output stream").
///
/// | builtin     | writes                                                    |
/// | ----------- | --------------------------------------------------------- |
/// | `print_i64` | an `int` and its newline                                  |
/// | `putchar`   | one byte: a newline, or a character of a float's `repr`   |
///
/// Since LANG83 PR7c-py the module writes every character of a float itself
/// (`__py_write_float`), so the runner registers no float writer.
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
            .map_err(|_| RunError::Vm("Python output lock poisoned".into()))?,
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
            .map_err(|_| HostError::WriteFailed("Python output lock poisoned".into()))?;
        if buffer.len() >= MAX_OUTPUT_BYTES {
            return Err(HostError::WriteFailed("Python output limit exceeded".into()));
        }
        buffer.push(byte);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), HostError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    //! LANG83 PR7c-py: the module's own `repr(float)` against a Rust `repr`
    //! oracle (the PR6a layout `write_f64_py` wrote, removed in PR7e) and
    //! host `python3`, what one print costs on the VM, and the runner's step
    //! budget against the largest program the limits accept.

    use super::*;
    use coding_adventures_python_parser::{MAX_TRUSTED_SOURCE_BYTES, MAX_TRUSTED_TOKENS};

    /// `repr(x)` for a float, as a Rust oracle: the layout vm-core's PR6a
    /// formatter wrote for `write_f64_py` (removed in LANG83 PR7e with the
    /// builtin), over vm-core's shortest digits. It is the reference the
    /// module's own `__py_write_float` must match.
    fn repr_oracle(x: f64) -> String {
        if x.is_nan() {
            return "nan".into(); // every NaN, whatever its sign bit
        }
        let sign = if x.is_sign_negative() { "-" } else { "" };
        if x.is_infinite() {
            return format!("{sign}inf");
        }
        if x == 0.0 {
            return format!("{sign}0.0");
        }
        let (d, e) = vm_core::float_format::shortest_digits(x);
        let digits = d.to_string();
        let n = digits.len() as i32;
        let body = if (-4..16).contains(&e) {
            if e < 0 {
                format!("0.{}{digits}", "0".repeat((-e - 1) as usize))
            } else if n <= e + 1 {
                format!("{digits}{}.0", "0".repeat((e + 1 - n) as usize))
            } else {
                format!("{}.{}", &digits[..(e + 1) as usize], &digits[(e + 1) as usize..])
            }
        } else {
            let point = if n > 1 { format!(".{}", &digits[1..]) } else { String::new() };
            format!("{}{point}e{}{:02}", &digits[..1], if e < 0 { '-' } else { '+' }, e.unsigned_abs())
        };
        format!("{sign}{body}")
    }

    /// The oracle is what host `python3` prints: rows generated by python3
    /// 3.13 (`repr`) for every layout edge, the extremes and a tie.
    #[test]
    fn the_repr_oracle_matches_host_python3() {
        for (x, want) in [
            (1.0, "1.0"),
            (100.0, "100.0"),
            (0.1, "0.1"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e+16"),
            (1e-4, "0.0001"),
            (1e-5, "1e-05"),
            (1.5e-7, "1.5e-07"),
            (-2.5, "-2.5"),
            (5e-324, "5e-324"),
            (1.7976931348623157e308, "1.7976931348623157e+308"),
            (2.9802322387695312e-08, "2.9802322387695312e-08"),
            (123456789012345680.0, "1.2345678901234568e+17"),
            (1e100, "1e+100"),
            (-0.0, "-0.0"),
            (f64::NEG_INFINITY, "-inf"),
            (-f64::NAN, "nan"),
        ] {
            assert_eq!(repr_oracle(x), want, "{x:e}");
        }
    }

    /// A Python 3 spelling of `x` that reads back as exactly `x`: Rust's
    /// shortest round-trip `{:e}` form (`1.5e0`, `5e-324`), a `-` (that is,
    /// `f64_neg`) for a negative value, and arithmetic for the specials
    /// (`py-float-print` refuses a literal that overflows to `inf`).
    fn spelling(x: f64) -> String {
        let magnitude = if x.is_nan() {
            "(1e308 * 10 - 1e308 * 10)".to_string()
        } else if x.is_infinite() {
            "(1e308 * 10)".to_string()
        } else {
            format!("{:e}", x.abs())
        };
        if x.is_sign_negative() {
            format!("-{magnitude}")
        } else {
            magnitude
        }
    }

    /// Every layout boundary of `repr`, the specials, and a deterministic
    /// sweep of bit patterns, each with both signs: 1,248 values.
    fn sweep() -> Vec<f64> {
        let mut values: Vec<f64> = vec![
            0.0, f64::INFINITY, f64::NAN, 1.0, 1.5, 2.5, 0.1, 0.5, 0.3, 123.456, 4.35, 100.0, 1e15, 1e16,
            9.999999999999998e15, 1.0000000000000002e16, 1234567890123456.8, 1e-4, 1e-5, 9.999e-5,
            1.2345e-4, 0.00012345678901234567, 1.5e-7, 1e22, 1e21, 1e100, 1e-100, 1e-9, 1e-10, 1e9, 1e10,
            1.7976931348623157e308, 5e-324, 1e-323, 2.2250738585072014e-308, 1.2345678901234567e-308,
            4503599627370496.0, 9007199254740992.0, 9007199254740993.0, 12345678901234567.0,
            0.30000000000000004, 1.0 / 3.0, 2.0 / 3.0, 1e-300, 1e300, 0.14285714285714285,
        ];
        // xorshift64 over raw bit patterns; non-finite and zero patterns
        // are skipped (the specials above cover them).
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        while values.len() < 624 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let x = f64::from_bits(state);
            if x.is_finite() && x != 0.0 {
                values.push(x.abs());
            }
        }
        values.iter().flat_map(|&x| [x, -x]).collect()
    }

    /// Steps one module takes on vm-core, its output discarded.
    fn steps(mut module: IIRModule) -> u64 {
        let mut vm = VMCore::new();
        iir_builtin_lowering::lower_core_io(&mut module).unwrap();
        vm.set_byte_output(BoundedOutput(Arc::default()));
        vm.execute(&mut module, "main", &[]).unwrap();
        vm.metrics_instrs()
    }

    fn compile(source: &str) -> IIRModule {
        compile_source_at(source, None, "t", &FrontendBudgets::default()).unwrap()
    }

    /// `print(x)` writes `repr(x)` byte for byte as the PR6a layout
    /// ([`repr_oracle`]) does, over the sweep. The programs are batched (one
    /// print per line, each line checked) to keep the run short. Each batch
    /// is also a valid Python 3 program, so where a host `python3` is
    /// installed it runs the same source and must print the same bytes.
    #[test]
    fn write_float_matches_the_pr6a_repr_byte_for_byte() {
        let host = std::process::Command::new("python3")
            .args(["-I", "-c", "pass"])
            .output()
            .is_ok_and(|out| out.status.success());
        if !host {
            eprintln!("SKIP host python3 half: no `python3` on PATH");
        }
        let values = sweep();
        assert_eq!(values.len(), 1_248);
        for batch in values.chunks(208) {
            let source: String = batch.iter().map(|&x| format!("print({})\n", spelling(x))).collect();
            let want: String = batch
                .iter()
                .map(|&x| format!("{}\n", repr_oracle(x)))
                .collect();
            let ran = run_source_at(&source, None).unwrap();
            assert_eq!(ran.trap, None);
            for ((got, want), x) in ran.stdout.lines().zip(want.lines()).zip(batch) {
                assert_eq!(got, want, "print({})", spelling(*x));
            }
            assert_eq!(ran.stdout, want);
            if host {
                let out = std::process::Command::new("python3").args(["-I", "-c", &source]).output().unwrap();
                assert!(out.status.success());
                assert_eq!(String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"), want);
            }
        }
    }

    /// No float print costs more than [`MAX_STEPS_PER_FLOAT_PRINT`] steps,
    /// the whole `print(x)` program included, so the budget derived from it
    /// holds. The dearest are measured, not guessed.
    #[test]
    fn one_float_print_stays_within_its_step_bound() {
        let mut dearest = (0u64, 0.0f64);
        for x in sweep() {
            let cost = steps(compile(&format!("print({})\n", spelling(x))));
            assert!(cost <= MAX_STEPS_PER_FLOAT_PRINT, "print({}) took {cost} steps", spelling(x));
            if cost > dearest.0 {
                dearest = (cost, x);
            }
        }
        eprintln!("dearest float print: {} steps for {}", dearest.0, spelling(dearest.1));
        // The bound has headroom, but not so much that it means nothing.
        assert!(dearest.0 > MAX_STEPS_PER_FLOAT_PRINT / 2, "{dearest:?}");
        for source in ["print(1.5)\n", "print(-1.2345678901234567e-308)\n", "print(1e15)\n", "print(-1.2345678901234567e15)\n", "print(0.0)\n", "print(1e308 * 10 - 1e308 * 10)\n", "print(-0.00012345678901234567)\n"] {
            eprintln!("{source:?}: {} steps", steps(compile(source)));
        }
    }

    /// The step budget covers the largest program the limits accept with
    /// the dearest float print. A flat budget of `MAX_IIR_INSTRUCTIONS`
    /// (what the runner had while a print was one builtin step) refuses it.
    #[test]
    fn the_step_budget_covers_the_largest_float_printing_program() {
        let line = "print(-1.2345678901234567e-308)\n";
        let lines = |count: usize| line.repeat(count);
        // run_source_at's own limits: the default frontend budgets. Find the
        // largest repetition the compiler still accepts.
        let (mut fits, mut over) = (1usize, 2usize);
        while compile_source_at(&lines(over), None, "t", &FrontendBudgets::default()).is_ok() {
            fits = over;
            over *= 2;
        }
        while over - fits > 1 {
            let middle = fits + (over - fits) / 2;
            if compile_source_at(&lines(middle), None, "t", &FrontendBudgets::default()).is_ok() {
                fits = middle;
            } else {
                over = middle;
            }
        }
        let ran = run_source_at(&lines(fits), None).unwrap_or_else(|e| panic!("{fits} lines: {e}"));
        assert_eq!(ran.stdout, "-1.2345678901234567e-308\n".repeat(fits));
        let module = compile(&lines(fits));
        let budget = step_budget(&module);
        let needed = steps(module);
        assert!(needed > MAX_IIR_INSTRUCTIONS as u64, "{fits} lines took only {needed} steps");
        assert!(needed <= budget && budget <= MAX_VM_STEPS, "{needed} {budget}");

        // The trusted maximum a caller may ask for: 1 MiB of source and
        // 256 Ki tokens, run through `run_module`. Here the binding limit is
        // vm-core's frame, which holds at most 65,536 registers
        // (`MAX_REGISTERS_PER_FUNCTION`); each such line uses three, as it
        // did before PR7c-py, because every print's unused result shares
        // `py_repr`. `main` also holds `py_repr` and its exit register, so
        // `count` lines need 3 × count + 2 ≤ 65,536, and one line more is
        // refused by the compiler (#18419), not by the VM at load time.
        let trusted = FrontendBudgets {
            max_source_bytes: MAX_TRUSTED_SOURCE_BYTES,
            max_tokens: MAX_TRUSTED_TOKENS,
            ..FrontendBudgets::default()
        };
        let registers = |module: &IIRModule| {
            let main = module.get_function("main").unwrap();
            main.instructions.iter().filter_map(|i| i.dest.as_deref()).collect::<std::collections::HashSet<_>>().len()
        };
        let per_line = registers(&compile(&lines(2))) - registers(&compile(&lines(1)));
        assert_eq!(per_line, 3);
        let count = (MAX_REGISTERS_PER_FUNCTION - 2) / per_line;
        let module = compile_source_at(&lines(count), None, "t", &trusted).unwrap();
        assert_eq!(registers(&module), per_line * count + 2);
        assert!(registers(&module) <= MAX_REGISTERS_PER_FUNCTION);
        let over = compile_source_at(&lines(count + 1), None, "t", &trusted).unwrap_err();
        assert!(
            matches!(&over, FrontendError::Budget { which: "registers per function", function: Some(f), start: Some((line, 1)), .. }
                if f == "main" && *line == count + 1),
            "{over:?}"
        );
        assert!(step_budget(&module) < MAX_VM_STEPS);
        let ran = run_module(module).unwrap_or_else(|e| panic!("{count} lines: {e}"));
        assert_eq!(ran.stdout.lines().count(), count);
        eprintln!("default budgets: {fits} lines, {needed} steps; trusted: {count} lines");
    }

    /// A hand-built module that loops is stopped by a budget sized from its
    /// own length, not the 257-million-step ceiling (security review of
    /// PR7c-py): `label L; jmp L` in `main`, and a `main` that calls
    /// `__py_digit_count` in a loop, each fail with the step-limit error.
    #[test]
    fn a_looping_module_gets_a_budget_from_its_own_size() {
        use interpreter_ir::IIRInstr;
        let var = |name: &str| Operand::Var(name.to_string());
        let looping = |body: Vec<IIRInstr>| {
            let mut module = compile("print(1.5)\n");
            module.add_or_replace(IIRFunction::new("main", vec![], "i64", body));
            module
        };
        let spin = looping(vec![
            IIRInstr::new("label", None, vec![var("again")], "void"),
            IIRInstr::new("jmp", None, vec![var("again")], "void"),
        ]);
        assert_eq!(step_budget(&spin), 3);
        let calls = looping(vec![
            IIRInstr::new("const", Some("d".into()), vec![Operand::Int(12345)], "i64"),
            IIRInstr::new("label", None, vec![var("again")], "void"),
            IIRInstr::new("call", Some("n".into()), vec![var(float_repr::DIGIT_COUNT), var("d")], "i64"),
            IIRInstr::new("jmp", None, vec![var("again")], "void"),
        ]);
        assert_eq!(step_budget(&calls), 5);
        // A loop around the float helper itself gets one print's worth per call site.
        let prints = looping(vec![
            IIRInstr::new("const", Some("x".into()), vec![Operand::Float(1.5)], "f64"),
            IIRInstr::new("label", None, vec![var("again")], "void"),
            IIRInstr::new("call", Some("r".into()), vec![var(float_repr::WRITE_FLOAT), var("x")], "i64"),
            IIRInstr::new("jmp", None, vec![var("again")], "void"),
        ]);
        assert_eq!(step_budget(&prints), 5 + MAX_STEPS_PER_FLOAT_PRINT);
        for module in [spin, calls, prints] {
            match run_module(module) {
                Err(RunError::Vm(message)) => assert!(message.contains("step limit"), "{message}"),
                other => panic!("a looping module ran to {other:?}"),
            }
        }
        // Compiler output gets its own size's worth, plus the allowance for
        // each of its two `print` forms, and runs.
        let module = compile("print(1)\nprint(-1.7976931348623157e308)\n");
        let main_len = module.get_function("main").unwrap().instructions.len() as u64;
        let forms = 2 * MAX_STEPS_PER_OUTPUT_FORM;
        assert_eq!(step_budget(&module), main_len + 1 + MAX_STEPS_PER_FLOAT_PRINT + forms);
        assert_eq!(run_module(module).unwrap().stdout, "1\n-1.7976931348623157e+308\n");
    }
}
