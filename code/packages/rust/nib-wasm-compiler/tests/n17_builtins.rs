//! NIB00 N17 (14a) on the WebAssembly route, run on the WASM runtime.
//!
//! `lo` is an `AND 15`, `widen` and `digit` are copies, and `hi` (a right
//! shift, which the compiler IR lacks) is a clean refusal at the `ir-compile`
//! stage.  Expected values are the N17 definitions, worked out here.

use nib_wasm_compiler::compile_source;
use wasm_runtime::WasmRuntime;

fn run(source: &str, entry: &str) -> i64 {
    let source = format!("{source} fn main() {{ }}");
    let result = compile_source(&source).unwrap_or_else(|e| panic!("{source}: {e}"));
    WasmRuntime::new()
        .load_and_run(&result.binary, entry, &[])
        .expect("runtime should execute compiled Nib")[0]
}

#[test]
fn lo_is_the_low_nibble_on_boundary_values() {
    for (x, want) in [
        (0u32, 0i64),
        (15, 15),
        (16, 0),
        (0xAB, 11),
        (0xF0, 0),
        (255, 15),
    ] {
        let src = format!("fn f() -> u4 {{ let x: u8 = {x}; return lo(x); }}");
        assert_eq!(run(&src, "f"), want, "lo({x})");
    }
}

#[test]
fn widen_and_digit_keep_the_integer() {
    for x in [0i64, 1, 9, 15] {
        let w = format!("fn f() -> u8 {{ let x: u4 = {x}; return widen(x); }}");
        assert_eq!(run(&w, "f"), x, "widen({x})");
    }
    for d in [0i64, 1, 9] {
        let s = format!("fn f() -> u4 {{ let d: bcd = {d}; return digit(d); }}");
        assert_eq!(run(&s, "f"), d, "digit({d})");
    }
}

#[test]
fn builtins_nest() {
    assert_eq!(
        run(
            "fn f() -> u4 { let d: bcd = 9; return lo(widen(digit(d))); }",
            "f"
        ),
        9
    );
}

#[test]
fn hi_is_refused_cleanly_at_ir_compile() {
    let error = compile_source("fn main() { let x: u8 = 171; let r: u4 = hi(x); }").unwrap_err();
    assert_eq!(error.stage, "ir-compile");
    assert!(error.message.contains("`hi`"), "{}", error.message);
}
