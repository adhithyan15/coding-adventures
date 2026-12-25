//! The **native profile**: what `aarch64-backend` output needs, checked
//! against the Arm Architecture Reference Manual (ARM ARM, DDI 0487).
//!
//! Every word here comes from the production `aarch64-encoder` or is written
//! out from the ARM ARM encoding diagram, never from this crate's own
//! teaching encoder: a simulator that shares an encoder's idea of an
//! instruction cannot find that the idea is wrong (LANG109 NJ21).

use aarch64_encoder::{Assembler, Reg};
use aarch64_simulator::{
    encoding as teaching, AArch64Error, AArch64Simulator, HostCalls, HostControl,
};

const STACK: u64 = 0xF000;

fn words(ws: &[u32]) -> Vec<u8> {
    ws.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn asm(f: impl FnOnce(&mut Assembler)) -> Vec<u8> {
    let mut a = Assembler::new();
    f(&mut a);
    a.finish().unwrap()
}

/// Load `code` at 0 with SP at [`STACK`], then run `n` instructions.
fn run(code: &[u8], setup: impl FnOnce(&mut AArch64Simulator), n: usize) -> AArch64Simulator {
    let mut cpu = AArch64Simulator::native();
    cpu.load_checked(code).unwrap();
    cpu.set_stack_pointer(STACK);
    setup(&mut cpu);
    for k in 0..n {
        cpu.step_checked()
            .unwrap_or_else(|e| panic!("step {k}: {e}"));
    }
    cpu
}

fn first_error(word: u32) -> AArch64Error {
    let mut cpu = AArch64Simulator::native();
    cpu.load_checked(&words(&[word])).unwrap();
    cpu.set_stack_pointer(STACK);
    cpu.step_checked().expect_err("must fail closed")
}

fn x(cpu: &AArch64Simulator, r: usize) -> u64 {
    cpu.read_register(r).unwrap()
}

fn le64(cpu: &AArch64Simulator, at: u64) -> u64 {
    u64::from_le_bytes(std::array::from_fn(|i| {
        cpu.read_byte(at + i as u64).unwrap()
    }))
}

fn put64(cpu: &mut AArch64Simulator, at: u64, v: u64) {
    for (i, b) in v.to_le_bytes().into_iter().enumerate() {
        cpu.write_byte(at + i as u64, b).unwrap();
    }
}

// ── Endianness ──────────────────────────────────────────────────────────────

/// ARM ARM "Instruction endianness": A64 instructions are little-endian.
/// `0xD2800540` (`movz x0, #42`) is the bytes `40 05 80 D2`.
#[test]
fn instruction_fetch_is_little_endian() {
    let cpu = run(&[0x40, 0x05, 0x80, 0xD2], |_| {}, 1);
    assert_eq!(x(&cpu, 0), 42);
}

/// ARM ARM "Data endianness" with SCTLR_ELx.EE = 0 (Linux, macOS): the least
/// significant byte is at the lowest address.
#[test]
fn data_accesses_are_little_endian() {
    let code = asm(|a| {
        a.str_(Reg::X1, Reg::X0, 0).unwrap();
        a.ldrb(Reg::X2, Reg::X0, 0).unwrap();
    });
    let cpu = run(
        &code,
        |c| {
            c.write_register(0, 0x8000).unwrap();
            c.write_register(1, 0x0102_0304_0506_0708).unwrap();
        },
        2,
    );
    assert_eq!(cpu.read_byte(0x8000), Ok(0x08));
    assert_eq!(cpu.read_byte(0x8007), Ok(0x01));
    assert_eq!(x(&cpu, 2), 0x08);
}

// ── ADD / SUB (immediate): register 31 ──────────────────────────────────────

/// ARM ARM "ADD (immediate)" / "SUB (immediate)": the operands are
/// `<Xd|SP>, <Xn|SP>`, so register 31 is SP, not XZR.
#[test]
fn add_and_sub_immediate_use_sp_as_base_and_destination() {
    let code = asm(|a| {
        a.sub_imm(Reg::Sp, Reg::Sp, 64).unwrap();
        a.add_imm(Reg::X0, Reg::Sp, 8).unwrap();
        a.add_imm(Reg::Sp, Reg::X0, 24).unwrap();
    });
    let cpu = run(&code, |_| {}, 3);
    assert_eq!(x(&cpu, 0), STACK - 64 + 8);
    assert_eq!(cpu.stack_pointer(), STACK - 64 + 8 + 24);
}

/// ARM ARM "SUBS (immediate)": `Rd = 31` is XZR (the `CMP` alias) while
/// `Rn = 31` is still SP.
#[test]
fn flag_setting_immediate_discards_into_xzr_but_reads_sp() {
    // subs xzr, sp, #0xF, lsl #12  (= cmp sp, #0xF000)
    let cpu = run(&words(&[0xF140_3FFF]), |_| {}, 1);
    assert_eq!(cpu.stack_pointer(), STACK, "SUBS never writes SP");
    assert_eq!(cpu.nzcv(), 0b0110, "Z and C: SP equals the immediate");
}

/// The 32-bit form reads WSP and zero-extends into SP.
#[test]
fn word_sized_sp_arithmetic_zero_extends() {
    // add wsp, wsp, #16
    let cpu = run(
        &words(&[0x1100_43FF]),
        |c| c.set_stack_pointer(0xFFFF_FFFF_0000_0100),
        1,
    );
    assert_eq!(cpu.stack_pointer(), 0x110);
}

/// The same rule in the Spec 07v teaching profile (the simulator
/// `apple-m1-simulator` delegates to): register 31 is SP there too.
#[test]
fn teaching_profile_add_immediate_also_uses_sp() {
    let mut cpu = AArch64Simulator::new();
    cpu.load_checked(&teaching::program(&[
        teaching::add_sub_immediate(1, 1, 0, 32, 0, 31, 31),
        teaching::add_sub_immediate(1, 0, 0, 8, 0, 31, 3),
    ]))
    .unwrap();
    cpu.set_stack_pointer(STACK);
    cpu.step_checked().unwrap();
    cpu.step_checked().unwrap();
    assert_eq!(cpu.stack_pointer(), STACK - 32);
    assert_eq!(x(&cpu, 3), STACK - 24);
}

/// ARM ARM "ORR (immediate)": `<Xd|SP>`; "ANDS (immediate)": `<Xd>` (XZR).
#[test]
fn logical_immediate_destination_31_is_sp_unless_flags_are_set() {
    // orr sp, x0, #0xff00 ; ands xzr, x0, #0xff00
    let cpu = run(
        &words(&[0xB278_1C1F, 0xF278_1C1F]),
        |c| c.write_register(0, 0x1000).unwrap(),
        2,
    );
    assert_eq!(cpu.stack_pointer(), 0xFF00);
    assert_eq!(x(&cpu, 31), 0);
}

// ── STP / LDP (64-bit) ──────────────────────────────────────────────────────

/// ARM ARM "STP": signed offset, pre-index and post-index; `imm7` is scaled by
/// 8; `Rn = 31` is SP; only pre/post-index write the base back.
#[test]
fn store_pair_addressing_modes() {
    let set = |c: &mut AArch64Simulator| {
        c.write_register(0, 0xAAAA).unwrap();
        c.write_register(1, 0xBBBB).unwrap();
    };
    // stp x0, x1, [sp, #-32]!  (pre-index)
    let cpu = run(
        &asm(|a| a.stp_pre(Reg::X0, Reg::X1, Reg::Sp, -32).unwrap()),
        set,
        1,
    );
    assert_eq!(cpu.stack_pointer(), STACK - 32);
    assert_eq!(
        (le64(&cpu, STACK - 32), le64(&cpu, STACK - 24)),
        (0xAAAA, 0xBBBB)
    );
    // stp x0, x1, [sp, #16]  (signed offset)
    let cpu = run(&words(&[0xA901_07E0]), set, 1);
    assert_eq!(cpu.stack_pointer(), STACK);
    assert_eq!(
        (le64(&cpu, STACK + 16), le64(&cpu, STACK + 24)),
        (0xAAAA, 0xBBBB)
    );
    // stp x0, x1, [sp], #-16  (post-index)
    let cpu = run(&words(&[0xA8BF_07E0]), set, 1);
    assert_eq!(cpu.stack_pointer(), STACK - 16);
    assert_eq!((le64(&cpu, STACK), le64(&cpu, STACK + 8)), (0xAAAA, 0xBBBB));
}

/// ARM ARM "LDP": the three modes mirror STP.
#[test]
fn load_pair_addressing_modes() {
    let set = |c: &mut AArch64Simulator| {
        put64(c, STACK - 16, 1);
        put64(c, STACK - 8, 2);
        put64(c, STACK, 3);
        put64(c, STACK + 8, 4);
        put64(c, STACK + 16, 5);
        put64(c, STACK + 24, 6);
    };
    // ldp x0, x1, [sp], #32  (post-index)
    let cpu = run(
        &asm(|a| a.ldp_post(Reg::X0, Reg::X1, Reg::Sp, 32).unwrap()),
        set,
        1,
    );
    assert_eq!(
        (x(&cpu, 0), x(&cpu, 1), cpu.stack_pointer()),
        (3, 4, STACK + 32)
    );
    // ldp x0, x1, [sp, #16]  (signed offset)
    let cpu = run(&words(&[0xA941_07E0]), set, 1);
    assert_eq!((x(&cpu, 0), x(&cpu, 1), cpu.stack_pointer()), (5, 6, STACK));
    // ldp x0, x1, [sp, #-16]!  (pre-index)
    let cpu = run(&words(&[0xA9FF_07E0]), set, 1);
    assert_eq!(
        (x(&cpu, 0), x(&cpu, 1), cpu.stack_pointer()),
        (1, 2, STACK - 16)
    );
}

/// ARM ARM "LDP"/"STP", CONSTRAINED UNPREDICTABLE: `LDP` with `Rt == Rt2`,
/// and writeback when the base is also transferred. Refused, not guessed.
#[test]
fn unpredictable_pair_forms_are_refused() {
    for word in [
        0xA940_03E0, // ldp x0, x0, [sp]
        0xA8C1_0400, // ldp x0, x1, [x0], #16
        0xA9BF_0400, // stp x0, x1, [x0, #-16]!
    ] {
        assert!(
            matches!(first_error(word), AArch64Error::UnknownInstruction { .. }),
            "{word:08X}"
        );
    }
}

/// ARM ARM "SP alignment checking" (SCTLR_EL1.SA0, set by Linux and macOS):
/// a memory access whose base is an unaligned SP faults.
#[test]
fn a_misaligned_stack_pointer_faults_on_access() {
    for code in [
        asm(|a| a.str_(Reg::X0, Reg::Sp, 8).unwrap()),
        words(&[0xA901_07E0]),
    ] {
        let mut cpu = AArch64Simulator::native();
        cpu.load_checked(&code).unwrap();
        cpu.set_stack_pointer(STACK + 8);
        assert!(matches!(
            cpu.step_checked(),
            Err(AArch64Error::MisalignedData { .. })
        ));
    }
}

// ── ADR / ADRP ──────────────────────────────────────────────────────────────

/// ARM ARM "ADR": `Xd = PC + SignExtend(immhi:immlo)`. "ADRP":
/// `Xd = (PC & !0xFFF) + SignExtend(immhi:immlo:Zeros(12))`.
#[test]
fn adr_and_adrp_are_pc_relative() {
    let cpu = run(
        &words(&[
            0xD503_201F, // nop
            0x7000_0040, // adr  x0, pc+11   (immlo=3, immhi=2)
            0xB000_0001, // adrp x1, +1 page
            0x10FF_FFE2, // adr  x2, pc-4
        ]),
        |_| {},
        4,
    );
    assert_eq!(x(&cpu, 0), 4 + 11);
    assert_eq!(x(&cpu, 1), 0x1000);
    assert_eq!(x(&cpu, 2), 12 - 4);
}

// ── Multiply high ───────────────────────────────────────────────────────────

/// ARM ARM "SMULH" (`op31 = 010`) and "UMULH" (`op31 = 110`), both with
/// `Ra = 11111`.
#[test]
fn multiply_high_uses_the_architectural_encodings() {
    let mut code = asm(|a| a.smulh(Reg::X0, Reg::X1, Reg::X2));
    code.extend(words(&[0x9BC2_7C23])); // umulh x3, x1, x2
    let cpu = run(
        &code,
        |c| {
            c.write_register(1, u64::MAX).unwrap();
            c.write_register(2, 2).unwrap();
        },
        2,
    );
    assert_eq!(x(&cpu, 0), u64::MAX, "-1 * 2 has all-ones high half");
    assert_eq!(x(&cpu, 3), 1, "(2^64-1) * 2 has high half 1");
}

// ── Fail closed (NJ20) ──────────────────────────────────────────────────────

/// ARM ARM "UDF": bits 31:16 are zero. It is permanently undefined, so it is a
/// typed stop, never a successful halt.
#[test]
fn udf_is_a_typed_stop_including_the_all_zero_word() {
    for imm in [0_u16, 0x7EA9, 0xDEAD] {
        assert_eq!(
            first_error(u32::from(imm)),
            AArch64Error::PermanentlyUndefined { imm, pc: 0 }
        );
    }
}

/// Words the profile does not model. Each is a real instruction (or a teaching
/// encoding that is not one); none may execute or be skipped.
#[test]
fn unmodelled_instructions_fail_closed() {
    for word in [
        0xD400_0001,                // svc #0 (no system calls in generated code, NJ30)
        0xD503_3BBF,                // dmb ish
        0x1E60_2800,                // fadd d0, d0, d0
        0xFD40_03E0,                // ldr d0, [sp]
        0x9B22_0C20,                // smaddl x0, w1, w2, x3
        0x8B20_63E0,                // add x0, sp, x0 (extended register)
        0xA901_07E0 & !0x8000_0000, // stp w0, w1 (32-bit pair)
    ] {
        assert!(
            matches!(first_error(word), AArch64Error::UnknownInstruction { .. }),
            "{word:08X}"
        );
    }
}

// ── Host calls ──────────────────────────────────────────────────────────────

/// Records each call; doubles X0 for `DOUBLE`, stops at `EXIT`.
struct Host {
    calls: Vec<u64>,
}
const DOUBLE: u64 = 0xFF00;
const EXIT: u64 = 0xFF10;

impl HostCalls for Host {
    fn is_stub(&self, address: u64) -> bool {
        address == DOUBLE || address == EXIT
    }
    fn call(&mut self, address: u64, cpu: &mut AArch64Simulator) -> Result<HostControl, String> {
        self.calls.push(address);
        if address == EXIT {
            return Ok(HostControl::Stop);
        }
        let v = cpu.read_register(0).map_err(|e| e.to_string())?;
        if v == 0 {
            return Err("zero".into());
        }
        cpu.write_register(0, v * 2).map_err(|e| e.to_string())?;
        Ok(HostControl::Return)
    }
}

/// ARM ARM "BL"/"BLR": both set X30 to the next instruction, which is where a
/// stub returns to.
#[test]
fn bl_and_blr_to_registered_stubs_call_the_host() {
    // bl DOUBLE ; blr x9 ; mov x30 <- x10 ; ret
    let code = asm(|a| {
        a.bl_external("double");
        a.blr(Reg::X9);
        a.mvn(Reg::Lr, Reg::X10);
        a.ret();
    });
    let mut code = code;
    code[..4].copy_from_slice(&(0x9400_0000_u32 | (DOUBLE as u32 / 4)).to_le_bytes());
    let mut cpu = AArch64Simulator::native();
    cpu.load_checked(&code).unwrap();
    cpu.write_register(0, 5).unwrap();
    cpu.write_register(9, DOUBLE).unwrap();
    cpu.write_register(10, !EXIT).unwrap();
    let mut host = Host { calls: vec![] };
    let run = cpu.run_hosted(20, &mut host).unwrap();
    assert_eq!(x(&cpu, 0), 20);
    assert_eq!(host.calls, [DOUBLE, DOUBLE, EXIT]);
    assert_eq!(run.stopped_at, EXIT);
}

#[test]
fn hosted_runs_fail_closed() {
    let call_double = words(&[0x9400_0000 | (DOUBLE as u32 / 4)]);
    let mut cpu = AArch64Simulator::native();
    cpu.load_checked(&call_double).unwrap();
    let mut host = Host { calls: vec![] };
    // The host refuses: typed, not ignored.
    assert_eq!(
        cpu.run_hosted(10, &mut host),
        Err(AArch64Error::HostCallFailed {
            address: DOUBLE,
            reason: "zero".into()
        })
    );
    // A branch to an address that is neither code nor a stub.
    cpu.load_checked(&words(&[0x9400_0000 | 0x100])).unwrap();
    assert_eq!(
        cpu.run_hosted(10, &mut host),
        Err(AArch64Error::FetchOutsideProgram { pc: 0x400 })
    );
    // Every run has a step limit (NJ20).
    cpu.load_checked(&words(&[0x1400_0000])).unwrap(); // b .
    assert_eq!(
        cpu.run_hosted(10, &mut host),
        Err(AArch64Error::StepLimitExceeded { max_steps: 10 })
    );
}

// ── Byte reversal ───────────────────────────────────────────────────────────

/// ARM ARM "REV", "REV16", "REV32": in the 64-bit class, `opc = 10` is REV32
/// and `opc = 11` is REV; in the 32-bit class `opc = 10` is REV. The words are
/// as `llvm-mc` assembles them.
#[test]
fn byte_reversals_use_the_architectural_opcodes() {
    const IN: u64 = 0x0102_0304_0506_0708;
    for (word, rn, rd, want, what) in [
        (
            0xDAC0_0A1E_u32,
            16,
            30,
            0x0403_0201_0807_0605_u64,
            "rev32 x30, x16",
        ),
        (0xDAC0_0DB3, 13, 19, 0x0807_0605_0403_0201, "rev x19, x13"),
        (0xDAC0_0420, 1, 0, 0x0201_0403_0605_0807, "rev16 x0, x1"),
        (0x5AC0_0820, 1, 0, 0x0807_0605, "rev w0, w1"),
    ] {
        let cpu = run(&words(&[word]), |c| c.write_register(rn, IN).unwrap(), 1);
        assert_eq!(x(&cpu, rd), want, "{what}");
    }
}

/// There is no 32-bit `opc = 11`, and `Rm`/`opcode2` other than zero belong to
/// instructions this profile does not model.
#[test]
fn unallocated_one_source_words_fail_closed() {
    for word in [
        0x5AC0_0C20, // sf=0, opc=000011
        0xDAC1_0020, // pacia x0, x1
        0xDAC0_1420, // cls x0, x1
    ] {
        assert!(
            matches!(first_error(word), AArch64Error::UnknownInstruction { .. }),
            "{word:08X}"
        );
    }
}
