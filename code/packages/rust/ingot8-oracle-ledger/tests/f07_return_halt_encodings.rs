//! # F7 — three encodings of "return", two of "halt"
//!
//! **Spec text pinned** (ING07 section 3.4, F7): "The encoder's `RET` constant is `0x07`, which
//! both oracles decode as `RTC` (return if carry **set**); the assembler's `RET` is `0x03`, i.e.
//! `RFC` (return if carry clear), correct only because the generator emits `MVI A,0; ADD C`
//! first, which clears carry; the oracles' own unconditional `RET` is `0x3F`. `HLT` is `0x76` in
//! the encoder and `0xFF` in the assembler; both halt in both oracles."  Tracked as #21761.
//!
//! **Fixed by I8-06a for `RET`:** the encoder and assembler now both use `0x3F`; the tests that
//! pin what the oracles do with `0x07` (RTC) and `0x03` (RFC) are unchanged.  `HLT` still has
//! two spellings, which is correct (F9: `HLT` owns two bytes).
//!
//! **Bytes and state.**  The return probes share one program, with the byte under test at
//! `0x0014`:
//!
//! ```text
//! 0000  7E 10 00   CAL 0x0010        (saves 0x0003, depth 1)
//! 0003  FF         HLT               (where a taken return lands)
//! 0010  3E FF      MVI A,0xFF
//! 0012  C4 xx      ADI xx            xx = 01 sets carry (A=0x00), xx = 00 leaves it clear (A=0xFF)
//! 0014  <byte>     the return under test
//! 0015  FF         HLT               (where a fall-through lands)
//! ```
//!
//! After four steps the return was taken exactly when `PC == 3` and the depth is 0.
//!
//! **What each oracle does.**  They agree on every row; each test runs on both.

use ingot8_oracle_ledger::{boot, for_each_oracle, probe, step_n, Intel8008Error, Oracle};
use intel_8008_assembler::assemble;

/// Run the shared program with `byte` as the return under test; was the return taken?
fn return_taken(o: &mut dyn Oracle, byte: u8, carry_set: bool) -> bool {
    boot(o, &[0x7E, 0x10, 0x00, 0xFF]);
    o.load_program(&[0x3E, 0xFF, 0xC4, u8::from(carry_set), byte, 0xFF], 0x10)
        .unwrap();
    step_n(o, 4);
    assert_eq!(o.flags().carry, carry_set, "{}: setup", o.label());
    let taken = o.pc() == 3;
    if taken {
        assert_eq!(o.stack_depth(), 0, "{}: taken return pops", o.label());
    } else {
        // Not taken: execution fell through to the HLT at 0x15 and the frame is still there.
        assert_eq!(
            o.pc(),
            0x15,
            "{}: fall-through lands after the return byte",
            o.label()
        );
        assert_eq!(o.stack_depth(), 1, "{}: nothing popped", o.label());
    }
    taken
}

/// FIXED (I8-06a, #21761): the encoder, the assembler and both oracles agree that `RET` is
/// `0x3F`.  `HLT` still differs (`0x76` encoder, `0xFF` assembler); both halt on both oracles.
#[test]
fn fixed_f07_encoder_assembler_and_oracles_agree_ret_is_0x3f() {
    assert_eq!(intel8008_encoder::RET, 0x3F);
    assert_eq!(assemble("RET").unwrap(), vec![0x3F]);
    for_each_oracle(|o| {
        assert_eq!(
            probe(o, &[intel8008_encoder::RET, 0, 0]).unwrap().mnemonic,
            "RET"
        );
        assert_eq!(probe(o, &assemble("RET").unwrap()).unwrap().mnemonic, "RET");
        // Unconditional: taken in both carry states, with no carry-clearing idiom needed.
        for carry in [true, false] {
            assert!(
                return_taken(o, intel8008_encoder::RET, carry),
                "{}",
                o.label()
            );
            assert!(
                return_taken(o, assemble("RET").unwrap()[0], carry),
                "{}",
                o.label()
            );
        }
    });
    assert_eq!(intel8008_encoder::HLT, 0x76);
    assert_eq!(assemble("HLT").unwrap(), vec![0xFF]);
    // The conditional mnemonics keep their real encodings, and RET is no longer RFC or RTC.
    assert_eq!(assemble("RTC").unwrap(), vec![0x07]);
    assert_eq!(assemble("RFC").unwrap(), vec![0x03]);
}

/// OBSERVED: the byte the encoder *used to* call `RET` (0x07) is `RTC` on both oracles: it returns only
/// when carry is **set**.  With carry clear it falls through.
#[test]
fn observed_f07_encoder_ret_0x07_is_rtc_return_if_carry_set() {
    for_each_oracle(|o| {
        assert_eq!(probe(o, &[0x07, 0, 0]).unwrap().mnemonic, "RTC");
        assert!(
            return_taken(o, 0x07, true),
            "{}: carry set returns",
            o.label()
        );
        assert!(
            !return_taken(o, 0x07, false),
            "{}: carry clear falls through",
            o.label()
        );
    });
}

/// OBSERVED: the byte the assembler *used to* call `RET` (0x03) is `RFC` on both oracles: it returns only
/// when carry is **clear** (so it works only after a carry-clearing instruction).
#[test]
fn observed_f07_assembler_ret_0x03_is_rfc_return_if_carry_clear() {
    for_each_oracle(|o| {
        assert_eq!(probe(o, &[0x03, 0, 0]).unwrap().mnemonic, "RFC");
        assert!(
            return_taken(o, 0x03, false),
            "{}: carry clear returns",
            o.label()
        );
        assert!(
            !return_taken(o, 0x03, true),
            "{}: carry set falls through",
            o.label()
        );
    });
}

/// OBSERVED: the oracles' own unconditional `RET` is `0x3F`: it returns in both carry states.
#[test]
fn observed_f07_oracle_unconditional_ret_is_0x3f() {
    for_each_oracle(|o| {
        assert_eq!(probe(o, &[0x3F, 0, 0]).unwrap().mnemonic, "RET");
        assert!(return_taken(o, 0x3F, true), "{}", o.label());
        assert!(return_taken(o, 0x3F, false), "{}", o.label());
    });
}

/// OBSERVED: both `0x76` (the encoder's `HLT`, also `MOV M,M`) and `0xFF` (the assembler's `HLT`)
/// halt on both oracles; a further step is `Err(Halted)`.  The halt changes nothing else: before
/// and after differ only in `halted` and the program-counter word (`stack[0]`), which has moved
/// past the one-byte instruction.
#[test]
fn observed_f07_both_hlt_bytes_halt_both_oracles() {
    for_each_oracle(|o| {
        for byte in [0x76u8, 0xFF] {
            boot(o, &[byte, 0, 0]);
            let before = o.snapshot();
            let trace = o.step().unwrap();
            assert_eq!(trace.mnemonic, "HLT", "{}: {byte:#04X}", o.label());
            assert!(o.halted(), "{}: {byte:#04X}", o.label());
            let after = o.snapshot();
            assert!(after.halted, "{}: {byte:#04X}", o.label());
            assert_eq!(after.stack[0], 1, "{}: PC moved past the HLT", o.label());
            let mut expected = before;
            expected.halted = true;
            expected.stack[0] = 1;
            assert_eq!(
                after,
                expected,
                "{}: {byte:#04X} changed more than halt and PC",
                o.label()
            );
            assert_eq!(
                o.step().unwrap_err(),
                Intel8008Error::Halted,
                "{}",
                o.label()
            );
        }
    });
}

/// OBSERVED: the clause "correct only because the generator emits `MVI A,0; ADD C` first, which
/// clears carry".  Here carry is first *set* (`MVI A,0xFF; ADI 1`), then the generator idiom
/// `MVI A,0; ADD C` clears it (C is 0), and RFC (`0x03`, the assembler's old `RET`) returns.
#[test]
fn observed_f07_generator_idiom_clears_carry_so_assembler_ret_returns() {
    for_each_oracle(|o| {
        boot(o, &[0x7E, 0x10, 0x00, 0xFF]);
        // MVI A,0xFF ; ADI 1 ; MVI A,0 ; ADD C ; RFC(0x03)
        o.load_program(
            &[0x3E, 0xFF, 0xC4, 0x01, 0x3E, 0x00, 0x81, 0x03, 0xFF],
            0x10,
        )
        .unwrap();
        step_n(o, 3);
        assert!(o.flags().carry, "{}: ADI 1 on 0xFF sets carry", o.label());
        step_n(o, 2);
        assert!(
            !o.flags().carry,
            "{}: ADD C with A = C = 0 clears carry",
            o.label()
        );
        step_n(o, 1);
        assert_eq!(o.pc(), 3, "{}: RFC returns after the idiom", o.label());
        assert_eq!(o.stack_depth(), 0, "{}", o.label());
    });
}
