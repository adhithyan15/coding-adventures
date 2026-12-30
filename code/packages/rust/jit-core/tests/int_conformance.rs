//! The JIT differential gate: every oracle corpus cell, executed COMPILED on
//! `GenericCirJit` via `JITCore` and diffed against the contract. Companion
//! to `vm-core`'s `int_conformance.rs` — same cells, same programs, the
//! compiled tier instead of the interpreter.
//!
//! Three properties make this gate load-bearing rather than vacuous:
//!
//! 1. **Operands are constants**, exactly like the interpreter gate, so the
//!    run exercises the whole pipeline — specialise, constant folding,
//!    emission, execution. A full-width overflow that folds to a wrapped
//!    constant would sail through emission and fail here (#24328's class).
//! 2. **The cell runs as a callee.** VM JIT handlers fire only on `call`
//!    instructions, never for the entry point — executing the cell program
//!    as `main` would run it interpreted while `is_compiled` smiled. Each
//!    cell compiles as `calc<n>` and a trivial `main` calls it, so the
//!    compiled binary really executes.
//! 3. **Compiled execution is proven, not assumed.** For every op the JIT
//!    lowers (`add`/`sub`/`mul`/`div`/`neg`) the test asserts the VM's
//!    `metrics_jit_hits` counter incremented across the run — a refusal
//!    would run the interpreter and agree vacuously. `mod`/`shl`/`shr`
//!    have no JIT lowering by design (the interpreter owns them); folded
//!    in-range constants still compile, out-of-range ones fall back and
//!    must still agree.
//!
//! `u8_wrap` mode is covered differentially (JIT vs interpreter, both
//! flagged) rather than against the oracle table, whose expectations are
//! written for the default mode.

use iir_int_oracle::corpus::{boundary_cells, exhaustive_u8_cells, Cell};
use iir_int_oracle::{check_engine, EngineAdapter, Mismatch, Op, Outcome, Width};
use interpreter_ir::function::{FunctionTypeStatus, IIRFunction};
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use jit_core::core::JITCore;
use jit_core::GenericCirJit;
use vm_core::core::VMCore;
use vm_core::errors::VMError;
use vm_core::value::Value;

/// `GenericCirJit` as an engine under test: one corpus cell becomes one tiny
/// IIR callee, compiled for real and invoked through a `call` so the JIT
/// handler fires.
struct JitEngine {
    vm: VMCore,
    jit: JITCore,
    next_callee: usize,
}

impl JitEngine {
    fn new(u8_wrap: bool) -> Self {
        let mut vm = VMCore::new();
        vm.u8_wrap = u8_wrap;
        let jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
        Self {
            vm,
            jit,
            next_callee: 0,
        }
    }

    fn hint(width: Width) -> &'static str {
        match width {
            Width::I64 => "i64",
            Width::U4 => "u4",
            Width::U8 => "u8",
            Width::U16 => "u16",
            Width::U32 => "u32",
        }
    }

    /// The JIT lowers these to real opcodes; anything else may fall back to
    /// the interpreter tier.
    fn lowers(op: Op) -> bool {
        matches!(op, Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Neg)
    }

    fn map_result(cell: &Cell, r: Result<Option<Value>, VMError>) -> Outcome {
        match r {
            Ok(Some(Value::Int(v))) => Outcome::Value(v),
            Ok(other) => panic!("{}: non-integer result {other:?}", cell.id()),
            Err(VMError::Trap { kind }) if kind == "Trap.Overflow" => Outcome::TrapOverflow,
            Err(VMError::DivisionByZero) => Outcome::DivZero,
            Err(other) => panic!("{}: unmappable engine error {other:?}", cell.id()),
        }
    }

    fn cell_instrs(cell: &Cell, hint: &str) -> Vec<IIRInstr> {
        let body = if cell.op.is_unary() {
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Int(cell.a)], "i64"),
                IIRInstr::new(
                    cell.op.name(),
                    Some("r".into()),
                    vec![Operand::Var("a".into())],
                    hint,
                ),
            ]
        } else {
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Int(cell.a)], "i64"),
                IIRInstr::new("const", Some("b".into()), vec![Operand::Int(cell.b)], "i64"),
                IIRInstr::new(
                    cell.op.name(),
                    Some("r".into()),
                    vec![Operand::Var("a".into()), Operand::Var("b".into())],
                    hint,
                ),
            ]
        };
        let mut instrs = body;
        instrs.push(IIRInstr::new(
            "ret",
            None,
            vec![Operand::Var("r".into())],
            hint,
        ));
        instrs
    }

    fn run_cell_once(&mut self, cell: &Cell) -> Outcome {
        // Unique callee per cell: the JIT cache and handler map are keyed by
        // function name, so reusing one name would run the first cell's
        // binary for every later cell (stale constants, wrong answers).
        let callee = format!("calc{}", self.next_callee);
        self.next_callee += 1;
        let hint = Self::hint(cell.width);
        // The signature stays `i64` (a register carrier): the guard refuses
        // `u4`-signed functions, and the width lives on the instructions,
        // which is what specialise and the emitter read.
        let mut calc = IIRFunction::new(&callee, vec![], "i64", Self::cell_instrs(cell, hint));
        calc.type_status = FunctionTypeStatus::FullyTyped;
        // The entry point only calls: its `call` dispatches to the compiled
        // handler when one was registered, else interprets.
        let entry = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new(
                    "call",
                    Some("r".into()),
                    vec![Operand::Var(callee.clone())],
                    hint,
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], hint),
            ],
        );
        let mut m = IIRModule::new("conform", "conform");
        m.add_or_replace(calc);
        m.add_or_replace(entry);
        let hits_before = self.vm.metrics_jit_hits();
        let r = self.jit.execute_with_jit(&mut self.vm, &mut m, "main", &[]);
        let outcome = Self::map_result(cell, r);
        if Self::lowers(cell.op) {
            // Proof the compiled binary executed: the handler ran exactly
            // once. Without this, a silent refusal would agree via the
            // interpreter and the gate would test nothing.
            assert!(
                self.jit.is_compiled(&callee),
                "{}: lowered op did not compile — gate would test the interpreter",
                cell.id()
            );
            assert_eq!(
                self.vm.metrics_jit_hits(),
                hits_before + 1,
                "{}: call did not reach compiled code",
                cell.id()
            );
        }
        outcome
    }
}

impl EngineAdapter for JitEngine {
    fn name(&self) -> &'static str {
        "generic-cir-jit"
    }

    fn run_cell(&mut self, cell: &Cell) -> Outcome {
        Self::run_cell_once(self, cell)
    }
}

fn assert_no_mismatches(mismatches: Vec<Mismatch>, layer: &str) {
    assert!(
        mismatches.is_empty(),
        "{layer}: {} cells diverge from the oracle (first 10):\n{}",
        mismatches.len(),
        mismatches
            .iter()
            .take(10)
            .map(|m| format!("  {}: expected {:?}, got {:?}", m.cell, m.expected, m.got))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn boundary_layer_agrees_with_the_oracle_compiled() {
    let cells = boundary_cells();
    let mut engine = JitEngine::new(false);
    let mismatches = check_engine(&mut engine, &cells);
    assert_no_mismatches(mismatches, "boundary");
}

#[test]
fn exhaustive_u8_layer_agrees_with_the_oracle_compiled() {
    let cells = exhaustive_u8_cells();
    let mut engine = JitEngine::new(false);
    let mismatches = check_engine(&mut engine, &cells);
    assert_no_mismatches(mismatches, "exhaustive-u8");
}

/// Tetrad mode, differentially: the JIT and the interpreter, both flagged,
/// must agree cell-for-cell (wrap-and-mask to 8 bits, never a trap).
/// Covers #24327 — the flag the JIT used to ignore.
#[test]
fn u8_wrap_mode_jit_agrees_with_interpreter() {
    let cells = boundary_cells();
    let mut jit = JitEngine::new(true);
    let mut vm = VMCore::new();
    vm.u8_wrap = true;
    let mut divergences = Vec::new();
    for cell in &cells {
        let got = jit.run_cell_once(cell);
        let want = run_interpreted(&mut vm, cell);
        if got != want {
            divergences.push(format!("{}: jit {got:?}, interp {want:?}", cell.id()));
            if divergences.len() >= 10 {
                break;
            }
        }
    }
    assert!(
        divergences.is_empty(),
        "u8_wrap: {} cells diverge between JIT and interpreter:\n{}",
        divergences.len(),
        divergences.join("\n")
    );
}

fn run_interpreted(vm: &mut VMCore, cell: &Cell) -> Outcome {
    let hint = JitEngine::hint(cell.width);
    let f = IIRFunction::new("main", vec![], hint, JitEngine::cell_instrs(cell, hint));
    let mut m = IIRModule::new("conform", "conform");
    m.add_or_replace(f);
    match vm.execute(&mut m, "main", &[]) {
        Ok(Some(Value::Int(v))) => Outcome::Value(v),
        Ok(other) => panic!("{}: non-integer result {other:?}", cell.id()),
        Err(VMError::Trap { kind }) if kind == "Trap.Overflow" => Outcome::TrapOverflow,
        Err(VMError::DivisionByZero) => Outcome::DivZero,
        Err(other) => panic!("{}: unmappable engine error {other:?}", cell.id()),
    }
}
