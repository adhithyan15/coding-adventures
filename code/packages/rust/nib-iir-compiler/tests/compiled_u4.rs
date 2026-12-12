//! Finite source-to-backend canaries: interpreter fallback cannot satisfy them.
//!
//! A nibble has only sixteen values. Enumerating every pair gives a complete
//! input domain for these two pure additions, with an arithmetic oracle that
//! does not inspect the compiler's instruction selection or result mask.
use jit_core::{GenericCirJit, JITCore};
use vm_core::{core::VMCore, value::Value};

fn check_addition(operator: &str, saturating: bool) {
    let source =
        format!("fn probe(a: u4, b: u4) -> u4 {{ return a {operator} b; }} fn main() {{ }}");
    let mut module = nib_iir_compiler::compile_source(&source, "compiled_u4").unwrap();
    let mut interpreted_module = module.clone();
    let mut interpreter = VMCore::new();
    let mut vm = VMCore::new();
    let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
    assert!(
        jit.compile(&mut vm, &module, "probe").unwrap(),
        "Nib {operator} must compile; interpreter fallback is not this canary"
    );
    assert!(jit.is_compiled("probe"));

    for a in 0..16 {
        for b in 0..16 {
            let expected = if saturating {
                (a + b).min(15)
            } else {
                (a + b) % 16
            };
            let args = [Value::Int(a), Value::Int(b)];
            let interpreted = interpreter
                .execute(&mut interpreted_module, "probe", &args)
                .unwrap()
                .and_then(|v| v.as_i64());
            assert_eq!(
                interpreted,
                Some(expected),
                "interpreted {a} {operator} {b}"
            );
            // `execute` calls the cached backend directly when the entry exists.
            // The final counter also catches accidental interpreter fallback.
            let compiled = jit
                .execute(&mut vm, &mut module, "probe", &args)
                .unwrap()
                .and_then(|v| v.as_i64());
            assert_eq!(compiled, Some(expected), "compiled {a} {operator} {b}");
        }
    }
    assert_eq!(jit.cache_stats()["probe"]["exec_count"], "256");
}

#[test]
fn wrapping_add_all_nibble_pairs_run_compiled() {
    check_addition("+%", false);
}

#[test]
fn saturating_add_all_nibble_pairs_run_compiled() {
    check_addition("+?", true);
}
