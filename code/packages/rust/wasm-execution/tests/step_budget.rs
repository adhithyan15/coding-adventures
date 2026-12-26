//! # Step budget: a looping program ends with a typed error
//!
//! See `src/budget.rs` for the rules these tests pin: one step per dispatched
//! instruction (structural ones included), the budget is exact, it covers one
//! top-level call with all its nested calls, and no WebAssembly construct can
//! catch its exhaustion.
//!
//! Bodies are hand-assembled so that each test can count its instructions.
//! The opcodes used (WebAssembly Core Specification §5.4):
//!
//! | byte | instruction | byte | instruction |
//! |------|-------------|------|-------------|
//! | 0x00 | unreachable | 0x10 | call        |
//! | 0x02 | block       | 0x12 | return_call |
//! | 0x03 | loop        | 0x1A | drop        |
//! | 0x0B | end         | 0x1F | try_table   |
//! | 0x0C | br          | 0x41 | i32.const   |

use std::rc::Rc;
use wasm_execution::{
    HostFunction, Limit, LinearMemory, StepBudget, TrapError, WasmEngineConfig,
    WasmExecutionEngine, WasmValue,
};
use wasm_types::{FuncType, FunctionBody};

/// `(loop (br 0))` then the function's `end`: never terminates.
const SPIN: &[u8] = &[0x03, 0x40, 0x0C, 0x00, 0x0B, 0x0B];
/// `i32.const 1; drop; end`: exactly three steps.
const THREE_STEPS: &[u8] = &[0x41, 0x01, 0x1A, 0x0B];

fn nullary() -> FuncType {
    FuncType {
        params: vec![],
        results: vec![],
    }
}

fn engine(
    bodies: &[Option<&[u8]>],
    host_functions: Vec<Option<Rc<dyn HostFunction>>>,
) -> WasmExecutionEngine {
    WasmExecutionEngine::new(WasmEngineConfig {
        memories: vec![],
        tables: vec![],
        globals: vec![],
        global_types: vec![],
        func_types: bodies.iter().map(|_| nullary()).collect(),
        func_bodies: bodies
            .iter()
            .map(|b| {
                b.map(|code| FunctionBody {
                    locals: vec![],
                    code: code.to_vec(),
                })
            })
            .collect(),
        host_functions,
    })
}

/// Run function 0 of a module-defined-only program under `budget`.
fn run(bodies: &[&[u8]], budget: StepBudget) -> Result<Vec<WasmValue>, TrapError> {
    let some: Vec<Option<&[u8]>> = bodies.iter().map(|b| Some(*b)).collect();
    let mut e = engine(&some, bodies.iter().map(|_| None).collect());
    e.set_step_budget(budget);
    e.call_function(0, &[])
}

fn assert_exhausted(result: Result<Vec<WasmValue>, TrapError>, budget: u64) {
    let error = result.expect_err("the budget should have run out");
    assert_eq!(error.limit, Some(Limit::StepBudget { budget }));
    assert!(!error.is_exception);
    assert_eq!(
        error.to_string(),
        format!("TrapError: step budget of {budget} instructions exhausted")
    );
}

#[test]
fn an_infinite_loop_ends_with_a_typed_budget_error() {
    assert_exhausted(run(&[SPIN], StepBudget::Limited(1_000)), 1_000);
}

#[test]
fn the_budget_is_exact_at_the_boundary() {
    assert!(run(&[THREE_STEPS], StepBudget::Limited(3)).is_ok());
    assert_exhausted(run(&[THREE_STEPS], StepBudget::Limited(2)), 2);
    assert_exhausted(run(&[THREE_STEPS], StepBudget::Limited(0)), 0);
}

#[test]
fn a_program_under_budget_is_unaffected_and_the_default_is_unlimited() {
    // local i32 counter := 10_000; loop { counter -= 1; br_if 0 counter != 0 }
    // then return the counter (0).
    let countdown: &[u8] = &[
        0x41, 0x90, 0xCE, 0x00, // i32.const 10000
        0x21, 0x00, // local.set 0
        0x03, 0x40, // loop
        0x20, 0x00, 0x41, 0x01, 0x6B, 0x22, 0x00, // local.get 0 - 1, local.tee 0
        0x0D, 0x00, // br_if 0
        0x0B, // end (loop)
        0x20, 0x00, // local.get 0
        0x0B, // end
    ];
    let program = |budget: Option<StepBudget>| {
        let mut e = WasmExecutionEngine::new(WasmEngineConfig {
            memories: vec![],
            tables: vec![],
            globals: vec![],
            global_types: vec![],
            func_types: vec![FuncType {
                params: vec![],
                results: vec![wasm_types::ValueType::I32],
            }],
            func_bodies: vec![Some(FunctionBody {
                locals: vec![wasm_types::ValueType::I32],
                code: countdown.to_vec(),
            })],
            host_functions: vec![None],
        });
        if let Some(b) = budget {
            e.set_step_budget(b);
        }
        e.call_function(0, &[])
    };
    let expected = vec![WasmValue::I32(0)];
    assert_eq!(program(None).unwrap(), expected);
    assert_eq!(program(Some(StepBudget::Unlimited)).unwrap(), expected);
    assert_eq!(program(Some(StepBudget::Limited(1_000_000))).unwrap(), expected);
}

#[test]
fn nested_calls_spend_the_same_budget() {
    // main: call 1; end  (2 steps) + callee (3 steps) = 5.
    let main: &[u8] = &[0x10, 0x01, 0x0B];
    assert!(run(&[main, THREE_STEPS], StepBudget::Limited(5)).is_ok());
    assert_exhausted(run(&[main, THREE_STEPS], StepBudget::Limited(4)), 4);
    // An infinite loop inside a callee is stopped too.
    assert_exhausted(run(&[main, SPIN], StepBudget::Limited(1_000)), 1_000);
}

#[test]
fn an_endless_tail_call_chain_is_stopped() {
    // return_call 0: constant stack depth, so the call-depth guard never fires.
    let forever: &[u8] = &[0x12, 0x00, 0x0B];
    assert_exhausted(run(&[forever], StepBudget::Limited(1_000)), 1_000);
}

#[test]
fn every_top_level_call_gets_a_full_budget() {
    let mut e = engine(&[Some(THREE_STEPS)], vec![None]);
    e.set_step_budget(StepBudget::Limited(3));
    assert!(e.call_function(0, &[]).is_ok());
    assert!(e.call_function(0, &[]).is_ok());
}

#[test]
fn catch_all_cannot_catch_budget_exhaustion() {
    // block { try_table (catch_all 0) { loop { br 0 } } }
    let guarded_spin: &[u8] = &[
        0x02, 0x40, // block
        0x1F, 0x40, 0x01, 0x02, 0x00, // try_table (catch_all label=0)
        0x03, 0x40, 0x0C, 0x00, 0x0B, // loop br 0 end
        0x0B, // end (try_table)
        0x0B, // end (block)
        0x0B, // end
    ];
    assert_exhausted(run(&[guarded_spin], StepBudget::Limited(1_000)), 1_000);
}

#[test]
fn an_ordinary_trap_under_budget_carries_no_limit() {
    let error = run(&[&[0x00, 0x0B]], StepBudget::Limited(10)).unwrap_err();
    assert_eq!(error.limit, None);
}

/// A host function standing in for a second engine that ran out of budget.
struct Exhausted(FuncType);

impl HostFunction for Exhausted {
    fn func_type(&self) -> &FuncType {
        &self.0
    }

    fn call(
        &self,
        _args: &[WasmValue],
        _memory: Option<&mut LinearMemory>,
    ) -> Result<Vec<WasmValue>, TrapError> {
        Err(TrapError::limit_exceeded(Limit::StepBudget { budget: 7 }))
    }
}

#[test]
fn a_host_functions_typed_limit_survives_every_call_path() {
    let host = || Some(Rc::new(Exhausted(nullary())) as Rc<dyn HostFunction>);
    let expected = Some(Limit::StepBudget { budget: 7 });

    // Called directly as the entry point.
    let mut direct = engine(&[None], vec![host()]);
    assert_eq!(direct.call_function(0, &[]).unwrap_err().limit, expected);

    // `call` from the top-level function, `return_call` from it, and `call`
    // from a nested function (the three places a host error enters the
    // string-only VMError).
    let call: &[u8] = &[0x10, 0x01, 0x0B];
    let tail: &[u8] = &[0x12, 0x01, 0x0B];
    let mut a = engine(&[Some(call), None], vec![None, host()]);
    assert_eq!(a.call_function(0, &[]).unwrap_err().limit, expected);
    let mut b = engine(&[Some(tail), None], vec![None, host()]);
    assert_eq!(b.call_function(0, &[]).unwrap_err().limit, expected);
    let inner: &[u8] = &[0x10, 0x02, 0x0B];
    let outer: &[u8] = &[0x10, 0x01, 0x0B];
    let mut c = engine(&[Some(outer), Some(inner), None], vec![None, None, host()]);
    assert_eq!(c.call_function(0, &[]).unwrap_err().limit, expected);
}
