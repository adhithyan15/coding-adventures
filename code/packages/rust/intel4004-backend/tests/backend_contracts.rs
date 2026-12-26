//! Public backend admission, module-slot, and capacity contracts.

use intel4004_backend::{compile, compile_with_global_slots, BackendError, Intel4004Backend};
use intel4004_simulator::{Intel4004Simulator, Intel4004State};
use jit_core::backend::{Backend, FunctionContext};
use jit_core::cir::{CIRInstr, CIROperand};
use std::collections::HashMap;

fn ci(op: &str, dest: Option<&str>, srcs: Vec<CIROperand>) -> CIRInstr {
    CIRInstr::new(op, dest, srcs, "i64")
}

fn ctx() -> FunctionContext<'static> {
    FunctionContext {
        name: "backend_contract",
        params: &[],
        return_type: "i64",
    }
}

fn store_then_load() -> Vec<CIRInstr> {
    vec![
        ci("const_i64", Some("value"), vec![CIROperand::Int(9)]),
        ci(
            "global_store",
            None,
            vec![
                CIROperand::Var("cell".into()),
                CIROperand::Var("value".into()),
            ],
        ),
        ci(
            "global_load",
            Some("loaded"),
            vec![CIROperand::Var("cell".into())],
        ),
        ci("ret_i64", None, vec![CIROperand::Var("loaded".into())]),
    ]
}

fn run_return(bytes: &[u8]) -> Intel4004State {
    let mut simulator = Intel4004Simulator::new(4096);
    simulator
        .load_program(bytes)
        .expect("backend output fits ROM");
    for _ in 0..128 {
        if simulator.halted {
            return simulator.snapshot();
        }
        simulator.step().expect("compiled instruction is valid");
    }
    panic!("compiled code did not halt");
}

#[test]
fn public_constructor_and_backend_function_entrypoint_are_available() {
    assert_eq!(Intel4004Backend::new().name(), "intel4004");
    let code = vec![
        ci("const_i64", Some("v"), vec![CIROperand::Int(6)]),
        ci("ret_i64", None, vec![CIROperand::Var("v".into())]),
    ];
    assert_eq!(
        Intel4004Backend.compile_function(&ctx(), &code),
        Some(vec![0xd6, 0x01])
    );
}

#[test]
fn explicit_module_slots_round_trip_through_main_and_status_ram() {
    for (slot, is_last_status_character) in [(0, false), (319, true)] {
        let mut slots = HashMap::new();
        slots.insert("cell".to_string(), slot);
        let bytes = compile_with_global_slots(&ctx(), &store_then_load(), &slots)
            .expect("the declared module slot is within RAM");
        let state = run_return(&bytes);
        assert_eq!(state.accumulator, 9, "RAM store/load must preserve value");
        if is_last_status_character {
            assert_eq!(state.ram_status[3][3][3], 9);
        } else {
            assert_eq!(state.ram[0][0][0], 9);
        }
    }
}

#[test]
fn caller_supplied_global_slots_refuse_missing_and_out_of_range_names() {
    let load = vec![ci(
        "global_load",
        Some("loaded"),
        vec![CIROperand::Var("missing".into())],
    )];
    let unknown = compile_with_global_slots(&ctx(), &load, &HashMap::new())
        .expect_err("an explicit module map must contain referenced globals");
    assert_eq!(
        unknown,
        BackendError::InvalidOperand("unknown global \"missing\"".into())
    );
    assert_eq!(
        unknown.to_string(),
        "intel4004-backend: invalid operand: unknown global \"missing\""
    );

    let mut invalid = HashMap::new();
    invalid.insert("missing".to_string(), 320);
    let out_of_ram = compile_with_global_slots(&ctx(), &load, &invalid)
        .expect_err("slot 320 lies beyond the 320-nibble RAM");
    assert_eq!(out_of_ram, BackendError::OutOfRam("missing".into()));
    assert_eq!(
        out_of_ram.to_string(),
        "intel4004-backend: global \"missing\" exceeds the 320-nibble RAM capacity"
    );
}

#[test]
fn malformed_and_unsupported_cir_return_actionable_errors() {
    let missing_dest = compile(&ctx(), &[ci("const_i64", None, vec![CIROperand::Int(1)])])
        .expect_err("const requires a destination");
    assert_eq!(
        missing_dest.to_string(),
        "intel4004-backend: invalid operand: const_i64 requires a dest"
    );

    let wrong_const_operand = compile(
        &ctx(),
        &[ci("const_i64", Some("v"), vec![CIROperand::Float(1.5)])],
    )
    .expect_err("the 4004 immediate path accepts only integers and booleans");
    assert_eq!(
        wrong_const_operand.to_string(),
        "intel4004-backend: invalid operand: const_* srcs[0] must be Int or Bool"
    );

    let wide_constant = compile(
        &ctx(),
        &[ci("const_i64", Some("v"), vec![CIROperand::Int(100)])],
    )
    .expect_err("the 4004 must refuse a wide value rather than truncate it");
    assert_eq!(wide_constant, BackendError::ImmediateOutOfRange(100));
    assert_eq!(
        wide_constant.to_string(),
        "intel4004-backend: const 100 exceeds 4-bit nibble range [-8, 15]"
    );

    let undefined_move = compile(
        &ctx(),
        &[ci(
            "mov_i64",
            Some("out"),
            vec![CIROperand::Var("absent".into())],
        )],
    )
    .expect_err("move cannot read an undefined CIR variable");
    assert_eq!(
        undefined_move.to_string(),
        "intel4004-backend: undefined variable \"absent\""
    );

    let undefined_add = compile(
        &ctx(),
        &[ci(
            "add_u4",
            Some("sum"),
            vec![
                CIROperand::Var("absent".into()),
                CIROperand::Var("also_absent".into()),
            ],
        )],
    )
    .expect_err("add_u4 cannot read undefined operands");
    assert_eq!(
        undefined_add,
        BackendError::UndefinedVariable("absent".into())
    );

    let wrong_global_operand = compile(
        &ctx(),
        &[ci("global_load", Some("v"), vec![CIROperand::Int(0)])],
    )
    .expect_err("global operations need a variable name");
    assert_eq!(
        wrong_global_operand.to_string(),
        "intel4004-backend: invalid operand: global_load srcs[0] must be Var"
    );

    let undefined_store_value = compile(
        &ctx(),
        &[ci(
            "global_store",
            None,
            vec![
                CIROperand::Var("cell".into()),
                CIROperand::Var("absent".into()),
            ],
        )],
    )
    .expect_err("global store cannot read an undefined value");
    assert_eq!(
        undefined_store_value,
        BackendError::UndefinedVariable("absent".into())
    );

    let unsupported = compile(
        &ctx(),
        &[ci(
            "add_u8",
            Some("sum"),
            vec![CIROperand::Int(1), CIROperand::Int(2)],
        )],
    )
    .expect_err("wider arithmetic is outside this target's admitted subset");
    assert_eq!(
        unsupported.to_string(),
        "intel4004-backend: unsupported op \"add_u8\""
    );
}

#[test]
fn allocator_limits_are_reported_without_wrapping_register_indices() {
    let constants: Vec<_> = (0..17)
        .map(|n| {
            ci(
                "const_i64",
                Some(&format!("v{n}")),
                vec![CIROperand::Int(n % 16)],
            )
        })
        .collect();
    let mut evict = constants.clone();
    evict.push(ci("const_i64", Some("v17"), vec![CIROperand::Int(0)]));
    let eviction_error = compile(&ctx(), &evict).expect_err("the 16-register file is finite");
    assert_eq!(eviction_error, BackendError::OutOfRegisters("v16".into()));
    assert_eq!(eviction_error.to_string(), "intel4004-backend: out of registers (r0/r1 are reserved for RAM addressing) while binding \"v16\"");

    let mut allocate = constants;
    allocate.push(ci(
        "mov_i64",
        Some("copy"),
        vec![CIROperand::Var("v0".into())],
    ));
    assert_eq!(
        compile(&ctx(), &allocate).expect_err("move destination must have a free register"),
        BackendError::OutOfRegisters("copy".into())
    );
}

#[test]
fn auto_slot_collection_reports_ram_capacity_before_emission() {
    let globals: Vec<_> = (0..321)
        .map(|n| {
            ci(
                "global_load",
                Some("loaded"),
                vec![CIROperand::Var(format!("g{n}"))],
            )
        })
        .collect();
    let error = compile(&ctx(), &globals).expect_err("4004 RAM has 320 nibble locations");
    assert_eq!(error, BackendError::OutOfRam("g320".into()));
    assert_eq!(
        error.to_string(),
        "intel4004-backend: global \"g320\" exceeds the 320-nibble RAM capacity"
    );
}

/// Guard for `ret` (#23041).  Every `ret` here is `HLT`, which is right only
/// while nothing can call a function.  A module with a `call` must therefore be
/// refused.  If this test fails because calls are now lowered, do not just
/// delete it: first make a non-entry function's `ret` `BBL`.
#[test]
fn a_call_is_refused_until_ret_is_revisited() {
    let cir = vec![
        ci("call", Some("v"), vec![CIROperand::Var("callee".into())]),
        ci("ret_i64", None, vec![CIROperand::Var("v".into())]),
    ];
    let result = compile_with_global_slots(&ctx(), &cir, &HashMap::new());
    assert!(matches!(result, Err(BackendError::UnsupportedOp(op)) if op == "call"));
}
