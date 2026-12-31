//! Case families. Each builder returns [`Case`]s whose programs every engine
//! can execute; the oracle outcome is always computed live by `vm-core`.

use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;

use crate::Case;

/// `main() -> u64 { a = <a>; r = <op> a : <ty>; ret r }`.
///
/// Single-operand form for ops like `i64_neg_ovf`.
fn unop(op: &str, ty: &str, a: i64) -> IIRModule {
    let instrs = vec![
        IIRInstr::new("const", Some("a".into()), vec![Operand::Int(a)], "i64"),
        IIRInstr::new(op, Some("r".into()), vec![Operand::Var("a".into())], ty),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "u64"),
    ];
    let mut module = IIRModule::new("matrix-case", "iir-engine-matrix");
    module.add_or_replace(IIRFunction::new("main", vec![], "u64", instrs));
    module.entry_point = Some("main".into());
    module
}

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

/// The wide-shift family v1.
///
/// `shl`/`shr` over `u16`/`u32` at width-relative boundaries: zero, one
/// below the width, the width, past it, the 63/64 i64-clamp edge, and a
/// negative amount. Results stay under 2^31: the riscv driver observes
/// the `i32` return register, so anything wider would read wrapped
/// there. Every case pins width-masking and amount handling per engine.
pub fn shifts_wide() -> Vec<Case> {
    let mut cases = Vec::new();
    for (op, ty, top) in [
        ("shl", "u16", 1i64),
        ("shr", "u16", 1i64),
        ("shl", "u16", 171i64),
        ("shr", "u16", 171i64),
        ("shl", "u32", 1i64),
        ("shr", "u32", 1i64),
        ("shl", "u32", 0x00FF00FFi64),
        ("shr", "u32", 0x00FF00FFi64),
    ] {
        for amount in [0i64, 1, 7, 8, 15, 16, 31, 32, -1] {
            // Wide results that would not fit the riscv `i32` channel
            // are not cases: the matrix cannot observe what a driver
            // cannot carry. Negative amounts stay: every engine folds
            // or clamps them small.
            if amount >= 0 {
                let exact = if op == "shl" {
                    (top as u64).checked_shl(amount as u32)
                } else {
                    (top as u64).checked_shr(amount as u32)
                };
                if exact.is_some_and(|v| v >= (1 << 31)) {
                    continue;
                }
            }
            cases.push(Case {
                name: format!("{op}_{ty}_{top}_{amount}"),
                module: binop(op, ty, top, amount),
            });
        }
    }
    cases
}

/// The exact-or-trap family v1 (`#24322`, `#24327`, `#24328`).
///
/// The `i64_*_ovf` ops at their extremes plus small controls. All results
/// are traps or small values, so both observation channels work. The
/// oracle (`vm-core`) traps `Trap.Overflow` on overflow; every case pins
/// what each driver does against that. (Plain `add`/`sub`/`mul` are a
/// different contract — profile-dependent in the oracle itself — and are
/// deliberately not in this family.)
pub fn int_overflow() -> Vec<Case> {
    let mut cases = Vec::new();
    for (op, a, b) in [
        ("i64_add_ovf", i64::MAX, 1i64),
        ("i64_add_ovf", i64::MIN, -1),
        ("i64_add_ovf", 3, 4),
        ("i64_sub_ovf", i64::MIN, 1),
        ("i64_sub_ovf", i64::MAX, -1),
        ("i64_sub_ovf", 5, 3),
        ("i64_mul_ovf", i64::MIN, -1),
        ("i64_mul_ovf", 1i64 << 32, 1i64 << 31),
        ("i64_mul_ovf", 6, 7),
    ] {
        cases.push(Case {
            name: format!("{op}_{a}_{b}"),
            module: binop(op, "i64", a, b),
        });
    }
    cases.push(Case {
        name: "i64_neg_ovf_MIN".to_string(),
        module: unop("i64_neg_ovf", "i64", i64::MIN),
    });
    // The non-trapping control is 0, not 5: the exit-code channel carries
    // bytes, so a negative control result (-5 -> 251) would read as a
    // divergence that is really the channel. 0 proves the compute path.
    cases.push(Case {
        name: "i64_neg_ovf_0".to_string(),
        module: unop("i64_neg_ovf", "i64", 0),
    });
    cases
}
