//! Route-B Nib → IIR → AOT specialization → Intel 4004 → simulator proof.
//!
//! These tests execute the bytes emitted by the new backend. Existing
//! Ingot-4 `.hex` images are Route-A inputs and cannot prove this route.

use aot_core::{infer::infer_types, specialise::aot_specialise};
use intel4004_backend::{compile, BackendError};
use intel4004_encoder::HALT_LOOP;
use intel4004_simulator::{Intel4004Simulator, Intel4004Trace};
use jit_core::backend::FunctionContext;
use nib_iir_compiler::compile_source;

/// Compile `main` through the same typed-IR stages used by `lang-aot`.
fn compile_nib_main(source: &str) -> (Vec<u8>, Vec<jit_core::cir::CIRInstr>) {
    let module = compile_source(source, "nib_routeb_u4").expect("Nib source parses and typechecks");
    let main = module
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("the test source has main");
    let inferred = infer_types(main);
    let cir = aot_specialise(main, Some(&inferred));
    let context = FunctionContext {
        name: &main.name,
        params: &main.params,
        return_type: &main.return_type,
    };
    let bytes = compile(&context, &cir).expect("the 4004 backend lowers this source");
    (bytes, cir)
}

/// Run straight-line emitted code up to its final `JUN 0x000` return loop.
///
/// The backend is emit-only and uses a self-loop instead of HLT. Stop when
/// the real simulator reaches that final instruction, then execute the jump
/// and read the architectural accumulator at the return observation point.
fn execute_to_return(bytes: &[u8]) -> (u8, Vec<Intel4004Trace>) {
    assert!(bytes.len() >= HALT_LOOP.len());
    let return_address = bytes.len() - HALT_LOOP.len();
    assert_eq!(&bytes[return_address..], &HALT_LOOP);

    let mut simulator = Intel4004Simulator::new(4096);
    simulator
        .load_program(bytes)
        .expect("emitted image fits 4004 ROM");
    let mut traces = Vec::new();
    for _ in 0..256 {
        if simulator.pc == return_address {
            let return_trace = simulator
                .step()
                .expect("return loop is a valid instruction");
            assert_eq!(return_trace.address, return_address);
            assert_eq!(return_trace.raw, HALT_LOOP[0]);
            assert_eq!(return_trace.raw2, Some(HALT_LOOP[1]));
            assert_eq!(simulator.pc, 0, "JUN 0x000 returns to the program entry");
            return (simulator.accumulator, traces);
        }
        traces.push(
            simulator
                .step()
                .expect("compiled body has valid 4004 opcodes"),
        );
    }
    panic!("simulator did not reach the generated return loop");
}

/// Independent host-side oracle for the value semantics of one Nib `u4` add.
fn nib_u4_add_oracle(lhs: u8, rhs: u8) -> u8 {
    ((u16::from(lhs) + u16::from(rhs)) & 0x0f) as u8
}

#[test]
fn nib_u4_wrap_add_survives_prior_hardware_carry_on_real_route_b_bytes() {
    // The first sum overflows and sets the 4004 carry flag. Nib's next `+%`
    // operation must clear that flag before ADD so carry is not an extra input.
    let (bytes, cir) = compile_nib_main("fn main() -> u4 { return (15 +% 1) +% 0; }");
    assert_eq!(
        cir.iter()
            .filter(|instruction| instruction.op == "add_u4")
            .count(),
        2,
        "AOT specialization must retain both Nib u4 additions"
    );

    // Independent language oracle: ((15 + 1) mod 16 + 0) mod 16 = 0.
    let expected = nib_u4_add_oracle(nib_u4_add_oracle(15, 1), 0);
    let (observed, traces) = execute_to_return(&bytes);
    // Assert the returned architectural result first. A no-CLC mutant must
    // fail here with observed 1 versus expected 0, before trace diagnostics
    // can mask the semantic wrong result.
    assert_eq!(
        observed, expected,
        "simulator result must match Nib's mod-16 oracle; emitted bytes={bytes:?}"
    );
    // Pin the compact Route-B binary for this straight-line program. This is
    // supplementary evidence: the assertion above already executed these
    // bytes on the simulator and compared the observed result to the oracle.
    assert_eq!(
        bytes.as_slice(),
        &[
            0xdf, 0xb0, 0xd1, 0xb1, 0xa0, 0xf1, 0x81, 0xb2, 0xd0, 0xb3, 0xa2, 0xf1, 0x83, 0x40,
            0x00,
        ],
        "Route-B bytes for (15 +% 1) +% 0"
    );

    let additions: Vec<_> = traces
        .iter()
        .filter(|trace| trace.mnemonic.starts_with("ADD R"))
        .collect();
    assert_eq!(
        additions.len(),
        2,
        "the emitted program executed both ADD instructions"
    );
    assert!(
        additions[0].carry_after,
        "15 + 1 must set the hardware carry"
    );
    assert!(
        additions.iter().all(|trace| !trace.carry_before),
        "each Nib addition begins with carry cleared"
    );
}

#[test]
fn nib_u4_constant_return_is_a_successful_route_b_control() {
    let (bytes, cir) = compile_nib_main("fn main() -> u4 { return 7; }");
    // Nib's IIR materializes literals in i64 slots; this control checks that
    // the target accepts an in-range i64-shaped immediate without changing its
    // architectural nibble value.
    assert!(cir.iter().any(|instruction| instruction.op == "const_i64"));
    let (observed, _) = execute_to_return(&bytes);
    assert_eq!(observed, 7);
}

#[test]
fn nib_wide_constant_is_refused_instead_of_truncated_to_a_nibble() {
    let module = compile_source("fn main() -> u8 { return 100; }", "nib_wide_refusal")
        .expect("100 is a valid Nib u8 constant");
    let main = module
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("the test source has main");
    let inferred = infer_types(main);
    let cir = aot_specialise(main, Some(&inferred));
    let context = FunctionContext {
        name: &main.name,
        params: &main.params,
        return_type: &main.return_type,
    };
    let error = compile(&context, &cir).expect_err("the 4004 must refuse a wide immediate");
    assert_eq!(error, BackendError::ImmediateOutOfRange(100));
}
