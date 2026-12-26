//! A function with no value still has to write `{x,0}` before `return`.
//!
//! The caller moves `{x,0}` into a register and counts it as a GC root. Real
//! `erl` loads code that leaves it unwritten; `beam_validator` rejects it
//! (`uninitialized_reg`).

use iir_to_beam::{lower_iir_to_beam, IIRBeamConfig};
use interpreter_ir::{IIRFunction, IIRInstr, IIRModule};

const MOVE: u8 = 64;
const RETURN: u8 = 19;

#[test]
fn ret_void_returns_nil() {
    let body = vec![IIRInstr::new("ret_void", None, vec![], "void")];
    let module = IIRModule {
        name: "m".into(),
        functions: vec![IIRFunction::new("f", vec![], "void", body)],
        entry_point: None,
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let beam = lower_iir_to_beam(&module, &IIRBeamConfig::new("m")).expect("lower");
    let ret = beam.instructions.iter().position(|i| i.opcode == RETURN).expect("return");
    let before = &beam.instructions[ret - 1];
    assert_eq!(before.opcode, MOVE);
    // `{move, {atom, 0}, {x, 0}}`: atom index 0 is `[]`.
    let operands: Vec<u64> = before.operands.iter().map(|o| o.value).collect();
    assert_eq!(operands, [0, 0]);
}
