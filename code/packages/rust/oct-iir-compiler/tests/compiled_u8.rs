//! Oct is the independent byte-width control for the Nib four-bit canary.
//! All 65,536 pairs must run in the compiled cache, not interpreter fallback.
use jit_core::{GenericCirJit, JITCore};
use vm_core::{core::VMCore, value::Value};

#[test]
fn wrapping_add_all_byte_pairs_run_compiled() {
    let source = "fn probe(a: u8, b: u8) -> u8 { return a + b; } fn main() { }";
    let mut module = oct_iir_compiler::compile_source(source, "compiled_u8").unwrap();
    let mut interpreted_module = module.clone();
    let mut interpreter = VMCore::new();
    let mut vm = VMCore::new();
    let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
    assert!(jit.compile(&mut vm, &module, "probe").unwrap());
    assert!(jit.is_compiled("probe"));
    for a in 0..256 {
        for b in 0..256 {
            let expected = (a + b) % 256;
            let args = [Value::Int(a), Value::Int(b)];
            let interpreted = interpreter
                .execute(&mut interpreted_module, "probe", &args)
                .unwrap()
                .and_then(|v| v.as_i64());
            assert_eq!(interpreted, Some(expected), "interpreted {a} + {b}");
            let compiled = jit
                .execute(&mut vm, &mut module, "probe", &args)
                .unwrap()
                .and_then(|v| v.as_i64());
            assert_eq!(compiled, Some(expected), "compiled {a} + {b}");
        }
    }
    assert_eq!(jit.cache_stats()["probe"]["exec_count"], "65536");
}
