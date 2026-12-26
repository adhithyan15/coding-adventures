//! # `WasmRuntime::with_step_budget`
//!
//! The counting rules are pinned in `wasm-execution/tests/step_budget.rs`.
//! These tests check that the runtime passes the budget to every engine it
//! builds (exports and the start function) and surfaces the typed error.

use wasm_runtime::{Limit, StepBudget, WasmRuntime};

/// `spin` never returns; `three` dispatches `i32.const`, `end`.
const MODULE: &str = r#"(module
  (func (export "spin") (loop (br 0)))
  (func (export "answer") (result i32) i32.const 42))"#;

fn instantiate(
    runtime: &WasmRuntime,
    wat: &str,
) -> Result<wasm_runtime::WasmInstance, wasm_execution::TrapError> {
    let module = wasm_wast_parser::parse_module(wat).expect("module should parse");
    let validated = runtime.validate(&module).expect("module should validate");
    runtime.instantiate(&validated)
}

#[test]
fn an_exported_loop_ends_with_the_typed_error() {
    let runtime = WasmRuntime::new().with_step_budget(StepBudget::Limited(10_000));
    let mut instance = instantiate(&runtime, MODULE).unwrap();
    let error = runtime.call(&mut instance, "spin", &[]).unwrap_err();
    assert_eq!(error.limit, Some(Limit::StepBudget { budget: 10_000 }));
    // The instance stays usable: the next call starts with a full budget.
    assert_eq!(runtime.call(&mut instance, "answer", &[]).unwrap(), vec![42]);
}

#[test]
fn the_budget_is_exact_through_the_runtime() {
    let enough = WasmRuntime::new().with_step_budget(StepBudget::Limited(2));
    let mut instance = instantiate(&enough, MODULE).unwrap();
    assert_eq!(enough.call(&mut instance, "answer", &[]).unwrap(), vec![42]);

    let short = WasmRuntime::new().with_step_budget(StepBudget::Limited(1));
    let error = short.call(&mut instance, "answer", &[]).unwrap_err();
    assert_eq!(error.limit, Some(Limit::StepBudget { budget: 1 }));
}

#[test]
fn a_looping_start_function_fails_instantiation_with_the_typed_error() {
    let runtime = WasmRuntime::new().with_step_budget(StepBudget::Limited(1_000));
    let error = match instantiate(
        &runtime,
        "(module (func $main (loop (br 0))) (start $main))",
    ) {
        Ok(_) => panic!("instantiation must fail"),
        Err(error) => error,
    };
    assert_eq!(error.limit, Some(Limit::StepBudget { budget: 1_000 }));
}
