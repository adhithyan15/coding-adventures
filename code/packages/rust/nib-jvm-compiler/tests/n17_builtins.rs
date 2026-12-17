//! NIB00 N17 (14a) on the JVM route.
//!
//! `lo`, `widen` and `digit` are inlined (no `call` to a function that does
//! not exist, so no unresolved callable label); `hi` needs a shift the
//! compiler IR lacks and is a clean refusal at the `ir-compile` stage.

use compiler_ir::{IrOp, IrOperand};
use nib_jvm_compiler::compile_source;

#[test]
fn lo_widen_digit_compile_without_a_call() {
    for src in [
        "fn main() { let x: u8 = 171; let a: u4 = lo(x); }",
        "fn main() { let x: u4 = 7; let a: u8 = widen(x); }",
        "fn main() { let x: bcd = 7; let a: u4 = digit(x); }",
        "fn main() { let d: bcd = 9; let a: u4 = lo(widen(digit(d))); }",
    ] {
        let result = compile_source(src).unwrap_or_else(|e| panic!("{src}: {e}"));
        assert!(
            !result.raw_ir.instructions.iter().any(|i| i.opcode == IrOp::Call
                    && matches!(&i.operands[..], [IrOperand::Label(l)] if ["lo", "hi", "widen", "digit"].iter().any(|n| l == &format!("_fn_{n}")))),
            "{src}"
        );
        assert!(!result.class_bytes.is_empty());
    }
}

#[test]
fn lo_masks_with_and() {
    let result = compile_source("fn main() { let x: u8 = 171; let a: u4 = lo(x); }").unwrap();
    assert!(result
        .raw_ir
        .instructions
        .iter()
        .any(|i| i.opcode == IrOp::And));
}

#[test]
fn hi_is_refused_cleanly_at_ir_compile() {
    for src in [
        "fn main() { let x: u8 = 171; let r: u4 = hi(x); }",
        "fn main() { let r: u8 = widen(hi(240)); }",
    ] {
        let error = compile_source(src).unwrap_err();
        assert_eq!(error.stage, "ir-compile", "{src}");
        assert!(error.message.contains("`hi`"), "{}", error.message);
    }
}
