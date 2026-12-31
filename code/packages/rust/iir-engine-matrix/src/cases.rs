//! Case families. Each builder returns [`Case`]s whose programs every engine
//! can execute; the oracle outcome is always computed live by `vm-core`.

use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;

use crate::Case;

/// `main() -> u64 { a = <a>; b = <b>; r = <op> a, b : <ty>; ret r }`.
///
/// The op is the bare mnemonic (`shl`); the width travels in the type
/// hint — the form `vm-core` dispatches on. Suffixed spellings (`shl_u8`)
/// are a CIR/folder convention and `vm-core` refuses them.
fn binop(op: &str, ty: &str, a: i64, b: i64) -> IIRModule {
    let instrs = vec![
        IIRInstr::new("const", Some("a".into()), vec![Operand::Int(a)], "i64"),
        IIRInstr::new("const", Some("b".into()), vec![Operand::Int(b)], "i64"),
        IIRInstr::new(
            op,
            Some("r".into()),
            vec![Operand::Var("a".into()), Operand::Var("b".into())],
            ty,
        ),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "u64"),
    ];
    let mut module = IIRModule::new("matrix-case", "iir-engine-matrix");
    module.add_or_replace(IIRFunction::new("main", vec![], "u64", instrs));
    module.entry_point = Some("main".into());
    module
}

/// The shift family v1 (`#24431`, `#24392`).
///
/// `shl`/`shr` over `u8` at boundary amounts: zero, one, width-1, width,
/// past the width, the 63/64 i64-clamp edge, and a negative amount. All
/// results fit in a byte so subprocess drivers can observe them as exit
/// codes. The oracle (`vm-core`) clamps amounts to `0..63` and masks —
/// every case pins that contract against each driver.
pub fn shifts() -> Vec<Case> {
    let mut cases = Vec::new();
    for op in ["shl", "shr"] {
        for amount in [0i64, 1, 7, 8, 15, 63, 64, -1] {
            for operand in [1i64, 171] {
                cases.push(Case {
                    name: format!("{op}_u8_{operand}_{amount}"),
                    module: binop(op, "u8", operand, amount),
                });
            }
        }
    }
    cases
}
