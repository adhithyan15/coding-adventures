//! NJ19 / NJ41 (LANG109 §9): every instruction form this back end emits is
//! either executed by the simulator or listed here as not yet modelled.
//!
//! The list of forms is read from the back end's source (every `asm.<name>(`
//! call), so a new one fails this test until it is classified. The unmodelled
//! list only shrinks: an entry that starts executing fails too.

use std::collections::BTreeSet;

use aarch64_encoder::{Assembler, Cond, Reg};
use aarch64_simulator::{AArch64Error, AArch64Simulator};

use Reg::{Sp, X0, X1, X2, X3};

/// Encoder methods that emit no instruction.
const NOT_INSTRUCTIONS: &[&str] = &[
    "bind",
    "create_label",
    "external_relocs",
    "finish",
    "len_words",
];

/// Floating point: the simulator has no V registers. Each stops the run with
/// `UnknownInstruction`; none is skipped.
const UNMODELLED: &[&str] = &[
    "fadd", "fcmp", "fcvtzs", "fdiv", "fmul", "frintm", "frintz", "fsqrt", "fsub", "ldr_d",
    "scvtf", "str_d",
];

/// Emit one instance of the form the back end calls `name`.
fn emit(a: &mut Assembler, name: &str) {
    let here = a.create_label();
    a.bind(here).unwrap();
    match name {
        "add" => a.add(X0, X1, X2),
        "add_imm" => a.add_imm(Sp, Sp, 16).unwrap(),
        "adds" => a.adds(X0, X1, X2),
        "adrp_placeholder" => drop(a.adrp_placeholder(X1)),
        "and_" => a.and_(X0, X1, X2),
        "asr_reg" => a.asr_reg(X0, X1, X2),
        "b" => a.b(here),
        "b_cond" => a.b_cond(Cond::Eq, here),
        "bl" => a.bl(here),
        "bl_external" => drop(a.bl_external("f")),
        "cbnz" => a.cbnz(X0, here),
        "cbz" => a.cbz(X0, here),
        "cmp" => a.cmp(X0, X1),
        "cmp_asr" => a.cmp_asr(X0, X1, 63).unwrap(),
        "cmp_imm" => a.cmp_imm(X0, 1).unwrap(),
        "cset" => a.cset(X0, Cond::Lt),
        "eor" => a.eor(X0, X1, X2),
        "fadd" => a.fadd(X0, X1, X2),
        "fcmp" => a.fcmp(X0, X1),
        "fcvtzs" => a.fcvtzs(X0, X1),
        "fdiv" => a.fdiv(X0, X1, X2),
        "fmul" => a.fmul(X0, X1, X2),
        "frintm" => a.frintm(X0, X1),
        "frintz" => a.frintz(X0, X1),
        "fsqrt" => a.fsqrt(X0, X1),
        "fsub" => a.fsub(X0, X1, X2),
        "ldp_post" => a.ldp_post(X0, X1, Sp, 16).unwrap(),
        "ldr" => a.ldr(X0, Sp, 8).unwrap(),
        "ldr_d" => a.ldr_d(X0, Sp, 8).unwrap(),
        "ldrb" => a.ldrb(X0, X1, 0).unwrap(),
        "lsl_reg" => a.lsl_reg(X0, X1, X2),
        "lsr_reg" => a.lsr_reg(X0, X1, X2),
        "mov_imm64" => a.mov_imm64(X0, 7),
        "movz" => a.movz(X0, 7, 0),
        "msub" => a.msub(X0, X1, X2, X3),
        "mul" => a.mul(X0, X1, X2),
        "mvn" => a.mvn(X0, X1),
        "neg_" => a.neg_(X0, X1),
        "negs" => a.negs(X0, X1),
        "orr" => a.orr(X0, X1, X2),
        "ret" => a.ret(),
        "scvtf" => a.scvtf(X0, X1),
        "sdiv" => a.sdiv(X0, X1, X2),
        "smulh" => a.smulh(X0, X1, X2),
        "stp_pre" => a.stp_pre(X0, X1, Sp, -16).unwrap(),
        "str_" => a.str_(X0, Sp, 8).unwrap(),
        "str_d" => a.str_d(X0, Sp, 8).unwrap(),
        "strb" => a.strb(X0, X1, 0).unwrap(),
        "sub" => a.sub(X0, X1, X2),
        "sub_imm" => a.sub_imm(Sp, Sp, 16).unwrap(),
        "subs" => a.subs(X0, X1, X2),
        "udf" => a.udf(0xDEAD),
        "udiv" => a.udiv(X0, X1, X2),
        other => panic!("new encoder form `{other}`: add it here, and to the simulator"),
    }
}

/// The names called on the assembler in the back end's source.
fn forms_used() -> BTreeSet<&'static str> {
    include_str!("../src/lib.rs")
        .split("asm.")
        .skip(1)
        .filter_map(|rest| {
            let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))?;
            // A method call or a field access; prose such as "asm." has neither.
            (end > 0).then(|| &rest[..end])
        })
        .collect()
}

#[test]
fn every_emitted_form_is_executed_or_listed_as_unmodelled() {
    let used = forms_used();
    for name in UNMODELLED {
        assert!(
            used.contains(name),
            "`{name}` is no longer emitted: remove it"
        );
    }
    for name in used {
        if NOT_INSTRUCTIONS.contains(&name) {
            continue;
        }
        let mut a = Assembler::new();
        emit(&mut a, name);
        let code = a.finish().unwrap();
        let mut cpu = AArch64Simulator::native();
        cpu.load_checked(&code).unwrap();
        cpu.set_stack_pointer(0x8000);
        cpu.write_register(1, 0x4000).unwrap();
        let result = cpu.step_checked();
        match (UNMODELLED.contains(&name), name) {
            (true, _) => assert!(
                matches!(result, Err(AArch64Error::UnknownInstruction { .. })),
                "`{name}` is listed as unmodelled but gave {result:?}"
            ),
            (false, "udf") => assert!(
                matches!(
                    result,
                    Err(AArch64Error::PermanentlyUndefined { imm: 0xDEAD, .. })
                ),
                "{result:?}"
            ),
            (false, _) => {
                result.unwrap_or_else(|e| panic!("`{name}`: {e}"));
            }
        }
    }
}
