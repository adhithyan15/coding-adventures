//! NIB00 N18 lowering: `io_in` / `io_out` to `SRC` plus `RDR` / `WRR` / `WMP`.
//!
//! The byte sequences are written out by hand from the MCS-4 opcode table, so
//! a change to the lowering has to be deliberate.

use intel4004_backend::{compile, compile_with_global_slots, BackendError, Intel4004Backend};
use intel4004_simulator::Intel4004Simulator;
use jit_core::backend::{Backend, FunctionContext};
use jit_core::cir::{CIRInstr, CIROperand};

fn ins(op: &str, dest: Option<&str>, srcs: Vec<CIROperand>) -> CIRInstr {
    CIRInstr::new(op, dest.map(str::to_string), srcs, "u4")
}

fn int(n: i64) -> CIROperand {
    CIROperand::Int(n)
}

fn var(n: &str) -> CIROperand {
    CIROperand::Var(n.to_string())
}

fn constant(dest: &str, n: i64) -> CIRInstr {
    ins("const_u4", Some(dest), vec![int(n)])
}

fn out(port: i64, value: &str) -> CIRInstr {
    ins("io_out", None, vec![int(port), var(value)])
}

fn read(port: i64, dest: &str) -> CIRInstr {
    ins("io_in", Some(dest), vec![int(port)])
}

fn ret_void() -> CIRInstr {
    ins("ret_void", None, vec![])
}

fn lower(cir: &[CIRInstr]) -> Result<Vec<u8>, BackendError> {
    let params: Vec<(String, String)> = Vec::new();
    let ctx = FunctionContext {
        name: "main",
        params: &params,
        return_type: "void",
    };
    compile(&ctx, cir)
}

#[test]
fn rom_write_selects_the_chip_and_writes_the_accumulator() {
    let got = lower(&[constant("a", 9), out(5, "a"), ret_void()]).unwrap();
    // LDM 9; FIM P0,0x50; SRC P0; WRR; JUN 0x005 (to itself)
    assert_eq!(got, vec![0xD9, 0x20, 0x50, 0x21, 0xE2, 0x40, 0x05]);
}

#[test]
fn ram_write_selects_bank_zero_and_the_chip() {
    let got = lower(&[constant("a", 6), out(16 + 3, "a"), ret_void()]).unwrap();
    // LDM 6; XCH r2; LDM 0; DCL; FIM P0,0xC0; SRC P0; LD r2; WMP; JUN self
    assert_eq!(
        got,
        vec![0xD6, 0xB2, 0xD0, 0xFD, 0x20, 0xC0, 0x21, 0xA2, 0xE1, 0x40, 0x09]
    );
}

#[test]
fn read_puts_the_port_in_the_accumulator() {
    let got = lower(&[read(2, "v"), ins("ret_u4", None, vec![var("v")])]).unwrap();
    // FIM P0,0x20; SRC P0; RDR; JUN self
    assert_eq!(got, vec![0x20, 0x20, 0x21, 0xEA, 0x40, 0x04]);
}

#[test]
fn an_unread_read_still_reads_and_equal_writes_are_both_emitted() {
    let got = lower(&[
        read(0, "v"),
        constant("a", 1),
        out(0, "a"),
        out(0, "a"),
        ret_void(),
    ])
    .unwrap();
    let count = |byte| got.iter().filter(|&&b| b == byte).count();
    assert_eq!(count(0xEA), 1, "{got:02X?}");
    assert_eq!(count(0xE2), 2, "{got:02X?}");
}

/// Forty steps of constant, move and write: without register reuse the sixteen
/// registers would be exhausted.
#[test]
fn dead_registers_are_reused() {
    let mut cir = Vec::new();
    for i in 0..40 {
        let (c, v) = (format!("c{i}"), format!("v{i}"));
        cir.push(constant(&c, i % 16));
        cir.push(ins("mov_u4", Some(&v), vec![var(&c)]));
        cir.push(out(0, &v));
    }
    cir.push(ret_void());
    lower(&cir).expect("register reuse keeps a long program within 14 registers");
}

/// A value held in the accumulator across a port read and a `mov` must
/// survive both.
#[test]
fn a_live_accumulator_value_survives_port_operations() {
    let cir = [
        constant("a", 11),
        constant("b", 3),
        ins("mov_u4", Some("x"), vec![var("b")]),
        constant("c", 7),
        read(0, "r"),
        out(16, "c"),
        ins("mov_u4", Some("y"), vec![var("x")]),
        out(0, "a"),
        out(0, "y"),
        out(0, "r"),
        out(0, "c"),
        ret_void(),
    ];
    let image = lower(&cir).unwrap();
    let mut sim = Intel4004Simulator::new(4096);
    sim.load_program(&image).unwrap();
    let mut written = Vec::new();
    while sim.pc != image.len() - 2 {
        let trace = sim.step().unwrap();
        if trace.mnemonic == "WRR" {
            written.push(trace.accumulator_before);
        }
    }
    assert_eq!(written, vec![11, 3, 0, 7]);
    assert_eq!(sim.ram_output[0], 7);
}

#[test]
fn the_image_is_the_same_on_every_run() {
    let cir = [
        constant("a", 1),
        constant("b", 2),
        constant("c", 3),
        out(0, "a"),
        out(0, "b"),
        out(0, "c"),
        constant("d", 4),
        constant("e", 5),
        out(0, "d"),
        out(0, "e"),
        ret_void(),
    ];
    let first = lower(&cir).unwrap();
    for _ in 0..20 {
        assert_eq!(lower(&cir).unwrap(), first);
    }
}

#[test]
fn ports_the_4004_does_not_have_are_typed_errors() {
    for cir in [
        vec![constant("a", 1), out(20, "a")],
        vec![constant("a", 1), out(-1, "a")],
        vec![read(16, "v")],
    ] {
        assert!(matches!(lower(&cir), Err(BackendError::PortOutOfRange(_))));
    }
    let no_port = [
        constant("a", 1),
        ins("io_out", None, vec![var("a"), var("a")]),
    ];
    assert!(matches!(
        lower(&no_port),
        Err(BackendError::InvalidOperand(_))
    ));
    let undefined = [out(0, "nope")];
    assert!(matches!(
        lower(&undefined),
        Err(BackendError::UndefinedVariable(_))
    ));
    assert_eq!(
        BackendError::PortOutOfRange(20).to_string(),
        "intel4004-backend: port 20 does not exist (ROM ports are 0..=15; \
         RAM output ports are 16..=19 for writes only)"
    );
}

#[test]
fn a_port_program_longer_than_the_rom_is_refused() {
    let mut cir = vec![constant("a", 1)];
    cir.extend(std::iter::repeat_with(|| out(0, "a")).take(1100));
    cir.push(ret_void());
    assert!(matches!(lower(&cir), Err(BackendError::OutOfRom(_))));
}

/// A one-operand `io_out` is `print`, not a port write: still an unsupported
/// op, alone or inside a port function.
#[test]
fn a_print_shaped_io_out_is_still_unsupported() {
    let print = ins("io_out", None, vec![var("a")]);
    for cir in [
        vec![constant("a", 1), print.clone(), ret_void()],
        vec![constant("a", 1), out(0, "a"), print.clone(), ret_void()],
    ] {
        assert!(matches!(lower(&cir), Err(BackendError::UnsupportedOp(op)) if op == "io_out"));
    }
}

/// The halt of a port function jumps to where the caller says the code sits,
/// and a place outside the ROM is refused.
#[test]
fn the_halt_loop_follows_the_origin() {
    let cir = [constant("a", 9), out(5, "a"), ret_void()];
    let params: Vec<(String, String)> = Vec::new();
    let ctx = FunctionContext {
        name: "main",
        params: &params,
        return_type: "void",
    };
    let at = |origin| compile_with_global_slots(&ctx, &cir, &Default::default(), origin);
    // The JUN is the sixth byte: at 0x100 + 5.
    assert_eq!(at(0x100).unwrap()[5..], [0x41, 0x05]);
    assert_eq!(at(4089).unwrap()[5..], [0x4F, 0xFE]);
    for origin in [4090, 4096, usize::MAX] {
        assert!(
            matches!(at(origin), Err(BackendError::OutOfRom(_))),
            "{origin}"
        );
    }
    // The trait cannot name an origin, so it declines port functions.
    assert_eq!(Intel4004Backend.compile(&cir), None);
    assert_eq!(Intel4004Backend.compile_function(&ctx, &cir), None);
}

/// Every way of binding a name again must free its old register: each loop
/// here rebinds one name far more often than there are registers.
#[test]
fn rebinding_a_name_does_not_leak_its_register() {
    let mut cir = vec![constant("one", 1), constant("x", 0)];
    for i in 0..30 {
        cir.push(constant("c", i % 16));
        cir.push(out(0, "c"));
        cir.push(ins("add_u4", Some("x"), vec![var("x"), var("one")]));
        cir.push(out(1, "x"));
        cir.push(read(1, "r"));
        cir.push(out(2, "r"));
        cir.push(ins("global_store", None, vec![var("g"), var("x")]));
        cir.push(ins("global_load", Some("y"), vec![var("g")]));
    }
    // Keep every name alive to the end, so nothing is released as dead.
    for name in ["one", "x", "c", "r", "y"] {
        cir.push(out(3, name));
    }
    cir.push(ret_void());
    let image = lower(&cir).expect("rebinding stays within the registers");

    let mut sim = Intel4004Simulator::new(4096);
    sim.load_program(&image).unwrap();
    let mut written = Vec::new();
    while sim.pc != image.len() - 2 {
        let trace = sim.step().unwrap();
        if trace.mnemonic == "WRR" {
            written.push(trace.accumulator_before);
        }
    }
    let mut want = Vec::new();
    for i in 0..30u8 {
        let x = (i + 1) % 16;
        want.extend([i % 16, x, x]);
    }
    assert_eq!(written[..written.len() - 5], want);
}
