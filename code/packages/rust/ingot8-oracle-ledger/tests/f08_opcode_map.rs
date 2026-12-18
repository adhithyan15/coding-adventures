//! # F8 — the opcode map is irregular, and `MOV` has holes
//!
//! **Spec text pinned** (ING07 section 3.4, F8): "193 of 256 first bytes are defined, 63 are not
//! (`UnknownOpcode`). Group `01` is shared: `MOV r,r` has only **37** valid slots because
//! `01 DDD 001` is `IN`, `01 DDD 0x0` with `DDD <= 3` is a conditional jump or call, `0x7C` is
//! `JMP`, `0x7E` is `CAL`, `0x76` is `HLT`. So `MOV A,C` (`0x79`) is `IN 7`, `MOV A,H` (`0x7C`) is
//! `JMP`, `MOV A,M` (`0x7E`) is `CAL`. ... Both oracles agree on all 256 bytes."
//!
//! **Bytes and state.**  For each first byte `b`, the probe is `[b, 0x00, 0x00]` at address 0 on
//! a freshly reset machine.  An undefined byte must return `UnknownOpcode` **and leave the whole
//! state unchanged** (the spec's section 3.5 "Undefined byte" row).
//!
//! **What each oracle does.**  Identical on all 256 bytes; each test runs on both.

use ingot8_oracle_ledger::{boot, for_each_oracle, Intel8008Error, Oracle};

/// The 63 undefined first bytes, pinned literally: `00 DDD 100` (eight bytes) and 55 bytes of
/// group 11 (everything except `ADI ACI SUI SBI ANI XRI ORI CPI` and `HLT = 0xFF`).
const UNDEFINED: [u8; 63] = [
    0x04, 0x0C, 0x14, 0x1C, 0x24, 0x2C, 0x34, 0x3C, 0xC0, 0xC1, 0xC2, 0xC3, 0xC5, 0xC6, 0xC7, 0xC8,
    0xC9, 0xCA, 0xCB, 0xCD, 0xCE, 0xCF, 0xD0, 0xD1, 0xD2, 0xD3, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA,
    0xDB, 0xDD, 0xDE, 0xDF, 0xE0, 0xE1, 0xE2, 0xE3, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xEB, 0xED,
    0xEE, 0xEF, 0xF0, 0xF1, 0xF2, 0xF3, 0xF5, 0xF6, 0xF7, 0xF8, 0xF9, 0xFA, 0xFB, 0xFD, 0xFE,
];

/// The full mnemonic of every first byte, probed as `[byte, 0, 0]` (so operands print as zero),
/// or `None` for the 63 undefined bytes.  **Written out literally**, derived by hand from the
/// decode rules in `intel8008-simulator/src/lib.rs` (`step`), never computed from an oracle at
/// test time.  Unlike the count tests below, it catches a byte *moving between families* (a
/// swap keeps every count the same): `DCR` reporting `INR`, a conditional jump and call decode
/// swapped, `0x32` reporting `OUT 9` instead of `OUT 25`.
const MNEMONIC_OF: [Option<&str>; 256] = [
    // 00
    Some("INR B"),
    Some("DCR B"),
    Some("RLC"),
    Some("RFC"),
    // 04
    None,
    Some("RST 0"),
    Some("MVI B, 0x00"),
    Some("RTC"),
    // 08
    Some("INR C"),
    Some("DCR C"),
    Some("RRC"),
    Some("RFZ"),
    // 0C
    None,
    Some("RST 1"),
    Some("MVI C, 0x00"),
    Some("RTZ"),
    // 10
    Some("INR D"),
    Some("DCR D"),
    Some("RAL"),
    Some("RFS"),
    // 14
    None,
    Some("RST 2"),
    Some("MVI D, 0x00"),
    Some("RTS"),
    // 18
    Some("INR E"),
    Some("DCR E"),
    Some("RAR"),
    Some("RFP"),
    // 1C
    None,
    Some("RST 3"),
    Some("MVI E, 0x00"),
    Some("RTP"),
    // 20
    Some("INR H"),
    Some("DCR H"),
    Some("OUT 17"),
    Some("RFC"),
    // 24
    None,
    Some("RST 4"),
    Some("MVI H, 0x00"),
    Some("RTC"),
    // 28
    Some("INR L"),
    Some("DCR L"),
    Some("OUT 21"),
    Some("RFZ"),
    // 2C
    None,
    Some("RST 5"),
    Some("MVI L, 0x00"),
    Some("RTZ"),
    // 30
    Some("INR M"),
    Some("DCR M"),
    Some("OUT 25"),
    Some("RFS"),
    // 34
    None,
    Some("RST 6"),
    Some("MVI M, 0x00"),
    Some("RTS"),
    // 38
    Some("INR A"),
    Some("DCR A"),
    Some("OUT 29"),
    Some("RFP"),
    // 3C
    None,
    Some("RST 7"),
    Some("MVI A, 0x00"),
    Some("RET"),
    // 40
    Some("JFC 0x0000"),
    Some("IN 0"),
    Some("CFC 0x0000"),
    Some("MOV B, E"),
    // 44
    Some("JTC 0x0000"),
    Some("MOV B, L"),
    Some("CTC 0x0000"),
    Some("MOV B, A"),
    // 48
    Some("JFZ 0x0000"),
    Some("IN 1"),
    Some("CFZ 0x0000"),
    Some("MOV C, E"),
    // 4C
    Some("JTZ 0x0000"),
    Some("MOV C, L"),
    Some("CTZ 0x0000"),
    Some("MOV C, A"),
    // 50
    Some("JFS 0x0000"),
    Some("IN 2"),
    Some("CFS 0x0000"),
    Some("MOV D, E"),
    // 54
    Some("JTS 0x0000"),
    Some("MOV D, L"),
    Some("CTS 0x0000"),
    Some("MOV D, A"),
    // 58
    Some("JFP 0x0000"),
    Some("IN 3"),
    Some("CFP 0x0000"),
    Some("MOV E, E"),
    // 5C
    Some("JTP 0x0000"),
    Some("MOV E, L"),
    Some("CTP 0x0000"),
    Some("MOV E, A"),
    // 60
    Some("MOV H, B"),
    Some("IN 4"),
    Some("MOV H, D"),
    Some("MOV H, E"),
    // 64
    Some("MOV H, H"),
    Some("MOV H, L"),
    Some("MOV H, M"),
    Some("MOV H, A"),
    // 68
    Some("MOV L, B"),
    Some("IN 5"),
    Some("MOV L, D"),
    Some("MOV L, E"),
    // 6C
    Some("MOV L, H"),
    Some("MOV L, L"),
    Some("MOV L, M"),
    Some("MOV L, A"),
    // 70
    Some("MOV M, B"),
    Some("IN 6"),
    Some("MOV M, D"),
    Some("MOV M, E"),
    // 74
    Some("MOV M, H"),
    Some("MOV M, L"),
    Some("HLT"),
    Some("MOV M, A"),
    // 78
    Some("MOV A, B"),
    Some("IN 7"),
    Some("MOV A, D"),
    Some("MOV A, E"),
    // 7C
    Some("JMP 0x0000"),
    Some("MOV A, L"),
    Some("CAL 0x0000"),
    Some("MOV A, A"),
    // 80
    Some("ADD B"),
    Some("ADD C"),
    Some("ADD D"),
    Some("ADD E"),
    // 84
    Some("ADD H"),
    Some("ADD L"),
    Some("ADD M"),
    Some("ADD A"),
    // 88
    Some("ADC B"),
    Some("ADC C"),
    Some("ADC D"),
    Some("ADC E"),
    // 8C
    Some("ADC H"),
    Some("ADC L"),
    Some("ADC M"),
    Some("ADC A"),
    // 90
    Some("SUB B"),
    Some("SUB C"),
    Some("SUB D"),
    Some("SUB E"),
    // 94
    Some("SUB H"),
    Some("SUB L"),
    Some("SUB M"),
    Some("SUB A"),
    // 98
    Some("SBB B"),
    Some("SBB C"),
    Some("SBB D"),
    Some("SBB E"),
    // 9C
    Some("SBB H"),
    Some("SBB L"),
    Some("SBB M"),
    Some("SBB A"),
    // A0
    Some("ANA B"),
    Some("ANA C"),
    Some("ANA D"),
    Some("ANA E"),
    // A4
    Some("ANA H"),
    Some("ANA L"),
    Some("ANA M"),
    Some("ANA A"),
    // A8
    Some("XRA B"),
    Some("XRA C"),
    Some("XRA D"),
    Some("XRA E"),
    // AC
    Some("XRA H"),
    Some("XRA L"),
    Some("XRA M"),
    Some("XRA A"),
    // B0
    Some("ORA B"),
    Some("ORA C"),
    Some("ORA D"),
    Some("ORA E"),
    // B4
    Some("ORA H"),
    Some("ORA L"),
    Some("ORA M"),
    Some("ORA A"),
    // B8
    Some("CMP B"),
    Some("CMP C"),
    Some("CMP D"),
    Some("CMP E"),
    // BC
    Some("CMP H"),
    Some("CMP L"),
    Some("CMP M"),
    Some("CMP A"),
    // C0
    None,
    None,
    None,
    None,
    // C4
    Some("ADI 0x00"),
    None,
    None,
    None,
    // C8
    None,
    None,
    None,
    None,
    // CC
    Some("ACI 0x00"),
    None,
    None,
    None,
    // D0
    None,
    None,
    None,
    None,
    // D4
    Some("SUI 0x00"),
    None,
    None,
    None,
    // D8
    None,
    None,
    None,
    None,
    // DC
    Some("SBI 0x00"),
    None,
    None,
    None,
    // E0
    None,
    None,
    None,
    None,
    // E4
    Some("ANI 0x00"),
    None,
    None,
    None,
    // E8
    None,
    None,
    None,
    None,
    // EC
    Some("XRI 0x00"),
    None,
    None,
    None,
    // F0
    None,
    None,
    None,
    None,
    // F4
    Some("ORI 0x00"),
    None,
    None,
    None,
    // F8
    None,
    None,
    None,
    None,
    // FC
    Some("CPI 0x00"),
    None,
    None,
    Some("HLT"),
];

/// For every byte: `Some((mnemonic family, length))` or `None` when undefined.  The family is
/// the first word of the trace mnemonic.
fn sweep(o: &mut dyn Oracle) -> Vec<Option<(String, usize)>> {
    (0..=255u8)
        .map(|byte| {
            boot(o, &[byte, 0, 0]);
            let before = o.snapshot();
            let result = o.step();
            let out = match result {
                Ok(t) => Some((
                    t.mnemonic.split_whitespace().next().unwrap().to_string(),
                    t.raw.len(),
                )),
                Err(e) => {
                    assert_eq!(
                        e,
                        Intel8008Error::UnknownOpcode {
                            address: 0,
                            opcode: byte
                        },
                        "{}: {byte:#04X}",
                        o.label()
                    );
                    assert_eq!(
                        before,
                        o.snapshot(),
                        "{}: {byte:#04X} changed state",
                        o.label()
                    );
                    None
                }
            };
            out
        })
        .collect()
}

/// OBSERVED: exactly 193 defined and 63 undefined bytes, and the undefined set is the literal
/// list above, on both oracles.
#[test]
fn observed_f08_193_bytes_defined_63_undefined_on_both_oracles() {
    for_each_oracle(|o| {
        let table = sweep(o);
        let undefined: Vec<u8> = (0..=255u8)
            .filter(|b| table[*b as usize].is_none())
            .collect();
        assert_eq!(undefined, UNDEFINED.to_vec(), "{}", o.label());
        assert_eq!(256 - undefined.len(), 193, "{}", o.label());
    });
}

/// OBSERVED: instruction lengths over the defined bytes, 1 / 2 / 3 bytes.
#[test]
fn observed_f08_length_histogram_of_the_defined_bytes() {
    for_each_oracle(|o| {
        let table = sweep(o);
        let mut hist = [0usize; 4];
        for (_, len) in table.iter().flatten() {
            hist[*len] += 1;
        }
        // 16 two-byte: 8 `MVI` and 8 ALU-immediate.  18 three-byte: 8 conditional jumps,
        // 8 conditional calls, `JMP` and `CAL`.  The remaining 159 are one byte.
        assert_eq!(hist, [0, 159, 16, 18], "{}", o.label());
    });
}

/// OBSERVED: `MOV r,r` has 37 valid slots (and the count of every other family beside it;
/// counts alone cannot see a swap between families, which the full table test does).
#[test]
fn observed_f08_mov_has_37_slots_and_the_families_around_it() {
    for_each_oracle(|o| {
        let table = sweep(o);
        let count = |name: &str| {
            table
                .iter()
                .flatten()
                .filter(|(family, _)| family == name)
                .count()
        };
        assert_eq!(count("MOV"), 37, "{}", o.label());
        assert_eq!(count("IN"), 8, "{}", o.label());
        assert_eq!(count("OUT"), 4, "{}", o.label());
        assert_eq!(count("HLT"), 2, "{}: 0x76 and 0xFF", o.label());
        assert_eq!(count("JMP"), 1, "{}", o.label());
        assert_eq!(count("CAL"), 1, "{}", o.label());
        // JFC JTC JFZ JTZ JFS JTS JFP JTP, and the same eight for calls.
        let jumps = ["JFC", "JTC", "JFZ", "JTZ", "JFS", "JTS", "JFP", "JTP"];
        let calls = ["CFC", "CTC", "CFZ", "CTZ", "CFS", "CTS", "CFP", "CTP"];
        assert_eq!(
            jumps.iter().map(|n| count(n)).sum::<usize>(),
            8,
            "{}",
            o.label()
        );
        assert_eq!(
            calls.iter().map(|n| count(n)).sum::<usize>(),
            8,
            "{}",
            o.label()
        );
        // (Arithmetic behind 37: 64 slots of group 01, minus HLT, JMP, CAL, 8 IN, 8 conditional
        // jumps and 8 conditional calls.)
    });
}

/// OBSERVED: the three examples the spec names.  `MOV A,C` is `IN 7`, `MOV A,H` is `JMP`, and
/// `MOV A,M` is `CAL`; none of them moves a register.
#[test]
fn observed_f08_mov_a_c_is_in_7_mov_a_h_is_jmp_mov_a_m_is_cal() {
    for_each_oracle(|o| {
        boot(o, &[0x79, 0, 0]);
        let t = o.step().unwrap();
        assert_eq!(
            t.mnemonic,
            "IN 7",
            "{}: 0x79 (MOV A,C by the field layout)",
            o.label()
        );
        assert_eq!(t.raw.len(), 1);

        boot(o, &[0x7C, 0x34, 0x12]);
        let t = o.step().unwrap();
        assert_eq!(
            t.mnemonic,
            "JMP 0x1234",
            "{}: 0x7C (MOV A,H by the field layout)",
            o.label()
        );
        assert_eq!(o.pc(), 0x1234);
        assert_eq!(t.raw.len(), 3);

        boot(o, &[0x7E, 0x34, 0x12]);
        let t = o.step().unwrap();
        assert_eq!(
            t.mnemonic,
            "CAL 0x1234",
            "{}: 0x7E (MOV A,M by the field layout)",
            o.label()
        );
        assert_eq!(o.pc(), 0x1234);
        assert_eq!(o.stack_depth(), 1);
    });
}

/// OBSERVED: the 37 real `MOV` bytes, by name (every byte of group 01 not claimed by another
/// family).  Pinned as a byte list so a byte silently changing family shows up.
#[test]
fn observed_f08_the_37_mov_bytes_are_exactly_this_list() {
    const MOV_BYTES: [u8; 37] = [
        0x43, 0x45, 0x47, 0x4B, 0x4D, 0x4F, 0x53, 0x55, 0x57, 0x5B, 0x5D, 0x5F, 0x60, 0x62, 0x63,
        0x64, 0x65, 0x66, 0x67, 0x68, 0x6A, 0x6B, 0x6C, 0x6D, 0x6E, 0x6F, 0x70, 0x72, 0x73, 0x74,
        0x75, 0x77, 0x78, 0x7A, 0x7B, 0x7D, 0x7F,
    ];
    for_each_oracle(|o| {
        let table = sweep(o);
        let movs: Vec<u8> = (0..=255u8)
            .filter(|b| matches!(&table[*b as usize], Some((f, _)) if f == "MOV"))
            .collect();
        assert_eq!(movs, MOV_BYTES.to_vec(), "{}", o.label());
    });
}

/// OBSERVED: every one of the 256 first bytes has exactly the mnemonic in `MNEMONIC_OF` (or is
/// undefined where the table says `None`), on both oracles.
#[test]
fn observed_f08_every_byte_has_its_literal_mnemonic() {
    for_each_oracle(|o| {
        let mut bad = vec![];
        for byte in 0..=255u8 {
            boot(o, &[byte, 0, 0]);
            let got = o.step().ok().map(|t| t.mnemonic);
            if got.as_deref() != MNEMONIC_OF[byte as usize] {
                bad.push((byte, got, MNEMONIC_OF[byte as usize]));
            }
        }
        assert!(
            bad.is_empty(),
            "{}: bytes whose decode changed: {bad:?}",
            o.label()
        );
    });
}
