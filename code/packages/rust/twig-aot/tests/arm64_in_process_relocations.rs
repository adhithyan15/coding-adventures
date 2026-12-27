//! #22944: byte compilation refuses linker work instead of executing it.
//!
//! These architecture-neutral controls inspect compiler results only. In
//! particular, none maps or calls the unresolved ARM64 code on any host.

use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use twig_aot::{compile_module_to_arm64_bytes, compile_typed_module_to_arm64_bytes, AotError};

fn assert_refused(
    result: Result<(Vec<u8>, std::collections::HashMap<String, usize>), AotError>,
    external: bool,
    global: bool,
) {
    match result {
        Err(AotError::UnresolvedInProcessRelocations {
            external_branch_count,
            global_address_count,
        }) => {
            assert_eq!(external_branch_count > 0, external);
            assert_eq!(global_address_count > 0, global);
        }
        other => panic!("expected a typed unresolved-relocation refusal, got {other:?}"),
    }
}

fn module(instructions: Vec<IIRInstr>) -> IIRModule {
    let mut module = IIRModule::new("relocation-control", "twig");
    module
        .functions
        .push(IIRFunction::new("main", vec![], "i64", instructions));
    module
}

fn return_value(value: i64) -> Vec<IIRInstr> {
    vec![
        IIRInstr::new(
            "const",
            Some("value".into()),
            vec![Operand::Int(value)],
            "i64",
        ),
        IIRInstr::new("ret", None, vec![Operand::Var("value".into())], "i64"),
    ]
}

#[test]
fn untyped_twig_runtime_calls_are_refused_before_bytes_escape() {
    let module = twig_ir_compiler::compile_source(
        "(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2))))) (fib 10)",
        "untyped-fib",
    )
    .expect("valid Twig source");
    assert_refused(compile_module_to_arm64_bytes(&module), true, false);
}

#[test]
fn external_io_is_refused_by_both_byte_apis() {
    let mut instructions = return_value(42);
    instructions.insert(
        1,
        IIRInstr::new("io_out", None, vec![Operand::Var("value".into())], "void"),
    );
    let module = module(instructions);
    assert_refused(compile_module_to_arm64_bytes(&module), true, false);
    assert_refused(compile_typed_module_to_arm64_bytes(&module), true, false);
}

#[test]
fn global_addresses_are_refused_by_both_byte_apis() {
    let module = module(vec![
        IIRInstr::new(
            "global_load",
            Some("value".into()),
            vec![Operand::Str("g".into())],
            "i64",
        ),
        IIRInstr::new("ret", None, vec![Operand::Var("value".into())], "i64"),
    ]);
    assert_refused(compile_module_to_arm64_bytes(&module), false, true);
    assert_refused(compile_typed_module_to_arm64_bytes(&module), false, true);
}

#[test]
fn scalar_internal_calls_remain_compilable() {
    for helper_first in [false, true] {
        let mut module = module(vec![
            IIRInstr::new(
                "call",
                Some("value".into()),
                vec![Operand::Var("helper".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("value".into())], "i64"),
        ]);
        let helper = IIRFunction::new("helper", vec![], "i64", return_value(42));
        if helper_first {
            module.functions.insert(0, helper);
        } else {
            module.functions.push(helper);
        }
        for result in [
            compile_module_to_arm64_bytes(&module),
            compile_typed_module_to_arm64_bytes(&module),
        ] {
            let (code, offsets) = result.expect("self-contained internal call");
            assert_eq!(offsets.len(), 2, "only user functions are exposed");
            // Independently decode A64 BL's signed imm26 displacement. This
            // fixture has exactly one call, to helper, in either layout.
            let targets: Vec<i64> = code
                .chunks_exact(4)
                .enumerate()
                .filter_map(|(word_index, bytes)| {
                    let word = u32::from_le_bytes(bytes.try_into().unwrap());
                    if word & 0xfc00_0000 != 0x9400_0000 {
                        return None;
                    }
                    let signed_words = (i64::from(word & 0x03ff_ffff) << 38) >> 38;
                    Some((word_index * 4) as i64 + signed_words * 4)
                })
                .collect();
            assert_eq!(targets, vec![offsets["helper"] as i64]);
        }
    }
}

#[test]
fn finite_io_and_global_store_matrix_has_no_refusal_escape() {
    // Sixteen side-effecting IIR fixtures per API. This is a finite check of
    // actual compilation/refusal, not a proof about arbitrary programs.
    for outputs in 0..=3 {
        for globals in 0..=3 {
            let mut instructions = return_value(42);
            for _ in 0..outputs {
                instructions.insert(
                    1,
                    IIRInstr::new("io_out", None, vec![Operand::Var("value".into())], "void"),
                );
            }
            for index in 0..globals {
                instructions.insert(
                    1,
                    IIRInstr::new(
                        "global_store",
                        None,
                        vec![
                            Operand::Str(format!("g{index}")),
                            Operand::Var("value".into()),
                        ],
                        "void",
                    ),
                );
            }
            let module = module(instructions);
            for result in [
                compile_module_to_arm64_bytes(&module),
                compile_typed_module_to_arm64_bytes(&module),
            ] {
                if outputs == 0 && globals == 0 {
                    assert!(result.is_ok());
                } else {
                    assert_refused(result, outputs > 0, globals > 0);
                }
            }
        }
    }
}
