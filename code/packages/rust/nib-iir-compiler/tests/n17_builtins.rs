//! NIB00 N17 (14a): the conversion built-ins `lo`, `hi`, `widen`, `digit`
//! lower to the existing IIR ops `and`, `shr`, `mov` and `const`, with no
//! backend change.  Whether each backend handles them is the conformance
//! ledger's question: `hi` does not compile on LLVM (#21477), and the JIT
//! does not run them as compiled code (#21482).
//!
//! The tests check four things:
//!
//! 1. **Shape**: each built-in is a handful of ops, never a `call`.
//! 2. **Values**: every input of the parameter type, run on the VM
//!    interpreter.  The oracle is the arithmetic definition from N17
//!    (`x mod 16`, `x div 16`, identity), which never looks at the lowering.
//!    The native, JIT and managed columns run in the `lang-aot` conformance
//!    harness; `jit-core`'s generic CIR JIT declines `and`/`shr` for every Nib
//!    program, so it is not a canary here.
//! 3. **Backends**: the wasm, JVM, CLR and BEAM validators accept the IIR.
//! 4. **Frontend rules** reach the caller of `compile_source` with their ids:
//!    E07, E08, E01, E02, E11, E12, E09, E24, E18 and E28.

use interpreter_ir::module::IIRModule;
use nib_iir_compiler::{compile_source, CompileError};
use vm_core::{core::VMCore, value::Value};

/// One function per built-in plus a `main`, so each can be called by name.
const PROBES: &str = "\
fn flo(x: u8) -> u4 { return lo(x); }
fn fhi(x: u8) -> u4 { return hi(x); }
fn fwiden(x: u4) -> u8 { return widen(x); }
fn fdigit(x: bcd) -> u4 { return digit(x); }
fn main() -> u8 { return 0; }";

fn probes() -> IIRModule {
    compile_source(PROBES, "n17").expect("the built-ins compile")
}

fn ops_of(m: &IIRModule, f: &str) -> Vec<String> {
    m.functions
        .iter()
        .find(|func| func.name == f)
        .unwrap_or_else(|| panic!("no function {f}"))
        .instructions
        .iter()
        .map(|i| i.op.clone())
        .collect()
}

#[test]
fn a_builtin_is_lowered_in_place_and_never_a_call() {
    let m = probes();
    for f in ["flo", "fhi", "fwiden", "fdigit"] {
        let ops = ops_of(&m, f);
        assert!(!ops.iter().any(|o| o == "call"), "{f}: {ops:?}");
        assert!(!ops.iter().any(|o| o == "call_builtin"), "{f}: {ops:?}");
    }
    // The module has exactly the five declared functions: no helper.
    assert_eq!(m.functions.len(), 5);
}

#[test]
fn each_builtin_uses_the_documented_ops() {
    let m = probes();
    let has = |f: &str, op: &str| ops_of(&m, f).iter().any(|o| o == op);
    assert!(has("flo", "and") && !has("flo", "shr"));
    assert!(has("fhi", "shr") && !has("fhi", "and"));
    assert!(has("fwiden", "mov") && !has("fwiden", "and") && !has("fwiden", "shr"));
    assert!(has("fdigit", "mov") && !has("fdigit", "and") && !has("fdigit", "shr"));
}

#[test]
fn lo_masks_with_the_u4_hint_and_hi_shifts_with_the_u8_hint() {
    let m = probes();
    let f = |name: &str| m.functions.iter().find(|x| x.name == name).unwrap();
    let and = f("flo")
        .instructions
        .iter()
        .find(|i| i.op == "and")
        .unwrap();
    assert_eq!(and.type_hint, "u4");
    let shr = f("fhi")
        .instructions
        .iter()
        .find(|i| i.op == "shr")
        .unwrap();
    assert_eq!(shr.type_hint, "u8");
}

fn run_all(execute: &mut dyn FnMut(&str, i64) -> Option<i64>) {
    for x in 0..=255i64 {
        assert_eq!(execute("flo", x), Some(x % 16), "lo({x})");
        assert_eq!(execute("fhi", x), Some(x / 16), "hi({x})");
    }
    for x in 0..=15i64 {
        assert_eq!(execute("fwiden", x), Some(x), "widen({x})");
    }
    for x in 0..=9i64 {
        assert_eq!(execute("fdigit", x), Some(x), "digit({x})");
    }
}

#[test]
fn every_input_on_the_vm_interpreter() {
    let mut m = probes();
    let mut vm = VMCore::new();
    run_all(&mut |f, x| {
        vm.execute(&mut m, f, &[Value::Int(x)])
            .unwrap()
            .and_then(|v| v.as_i64())
    });
}

fn run_main(src: &str) -> i64 {
    let mut m = compile_source(src, "n17").expect("must compile");
    VMCore::new()
        .execute(&mut m, "main", &[])
        .unwrap()
        .and_then(|v| v.as_i64())
        .expect("an integer")
}

#[test]
fn literal_arguments_and_nesting_take_the_parameter_type() {
    // Boundary literals straight from the N17 table.
    assert_eq!(run_main("fn main() -> u8 { return widen(lo(0xFF)); }"), 15);
    assert_eq!(run_main("fn main() -> u8 { return widen(hi(0xF0)); }"), 15);
    assert_eq!(run_main("fn main() -> u8 { return widen(lo(0xAB)); }"), 11);
    assert_eq!(run_main("fn main() -> u8 { return widen(hi(0xAB)); }"), 10);
    assert_eq!(run_main("fn main() -> u8 { return widen(lo(16)); }"), 0);
    assert_eq!(run_main("fn main() -> u8 { return widen(15); }"), 15);
    assert_eq!(run_main("fn main() -> u8 { return widen(digit(9)); }"), 9);
    // A literal-only argument expression wraps at u8 first (N1): 200 + 100 = 44.
    assert_eq!(
        run_main("fn main() -> u8 { return widen(hi(200 + 100)); }"),
        2
    );
    // Nested built-ins and built-ins beside operators.
    assert_eq!(
        run_main("fn main() -> u8 { return widen(lo(widen(hi(0xAB)))); }"),
        10
    );
    assert_eq!(
        run_main("fn main() -> u8 { return widen(hi(0xAB)) + widen(lo(0xAB)); }"),
        21
    );
    assert_eq!(
        run_main("fn main() -> u8 { let x: u8 = 0xAB; return (widen(lo(x)) & 3) + 1; }"),
        4
    );
    // The argument's side effects happen once, before the conversion.
    assert_eq!(
        run_main(
            "static n: u8 = 0; fn bump() -> u8 { n = n + 1; return n + 0xF0; } \
             fn main() -> u8 { return widen(lo(bump())) + widen(hi(bump())); }"
        ),
        16
    );
}

#[test]
fn an_unchecked_wrong_arity_is_a_compile_error_not_a_panic() {
    use coding_adventures_nib_parser::parse_nib;
    // `compile_typed` is the backstop for a tree that skipped the checker.
    for call in ["lo()", "hi(1, 2)", "widen()", "digit(1, 2)"] {
        let src = format!("fn main() -> u8 {{ let a: u8 = {call}; return a; }}");
        let ast = parse_nib(&src).expect("parses");
        let typed = nib_type_checker::TypedAst {
            root: ast,
            types: Default::default(),
        };
        let err = nib_iir_compiler::compile_typed(typed, "n17").unwrap_err();
        assert!(
            matches!(err, CompileError::Unsupported(ref m) if m.contains("exactly 1 argument")),
            "{call}: {err:?}"
        );
    }
}

#[test]
fn every_backend_validator_accepts_the_builtins() {
    let m = probes();
    for (name, errs) in [
        ("wasm", iir_to_wasm::validate::validate_for_wasm(&m)),
        ("jvm", iir_to_jvm_class_file::validate::validate_for_jvm(&m)),
        (
            "clr",
            iir_to_cil_bytecode::validate::validate_iir_for_clr(&m),
        ),
        ("beam", iir_to_beam::validate::validate_for_beam(&m)),
    ] {
        assert!(errs.is_empty(), "[{name}] {errs:?}");
    }
}

// ---- the frontend's refusals reach compile_source's caller ------------------

fn refusal(src: &str) -> String {
    match compile_source(src, "n17").expect_err("must be refused") {
        CompileError::Type(msgs) => msgs.first().cloned().expect("a message"),
        CompileError::Parse(m) => m,
        other => panic!("unexpected {other:?}"),
    }
}

fn assert_id(src: &str, id: &str) {
    let msg = refusal(src);
    assert!(msg.starts_with(&format!("nib.{id}")), "{src}: {msg}");
}

#[test]
fn misuse_is_refused_with_the_documented_ids() {
    let b = |s: &str| format!("fn main() -> u8 {{ {s} }}");
    assert_id(&b("let a: u4 = lo(); return 0;"), "E07-arity");
    assert_id(
        &b("let x: u4 = 1; let a: u4 = lo(x); return 0;"),
        "E08-arg-type",
    );
    assert_id(&b("let a: u4 = lo(300); return 0;"), "E01-literal-range");
    assert_id(&b("let a: u8 = lo(1); return 0;"), "E02-type-mismatch");
    assert_id(
        "fn lo() { } fn main() -> u8 { return 0; }",
        "E11-duplicate-global",
    );
    assert_id(&b("let hi: u8 = 1; return 0;"), "E12-duplicate-local");
    assert_id(&b("return widen;"), "E09-unknown-name");
    assert_id(
        "const K: u4 = lo(0xAB); fn main() -> u8 { return 0; }",
        "E24-nonconst-init",
    );
    assert_id(
        &b("for i: u4 in 0..lo(1) { } return 0;"),
        "E18-for-bound-nonconst",
    );
}

#[test]
fn mixed_precedence_is_refused_and_parenthesised_mixes_compile() {
    let b = |e: &str| {
        format!("fn main() -> u8 {{ let a: u8 = 1; let b: u8 = 2; let c: u8 = 3; return {e}; }}")
    };
    assert_id(&b("a + b & c"), "E28-mixed-precedence");
    assert_id(&b("a << 1 + b"), "E28-mixed-precedence");
    assert_eq!(run_main(&b("(a + b) & c")), 3);
    assert_eq!(run_main(&b("a + (b & c)")), 3);
    assert_eq!(run_main(&b("a & b | c")), 3);
    // Parentheses change nothing in the lowering: the same value as the
    // unparenthesised same-level chain.
    assert_eq!(run_main(&b("((a + b)) - c")), 0);
}
