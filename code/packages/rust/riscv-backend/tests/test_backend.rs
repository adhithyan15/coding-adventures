//! End-to-end byte and simulator tests for the RV32I CIR backend.

use jit_core::backend::{Backend, FunctionContext};
use jit_core::cir::{CIRInstr, CIROperand, RAW_BYTES_LITERAL_NAME};
use riscv_encoder::{assemble, encode_addi, encode_lw, encode_srai, encode_sw, A0, RET_WORD};
use riscv_backend::{compile, compile_module, run_binary, run_binary_with_input, BackendError, ModuleFunction, Riscv32Backend};
use riscv_simulator::HOST_ECALL_FLOAT_CONVERSION_FAULT_EXIT_CODE;
use vm_core::value::Value;

fn ctx<'a>(name: &'a str, params: &'a [(String, String)], ret_ty: &'a str) -> FunctionContext<'a> {
    FunctionContext {
        name,
        params,
        return_type: ret_ty,
    }
}

fn ci(op: &str, dest: Option<&str>, srcs: Vec<CIROperand>, ty: &str) -> CIRInstr {
    CIRInstr::new(op, dest, srcs, ty)
}

fn compile_and_run(cir: &[CIRInstr]) -> i32 {
    let binary = compile(&ctx("main", &[], "i32"), cir).expect("lowering");
    let run = run_binary(&binary, &[]).expect("simulator execution");
    assert!(run.halted);
    assert!(run.steps > 0);
    run.return_value
}

#[test]
fn empty_cir_emits_canonical_ret() {
    let bytes = compile(&ctx("empty", &[], "void"), &[]).expect("lowering");
    assert_eq!(bytes, vec![0x67, 0x80, 0x00, 0x00]);
}

#[test]
fn backend_name_is_riscv32() {
    assert_eq!(Riscv32Backend.name(), "riscv32");
}

#[test]
fn backend_run_executes_the_binary_in_the_simulator() {
    let binary = compile(
        &ctx("answer", &[], "i32"),
        &[
            ci(
                "const_i32",
                Some("answer"),
                vec![CIROperand::Int(42)],
                "i32",
            ),
            ci(
                "ret_i32",
                None,
                vec![CIROperand::Var("answer".into())],
                "i32",
            ),
        ],
    )
    .unwrap();
    assert_eq!(Riscv32Backend.run(&binary, &[]), Value::Int(42));
}

#[test]
fn canonical_twig_42_bytes_are_preserved_and_execute() {
    let cir = vec![
        ci("const_i64", Some("v"), vec![CIROperand::Int(42)], "i64"),
        ci("ret_i64", None, vec![CIROperand::Var("v".into())], "i64"),
    ];
    let bytes = compile(&ctx("fortytwo", &[], "i64"), &cir).expect("lowering");
    // The whole shape of the lowering, on the smallest program: a frame with
    // one 8-byte slot, the constant computed into a register and stored (low
    // word, then its sign), and the slot reloaded for the return.
    let (sp, t0, t1, high) = (2, 5, 6, 27);
    assert_eq!(
        bytes,
        assemble(&[
            encode_addi(sp, sp, -16),
            encode_addi(t0, 0, 42),
            encode_sw(t0, sp, 0),
            encode_srai(high, t0, 31),
            encode_sw(high, sp, 4),
            encode_lw(t0, sp, 0),
            encode_lw(t1, sp, 4),
            encode_addi(A0, t0, 0),
            encode_addi(11, t1, 0),
            encode_addi(sp, sp, 16),
            RET_WORD,
        ])
    );
    assert_eq!(run_binary(&bytes, &[]).unwrap().return_value, 42);
}

#[test]
fn f64_constants_and_moves_preserve_raw_bits() {
    let cir = vec![
        ci(
            "const_f64",
            Some("value"),
            vec![CIROperand::Float(-13.25)],
            "f64",
        ),
        ci(
            "mov_f64",
            Some("copy"),
            vec![CIROperand::Var("value".into())],
            "f64",
        ),
        ci(
            "ret_f64",
            None,
            vec![CIROperand::Var("copy".into())],
            "f64",
        ),
    ];
    let binary = compile(&ctx("f64_bits", &[], "f64"), &cir).expect("f64 lowering");
    let run = run_binary(&binary, &[]).expect("f64 execution");
    assert!(run.halted);
    let bits = ((run.return_value_high as u64) << 32) | (run.return_value as u32 as u64);
    assert_eq!(bits, (-13.25_f64).to_bits());
}

#[test]
fn print_f64_writes_host_decimal_bytes() {
    let cir = vec![
        ci(
            "const_f64",
            Some("value"),
            vec![CIROperand::Float(1.75)],
            "f64",
        ),
        ci(
            "call_builtin",
            None,
            vec![
                CIROperand::Var("print_f64".into()),
                CIROperand::Var("value".into()),
            ],
            "void",
        ),
        ci("ret_void", None, vec![], "void"),
    ];
    let binary = compile(&ctx("print_f64", &[], "void"), &cir).expect("f64 print lowering");
    let run = run_binary(&binary, &[]).expect("f64 print execution");
    assert_eq!(run.byte_output, b"1.75");
}

#[test]
fn linked_module_passes_and_returns_f64_bit_pairs() {
    let round_trip = vec![ci(
        "ret_f64",
        None,
        vec![CIROperand::Var("value".into())],
        "f64",
    )];
    let main = vec![
        ci(
            "const_f64",
            Some("input"),
            vec![CIROperand::Float(2.25)],
            "f64",
        ),
        ci(
            "call",
            Some("result"),
            vec![
                CIROperand::Var("round_trip".into()),
                CIROperand::Var("input".into()),
            ],
            "f64",
        ),
        ci(
            "ret_f64",
            None,
            vec![CIROperand::Var("result".into())],
            "f64",
        ),
    ];
    let params = [("value".to_string(), "f64".to_string())];
    let functions = [
        ModuleFunction {
            context: ctx("round_trip", &params, "f64"),
            cir: &round_trip,
        },
        ModuleFunction {
            context: ctx("main", &[], "f64"),
            cir: &main,
        },
    ];

    let binary = compile_module(&functions, Some("main")).expect("f64 module linking");
    let run = run_binary(&binary, &[]).expect("f64 module execution");
    assert!(run.halted);
    let bits = ((run.return_value_high as u64) << 32) | (run.return_value as u32 as u64);
    assert_eq!(bits, 2.25_f64.to_bits());
}

#[test]
fn f64_arithmetic_uses_the_simulator_softfloat_abi() {
    let cir = vec![
        ci(
            "const_f64",
            Some("left"),
            vec![CIROperand::Float(6.5)],
            "f64",
        ),
        ci(
            "const_f64",
            Some("right"),
            vec![CIROperand::Float(2.0)],
            "f64",
        ),
        ci(
            "mul_f64",
            Some("product"),
            vec![
                CIROperand::Var("left".into()),
                CIROperand::Var("right".into()),
            ],
            "f64",
        ),
        ci(
            "sub_f64",
            Some("difference"),
            vec![
                CIROperand::Var("product".into()),
                CIROperand::Var("left".into()),
            ],
            "f64",
        ),
        ci(
            "div_f64",
            Some("quotient"),
            vec![
                CIROperand::Var("difference".into()),
                CIROperand::Var("right".into()),
            ],
            "f64",
        ),
        ci(
            "add_f64",
            Some("answer"),
            vec![
                CIROperand::Var("quotient".into()),
                CIROperand::Var("right".into()),
            ],
            "f64",
        ),
        ci(
            "ret_f64",
            None,
            vec![CIROperand::Var("answer".into())],
            "f64",
        ),
    ];
    let binary = compile(&ctx("f64_arithmetic", &[], "f64"), &cir).expect("f64 lowering");
    let run = run_binary(&binary, &[]).expect("f64 execution");
    let bits = ((run.return_value_high as u64) << 32) | (run.return_value as u32 as u64);
    assert_eq!(bits, 5.25_f64.to_bits());
}

#[test]
fn f64_comparisons_use_signed_host_compare_results() {
    for (relation, expected) in [
        ("eq", 0),
        ("ne", 1),
        ("lt", 1),
        ("le", 1),
        ("gt", 0),
        ("ge", 0),
    ] {
        let cir = vec![
            ci(
                "const_f64",
                Some("left"),
                vec![CIROperand::Float(1.5)],
                "f64",
            ),
            ci(
                "const_f64",
                Some("right"),
                vec![CIROperand::Float(2.5)],
                "f64",
            ),
            ci(
                &format!("cmp_{relation}_f64"),
                Some("answer"),
                vec![
                    CIROperand::Var("left".into()),
                    CIROperand::Var("right".into()),
                ],
                "bool",
            ),
            ci(
                "ret_bool",
                None,
                vec![CIROperand::Var("answer".into())],
                "bool",
            ),
        ];
        let binary = compile(&ctx("f64_compare", &[], "bool"), &cir).expect("f64 lowering");
        let run = run_binary(&binary, &[]).expect("f64 execution");
        assert_eq!(run.return_value, expected, "cmp_{relation}_f64");
    }
}

#[test]
fn f64_host_calls_stage_swapped_parameters_and_preserve_live_pairs() {
    let worker = vec![
        ci(
            "sub_f64",
            Some("difference"),
            vec![
                CIROperand::Var("right".into()),
                CIROperand::Var("left".into()),
            ],
            "f64",
        ),
        ci(
            "add_f64",
            Some("answer"),
            vec![
                CIROperand::Var("difference".into()),
                CIROperand::Var("left".into()),
            ],
            "f64",
        ),
        ci(
            "ret_f64",
            None,
            vec![CIROperand::Var("answer".into())],
            "f64",
        ),
    ];
    let main = vec![
        ci(
            "const_f64",
            Some("left"),
            vec![CIROperand::Float(3.0)],
            "f64",
        ),
        ci(
            "const_f64",
            Some("right"),
            vec![CIROperand::Float(9.25)],
            "f64",
        ),
        ci(
            "call",
            Some("answer"),
            vec![
                CIROperand::Var("worker".into()),
                CIROperand::Var("left".into()),
                CIROperand::Var("right".into()),
            ],
            "f64",
        ),
        ci(
            "ret_f64",
            None,
            vec![CIROperand::Var("answer".into())],
            "f64",
        ),
    ];
    let params = [
        ("left".to_string(), "f64".to_string()),
        ("right".to_string(), "f64".to_string()),
    ];
    let functions = [
        ModuleFunction {
            context: ctx("worker", &params, "f64"),
            cir: &worker,
        },
        ModuleFunction {
            context: ctx("main", &[], "f64"),
            cir: &main,
        },
    ];
    let binary = compile_module(&functions, Some("main")).expect("f64 module linking");
    let run = run_binary(&binary, &[]).expect("f64 module execution");
    let bits = ((run.return_value_high as u64) << 32) | (run.return_value as u32 as u64);
    assert_eq!(bits, 9.25_f64.to_bits());
}

#[test]
fn f64_integer_conversions_use_the_simulator_softfloat_abi() {
    let cir = vec![
        ci(
            "const_i64",
            Some("integer"),
            vec![CIROperand::Int(-42)],
            "i64",
        ),
        ci(
            "int_to_real",
            Some("real"),
            vec![CIROperand::Var("integer".into())],
            "f64",
        ),
        ci(
            "const_f64",
            Some("fraction"),
            vec![CIROperand::Float(0.75)],
            "f64",
        ),
        ci(
            "sub_f64",
            Some("adjusted"),
            vec![
                CIROperand::Var("real".into()),
                CIROperand::Var("fraction".into()),
            ],
            "f64",
        ),
        ci(
            "real_to_int_trunc",
            Some("answer"),
            vec![CIROperand::Var("adjusted".into())],
            "i64",
        ),
        ci(
            "ret_i64",
            None,
            vec![CIROperand::Var("answer".into())],
            "i64",
        ),
    ];
    let binary = compile(&ctx("f64_conversions", &[], "i64"), &cir).expect("f64 lowering");
    let run = run_binary(&binary, &[]).expect("f64 execution");
    assert_eq!(run.return_value, -42);
    assert_eq!(run.return_value_high, u32::MAX);
}

#[test]
fn f64_floor_conversion_rounds_negative_values_toward_negative_infinity() {
    let cir = vec![
        ci(
            "const_f64",
            Some("value"),
            vec![CIROperand::Float(-2.7)],
            "f64",
        ),
        ci(
            "real_to_int_floor",
            Some("answer"),
            vec![CIROperand::Var("value".into())],
            "i64",
        ),
        ci(
            "ret_i64",
            None,
            vec![CIROperand::Var("answer".into())],
            "i64",
        ),
    ];
    let binary = compile(&ctx("f64_floor", &[], "i64"), &cir).expect("f64 lowering");
    let run = run_binary(&binary, &[]).expect("f64 execution");
    assert_eq!(run.return_value, -3);
    assert_eq!(run.return_value_high, u32::MAX);
}

#[test]
fn f64_to_i64_conversion_halts_on_invalid_values() {
    for value in [f64::NAN, f64::INFINITY, 9_223_372_036_854_775_808.0] {
        let cir = vec![
            ci(
                "const_f64",
                Some("value"),
                vec![CIROperand::Float(value)],
                "f64",
            ),
            ci(
                "real_to_int_trunc",
                Some("answer"),
                vec![CIROperand::Var("value".into())],
                "i64",
            ),
            ci(
                "ret_i64",
                None,
                vec![CIROperand::Var("answer".into())],
                "i64",
            ),
        ];
        let binary = compile(&ctx("f64_conversion_fault", &[], "i64"), &cir)
            .expect("f64 lowering");
        let run = run_binary(&binary, &[]).expect("simulator execution");
        assert_eq!(
            run.exit_code,
            Some(HOST_ECALL_FLOAT_CONVERSION_FAULT_EXIT_CODE),
            "{value:?} must fail closed"
        );
    }
}

#[test]
fn character_builtins_round_trip_host_bytes_and_preserve_eof() {
    let echo = vec![
        ci(
            "call_builtin",
            Some("value"),
            vec![CIROperand::Var("getchar".into())],
            "i64",
        ),
        ci(
            "call_builtin",
            None,
            vec![
                CIROperand::Var("putchar".into()),
                CIROperand::Var("value".into()),
            ],
            "void",
        ),
        ci("ret_void", None, vec![], "void"),
    ];
    let echo_binary = compile(&ctx("echo", &[], "void"), &echo).expect("character lowering");
    let echo_run = run_binary_with_input(&echo_binary, &[], b"Z").expect("character execution");
    assert!(echo_run.halted);
    assert_eq!(echo_run.byte_output, b"Z");

    let eof = vec![
        ci(
            "call_builtin",
            Some("value"),
            vec![CIROperand::Var("getchar".into())],
            "i64",
        ),
        ci("ret_i64", None, vec![CIROperand::Var("value".into())], "i64"),
    ];
    let eof_binary = compile(&ctx("eof", &[], "i64"), &eof).expect("getchar lowering");
    let eof_run = run_binary_with_input(&eof_binary, &[], b"").expect("EOF execution");
    assert_eq!(eof_run.return_value, -1);
    assert_eq!(eof_run.return_value_high, u32::MAX);
}

#[test]
fn print_i64_builtin_writes_signed_pair_values_through_the_host_abi() {
    let cir = vec![
        ci(
            "const_i64",
            Some("value"),
            vec![CIROperand::Int(-42)],
            "i64",
        ),
        ci(
            "call_builtin",
            None,
            vec![
                CIROperand::Var("print_i64".into()),
                CIROperand::Var("value".into()),
            ],
            "void",
        ),
        ci("ret_void", None, vec![], "void"),
    ];

    let binary = compile(&ctx("prints", &[], "void"), &cir).expect("print_i64 lowering");
    let run = run_binary(&binary, &[]).expect("simulator execution");
    assert!(run.halted);
    assert_eq!(run.output, vec![-42]);
    assert_eq!(run.exit_code, None);
}

#[test]
fn executes_large_32_bit_constants() {
    let cir = vec![
        ci(
            "const_i32",
            Some("value"),
            vec![CIROperand::Int(1_000_000)],
            "i32",
        ),
        ci(
            "ret_i32",
            None,
            vec![CIROperand::Var("value".into())],
            "i32",
        ),
    ];
    assert_eq!(compile_and_run(&cir), 1_000_000);
}

#[test]
fn executes_parameterized_cir_functions_via_the_rv32i_abi() {
    let params = vec![
        ("left".to_owned(), "i32".to_owned()),
        ("right".to_owned(), "i32".to_owned()),
    ];
    let cir = vec![
        ci(
            "add_i32",
            Some("sum"),
            vec![
                CIROperand::Var("left".into()),
                CIROperand::Var("right".into()),
            ],
            "i32",
        ),
        ci("ret_i32", None, vec![CIROperand::Var("sum".into())], "i32"),
    ];
    let binary = compile(&ctx("sum", &params, "i32"), &cir).expect("lowering");
    let result =
        run_binary(&binary, &[Value::Int(19), Value::Int(23)]).expect("simulator execution");
    assert_eq!(result.return_value, 42);
}

#[test]
fn masks_u16_results_without_sign_extending_the_mask() {
    let cir = vec![
        ci("const_u16", Some("a"), vec![CIROperand::Int(65_535)], "u16"),
        ci("const_u16", Some("b"), vec![CIROperand::Int(1)], "u16"),
        ci(
            "add_u16",
            Some("sum"),
            vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
            "u16",
        ),
        ci("ret_u16", None, vec![CIROperand::Var("sum".into())], "u16"),
    ];
    assert_eq!(compile_and_run(&cir), 0);
}

#[test]
fn executes_integer_arithmetic_and_bitwise_ops() {
    let cir = vec![
        ci("const_i32", Some("a"), vec![CIROperand::Int(40)], "i32"),
        ci("const_i32", Some("b"), vec![CIROperand::Int(2)], "i32"),
        ci(
            "add_i32",
            Some("sum"),
            vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
            "i32",
        ),
        ci("const_i32", Some("mask"), vec![CIROperand::Int(15)], "i32"),
        ci(
            "xor_i32",
            Some("mixed"),
            vec![
                CIROperand::Var("sum".into()),
                CIROperand::Var("mask".into()),
            ],
            "i32",
        ),
        ci(
            "ret_i32",
            None,
            vec![CIROperand::Var("mixed".into())],
            "i32",
        ),
    ];
    assert_eq!(compile_and_run(&cir), 37);
}

#[test]
fn executes_scalar_division_and_modulo() {
    let evaluate = |op: &str, ty: &str, left: i64, right: i64| {
        let cir = vec![
            ci(&format!("const_{ty}"), Some("left"), vec![CIROperand::Int(left)], ty),
            ci(&format!("const_{ty}"), Some("right"), vec![CIROperand::Int(right)], ty),
            ci(
                &format!("{op}_{ty}"),
                Some("result"),
                vec![CIROperand::Var("left".into()), CIROperand::Var("right".into())],
                ty,
            ),
            ci(&format!("ret_{ty}"), None, vec![CIROperand::Var("result".into())], ty),
        ];
        compile_and_run(&cir)
    };

    assert_eq!(evaluate("div", "i32", -20, 6), -3);
    assert_eq!(evaluate("mod", "i32", -20, 6), -2);
    assert_eq!(evaluate("div", "u32", 20, 6), 3);
    assert_eq!(evaluate("mod", "u32", 20, 6), 2);
}

#[test]
fn executes_signed_and_unsigned_comparisons() {
    let signed = vec![
        ci("const_i32", Some("a"), vec![CIROperand::Int(-3)], "i32"),
        ci("const_i32", Some("b"), vec![CIROperand::Int(2)], "i32"),
        ci(
            "cmp_lt_i32",
            Some("result"),
            vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
            "bool",
        ),
        ci(
            "ret_bool",
            None,
            vec![CIROperand::Var("result".into())],
            "bool",
        ),
    ];
    assert_eq!(compile_and_run(&signed), 1);

    let unsigned = vec![
        ci("const_u32", Some("a"), vec![CIROperand::Int(-1)], "u32"),
        ci("const_u32", Some("b"), vec![CIROperand::Int(1)], "u32"),
        ci(
            "cmp_gt_u32",
            Some("result"),
            vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
            "bool",
        ),
        ci(
            "ret_bool",
            None,
            vec![CIROperand::Var("result".into())],
            "bool",
        ),
    ];
    assert_eq!(compile_and_run(&unsigned), 1);
}

#[test]
fn preserves_narrow_unsigned_wrap_semantics() {
    let cir = vec![
        ci("const_u8", Some("a"), vec![CIROperand::Int(250)], "u8"),
        ci("const_u8", Some("b"), vec![CIROperand::Int(10)], "u8"),
        ci(
            "add_u8",
            Some("sum"),
            vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
            "u8",
        ),
        ci("ret_u8", None, vec![CIROperand::Var("sum".into())], "u8"),
    ];
    assert_eq!(compile_and_run(&cir), 4);
}

#[test]
fn executes_wide_integer_addition_and_subtraction_with_register_pairs() {
    let add = vec![
        ci(
            "const_i64",
            Some("base"),
            vec![CIROperand::Int(4_294_967_296)],
            "i64",
        ),
        ci(
            "const_i64",
            Some("offset"),
            vec![CIROperand::Int(42)],
            "i64",
        ),
        ci(
            "add_i64",
            Some("sum"),
            vec![
                CIROperand::Var("base".into()),
                CIROperand::Var("offset".into()),
            ],
            "i64",
        ),
        ci("ret_i64", None, vec![CIROperand::Var("sum".into())], "i64"),
    ];
    let add_bytes = compile(&ctx("wide_add", &[], "i64"), &add).expect("wide add lowering");
    let add_result = run_binary(&add_bytes, &[]).expect("wide add execution");
    assert_eq!(add_result.return_value as u32, 42);
    assert_eq!(add_result.return_value_high, 1);

    let subtract = vec![
        ci(
            "const_i64",
            Some("base"),
            vec![CIROperand::Int(4_294_967_296)],
            "i64",
        ),
        ci("const_i64", Some("one"), vec![CIROperand::Int(1)], "i64"),
        ci(
            "sub_i64",
            Some("difference"),
            vec![
                CIROperand::Var("base".into()),
                CIROperand::Var("one".into()),
            ],
            "i64",
        ),
        ci(
            "ret_i64",
            None,
            vec![CIROperand::Var("difference".into())],
            "i64",
        ),
    ];
    let subtract_bytes =
        compile(&ctx("wide_sub", &[], "i64"), &subtract).expect("wide sub lowering");
    let subtract_result = run_binary(&subtract_bytes, &[]).expect("wide sub execution");
    assert_eq!(subtract_result.return_value as u32, u32::MAX);
    assert_eq!(subtract_result.return_value_high, 0);

    let signed = vec![
        ci(
            "const_i64",
            Some("minus_one"),
            vec![CIROperand::Int(-1)],
            "i64",
        ),
        ci("const_i64", Some("one"), vec![CIROperand::Int(1)], "i64"),
        ci(
            "add_i64",
            Some("zero"),
            vec![
                CIROperand::Var("minus_one".into()),
                CIROperand::Var("one".into()),
            ],
            "i64",
        ),
        ci("ret_i64", None, vec![CIROperand::Var("zero".into())], "i64"),
    ];
    let signed_bytes =
        compile(&ctx("signed_wide_add", &[], "i64"), &signed).expect("signed wide add lowering");
    let signed_result = run_binary(&signed_bytes, &[]).expect("signed wide add execution");
    assert_eq!(signed_result.return_value, 0);
    assert_eq!(signed_result.return_value_high, 0);
}

#[test]
fn executes_unsigned_64_bit_wraparound() {
    let cir = vec![
        ci("const_u64", Some("max"), vec![CIROperand::Int(-1)], "u64"),
        ci("const_u64", Some("one"), vec![CIROperand::Int(1)], "u64"),
        ci(
            "add_u64",
            Some("wrapped"),
            vec![CIROperand::Var("max".into()), CIROperand::Var("one".into())],
            "u64",
        ),
        ci(
            "ret_u64",
            None,
            vec![CIROperand::Var("wrapped".into())],
            "u64",
        ),
    ];
    let bytes = compile(&ctx("wide_wrap", &[], "u64"), &cir).expect("wide add lowering");
    let result = run_binary(&bytes, &[]).expect("wide add execution");
    assert_eq!(result.return_value, 0);
    assert_eq!(result.return_value_high, 0);
}

#[test]
fn executes_pair_aware_64_bit_multiplication() {
    let unsigned = vec![
        ci("const_u64", Some("left"), vec![CIROperand::Int(4_294_967_297)], "u64"),
        ci("const_u64", Some("right"), vec![CIROperand::Int(4_294_967_297)], "u64"),
        ci(
            "mul_u64",
            Some("product"),
            vec![CIROperand::Var("left".into()), CIROperand::Var("right".into())],
            "u64",
        ),
        ci("ret_u64", None, vec![CIROperand::Var("product".into())], "u64"),
    ];
    let bytes = compile(&ctx("wide_unsigned_mul", &[], "u64"), &unsigned)
        .expect("wide unsigned multiplication lowering");
    let result = run_binary(&bytes, &[]).expect("wide unsigned multiplication execution");
    assert_eq!(result.return_value as u32, 1);
    assert_eq!(result.return_value_high, 2);

    let signed = vec![
        ci("const_i64", Some("left"), vec![CIROperand::Int(-2)], "i64"),
        ci("const_i64", Some("right"), vec![CIROperand::Int(2)], "i64"),
        ci(
            "mul_i64",
            Some("product"),
            vec![CIROperand::Var("left".into()), CIROperand::Var("right".into())],
            "i64",
        ),
        ci("ret_i64", None, vec![CIROperand::Var("product".into())], "i64"),
    ];
    let bytes = compile(&ctx("wide_signed_mul", &[], "i64"), &signed)
        .expect("wide signed multiplication lowering");
    let result = run_binary(&bytes, &[]).expect("wide signed multiplication execution");
    assert_eq!(result.return_value, -4);
    assert_eq!(result.return_value_high, u32::MAX);
}

#[test]
fn executes_pair_aware_unsigned_64_bit_division_and_modulo() {
    let evaluate = |op: &str, dividend: i64, divisor: i64| {
        let cir = vec![
            ci("const_u64", Some("dividend"), vec![CIROperand::Int(dividend)], "u64"),
            ci("const_u64", Some("divisor"), vec![CIROperand::Int(divisor)], "u64"),
            ci(
                op,
                Some("result"),
                vec![
                    CIROperand::Var("dividend".into()),
                    CIROperand::Var("divisor".into()),
                ],
                "u64",
            ),
            ci("ret_u64", None, vec![CIROperand::Var("result".into())], "u64"),
        ];
        let bytes = compile(&ctx("wide_unsigned_divmod", &[], "u64"), &cir)
            .expect("wide unsigned div/mod lowering");
        run_binary(&bytes, &[]).expect("wide unsigned div/mod execution")
    };

    let quotient = evaluate("div_u64", 1_099_511_627_776, 3);
    assert_eq!(quotient.return_value as u32, 0x5555_5555);
    assert_eq!(quotient.return_value_high, 0x55);

    let cross_word_quotient = evaluate("div_u64", 1_311_768_467_463_790_320, 4_294_967_297);
    assert_eq!(cross_word_quotient.return_value as u32, 0x1234_5678);
    assert_eq!(cross_word_quotient.return_value_high, 0);

    for (dividend, divisor) in [(17, 5), (i64::MAX, 4_294_967_297), (-1, 7)] {
        let quotient = evaluate("div_u64", dividend, divisor);
        let remainder = evaluate("mod_u64", dividend, divisor);
        let quotient_bits = (u64::from(quotient.return_value_high) << 32)
            | u64::from(quotient.return_value as u32);
        let remainder_bits = (u64::from(remainder.return_value_high) << 32)
            | u64::from(remainder.return_value as u32);
        assert_eq!(quotient_bits, (dividend as u64) / (divisor as u64));
        assert_eq!(remainder_bits, (dividend as u64) % (divisor as u64));
    }

    let remainder = evaluate("mod_u64", 1_311_768_467_463_790_320, 4_294_967_297);
    assert_eq!(remainder.return_value as u32, 0x8888_8878);
    assert_eq!(remainder.return_value_high, 0);

    let zero_divisor_quotient = evaluate("div_u64", 1_099_511_627_776, 0);
    assert_eq!(zero_divisor_quotient.return_value as u32, u32::MAX);
    assert_eq!(zero_divisor_quotient.return_value_high, u32::MAX);

    let zero_divisor_remainder = evaluate("mod_u64", 1_099_511_627_776, 0);
    assert_eq!(zero_divisor_remainder.return_value, 0);
    assert_eq!(zero_divisor_remainder.return_value_high, 0x100);
}

#[test]
fn executes_pair_aware_signed_64_bit_division_and_modulo() {
    let evaluate = |op: &str, dividend: i64, divisor: i64| {
        let cir = vec![
            ci("const_i64", Some("dividend"), vec![CIROperand::Int(dividend)], "i64"),
            ci("const_i64", Some("divisor"), vec![CIROperand::Int(divisor)], "i64"),
            ci(
                op,
                Some("result"),
                vec![
                    CIROperand::Var("dividend".into()),
                    CIROperand::Var("divisor".into()),
                ],
                "i64",
            ),
            ci("ret_i64", None, vec![CIROperand::Var("result".into())], "i64"),
        ];
        let bytes = compile(&ctx("wide_signed_divmod", &[], "i64"), &cir)
            .expect("wide signed div/mod lowering");
        let result = run_binary(&bytes, &[]).expect("wide signed div/mod execution");
        (u64::from(result.return_value_high) << 32 | u64::from(result.return_value as u32)) as i64
    };

    for (dividend, divisor, quotient, remainder) in [
        (-20, 6, -3, -2),
        (-20, -6, 3, -2),
        (20, -6, -3, 2),
        (-1_099_511_627_776, 3, -366_503_875_925, -1),
        (i64::MIN, -1, i64::MIN, 0),
        (-20, 0, -1, -20),
    ] {
        assert_eq!(evaluate("div_i64", dividend, divisor), quotient);
        assert_eq!(evaluate("mod_i64", dividend, divisor), remainder);
    }
}

#[test]
fn bool_typed_compare_is_signed() {
    // #18453: a comparison's suffix is its RESULT type when the frontend gave
    // one, and Twig types every `(< a b)` / `string<?` result `bool` over
    // signed operands (`string<?` compares `str_cmp`'s -1/0/1 against 0).
    // `bool` used to select the unsigned `sltu`, so -1 < 0 was 0.
    let evaluate = |relation: &str, const_op: &str, ty: &str, a: i64, b: i64| {
        let cir = vec![
            ci(const_op, Some("a"), vec![CIROperand::Int(a)], ty),
            ci(const_op, Some("b"), vec![CIROperand::Int(b)], ty),
            ci(
                &format!("cmp_{relation}_bool"),
                Some("result"),
                vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
                "bool",
            ),
            ci("ret_bool", None, vec![CIROperand::Var("result".into())], "bool"),
        ];
        compile_and_run(&cir)
    };
    for (const_op, ty) in [("const_i32", "i32"), ("const_i64", "i64")] {
        assert_eq!(evaluate("lt", const_op, ty, -1, 0), 1, "{ty} -1 < 0");
        assert_eq!(evaluate("le", const_op, ty, -5, 0), 1, "{ty} -5 <= 0");
        assert_eq!(evaluate("gt", const_op, ty, -1, 0), 0, "{ty} -1 > 0");
        assert_eq!(evaluate("ge", const_op, ty, -5, 0), 0, "{ty} -5 >= 0");
        assert_eq!(evaluate("lt", const_op, ty, 1, 0), 0, "{ty} 1 < 0");
        assert_eq!(evaluate("gt", const_op, ty, 1, -1), 1, "{ty} 1 > -1");
    }
    // Genuine 0 / 1 booleans compare the same either way.
    assert_eq!(evaluate("lt", "const_i32", "i32", 0, 1), 1);
    assert_eq!(evaluate("gt", "const_i32", "i32", 1, 0), 1);
}

#[test]
fn bool_typed_compare_on_64_bit_pairs_compares_both_words() {
    // #18453 review / #18463 item 2: a `cmp_*_bool` over `i64` operands —
    // Twig's `(< a b)` shape — must compare the whole pair, not the low word.
    // Low-word-only, `3e9 < 1` read 3e9's low word 0xB2D0_5E00 as negative
    // (signed) and `2^32 == 0` saw two zero low words.
    let evaluate = |relation: &str, a: i64, b: i64| {
        let cir = vec![
            ci("const_i64", Some("a"), vec![CIROperand::Int(a)], "i64"),
            ci("const_i64", Some("b"), vec![CIROperand::Int(b)], "i64"),
            ci(
                &format!("cmp_{relation}_bool"),
                Some("result"),
                vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
                "bool",
            ),
            ci("ret_bool", None, vec![CIROperand::Var("result".into())], "bool"),
        ];
        compile_and_run(&cir)
    };
    const TWO_32: i64 = 1 << 32;
    let wrong = [
        ("lt", 3_000_000_000, 1, 0),
        ("lt", 1, 3_000_000_000, 1),
        ("lt", TWO_32, 1, 0),
        // -5e9 and -1 have low words that are negative as i32, so the
        // low-word compare got them right by accident; -2^32 and -(2^32 - 1)
        // (low words 0 and 1) it did not.
        ("lt", -5_000_000_000, 0, 1),
        ("lt", -1, 0, 1),
        ("lt", -TWO_32, 0, 1),
        ("lt", -(TWO_32 - 1), 0, 1),
        ("gt", 3_000_000_000, 1, 1),
        ("le", TWO_32, 0, 0),
        ("ge", -5_000_000_000, 0, 0),
        ("eq", TWO_32, 0, 0),
        ("ne", TWO_32, 0, 1),
        ("eq", TWO_32 + 1, 1, 0),
        ("ne", TWO_32 + 1, 1, 1),
        ("eq", TWO_32 + 1, TWO_32 + 1, 1),
    ]
    .into_iter()
    .filter_map(|(relation, a, b, want)| {
        let got = evaluate(relation, a, b);
        (got != want).then(|| format!("{a} {relation} {b}: got {got}, want {want}"))
    })
    .collect::<Vec<_>>();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// #18463 item 2, the 2^31 edge: a value that needs bit 31 but not the high
/// word has a low word that is *negative as an i32*. The two-word compare must
/// therefore test the high words signed and, only when they are equal, the low
/// words **unsigned** — a signed low-word compare calls 2^31 smaller than
/// 2^31 − 1. Each pair below straddles 2^31 or −2^31, with the order the low
/// words alone would get wrong. (#18464 landed the two-word lowering; this pins
/// the boundary the issue's acceptance list names, beside the 2^32 cases.)
#[test]
fn wide_bool_compare_orders_values_either_side_of_two_to_the_31() {
    let evaluate = |relation: &str, a: i64, b: i64| {
        let cir = vec![
            ci("const_i64", Some("a"), vec![CIROperand::Int(a)], "i64"),
            ci("const_i64", Some("b"), vec![CIROperand::Int(b)], "i64"),
            ci(
                &format!("cmp_{relation}_bool"),
                Some("result"),
                vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
                "bool",
            ),
            ci("ret_bool", None, vec![CIROperand::Var("result".into())], "bool"),
        ];
        compile_and_run(&cir)
    };
    const TWO_31: i64 = 1 << 31;
    let wrong = [
        // high words equal (0), low words 0x8000_0000 vs 0x7FFF_FFFF
        ("gt", TWO_31, TWO_31 - 1, 1),
        ("lt", TWO_31 - 1, TWO_31, 1),
        ("ge", TWO_31, TWO_31 - 1, 1),
        ("le", TWO_31, TWO_31 - 1, 0),
        // high words equal (-1), low words 0x8000_0000 vs 0x7FFF_FFFF
        ("lt", -TWO_31 - 1, -TWO_31, 1),
        ("gt", -TWO_31, -TWO_31 - 1, 1),
        // high words differ in sign: 2^31 (hi 0) against -1 (hi -1)
        ("gt", TWO_31, -1, 1),
        ("lt", -1, TWO_31, 1),
        ("eq", TWO_31, -TWO_31, 0),
        ("ne", TWO_31, -TWO_31, 1),
    ]
    .into_iter()
    .filter_map(|(relation, a, b, want)| {
        let got = evaluate(relation, a, b);
        (got != want).then(|| format!("{a} {relation} {b}: got {got}, want {want}"))
    })
    .collect::<Vec<_>>();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn executes_pair_aware_signed_and_unsigned_64_bit_comparisons() {
    let signed = vec![
        ci(
            "const_i64",
            Some("low"),
            vec![CIROperand::Int(-4_294_967_296)],
            "i64",
        ),
        ci("const_i64", Some("high"), vec![CIROperand::Int(-1)], "i64"),
        ci(
            "cmp_lt_i64",
            Some("result"),
            vec![
                CIROperand::Var("low".into()),
                CIROperand::Var("high".into()),
            ],
            "bool",
        ),
        ci(
            "ret_bool",
            None,
            vec![CIROperand::Var("result".into())],
            "bool",
        ),
    ];
    assert_eq!(compile_and_run(&signed), 1);

    let unsigned = vec![
        ci(
            "const_u64",
            Some("large"),
            vec![CIROperand::Int(4_294_967_296)],
            "u64",
        ),
        ci("const_u64", Some("small"), vec![CIROperand::Int(1)], "u64"),
        ci(
            "cmp_gt_u64",
            Some("result"),
            vec![
                CIROperand::Var("large".into()),
                CIROperand::Var("small".into()),
            ],
            "bool",
        ),
        ci(
            "ret_bool",
            None,
            vec![CIROperand::Var("result".into())],
            "bool",
        ),
    ];
    assert_eq!(compile_and_run(&unsigned), 1);

    let equality = vec![
        ci(
            "const_u64",
            Some("left"),
            vec![CIROperand::Int(4_294_967_297)],
            "u64",
        ),
        ci(
            "const_u64",
            Some("right"),
            vec![CIROperand::Int(4_294_967_297)],
            "u64",
        ),
        ci(
            "cmp_eq_u64",
            Some("result"),
            vec![
                CIROperand::Var("left".into()),
                CIROperand::Var("right".into()),
            ],
            "bool",
        ),
        ci(
            "ret_bool",
            None,
            vec![CIROperand::Var("result".into())],
            "bool",
        ),
    ];
    assert_eq!(compile_and_run(&equality), 1);

    for (relation, left_value, right_value) in [
        ("cmp_ne_u64", 4_294_967_296, 4_294_967_297),
        ("cmp_le_u64", 4_294_967_296, 4_294_967_297),
        ("cmp_ge_u64", 4_294_967_297, 4_294_967_296),
    ] {
        let cir = vec![
            ci(
                "const_u64",
                Some("left"),
                vec![CIROperand::Int(left_value)],
                "u64",
            ),
            ci(
                "const_u64",
                Some("right"),
                vec![CIROperand::Int(right_value)],
                "u64",
            ),
            ci(
                relation,
                Some("result"),
                vec![
                    CIROperand::Var("left".into()),
                    CIROperand::Var("right".into()),
                ],
                "bool",
            ),
            ci(
                "ret_bool",
                None,
                vec![CIROperand::Var("result".into())],
                "bool",
            ),
        ];
        assert_eq!(compile_and_run(&cir), 1, "{relation} must compare pairs");
    }
}

#[test]
fn executes_pair_aware_64_bit_bitwise_operations() {
    for (op, expected_low, expected_high) in
        [("and_u64", 15, 1), ("or_u64", 255, 1), ("xor_u64", 240, 0)]
    {
        let cir = vec![
            ci(
                "const_u64",
                Some("left"),
                vec![CIROperand::Int(4_294_967_551)],
                "u64",
            ),
            ci(
                "const_u64",
                Some("right"),
                vec![CIROperand::Int(4_294_967_311)],
                "u64",
            ),
            ci(
                op,
                Some("result"),
                vec![
                    CIROperand::Var("left".into()),
                    CIROperand::Var("right".into()),
                ],
                "u64",
            ),
            ci(
                "ret_u64",
                None,
                vec![CIROperand::Var("result".into())],
                "u64",
            ),
        ];
        let bytes = compile(&ctx("wide_bitwise", &[], "u64"), &cir).expect("wide bitwise lowering");
        let result = run_binary(&bytes, &[]).expect("wide bitwise execution");
        assert_eq!(result.return_value as u32, expected_low, "{op} low word");
        assert_eq!(result.return_value_high, expected_high, "{op} high word");
    }

    let complement = vec![
        ci("const_u64", Some("zero"), vec![CIROperand::Int(0)], "u64"),
        ci(
            "not_u64",
            Some("all_ones"),
            vec![CIROperand::Var("zero".into())],
            "u64",
        ),
        ci(
            "ret_u64",
            None,
            vec![CIROperand::Var("all_ones".into())],
            "u64",
        ),
    ];
    let bytes = compile(&ctx("wide_not", &[], "u64"), &complement).expect("wide not lowering");
    let result = run_binary(&bytes, &[]).expect("wide not execution");
    assert_eq!(result.return_value as u32, u32::MAX);
    assert_eq!(result.return_value_high, u32::MAX);
}

#[test]
fn executes_pair_aware_64_bit_shifts_across_word_boundaries() {
    let left = vec![
        ci("const_u64", Some("one"), vec![CIROperand::Int(1)], "u64"),
        ci("const_u64", Some("count"), vec![CIROperand::Int(40)], "u64"),
        ci(
            "shl_u64",
            Some("result"),
            vec![
                CIROperand::Var("one".into()),
                CIROperand::Var("count".into()),
            ],
            "u64",
        ),
        ci(
            "ret_u64",
            None,
            vec![CIROperand::Var("result".into())],
            "u64",
        ),
    ];
    let left_bytes =
        compile(&ctx("wide_left_shift", &[], "u64"), &left).expect("wide shift lowering");
    let left_result = run_binary(&left_bytes, &[]).expect("wide shift execution");
    assert_eq!(left_result.return_value, 0);
    assert_eq!(left_result.return_value_high, 256);

    let logical_right = vec![
        ci(
            "const_u64",
            Some("value"),
            vec![CIROperand::Int(1_099_511_627_776)],
            "u64",
        ),
        ci("const_u64", Some("count"), vec![CIROperand::Int(32)], "u64"),
        ci(
            "shr_u64",
            Some("result"),
            vec![
                CIROperand::Var("value".into()),
                CIROperand::Var("count".into()),
            ],
            "u64",
        ),
        ci(
            "ret_u64",
            None,
            vec![CIROperand::Var("result".into())],
            "u64",
        ),
    ];
    let right_bytes = compile(&ctx("wide_logical_right_shift", &[], "u64"), &logical_right)
        .expect("wide shift lowering");
    let right_result = run_binary(&right_bytes, &[]).expect("wide shift execution");
    assert_eq!(right_result.return_value, 256);
    assert_eq!(right_result.return_value_high, 0);

    let arithmetic_right = vec![
        ci(
            "const_i64",
            Some("minus_one"),
            vec![CIROperand::Int(-1)],
            "i64",
        ),
        ci("const_i64", Some("count"), vec![CIROperand::Int(40)], "i64"),
        ci(
            "shr_i64",
            Some("result"),
            vec![
                CIROperand::Var("minus_one".into()),
                CIROperand::Var("count".into()),
            ],
            "i64",
        ),
        ci(
            "ret_i64",
            None,
            vec![CIROperand::Var("result".into())],
            "i64",
        ),
    ];
    let arithmetic_bytes = compile(
        &ctx("wide_arithmetic_right_shift", &[], "i64"),
        &arithmetic_right,
    )
    .expect("wide shift lowering");
    let arithmetic_result = run_binary(&arithmetic_bytes, &[]).expect("wide shift execution");
    assert_eq!(arithmetic_result.return_value as u32, u32::MAX);
    assert_eq!(arithmetic_result.return_value_high, u32::MAX);

    let oversized = vec![
        ci("const_u64", Some("one"), vec![CIROperand::Int(1)], "u64"),
        ci("const_u64", Some("count"), vec![CIROperand::Int(64)], "u64"),
        ci(
            "shl_u64",
            Some("result"),
            vec![
                CIROperand::Var("one".into()),
                CIROperand::Var("count".into()),
            ],
            "u64",
        ),
        ci(
            "ret_u64",
            None,
            vec![CIROperand::Var("result".into())],
            "u64",
        ),
    ];
    let oversized_bytes =
        compile(&ctx("wide_oversized_shift", &[], "u64"), &oversized).expect("wide shift lowering");
    let oversized_result = run_binary(&oversized_bytes, &[]).expect("wide shift execution");
    assert_eq!(oversized_result.return_value, 0);
    assert_eq!(oversized_result.return_value_high, 0);
}

#[test]
fn executes_chained_wide_shifts_without_exhausting_registers() {
    let cir = vec![
        ci("const_u64", Some("one"), vec![CIROperand::Int(1)], "u64"),
        ci("const_u64", Some("left_count"), vec![CIROperand::Int(6)], "u64"),
        ci(
            "shl_u64",
            Some("shifted"),
            vec![
                CIROperand::Var("one".into()),
                CIROperand::Var("left_count".into()),
            ],
            "u64",
        ),
        ci(
            "const_u64",
            Some("right_count"),
            vec![CIROperand::Int(1)],
            "u64",
        ),
        ci(
            "shr_u64",
            Some("result"),
            vec![
                CIROperand::Var("shifted".into()),
                CIROperand::Var("right_count".into()),
            ],
            "u64",
        ),
        ci(
            "ret_u64",
            None,
            vec![CIROperand::Var("result".into())],
            "u64",
        ),
    ];

    let bytes = compile(&ctx("chained_wide_shifts", &[], "u64"), &cir)
        .expect("a dead wide shift result should be reusable by the next shift");
    let result = run_binary(&bytes, &[]).expect("wide shift execution");
    assert_eq!(result.return_value, 32);
    assert_eq!(result.return_value_high, 0);
}

#[test]
fn single_function_compile_refuses_calls_without_module_linking() {
    let cir = vec![ci(
        "call",
        Some("result"),
        vec![CIROperand::Var("helper".into())],
        "i32",
    )];
    let err = compile(&ctx("main", &[], "i32"), &cir).expect_err("calls are a later backend slice");
    assert!(matches!(err, BackendError::UnsupportedOp(op) if op.contains("call")));
}

#[test]
fn linked_module_executes_a_zero_argument_direct_call() {
    let helper = vec![
        ci("const_i32", Some("answer"), vec![CIROperand::Int(42)], "i32"),
        ci("ret_i32", None, vec![CIROperand::Var("answer".into())], "i32"),
    ];
    let main = vec![
        ci("call", Some("answer"), vec![CIROperand::Var("helper".into())], "i32"),
        ci("ret_i32", None, vec![CIROperand::Var("answer".into())], "i32"),
    ];
    let functions = [
        ModuleFunction {
            context: ctx("helper", &[], "i32"),
            cir: &helper,
        },
        ModuleFunction {
            context: ctx("main", &[], "i32"),
            cir: &main,
        },
    ];

    let binary = compile_module(&functions, Some("main")).expect("module linking");
    let result = run_binary(&binary, &[]).expect("linked module execution");
    assert!(result.halted);
    assert_eq!(result.return_value, 42);
}

#[test]
fn linked_module_marshals_scalar_call_arguments() {
    let params = vec![
        ("left".to_owned(), "i32".to_owned()),
        ("right".to_owned(), "i32".to_owned()),
    ];
    let helper = vec![
        ci(
            "add_i32",
            Some("sum"),
            vec![
                CIROperand::Var("left".into()),
                CIROperand::Var("right".into()),
            ],
            "i32",
        ),
        ci("ret_i32", None, vec![CIROperand::Var("sum".into())], "i32"),
    ];
    let main = vec![
        ci("const_i32", Some("left"), vec![CIROperand::Int(19)], "i32"),
        ci("const_i32", Some("right"), vec![CIROperand::Int(23)], "i32"),
        ci(
            "call",
            Some("answer"),
            vec![
                CIROperand::Var("add".into()),
                CIROperand::Var("left".into()),
                CIROperand::Var("right".into()),
            ],
            "i32",
        ),
        ci(
            "ret_i32",
            None,
            vec![CIROperand::Var("answer".into())],
            "i32",
        ),
    ];
    let functions = [
        ModuleFunction {
            context: ctx("add", &params, "i32"),
            cir: &helper,
        },
        ModuleFunction {
            context: ctx("main", &[], "i32"),
            cir: &main,
        },
    ];

    let binary = compile_module(&functions, Some("main")).expect("module linking");
    let result = run_binary(&binary, &[]).expect("linked module execution");
    assert!(result.halted);
    assert_eq!(result.return_value, 42);
}

#[test]
fn linked_module_marshals_wide_call_arguments() {
    let params = vec![
        ("left".to_owned(), "u64".to_owned()),
        ("right".to_owned(), "u64".to_owned()),
    ];
    let helper = vec![
        ci(
            "add_u64",
            Some("sum"),
            vec![
                CIROperand::Var("left".into()),
                CIROperand::Var("right".into()),
            ],
            "u64",
        ),
        ci("ret_u64", None, vec![CIROperand::Var("sum".into())], "u64"),
    ];
    let main = vec![
        ci(
            "const_u64",
            Some("high_word"),
            vec![CIROperand::Int(4_294_967_296)],
            "u64",
        ),
        ci("const_u64", Some("low_word"), vec![CIROperand::Int(42)], "u64"),
        ci(
            "call",
            Some("answer"),
            vec![
                CIROperand::Var("add".into()),
                CIROperand::Var("high_word".into()),
                CIROperand::Var("low_word".into()),
            ],
            "u64",
        ),
        ci(
            "ret_u64",
            None,
            vec![CIROperand::Var("answer".into())],
            "u64",
        ),
    ];
    let functions = [
        ModuleFunction {
            context: ctx("add", &params, "u64"),
            cir: &helper,
        },
        ModuleFunction {
            context: ctx("main", &[], "u64"),
            cir: &main,
        },
    ];

    let binary = compile_module(&functions, Some("main")).expect("module linking");
    let result = run_binary(&binary, &[]).expect("linked module execution");
    assert!(result.halted);
    assert_eq!(result.return_value, 42);
    assert_eq!(result.return_value_high, 1);
}

#[test]
fn linked_module_preserves_a_scalar_live_across_a_call() {
    let helper = vec![
        ci("const_i32", Some("two"), vec![CIROperand::Int(2)], "i32"),
        ci("ret_i32", None, vec![CIROperand::Var("two".into())], "i32"),
    ];
    let main = vec![
        ci("const_i32", Some("forty"), vec![CIROperand::Int(40)], "i32"),
        ci(
            "call",
            Some("two"),
            vec![CIROperand::Var("helper".into())],
            "i32",
        ),
        ci(
            "add_i32",
            Some("answer"),
            vec![
                CIROperand::Var("forty".into()),
                CIROperand::Var("two".into()),
            ],
            "i32",
        ),
        ci(
            "ret_i32",
            None,
            vec![CIROperand::Var("answer".into())],
            "i32",
        ),
    ];
    let functions = [
        ModuleFunction {
            context: ctx("helper", &[], "i32"),
            cir: &helper,
        },
        ModuleFunction {
            context: ctx("main", &[], "i32"),
            cir: &main,
        },
    ];

    let binary = compile_module(&functions, Some("main")).expect("module linking");
    let result = run_binary(&binary, &[]).expect("linked module execution");
    assert!(result.halted);
    assert_eq!(result.return_value, 42);
}

#[test]
fn linked_module_preserves_an_incoming_parameter_across_a_call() {
    let echo = vec![ci(
        "ret_i32",
        None,
        vec![CIROperand::Var("value".into())],
        "i32",
    )];
    let preserve = vec![
        ci("const_i32", Some("two"), vec![CIROperand::Int(2)], "i32"),
        ci(
            "call",
            Some("echoed"),
            vec![
                CIROperand::Var("echo".into()),
                CIROperand::Var("two".into()),
            ],
            "i32",
        ),
        ci(
            "add_i32",
            Some("answer"),
            vec![
                CIROperand::Var("input".into()),
                CIROperand::Var("echoed".into()),
            ],
            "i32",
        ),
        ci(
            "ret_i32",
            None,
            vec![CIROperand::Var("answer".into())],
            "i32",
        ),
    ];
    let main = vec![
        ci("const_i32", Some("forty"), vec![CIROperand::Int(40)], "i32"),
        ci(
            "call",
            Some("answer"),
            vec![
                CIROperand::Var("preserve".into()),
                CIROperand::Var("forty".into()),
            ],
            "i32",
        ),
        ci(
            "ret_i32",
            None,
            vec![CIROperand::Var("answer".into())],
            "i32",
        ),
    ];
    let preserve_params = [("input".to_string(), "i32".to_string())];
    let echo_params = [("value".to_string(), "i32".to_string())];
    let functions = [
        ModuleFunction {
            context: ctx("echo", &echo_params, "i32"),
            cir: &echo,
        },
        ModuleFunction {
            context: ctx("preserve", &preserve_params, "i32"),
            cir: &preserve,
        },
        ModuleFunction {
            context: ctx("main", &[], "i32"),
            cir: &main,
        },
    ];

    let binary = compile_module(&functions, Some("main")).expect("module linking");
    let result = run_binary(&binary, &[]).expect("linked module execution");
    assert!(result.halted);
    assert_eq!(result.return_value, 42);
}

#[test]
fn linked_module_preserves_a_wide_value_live_across_a_call() {
    let helper = vec![
        ci("const_u64", Some("answer"), vec![CIROperand::Int(42)], "u64"),
        ci(
            "ret_u64",
            None,
            vec![CIROperand::Var("answer".into())],
            "u64",
        ),
    ];
    let main = vec![
        ci(
            "const_u64",
            Some("high_word"),
            vec![CIROperand::Int(4_294_967_296)],
            "u64",
        ),
        ci(
            "call",
            Some("answer"),
            vec![CIROperand::Var("helper".into())],
            "u64",
        ),
        ci(
            "add_u64",
            Some("sum"),
            vec![
                CIROperand::Var("high_word".into()),
                CIROperand::Var("answer".into()),
            ],
            "u64",
        ),
        ci("ret_u64", None, vec![CIROperand::Var("sum".into())], "u64"),
    ];
    let functions = [
        ModuleFunction {
            context: ctx("helper", &[], "u64"),
            cir: &helper,
        },
        ModuleFunction {
            context: ctx("main", &[], "u64"),
            cir: &main,
        },
    ];

    let binary = compile_module(&functions, Some("main")).expect("module linking");
    let result = run_binary(&binary, &[]).expect("linked module execution");
    assert!(result.halted);
    assert_eq!(result.return_value, 42);
    assert_eq!(result.return_value_high, 1);
}

#[test]
fn linked_module_shares_a_wide_global_across_function_calls() {
    let bump = vec![
        ci(
            "global_load",
            Some("current"),
            vec![CIROperand::Var("counter".into())],
            "u64",
        ),
        ci("const_u64", Some("one"), vec![CIROperand::Int(1)], "u64"),
        ci(
            "add_u64",
            Some("next"),
            vec![
                CIROperand::Var("current".into()),
                CIROperand::Var("one".into()),
            ],
            "u64",
        ),
        ci(
            "global_store",
            None,
            vec![
                CIROperand::Var("counter".into()),
                CIROperand::Var("next".into()),
            ],
            "u64",
        ),
        ci("ret_u64", None, vec![CIROperand::Var("next".into())], "u64"),
    ];
    let main = vec![
        ci("const_u64", Some("seed"), vec![CIROperand::Int(40)], "u64"),
        ci(
            "global_store",
            None,
            vec![
                CIROperand::Var("counter".into()),
                CIROperand::Var("seed".into()),
            ],
            "u64",
        ),
        ci(
            "call",
            Some("first"),
            vec![CIROperand::Var("bump".into())],
            "u64",
        ),
        ci(
            "call",
            Some("second"),
            vec![CIROperand::Var("bump".into())],
            "u64",
        ),
        ci("ret_u64", None, vec![CIROperand::Var("second".into())], "u64"),
    ];
    let functions = [
        ModuleFunction {
            context: ctx("bump", &[], "u64"),
            cir: &bump,
        },
        ModuleFunction {
            context: ctx("main", &[], "u64"),
            cir: &main,
        },
    ];

    let binary = compile_module(&functions, Some("main")).expect("module linking");
    let result = run_binary(&binary, &[]).expect("linked module execution");
    assert!(result.halted);
    assert_eq!(result.return_value, 42);
    assert_eq!(result.return_value_high, 0);
}

#[test]
fn linked_module_executes_static_byte_buffer_loads_and_stores() {
    let main = vec![
        ci("const_i64", Some("size"), vec![CIROperand::Int(4)], "i64"),
        ci(
            "alloc_bytes",
            Some("buffer"),
            vec![CIROperand::Var("size".into())],
            "i64",
        ),
        ci("const_i64", Some("zero"), vec![CIROperand::Int(0)], "i64"),
        ci(
            "load_byte",
            Some("initial"),
            vec![
                CIROperand::Var("buffer".into()),
                CIROperand::Var("zero".into()),
            ],
            "i64",
        ),
        ci("const_i64", Some("one"), vec![CIROperand::Int(1)], "i64"),
        ci(
            "const_i64",
            Some("value"),
            vec![CIROperand::Int(0x142)],
            "i64",
        ),
        ci(
            "store_byte",
            None,
            vec![
                CIROperand::Var("buffer".into()),
                CIROperand::Var("one".into()),
                CIROperand::Var("value".into()),
            ],
            "void",
        ),
        ci(
            "load_byte",
            Some("stored"),
            vec![
                CIROperand::Var("buffer".into()),
                CIROperand::Var("one".into()),
            ],
            "i64",
        ),
        ci(
            "add_i64",
            Some("result"),
            vec![
                CIROperand::Var("initial".into()),
                CIROperand::Var("stored".into()),
            ],
            "i64",
        ),
        ci(
            "ret_i64",
            None,
            vec![CIROperand::Var("result".into())],
            "i64",
        ),
    ];
    let functions = [ModuleFunction {
        context: ctx("main", &[], "i64"),
        cir: &main,
    }];

    let binary = compile_module(&functions, Some("main")).expect("module linking");
    let result = run_binary(&binary, &[]).expect("static byte-buffer execution");
    assert!(result.halted);
    assert_eq!(result.return_value, 0x42, "store_byte truncates to one byte");
    assert_eq!(result.return_value_high, 0, "load_byte zero-extends to i64");
}

#[test]
fn linked_module_loads_initialized_string_data_images() {
    let main = vec![
        ci(
            "str_const",
            Some("message"),
            vec![CIROperand::Var("HI".into())],
            "str",
        ),
        ci("const_i64", Some("zero"), vec![CIROperand::Int(0)], "i64"),
        ci("const_i64", Some("one"), vec![CIROperand::Int(1)], "i64"),
        ci(
            "load_byte",
            Some("first"),
            vec![
                CIROperand::Var("message".into()),
                CIROperand::Var("zero".into()),
            ],
            "i64",
        ),
        ci(
            "load_byte",
            Some("second"),
            vec![
                CIROperand::Var("message".into()),
                CIROperand::Var("one".into()),
            ],
            "i64",
        ),
        ci(
            "add_i64",
            Some("result"),
            vec![
                CIROperand::Var("first".into()),
                CIROperand::Var("second".into()),
            ],
            "i64",
        ),
        ci(
            "ret_i64",
            None,
            vec![CIROperand::Var("result".into())],
            "i64",
        ),
    ];
    let functions = [ModuleFunction {
        context: ctx("main", &[], "i64"),
        cir: &main,
    }];

    let binary = compile_module(&functions, Some("main")).expect("module linking");
    let result = run_binary(&binary, &[]).expect("data-image execution");
    assert!(result.halted);
    assert_eq!(result.return_value, i32::from(b'H') + i32::from(b'I'));
    assert_eq!(result.return_value_high, 0);
}

/// LANG83 PR5b (security re-review, L2-a): a raw-byte `Operand::Bytes` literal
/// reaches CIR as the reserved name `RAW_BYTES_LITERAL_NAME`, which is not its
/// bytes. This backend takes a `str_const` operand's text as the literal, so it
/// emitted "\0<raw-byte literal>" for every raw-byte literal (all sharing one
/// data image). It now refuses one.
#[test]
fn a_raw_byte_literal_str_const_is_refused_not_miscompiled() {
    let main = vec![
        ci("str_const", Some("s"), vec![CIROperand::Var(RAW_BYTES_LITERAL_NAME.into())], "str"),
        ci("const_i64", Some("zero"), vec![CIROperand::Int(0)], "i64"),
        ci("ret_i64", None, vec![CIROperand::Var("zero".into())], "i64"),
    ];
    let functions = [ModuleFunction { context: ctx("main", &[], "i64"), cir: &main }];
    let err = compile_module(&functions, Some("main")).expect_err("a raw-byte literal must be refused");
    assert!(format!("{err}").contains("raw-byte"), "{err}");
}

#[test]
fn linked_module_allocates_a_runtime_sized_byte_buffer() {
    let params = vec![("size".to_owned(), "i64".to_owned())];
    let main = vec![
        ci(
            "alloc_bytes",
            Some("buffer"),
            vec![CIROperand::Var("size".into())],
            "i64",
        ),
        ci("const_i64", Some("offset"), vec![CIROperand::Int(1)], "i64"),
        ci(
            "const_i64",
            Some("value"),
            vec![CIROperand::Int(0x142)],
            "i64",
        ),
        ci(
            "store_byte",
            None,
            vec![
                CIROperand::Var("buffer".into()),
                CIROperand::Var("offset".into()),
                CIROperand::Var("value".into()),
            ],
            "void",
        ),
        ci(
            "load_byte",
            Some("result"),
            vec![
                CIROperand::Var("buffer".into()),
                CIROperand::Var("offset".into()),
            ],
            "i64",
        ),
        ci(
            "ret_i64",
            None,
            vec![CIROperand::Var("result".into())],
            "i64",
        ),
    ];
    let functions = [ModuleFunction {
        context: ctx("main", &params, "i64"),
        cir: &main,
    }];

    let binary = compile_module(&functions, Some("main")).expect("module linking");
    let result = run_binary(&binary, &[Value::Int(2)]).expect("dynamic byte-buffer execution");
    assert!(result.halted);
    assert_eq!(result.return_value, 0x42);
    assert_eq!(result.return_value_high, 0);
    assert_eq!(result.exit_code, None);
}

#[test]
fn linked_module_exits_on_a_byte_access_outside_its_allocation() {
    let params = vec![("size".to_owned(), "i64".to_owned())];
    let main = vec![
        ci(
            "alloc_bytes",
            Some("buffer"),
            vec![CIROperand::Var("size".into())],
            "i64",
        ),
        ci("const_i64", Some("offset"), vec![CIROperand::Int(2)], "i64"),
        ci("const_i64", Some("value"), vec![CIROperand::Int(42)], "i64"),
        ci(
            "store_byte",
            None,
            vec![
                CIROperand::Var("buffer".into()),
                CIROperand::Var("offset".into()),
                CIROperand::Var("value".into()),
            ],
            "void",
        ),
        ci("ret_void", None, vec![], "void"),
    ];
    let functions = [ModuleFunction {
        context: ctx("main", &params, "void"),
        cir: &main,
    }];

    let binary = compile_module(&functions, Some("main")).expect("module linking");
    let result = run_binary(&binary, &[Value::Int(2)]).expect("bounds-checked execution");
    assert!(result.halted);
    assert_eq!(result.exit_code, Some(2));
}

#[test]
fn linked_module_keeps_byte_buffer_bounds_through_escapes() {
    let buffer_param = vec![("buffer".to_owned(), "i64".to_owned())];
    let make_buffer = vec![
        ci("const_i64", Some("size"), vec![CIROperand::Int(3)], "i64"),
        ci(
            "alloc_bytes",
            Some("buffer"),
            vec![CIROperand::Var("size".into())],
            "i64",
        ),
        ci(
            "ret_i64",
            None,
            vec![CIROperand::Var("buffer".into())],
            "i64",
        ),
    ];
    let write_and_read = vec![
        ci(
            "mov_i64",
            Some("alias"),
            vec![CIROperand::Var("buffer".into())],
            "i64",
        ),
        ci("const_i64", Some("offset"), vec![CIROperand::Int(1)], "i64"),
        ci("const_i64", Some("value"), vec![CIROperand::Int(0x142)], "i64"),
        ci(
            "store_byte",
            None,
            vec![
                CIROperand::Var("alias".into()),
                CIROperand::Var("offset".into()),
                CIROperand::Var("value".into()),
            ],
            "void",
        ),
        ci(
            "load_byte",
            Some("result"),
            vec![
                CIROperand::Var("alias".into()),
                CIROperand::Var("offset".into()),
            ],
            "i64",
        ),
        ci(
            "ret_i64",
            None,
            vec![CIROperand::Var("result".into())],
            "i64",
        ),
    ];
    let main = vec![
        ci(
            "call",
            Some("buffer"),
            vec![CIROperand::Var("make_buffer".into())],
            "i64",
        ),
        ci(
            "global_store",
            None,
            vec![
                CIROperand::Var("saved_buffer".into()),
                CIROperand::Var("buffer".into()),
            ],
            "i64",
        ),
        ci(
            "global_load",
            Some("loaded_buffer"),
            vec![CIROperand::Var("saved_buffer".into())],
            "i64",
        ),
        ci(
            "call",
            Some("result"),
            vec![
                CIROperand::Var("write_and_read".into()),
                CIROperand::Var("loaded_buffer".into()),
            ],
            "i64",
        ),
        ci(
            "ret_i64",
            None,
            vec![CIROperand::Var("result".into())],
            "i64",
        ),
    ];
    let functions = [
        ModuleFunction {
            context: ctx("make_buffer", &[], "i64"),
            cir: &make_buffer,
        },
        ModuleFunction {
            context: ctx("write_and_read", &buffer_param, "i64"),
            cir: &write_and_read,
        },
        ModuleFunction {
            context: ctx("main", &[], "i64"),
            cir: &main,
        },
    ];

    let binary = compile_module(&functions, Some("main")).expect("module linking");
    let result = run_binary(&binary, &[]).expect("escaped byte-buffer execution");
    assert!(result.halted);
    assert_eq!(result.return_value, 0x42);
    assert_eq!(result.return_value_high, 0);
    assert_eq!(result.exit_code, None);
}

#[test]
fn widens_a_word_sized_i64_when_a_wide_operation_reassigns_it() {
    let cir = vec![
        ci("const_i64", Some("value"), vec![CIROperand::Int(0)], "i64"),
        ci("const_i64", Some("one"), vec![CIROperand::Int(1)], "i64"),
        ci(
            "sub_i64",
            Some("value"),
            vec![
                CIROperand::Var("value".into()),
                CIROperand::Var("one".into()),
            ],
            "i64",
        ),
        ci(
            "ret_i64",
            None,
            vec![CIROperand::Var("value".into())],
            "i64",
        ),
    ];

    let binary = compile(&ctx("wide_reassign", &[], "i64"), &cir).expect("wide reassignment");
    let result = run_binary(&binary, &[]).expect("simulator execution");
    assert_eq!(result.return_value, -1);
    assert_eq!(result.return_value_high, u32::MAX);
}

#[test]
fn loop_join_preserves_a_word_sized_i64_before_it_widens() {
    let cir = vec![
        ci("const_i64", Some("one"), vec![CIROperand::Int(1)], "i64"),
        ci("const_i64", Some("value"), vec![CIROperand::Int(0)], "i64"),
        ci("const_bool", Some("skip"), vec![CIROperand::Int(0)], "bool"),
        ci("label", None, vec![CIROperand::Var("high".into())], "void"),
        ci("jmp_if_false", None, vec![CIROperand::Var("skip".into()), CIROperand::Var("low".into())], "void"),
        ci("add_i64", Some("value"), vec![CIROperand::Var("value".into()), CIROperand::Var("one".into())], "i64"),
        ci("jmp", None, vec![CIROperand::Var("high".into())], "void"),
        ci("label", None, vec![CIROperand::Var("low".into())], "void"),
        ci("sub_i64", Some("value"), vec![CIROperand::Var("value".into()), CIROperand::Var("one".into())], "i64"),
        ci("ret_i64", None, vec![CIROperand::Var("value".into())], "i64"),
    ];
    let binary = compile(&ctx("wide_loop_join", &[], "i64"), &cir).expect("wide loop join");
    let result = run_binary(&binary, &[]).expect("simulator execution");
    assert_eq!(result.return_value, -1);
    assert_eq!(result.return_value_high, u32::MAX);
}

#[test]
fn moves_scalar_and_wide_values() {
    let scalar = vec![
        ci("const_i32", Some("source"), vec![CIROperand::Int(42)], "i32"),
        ci(
            "mov_i32",
            Some("copy"),
            vec![CIROperand::Var("source".into())],
            "i32",
        ),
        ci("ret_i32", None, vec![CIROperand::Var("copy".into())], "i32"),
    ];
    assert_eq!(compile_and_run(&scalar), 42);

    let wide = vec![
        ci(
            "const_u64",
            Some("source"),
            vec![CIROperand::Int(4_294_967_296)],
            "u64",
        ),
        ci(
            "mov_u64",
            Some("copy"),
            vec![CIROperand::Var("source".into())],
            "u64",
        ),
        ci(
            "add_u64",
            Some("sum"),
            vec![
                CIROperand::Var("source".into()),
                CIROperand::Var("copy".into()),
            ],
            "u64",
        ),
        ci("ret_u64", None, vec![CIROperand::Var("sum".into())], "u64"),
    ];
    let bytes = compile(&ctx("wide_move", &[], "u64"), &wide).expect("wide move lowering");
    let result = run_binary(&bytes, &[]).expect("wide move execution");
    assert_eq!(result.return_value, 0);
    assert_eq!(result.return_value_high, 2);
}

// ---------------------------------------------------------------------------
// Floating point: f64 transport is a raw pair ABI; unsupported float work
// still gets a specific refusal rather than silently changing the program.
//
// RV32I is the RISC-V *base integer* ISA — 32 integer registers, no `f0`..`f31`
// bank, no `fadd.d`.  Single/double precision live in the optional `F`/`D`
// extensions (RV32F/RV32D).  So a float here is not "a lowering nobody wrote
// yet"; f64 is only supported after being decomposed into a raw integer pair.
// `UnsupportedFloat` says which unsupported form the reader is looking at and
// names the site so a multi-function module points at the exact instruction.
// Truncating the double to an integer to "make it work" would be a silent
// wrong answer — never acceptable.
// ---------------------------------------------------------------------------

#[test]
fn rejects_an_f32_constant_with_a_reason_not_bytes() {
    let cir = vec![ci(
        "const_f32",
        Some("x"),
        vec![CIROperand::Float(42.0)],
        "f32",
    )];
    let err = compile(&ctx("main", &[], "i32"), &cir)
        .expect_err("RV32I has no floating-point registers");
    assert_eq!(
        err,
        BackendError::UnsupportedFloat {
            site: "op \"const_f32\"".to_owned(),
            ty: "f32".to_owned(),
        }
    );
    let msg = err.to_string();
    assert!(msg.contains("no floating-point registers"), "got: {msg}");
    assert!(msg.contains("RV32F/RV32D"), "got: {msg}");
}

#[test]
fn rejects_unimplemented_float_operations_and_f32_transport() {
    // `mod_f64` has no soft-float host service and must not turn into integer
    // remainder over the raw f64 bits.
    let arithmetic = vec![ci(
        "mod_f64",
        Some("remainder"),
        vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
        "f64",
    )];
    assert_eq!(
        compile(&ctx("main", &[], "i32"), &arithmetic)
            .expect_err("mod_f64 has no host service"),
        BackendError::UnsupportedOp("mod_f64".to_owned())
    );

    // `f64_sqrt` needs its own host service; it must not be approximated by
    // unrelated integer instructions over the raw f64 bits.
    let sqrt = vec![ci(
        "f64_sqrt",
        Some("root"),
        vec![CIROperand::Var("value".into())],
        "f64",
    )];
    assert_eq!(
        compile(&ctx("main", &[], "f64"), &sqrt)
            .expect_err("sqrt needs a dedicated host service"),
        BackendError::UnsupportedOp("f64_sqrt".to_owned())
    );

    // Return: an f64 cannot ride home in `a0`.
    let returned = vec![ci(
        "ret_f32",
        None,
        vec![CIROperand::Var("x".into())],
        "f32",
    )];
    assert_eq!(
        compile(&ctx("main", &[], "f32"), &returned).expect_err("no f registers"),
        BackendError::UnsupportedFloat {
            site: "op \"ret_f32\"".to_owned(),
            ty: "f32".to_owned(),
        }
    );

    // Parameters outside the f64 pair ABI remain rejected before a single
    // word is emitted and name the offending parameter.
    let params = vec![("mag".to_owned(), "f32".to_owned())];
    assert_eq!(
        compile(&ctx("__basic_print_real", &params, "i64"), &[])
            .expect_err("an f32 argument has no RV32I register to arrive in"),
        BackendError::UnsupportedFloat {
            site: "parameter \"mag\"".to_owned(),
            ty: "f32".to_owned(),
        }
    );
}

#[test]
fn non_float_unsupported_types_keep_the_generic_refusal() {
    // The float refusal must not swallow the ordinary "no lowering yet" case:
    // an aggregate is unsupported for a different reason and keeps its own error.
    let cir = vec![ci(
        "const_array",
        Some("s"),
        vec![CIROperand::Int(0)],
        "array<i64>",
    )];
    assert_eq!(
        compile(&ctx("main", &[], "i32"), &cir).expect_err("no array lowering"),
        BackendError::UnsupportedType("array".to_owned())
    );
}

#[test]
fn executes_conditional_and_unconditional_control_flow() {
    let conditional = vec![
        ci(
            "const_bool",
            Some("condition"),
            vec![CIROperand::Bool(true)],
            "bool",
        ),
        ci(
            "jmp_if_false",
            None,
            vec![
                CIROperand::Var("condition".into()),
                CIROperand::Var("otherwise".into()),
            ],
            "void",
        ),
        ci(
            "const_i32",
            Some("answer"),
            vec![CIROperand::Int(42)],
            "i32",
        ),
        ci(
            "ret_i32",
            None,
            vec![CIROperand::Var("answer".into())],
            "i32",
        ),
        ci(
            "label",
            None,
            vec![CIROperand::Var("otherwise".into())],
            "void",
        ),
        ci("const_i32", Some("wrong"), vec![CIROperand::Int(0)], "i32"),
        ci(
            "ret_i32",
            None,
            vec![CIROperand::Var("wrong".into())],
            "i32",
        ),
    ];
    assert_eq!(compile_and_run(&conditional), 42);

    let jump = vec![
        ci("jmp", None, vec![CIROperand::Var("end".into())], "void"),
        ci("const_i32", Some("dead"), vec![CIROperand::Int(0)], "i32"),
        ci("label", None, vec![CIROperand::Var("end".into())], "void"),
        ci(
            "const_i32",
            Some("answer"),
            vec![CIROperand::Int(42)],
            "i32",
        ),
        ci(
            "ret_i32",
            None,
            vec![CIROperand::Var("answer".into())],
            "i32",
        ),
    ];
    assert_eq!(compile_and_run(&jump), 42);
}

#[test]
fn rejects_control_flow_to_an_undefined_label() {
    let cir = vec![ci(
        "jmp",
        None,
        vec![CIROperand::Var("missing".into())],
        "void",
    )];
    let err = compile(&ctx("bad_jump", &[], "void"), &cir)
        .expect_err("an unresolved label must be reported");
    assert_eq!(err, BackendError::UndefinedLabel("missing".to_owned()));
}

#[test]
fn executes_jmp_if_true_when_its_branch_is_taken() {
    let cir = vec![
        ci(
            "const_bool",
            Some("condition"),
            vec![CIROperand::Bool(true)],
            "bool",
        ),
        ci(
            "jmp_if_true",
            None,
            vec![
                CIROperand::Var("condition".into()),
                CIROperand::Var("taken".into()),
            ],
            "void",
        ),
        ci("const_i32", Some("missed"), vec![CIROperand::Int(0)], "i32"),
        ci(
            "ret_i32",
            None,
            vec![CIROperand::Var("missed".into())],
            "i32",
        ),
        ci("label", None, vec![CIROperand::Var("taken".into())], "void"),
        ci(
            "const_i32",
            Some("answer"),
            vec![CIROperand::Int(42)],
            "i32",
        ),
        ci(
            "ret_i32",
            None,
            vec![CIROperand::Var("answer".into())],
            "i32",
        ),
    ];
    assert_eq!(compile_and_run(&cir), 42);
}

#[test]
fn spills_live_scalar_values_to_a_stack_frame() {
    let mut cir: Vec<CIRInstr> = (1..=7)
        .map(|value| {
            CIRInstr::new(
                "const_i32",
                Some(format!("v{value}")),
                vec![CIROperand::Int(value)],
                "i32",
            )
        })
        .collect();
    cir.extend([
        ci("add_i32", Some("ab"), vec![CIROperand::Var("v1".into()), CIROperand::Var("v2".into())], "i32"),
        ci("add_i32", Some("cd"), vec![CIROperand::Var("v3".into()), CIROperand::Var("v4".into())], "i32"),
        ci("add_i32", Some("ef"), vec![CIROperand::Var("v5".into()), CIROperand::Var("v6".into())], "i32"),
        ci("add_i32", Some("abcd"), vec![CIROperand::Var("ab".into()), CIROperand::Var("cd".into())], "i32"),
        ci("add_i32", Some("total"), vec![CIROperand::Var("abcd".into()), CIROperand::Var("ef".into())], "i32"),
        ci("add_i32", Some("answer"), vec![CIROperand::Var("total".into()), CIROperand::Var("v7".into())], "i32"),
        ci("ret_i32", None, vec![CIROperand::Var("answer".into())], "i32"),
    ]);
    assert_eq!(compile_and_run(&cir), 28);
}

#[test]
fn allocates_a_wide_pair_by_spilling_live_scalar_values() {
    let mut cir: Vec<CIRInstr> = (1..=6)
        .map(|value| ci("const_i32", Some(&format!("v{value}")), vec![CIROperand::Int(value)], "i32"))
        .collect();
    cir.extend([
        ci(
            "const_u64",
            Some("wide"),
            vec![CIROperand::Int(4_294_967_297)],
            "u64",
        ),
        ci(
            "add_i32",
            Some("answer"),
            vec![CIROperand::Var("v1".into()), CIROperand::Var("v2".into())],
            "i32",
        ),
        ci(
            "ret_i32",
            None,
            vec![CIROperand::Var("answer".into())],
            "i32",
        ),
    ]);
    assert_eq!(compile_and_run(&cir), 3);
}

#[test]
fn interleaves_scalar_and_wide_values_under_register_pressure() {
    let cir = vec![
        ci("const_u64", Some("wide1"), vec![CIROperand::Int(4_294_967_297)], "u64"),
        ci("const_i32", Some("scalar1"), vec![CIROperand::Int(20)], "i32"),
        ci("const_u64", Some("wide2"), vec![CIROperand::Int(4_294_967_298)], "u64"),
        ci("const_i32", Some("scalar2"), vec![CIROperand::Int(22)], "i32"),
        ci("const_u64", Some("wide3"), vec![CIROperand::Int(4_294_967_299)], "u64"),
        ci(
            "add_u64",
            Some("sum"),
            vec![CIROperand::Var("wide1".into()), CIROperand::Var("wide2".into())],
            "u64",
        ),
        ci(
            "add_u64",
            Some("sink"),
            vec![CIROperand::Var("sum".into()), CIROperand::Var("wide3".into())],
            "u64",
        ),
        ci(
            "add_i32",
            Some("answer"),
            vec![
                CIROperand::Var("scalar1".into()),
                CIROperand::Var("scalar2".into()),
            ],
            "i32",
        ),
        ci("ret_i32", None, vec![CIROperand::Var("answer".into())], "i32"),
    ];
    assert_eq!(compile_and_run(&cir), 42);
}

#[test]
fn spills_live_wide_pairs_to_a_stack_frame() {
    let mut cir: Vec<CIRInstr> = (1..=4)
        .map(|value| {
            ci(
                "const_u64",
                Some(&format!("v{value}")),
                vec![CIROperand::Int(4_294_967_296 + value)],
                "u64",
            )
        })
        .collect();
    cir.extend([
        ci(
            "add_u64",
            Some("first"),
            vec![CIROperand::Var("v1".into()), CIROperand::Var("v4".into())],
            "u64",
        ),
        ci(
            "add_u64",
            Some("answer"),
            vec![CIROperand::Var("first".into()), CIROperand::Var("v2".into())],
            "u64",
        ),
        ci(
            "ret_u64",
            None,
            vec![CIROperand::Var("answer".into())],
            "u64",
        ),
    ]);
    assert_eq!(compile_and_run(&cir), 7);
}

#[test]
fn reloads_spilled_pairs_for_wide_arithmetic_and_bitwise_ops() {
    let mut cir: Vec<CIRInstr> = (1..=4)
        .map(|value| {
            ci(
                "const_u64",
                Some(&format!("v{value}")),
                vec![CIROperand::Int(4_294_967_296 + value)],
                "u64",
            )
        })
        .collect();
    cir.extend([
        ci(
            "sub_u64",
            Some("difference"),
            vec![CIROperand::Var("v1".into()), CIROperand::Var("v4".into())],
            "u64",
        ),
        ci(
            "mul_u64",
            Some("product"),
            vec![CIROperand::Var("v2".into()), CIROperand::Var("v4".into())],
            "u64",
        ),
        ci(
            "xor_u64",
            Some("bits"),
            vec![CIROperand::Var("v2".into()), CIROperand::Var("v1".into())],
            "u64",
        ),
        ci(
            "not_u64",
            Some("answer"),
            vec![CIROperand::Var("v1".into())],
            "u64",
        ),
        ci(
            "ret_u64",
            None,
            vec![CIROperand::Var("answer".into())],
            "u64",
        ),
    ]);
    assert_eq!(compile_and_run(&cir), -2);
}

#[test]
fn shifts_a_spilled_wide_pair_with_a_parameterized_count() {
    let params = vec![("count".to_owned(), "i32".to_owned())];
    let cir = vec![
        ci(
            "const_u64",
            Some("v1"),
            vec![CIROperand::Int(4_294_967_297)],
            "u64",
        ),
        ci(
            "const_u64",
            Some("v2"),
            vec![CIROperand::Int(4_294_967_298)],
            "u64",
        ),
        ci(
            "const_u64",
            Some("v3"),
            vec![CIROperand::Int(4_294_967_299)],
            "u64",
        ),
        ci(
            "shl_u64",
            Some("shifted"),
            vec![
                CIROperand::Var("v1".into()),
                CIROperand::Var("count".into()),
            ],
            "u64",
        ),
        ci(
            "add_u64",
            Some("sum"),
            vec![CIROperand::Var("shifted".into()), CIROperand::Var("v2".into())],
            "u64",
        ),
        ci(
            "add_u64",
            Some("answer"),
            vec![CIROperand::Var("sum".into()), CIROperand::Var("v3".into())],
            "u64",
        ),
        ci(
            "ret_u64",
            None,
            vec![CIROperand::Var("answer".into())],
            "u64",
        ),
    ];

    let bytes = compile(&ctx("spill_shift", &params, "u64"), &cir).expect("wide shift lowering");
    let result = run_binary(&bytes, &[Value::Int(1)]).expect("wide shift execution");
    assert_eq!(result.return_value, 7);
    assert_eq!(result.return_value_high, 4);
}

#[test]
fn divides_spilled_wide_pairs_for_signed_and_unsigned_values() {
    for (name, op, ty, dividend, divisor) in [
        (
            "unsigned_spill_division",
            "div_u64",
            "u64",
            4_294_967_304,
            4_294_967_298,
        ),
        (
            "signed_spill_division",
            "div_i64",
            "i64",
            -4_294_967_304,
            -4_294_967_298,
        ),
    ] {
        let const_op = format!("const_{ty}");
        let ret_op = format!("ret_{ty}");
        let cir = vec![
            ci(&const_op, Some("a"), vec![CIROperand::Int(dividend)], ty),
            ci(&const_op, Some("b"), vec![CIROperand::Int(divisor)], ty),
            ci(&const_op, Some("c"), vec![CIROperand::Int(4_294_967_299)], ty),
            ci(&const_op, Some("d"), vec![CIROperand::Int(4_294_967_300)], ty),
            ci(
                op,
                Some("quotient"),
                vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
                ty,
            ),
            ci(
                &format!("add_{ty}"),
                Some("sink"),
                vec![CIROperand::Var("c".into()), CIROperand::Var("d".into())],
                ty,
            ),
            ci(&ret_op, None, vec![CIROperand::Var("quotient".into())], ty),
        ];
        let bytes = compile(&ctx(name, &[], ty), &cir).expect("spilled wide division lowering");
        let result = run_binary(&bytes, &[]).expect("spilled wide division execution");
        assert_eq!(result.return_value, 1, "{name}");
        assert_eq!(result.return_value_high, 0, "{name}");
    }
}

#[test]
fn compares_two_spilled_wide_pairs_under_mixed_width_pressure() {
    let cir = vec![
        ci("const_u64", Some("v1"), vec![CIROperand::Int(4_294_967_297)], "u64"),
        ci("const_u64", Some("v2"), vec![CIROperand::Int(8_589_934_592)], "u64"),
        ci("const_u64", Some("v3"), vec![CIROperand::Int(4_294_967_299)], "u64"),
        ci("const_u64", Some("v4"), vec![CIROperand::Int(4_294_967_300)], "u64"),
        ci("const_u64", Some("v5"), vec![CIROperand::Int(4_294_967_301)], "u64"),
        ci(
            "cmp_lt_u64",
            Some("answer"),
            vec![CIROperand::Var("v1".into()), CIROperand::Var("v2".into())],
            "bool",
        ),
        ci(
            "add_u64",
            Some("sum34"),
            vec![CIROperand::Var("v3".into()), CIROperand::Var("v4".into())],
            "u64",
        ),
        ci(
            "add_u64",
            Some("sink"),
            vec![CIROperand::Var("sum34".into()), CIROperand::Var("v5".into())],
            "u64",
        ),
        ci(
            "ret_bool",
            None,
            vec![CIROperand::Var("answer".into())],
            "bool",
        ),
    ];
    assert_eq!(compile_and_run(&cir), 1);
}

// ── The entry stub (#23054) ─────────────────────────────────────────────────

/// The stub only supplies a stack when nothing else did: reset leaves `sp` at
/// 0, but a loader with its own memory map sets `sp` before jumping to 0.
#[test]
fn the_entry_stub_keeps_a_loaders_stack_pointer() {
    let image = compile_module(&[], None).expect("an empty module links");
    let mut empty = riscv_simulator::RiscVSimulator::new(64);
    empty.load_program(&image);
    assert!(empty.run_loaded_with_limit(8).halted, "no functions: a bare halt");

    let cir = [ci("ret_void", None, vec![], "void")];
    let functions = [ModuleFunction {
        context: FunctionContext {
            name: "main",
            params: &[],
            return_type: "void",
        },
        cir: &cir,
    }];
    let image = compile_module(&functions, Some("main")).expect("module linking");
    for (before, after) in [(0_u32, 0x1_0000_u32), (0x4000, 0x4000)] {
        let mut simulator = riscv_simulator::RiscVSimulator::new(65536);
        simulator.load_program(&image);
        simulator.regs.write(2, before);
        assert!(simulator.run_loaded_with_limit(16).halted);
        assert_eq!(simulator.regs.read(2), after, "sp on entry: {before:#x}");
    }
}

/// The stub ends in `jal x0, 0`, so an `ecall` that returns (Linux user-mode
/// rules) spins there instead of falling into `main` and running it again.
#[test]
fn the_entry_stub_ends_in_a_self_loop() {
    let cir = [ci("ret_void", None, vec![], "void")];
    let functions = [ModuleFunction {
        context: FunctionContext {
            name: "main",
            params: &[],
            return_type: "void",
        },
        cir: &cir,
    }];
    let image = compile_module(&functions, Some("main")).expect("module linking");
    let words: Vec<u32> = image[..riscv_backend::ENTRY_STUB_BYTES]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|word| u32::from_le_bytes(*word))
        .collect();
    assert_eq!(
        words,
        [
            0x0001_1463, // bne  sp, x0, +8
            0x0001_0137, // lui  sp, 0x10
            0x0100_00EF, // jal  ra, +16   (main at 0x18)
            0x0000_0893, // addi a7, x0, 0
            0x0000_0073, // ecall
            0x0000_006F, // jal  x0, 0     (self-loop, last)
        ]
    );

    // Step over the halting `ecall` as Linux would, by resuming after it.
    let mut simulator = riscv_simulator::RiscVSimulator::new(65536);
    simulator.load_program(&image);
    assert!(simulator.run_loaded_with_limit(16).halted);
    simulator.halted = false;
    simulator.pc += 4;
    let after = simulator.run_loaded_with_limit(16);
    assert!(!after.halted);
    assert_eq!(after.pc as usize, riscv_backend::ENTRY_STUB_BYTES - 4);
}

// ---------------------------------------------------------------------------
// Values across control flow (#23340)
//
// CIR is not SSA.  Each test below was a wrong result, a non-halt or a refusal
// while the lowering remembered a variable's register in text order.
// ---------------------------------------------------------------------------

fn var(name: &str) -> CIROperand {
    CIROperand::Var(name.into())
}

fn int(dest: &str, value: i64) -> CIRInstr {
    ci("const_i64", Some(dest), vec![CIROperand::Int(value)], "i64")
}

fn mov(dest: &str, source: &str) -> CIRInstr {
    ci("mov_i64", Some(dest), vec![var(source)], "i64")
}

fn label(name: &str) -> CIRInstr {
    ci("label", None, vec![var(name)], "void")
}

fn skip_unless(condition: &str, target: &str) -> CIRInstr {
    ci("jmp_if_false", None, vec![var(condition), var(target)], "void")
}

fn ret(name: &str) -> CIRInstr {
    ci("ret_i64", None, vec![var(name)], "i64")
}

/// Run `main` alone as a linked module, as a flat image runs.
fn run_main(cir: &[CIRInstr]) -> riscv_backend::RunResult {
    let functions = [ModuleFunction { context: ctx("main", &[], "i64"), cir }];
    let binary = compile_module(&functions, Some("main")).expect("module linking");
    run_binary(&binary, &[]).expect("simulator execution")
}

/// `acc = first && second`, the shape Nib lowers `&&` to: `acc` is assigned
/// once before the branch and once inside it.
#[test]
fn a_variable_reassigned_on_one_arm_is_read_after_the_join() {
    for (first, second, want) in [(1, 0, 0), (1, 1, 1), (0, 1, 0)] {
        let cir = vec![
            int("a", first),
            mov("acc", "a"),
            skip_unless("acc", "join"),
            int("b", second),
            mov("acc", "b"),
            label("join"),
            ret("acc"),
        ];
        assert_eq!(run_main(&cir).return_value, want, "{first} && {second}");
    }
}

/// Both arms of an `if`/`else` assign `r`; only the arm that ran may be seen.
#[test]
fn an_if_else_assignment_reads_the_arm_that_ran() {
    for (condition, want) in [(1, 7), (0, 2)] {
        let cir = vec![
            int("c", condition),
            int("r", 0),
            skip_unless("c", "else"),
            int("x", 7),
            mov("r", "x"),
            ci("jmp", None, vec![var("end")], "void"),
            label("else"),
            int("y", 2),
            mov("r", "y"),
            label("end"),
            ret("r"),
        ];
        assert_eq!(run_main(&cir).return_value, want, "condition {condition}");
    }
}

/// `for i in 0..10 { total = total + i }`, with `i` and `total` reassigned on
/// every turn and more live values than there are temporary registers.
#[test]
fn a_loop_reassigns_its_counter_and_accumulator() {
    let mut cir = vec![
        int("zero", 0),
        int("one", 1),
        int("limit", 10),
        mov("i", "zero"),
        mov("total", "zero"),
    ];
    // Values defined before the loop and read after it.
    for k in 0..8 {
        cir.push(int(&format!("keep{k}"), k));
    }
    cir.extend([
        label("top"),
        ci("cmp_lt_i64", Some("more"), vec![var("i"), var("limit")], "i64"),
        skip_unless("more", "done"),
        ci("add_i64", Some("total"), vec![var("total"), var("i")], "i64"),
        ci("add_i64", Some("i"), vec![var("i"), var("one")], "i64"),
        ci("jmp", None, vec![var("top")], "void"),
        label("done"),
    ]);
    for k in 0..8 {
        let name = format!("keep{k}");
        cir.push(ci("add_i64", Some("total"), vec![var("total"), var(&name)], "i64"));
    }
    cir.push(ret("total"));
    assert_eq!(run_main(&cir).return_value, 45 + 28);
}

/// `x = x + x` must read the old `x` for both words: the carry is computed
/// from the left operand after the low word of the result is written.
#[test]
fn a_destination_that_is_also_an_operand_is_not_overwritten_early() {
    let cir = vec![
        int("x", 0xFFFF_FFFF),
        ci("add_i64", Some("x"), vec![var("x"), var("x")], "i64"),
        ret("x"),
    ];
    let run = run_main(&cir);
    assert_eq!((run.return_value as u32, run.return_value_high), (0xFFFF_FFFE, 1));
}

/// A frame past the 12-bit load/store offset, and a conditional branch over
/// more than the 4 KiB a `beq` reaches.
#[test]
fn a_large_frame_and_a_far_conditional_branch_work() {
    let mut cir = vec![int("c", 0), int("sum", 0), int("one", 1), skip_unless("c", "far")];
    for k in 0..400 {
        cir.push(int(&format!("skipped{k}"), k));
    }
    cir.push(label("far"));
    for k in 0..400 {
        let name = format!("v{k}");
        cir.push(int(&name, 1));
        cir.push(ci("add_i64", Some("sum"), vec![var("sum"), var(&name)], "i64"));
    }
    cir.push(ret("sum"));
    assert_eq!(run_main(&cir).return_value, 400);
}

/// Nib emits `_n = call f` for a statement call of a void function.
#[test]
fn a_void_call_with_an_unread_destination_is_accepted() {
    let helper = vec![ci("ret_void", None, vec![], "void")];
    let main = vec![
        ci("call", Some("unused"), vec![var("helper")], "void"),
        int("r", 3),
        ret("r"),
    ];
    let functions = [
        ModuleFunction { context: ctx("helper", &[], "void"), cir: &helper },
        ModuleFunction { context: ctx("main", &[], "i64"), cir: &main },
    ];
    let binary = compile_module(&functions, Some("main")).expect("module linking");
    assert_eq!(run_binary(&binary, &[]).unwrap().return_value, 3);
}

/// NIB00 N11: a void `main` reads as 0, whatever it last computed.
#[test]
fn returning_void_leaves_zero_in_the_result_register() {
    // `print_i64` leaves its argument in `a0`.
    let cir = vec![
        int("x", 9),
        ci("call_builtin", None, vec![var("print_i64"), var("x")], "void"),
        ci("ret_void", None, vec![], "void"),
    ];
    let run = run_main(&cir);
    assert_eq!((run.output, run.return_value), (vec![9], 0));
}

/// NIB00 N4: a shift count of the width or more gives 0.  RV32 itself shifts
/// by the count modulo 32, so 33 would act as 1.
#[test]
fn a_narrow_shift_by_32_or_more_is_zero() {
    for op in ["shl", "shr"] {
        for ty in ["u4", "u8"] {
            for (count, shifted) in [(1, true), (8, false), (32, false), (33, false)] {
                let cir = vec![
                    int("x", 6),
                    int("n", count),
                    ci(&format!("{op}_{ty}"), Some("r"), vec![var("x"), var("n")], ty),
                    ret("r"),
                ];
                let want = match (shifted, op) {
                    (false, _) => 0,
                    (true, "shl") => 12,
                    (true, _) => 3,
                };
                assert_eq!(run_main(&cir).return_value, want, "{op}_{ty} by {count}");
            }
        }
    }
}

/// A frame that would reach into the image stops the program with the
/// memory-bounds status instead of overwriting it.
#[test]
fn a_frame_that_would_overwrite_the_image_exits_with_the_memory_status() {
    // The runner sizes the machine to the image plus a 64 KiB stack reserve,
    // and the linker refuses frames bigger than the reserve outright, so the
    // runtime guard fires when image and frame together overflow the fixed
    // 64 KiB map.  Measured: 30 KiB of data plus 1000 live `i64` slots link
    // to a 64,076-byte image (under 64 KiB, so no bigger machine) whose frame
    // still reaches past the stack top.  (60 KiB of data plus 800 variables
    // used to suffice before the bigger-machine rule; the bigger image it
    // compiles to now earns a bigger machine, so the scenario moved, not the
    // guard.)
    let mut cir = vec![
        int("size", 30_000),
        ci("alloc_bytes", Some("buffer"), vec![var("size")], "i64"),
    ];
    for k in 0..1000 {
        cir.push(int(&format!("v{k}"), k));
    }
    cir.push(ret("v999"));
    let run = run_main(&cir);
    assert_eq!(run.exit_code, Some(2), "{run:?}");

    // The same function without the data fits, and computes its result.
    cir[0] = int("size", 16);
    let run = run_main(&cir);
    assert_eq!((run.exit_code, run.return_value), (None, 999));
}

// An image bigger than the 64 KiB simulated memory gets a bigger machine
// (its own pages plus stack reserve) instead of losing its tail to silent
// truncation and tripping the stack guard: 1200 chained `add_u8` lower to a
// ~200 KiB image that must still compute `(1 + 1200) mod 256` (#23340).
#[test]
fn an_image_bigger_than_memory_gets_a_bigger_machine() {
    let mut cir = vec![int("acc", 1)];
    for k in 0..1200 {
        let c = format!("c{k}");
        let a = format!("a{k}");
        cir.push(int(&c, 1));
        cir.push(ci("add_u8", Some(&a), vec![var("acc"), var(&c)], "u8"));
        cir.push(mov("acc", &a));
    }
    cir.push(ret("acc"));
    let functions = [ModuleFunction { context: ctx("main", &[], "i64"), cir: &cir }];
    let binary = compile_module(&functions, Some("main")).expect("module linking");
    assert!(binary.len() > 64 * 1024, "test must overflow the old map");
    let run = run_binary(&binary, &[]).expect("simulator execution");
    assert_eq!((run.exit_code, run.return_value), (None, 177));
}

/// The heap grows up and the stack grows down.  A runtime-sized buffer that
/// would reach into the frames exits with the memory status, as does a call
/// whose frame would reach into the heap.
#[test]
fn the_heap_and_the_stack_cannot_overlap() {
    // Frame for 1000 variables: about 8 KiB below the 64 KiB stack top.
    let big_frame = || (0..1000).map(|k| int(&format!("v{k}"), k));
    // Allocate a computed (so: heap) buffer that ends at `end`, in a module
    // whose `main` is `[buffer] + rest`, and run it.
    let run_with_heap_up_to = |end: i64, rest: &[CIRInstr], helper: &[CIRInstr]| {
        let link = |size: i64| {
            let mut main = vec![
                int("half", size / 2),
                ci("add_i64", Some("size"), vec![var("half"), var("half")], "i64"),
                ci("alloc_bytes", Some("buffer"), vec![var("size")], "i64"),
            ];
            main.extend_from_slice(rest);
            let functions = [
                ModuleFunction { context: ctx("helper", &[], "i64"), cir: helper },
                ModuleFunction { context: ctx("main", &[], "i64"), cir: &main },
            ];
            compile_module(&functions, Some("main")).expect("module linking")
        };
        // The heap starts where the image ends.
        let image = link(end).len() as i64;
        run_binary(&link(end - image), &[]).expect("simulator execution")
    };
    let trivial = [int("r", 1), ret("r")];

    let mut own_frame: Vec<CIRInstr> = big_frame().collect();
    own_frame.push(ret("v999"));
    let fits = run_with_heap_up_to(40_000, &own_frame, &trivial);
    assert_eq!((fits.exit_code, fits.return_value), (None, 999));
    let into_own_frame = run_with_heap_up_to(62_000, &own_frame, &trivial);
    assert_eq!(into_own_frame.exit_code, Some(2), "the buffer reaches the frame");

    // Below `main`'s small frame, but not below the callee's large one.
    let call = [ci("call", Some("r"), vec![var("helper")], "i64"), ret("r")];
    let into_callee_frame = run_with_heap_up_to(62_000, &call, &own_frame);
    assert_eq!(into_callee_frame.exit_code, Some(2), "the frame reaches the buffer");
}
