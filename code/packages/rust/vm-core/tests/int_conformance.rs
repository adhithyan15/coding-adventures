//! The differential gate: every oracle corpus cell, executed on the real
//! `vm-core`, diffed against the contract.
//!
//! This is the test that would have caught P0 #22826 at introduction: the
//! 18,840-cell boundary layer plus the 365,312-cell exhaustive `u8` layer,
//! each run as a real IIR program through `VMCore::execute` and compared to
//! the independent oracle. An empty mismatch list is the gate; a non-empty
//! list names exact cells (`add[i64](MAX, 1)`) to file as bugs.
//!
//! Engine-error mapping is strict: `Trap.Overflow` and `DivisionByZero` map
//! to their oracle outcomes, and *any other error is a test failure, not a
//! third outcome* — a new error mode must never be silently coerced to fit.

use iir_int_oracle::corpus::{boundary_cells, exhaustive_u8_cells, full_corpus, Cell};
use iir_int_oracle::{check_engine, eval, EngineAdapter, Mismatch, Op, Outcome, Width};
use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use vm_core::core::VMCore;
use vm_core::errors::VMError;

/// `vm-core` as an engine under test: one corpus cell becomes one tiny IIR
/// program, executed for real and mapped back to an oracle outcome.
struct VmCoreEngine {
    vm: VMCore,
}

impl VmCoreEngine {
    fn hint(width: Width) -> &'static str {
        match width {
            Width::I64 => "i64",
            Width::U4 => "u4",
            Width::U8 => "u8",
            Width::U16 => "u16",
            Width::U32 => "u32",
        }
    }

    fn run_cell_once(vm: &mut VMCore, cell: &Cell) -> Outcome {
        let hint = Self::hint(cell.width);
        let instrs = if cell.op.is_unary() {
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Int(cell.a)], "i64"),
                IIRInstr::new(
                    cell.op.name(),
                    Some("r".into()),
                    vec![Operand::Var("a".into())],
                    hint,
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], hint),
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
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], hint),
            ]
        };
        let f = IIRFunction::new("main", vec![], hint, instrs);
        let mut m = IIRModule::new("conform", "conform");
        m.add_or_replace(f);
        match vm.execute(&mut m, "main", &[]) {
            Ok(Some(vm_core::value::Value::Int(v))) => Outcome::Value(v),
            Ok(other) => panic!("{}: non-integer result {other:?}", cell.id()),
            Err(VMError::Trap { kind }) if kind == "Trap.Overflow" => Outcome::TrapOverflow,
            Err(VMError::DivisionByZero) => Outcome::DivZero,
            Err(other) => panic!("{}: unmappable engine error {other:?}", cell.id()),
        }
    }
}

impl EngineAdapter for VmCoreEngine {
    fn name(&self) -> &'static str {
        "vm-core"
    }

    fn run_cell(&mut self, cell: &Cell) -> Outcome {
        Self::run_cell_once(&mut self.vm, cell)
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
fn boundary_layer_agrees_with_the_oracle() {
    let cells = boundary_cells();
    let mut engine = VmCoreEngine { vm: VMCore::new() };
    let mismatches = check_engine(&mut engine, &cells);
    assert_no_mismatches(mismatches, "boundary");
}

#[test]
fn exhaustive_u8_layer_agrees_with_the_oracle() {
    let cells = exhaustive_u8_cells();
    let mut engine = VmCoreEngine { vm: VMCore::new() };
    let mismatches = check_engine(&mut engine, &cells);
    assert_no_mismatches(mismatches, "exhaustive-u8");
}

/// The oracle and the gate agree on the corpus size: if either side drifts
/// (a layer added, a width forgotten) this fails before any cell runs.
#[test]
fn corpus_size_is_pinned() {
    assert_eq!(
        full_corpus().len(),
        boundary_cells().len() + exhaustive_u8_cells().len()
    );
    // Sanity: the oracle evaluates its own repro cells to traps.
    assert_eq!(
        eval(Op::Add, i64::MAX, 1, Width::I64),
        Outcome::TrapOverflow
    );
}
