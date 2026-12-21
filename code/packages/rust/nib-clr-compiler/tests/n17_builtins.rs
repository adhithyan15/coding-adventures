//! NIB00 N17 (14a) on the CLR route.
//!
//! Before the built-ins were inlined, `lo(x)` compiled to a call of `_fn_lo`
//! and produced a CIL method with an empty body.  Now `lo`, `widen` and
//! `digit` are inlined (the artifact has only the program's own methods), and
//! `hi`, which needs a shift the compiler IR lacks, is a clean refusal at the
//! `ir-compile` stage.

use compiler_ir::{IrOp, IrOperand};
use nib_clr_compiler::compile_source;

#[test]
fn lo_widen_digit_compile_to_inline_code() {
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
        // No method named after a built-in, empty or otherwise.
        for method in &result.cil_artifact.methods {
            assert!(
                !["lo", "hi", "widen", "digit"]
                    .iter()
                    .any(|n| method.name.contains(n)),
                "{src}: stray method {}",
                method.name
            );
            assert!(
                !method.body.is_empty(),
                "{src}: empty method {}",
                method.name
            );
        }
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
