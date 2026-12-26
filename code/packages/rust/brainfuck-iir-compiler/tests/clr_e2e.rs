//! Brainfuck → CLR end-to-end test.
//!
//! ```text
//! BF source
//!   │ brainfuck-iir-compiler::compile_source
//! IIRModule (FullyTyped; `.` and `,` are the host byte ops)
//!   │ iir_to_cil_bytecode::lower_iir_to_cil   (binary, for clr-simulator)
//! CILProgramArtifact
//! ```
//!
//! The binary path lowers the tape ops but no host op, so a tape program
//! lowers and a program that does I/O is refused. Brainfuck I/O on real
//! CoreCLR goes through `lang-aot`'s textual column (its `lang_matrix` rows),
//! which rewrites the tape to the byte-memory ops first.

use brainfuck_iir_compiler::compile_source;
use iir_to_cil_bytecode::{lower_iir_to_cil, validate_iir_for_clr, IIRClrConfig};

#[test]
fn brainfuck_loop_lowers_to_cil() {
    let module = compile_source("++[-]", "clr_loop").expect("BF loop must compile to IIR");
    let errs = validate_iir_for_clr(&module);
    assert!(errs.is_empty(), "CLR validator rejected loop IIR: {errs:?}");

    let prog = lower_iir_to_cil(&module, &IIRClrConfig::new("LoopProgram"))
        .expect("lowering must succeed");
    // The body must contain `ldsfld <BF_TAPE_TOKEN>` (0x7E + 4 LE bytes of
    // 0x04000001) for the load_mem / store_mem ops.
    let main = prog.methods.iter().find(|m| m.name == "main").expect("a main method");
    let ldsfld_tape = [0x7Eu8, 0x01, 0x00, 0x00, 0x04];
    assert!(
        main.body.windows(5).any(|w| w == ldsfld_tape),
        "main body should load the BF tape; body: {:02X?}",
        main.body,
    );
}

/// An empty program pays for nothing: no tape reference.
#[test]
fn brainfuck_empty_program_emits_minimal_cil() {
    let module = compile_source("", "clr_empty").expect("empty BF must compile to IIR");
    let prog = lower_iir_to_cil(&module, &IIRClrConfig::new("EmptyProgram"))
        .expect("lowering must succeed");
    let main = prog.methods.iter().find(|m| m.name == "main").expect("a main method");
    let ldsfld_tape = [0x7Eu8, 0x01, 0x00, 0x00, 0x04];
    assert!(!main.body.windows(5).any(|w| w == ldsfld_tape), "{:02X?}", main.body);
}

#[test]
fn the_binary_cil_path_refuses_brainfuck_io() {
    for source in [".", ",", ",[.,]"] {
        let module = compile_source(source, "bin").expect("compiles");
        assert!(lower_iir_to_cil(&module, &IIRClrConfig::new("Bin")).is_err(), "{source:?}");
    }
}
