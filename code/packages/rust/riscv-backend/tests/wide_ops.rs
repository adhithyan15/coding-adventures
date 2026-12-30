//! Wide-op and saturating-sequence regression tests (#23340): the Nib
//! saturating-add lowering (wide add, compare, conditional clamp) must clamp
//! through both the single-function and the linked-module paths.
use jit_core::backend::FunctionContext;
use jit_core::cir::{CIRInstr, CIROperand};
use riscv_backend::{compile, run_binary};

fn ctx<'a>(name: &'a str, params: &'a [(String, String)], ret_ty: &'a str) -> FunctionContext<'a> {
    FunctionContext { name, params, return_type: ret_ty }
}

fn ci(op: &str, dest: Option<&str>, srcs: Vec<CIROperand>, ty: &str) -> CIRInstr {
    CIRInstr::new(op, dest, srcs, ty)
}

fn run(cir: &[CIRInstr]) -> i32 {
    let binary = compile(&ctx("main", &[], "i32"), cir).expect("lowering");
    let run = run_binary(&binary, &[]).expect("simulator execution");
    assert!(run.halted);
    run.return_value
}

fn run_module(cir: &[CIRInstr]) -> i32 {
    use riscv_backend::ModuleFunction;
    let mf = ModuleFunction {
        context: ctx("main", &[], "u8"),
        cir,
    };
    let binary =
        riscv_backend::compile_module(std::slice::from_ref(&mf), Some("main")).expect("module");
    let run = run_binary(&binary, &[]).expect("simulator execution");
    assert!(run.halted);
    run.return_value
}

#[test]
fn bisect_wide_add() {
    let cir = vec![
        ci("const_i64", Some("a"), vec![CIROperand::Int(200)], "i64"),
        ci("const_i64", Some("b"), vec![CIROperand::Int(100)], "i64"),
        ci("add_i64", Some("s"), vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())], "i64"),
        ci("ret_i64", None, vec![CIROperand::Var("s".into())], "i64"),
    ];
    assert_eq!(run(&cir), 300);
}

#[test]
fn bisect_sat_sequence() {
    // 200 +? 100 with max 255: the nib-iir-compiler shape (wide add, compare,
    // conditional clamp, label).
    let cir = vec![
        ci("const_i64", Some("a"), vec![CIROperand::Int(200)], "i64"),
        ci("const_i64", Some("b"), vec![CIROperand::Int(100)], "i64"),
        ci("add_i64", Some("sum"), vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())], "i64"),
        ci("const_i64", Some("maxc"), vec![CIROperand::Int(255)], "i64"),
        ci("cmp_gt_i64", Some("over"), vec![CIROperand::Var("sum".into()), CIROperand::Var("maxc".into())], "i64"),
        ci("mov_i64", Some("dest"), vec![CIROperand::Var("sum".into())], "i64"),
        ci("jmp_if_false", None, vec![CIROperand::Var("over".into()), CIROperand::Var("skip".into())], "void"),
        ci("mov_i64", Some("dest"), vec![CIROperand::Var("maxc".into())], "i64"),
        ci("label", None, vec![CIROperand::Var("skip".into())], "void"),
        ci("ret_i64", None, vec![CIROperand::Var("dest".into())], "i64"),
    ];
    assert_eq!(run(&cir), 255, "saturating clamp must win");
}

#[test]
fn bisect_sat_sequence_module() {
    let cir = vec![
        ci("const_i64", Some("_n0"), vec![CIROperand::Int(200)], "i64"),
        ci("const_i64", Some("_n1"), vec![CIROperand::Int(100)], "i64"),
        ci("add_i64", Some("_n2"), vec![CIROperand::Var("_n0".into()), CIROperand::Var("_n1".into())], "i64"),
        ci("const_i64", Some("_n3"), vec![CIROperand::Int(255)], "i64"),
        ci("cmp_gt_i64", Some("_n4"), vec![CIROperand::Var("_n2".into()), CIROperand::Var("_n3".into())], "i64"),
        ci("mov_i64", Some("_n5"), vec![CIROperand::Var("_n2".into())], "i64"),
        ci("jmp_if_false", None, vec![CIROperand::Var("_n4".into()), CIROperand::Var("_L0".into())], "void"),
        ci("mov_i64", Some("_n5"), vec![CIROperand::Var("_n3".into())], "i64"),
        ci("label", None, vec![CIROperand::Var("_L0".into())], "void"),
        ci("ret_i64", None, vec![CIROperand::Var("_n5".into())], "i64"),
    ];
    assert_eq!(run_module(&cir), 255, "module path must clamp too");
}

#[test]
fn bisect_cmp_gt_wide() {
    let cir = vec![
        ci("const_i64", Some("a"), vec![CIROperand::Int(300)], "i64"),
        ci("const_i64", Some("b"), vec![CIROperand::Int(255)], "i64"),
        ci("cmp_gt_i64", Some("c"), vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())], "i64"),
        ci("ret_i64", None, vec![CIROperand::Var("c".into())], "i64"),
    ];
    assert_eq!(run(&cir), 1, "300 > 255 must be true");
}

