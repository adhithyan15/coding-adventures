//! The isa-table against the assembler (`intel-8008-assembler`) and the encoder
//! (`intel8008-encoder`), per mnemonic (ING07 9.1, slice I8-03 acceptance).
//!
//! Two directions are checked, because they fail differently:
//!
//! * **table to assembler**: for every defined row, assemble the row's own mnemonic and compare
//!   the first byte with the row's byte. This finds bytes the assembler cannot produce, or
//!   produces as something else.
//! * **assembler to table**: for every mnemonic and operand the assembler accepts, look the
//!   byte it emits up in the table and compare the mnemonic. This finds assembler inputs that
//!   silently become a different instruction (the `OUT` and `MOV` findings).
//!
//! Where they disagree the **table records the oracle-defined behaviour** and this file pins the
//! disagreement, with the ING07 finding id, so a change in either crate fails here first.

use ingot8_isa_table_check::{committed, IsaTable, Row};
use intel_8008_assembler::assemble;
use std::collections::BTreeMap;

/// The assembler source line for a row, or `None` if the row has no assembler form.
fn source_for(row: &Row) -> String {
    match row.class.as_str() {
        // "MOV A,B" -> "MOV A, B"; "MVI A" needs its immediate; "ADI" needs one too.
        "MOV" => row.mnemonic.replace(',', ", "),
        "MVI" => format!("{}, 52", row.mnemonic),
        "ALUI" => format!("{} 52", row.mnemonic),
        "JMP" | "JCC" | "CAL" | "CCC" => format!("{} 0x1234", row.mnemonic),
        _ => row.mnemonic.clone(),
    }
}

/// The first byte the assembler emits for one line; the line's whole encoding must also be
/// `expected_len` bytes (the row's `length`) when given.
fn first_byte(src: &str) -> Result<u8, String> {
    assemble(src).map(|b| b[0]).map_err(|e| e.to_string())
}

fn assembled_len(src: &str) -> usize {
    assemble(src).map(|b| b.len()).unwrap_or(0)
}

#[test]
fn table_to_assembler_agrees_except_for_the_pinned_findings() {
    let table = committed();
    let mut exact = 0;
    let mut alias: BTreeMap<u8, u8> = BTreeMap::new(); // table byte -> assembled byte, same mnemonic
    let mut differs: BTreeMap<u8, Result<u8, ()>> = BTreeMap::new();
    for row in table.defined() {
        let src = source_for(row);
        // The whole encoding, not just its first byte, must be as long as the row says
        // (OUT 25 and OUT 29 cannot be assembled at all: length 0, pinned below).
        let n = assembled_len(&src);
        assert!(
            n == row.length || (n == 0 && matches!(row.byte, 0x32 | 0x3A)),
            "{src}: assembler length {n}, table {}",
            row.length
        );
        match first_byte(&src) {
            Ok(b) if b == row.byte => exact += 1,
            Ok(b) if table.row(b).mnemonic == row.mnemonic => {
                alias.insert(row.byte, b);
            }
            Ok(b) => {
                differs.insert(row.byte, Ok(b));
            }
            Err(_) => {
                differs.insert(row.byte, Err(()));
            }
        }
    }
    // 193 defined rows: 183 reproduced exactly (193 - 8 aliases - 2 unreachable) by the assembler's own mnemonic.
    // (`RET` is exact since I8-06a: it was a disagreement, F7 / #21761.)
    assert_eq!(exact, 183);
    // ALIASES. Eight conditional-return mnemonics own 15 bytes (F9: `00 DDD 011` and `00 DDD 111`
    // use `DDD & 3`), and `HLT` owns two (F9). The assembler emits one byte per mnemonic, so
    // the other byte of each pair never comes out of it. Same instruction, so not a defect.
    let want_alias: BTreeMap<u8, u8> = [
        (0x23, 0x03), // RFC
        (0x2B, 0x0B), // RFZ
        (0x33, 0x13), // RFS
        (0x3B, 0x1B), // RFP
        (0x27, 0x07), // RTC
        (0x2F, 0x0F), // RTZ
        (0x37, 0x17), // RTS
        (0x76, 0xFF), // HLT: the assembler uses 0xFF, the encoder 0x76 (F9: HLT owns two bytes)
    ]
    .into();
    assert_eq!(alias, want_alias);
    // UNREACHABLE, pinned.  (F7 / #21761 is fixed: `RET` assembles to 0x3F, the oracles'
    // unconditional return, and is no longer a disagreement.)
    let want_differs: BTreeMap<u8, Result<u8, ()>> = [
        // F4 / #21760: the assembler encodes only OUT ports 17 and 21, so the two oracle OUT
        // opcodes that decode to ports 25 and 29 (0x32, 0x3A) cannot be produced (they write
        // no latch in the oracles either).
        (0x32, Err(())),
        (0x3A, Err(())),
    ]
    .into();
    assert_eq!(differs, want_differs);
}

/// Every assembler input form, as (source line, the mnemonic the line means).
fn assembler_inputs() -> Vec<(String, String)> {
    let regs = ["B", "C", "D", "E", "H", "L", "M", "A"];
    let mut v: Vec<(String, String)> = Vec::new();
    let mut add = |src: String, means: String| v.push((src, means));
    for d in regs {
        for s in regs {
            add(format!("MOV {d}, {s}"), format!("MOV {d},{s}"));
        }
        add(format!("MVI {d}, 52"), format!("MVI {d}"));
        add(format!("INR {d}"), format!("INR {d}"));
        add(format!("DCR {d}"), format!("DCR {d}"));
    }
    for op in ["ADD", "ADC", "SUB", "SBB", "ANA", "XRA", "ORA", "CMP"] {
        for s in regs {
            add(format!("{op} {s}"), format!("{op} {s}"));
        }
    }
    for op in ["ADI", "ACI", "SUI", "SBI", "ANI", "XRI", "ORI", "CPI"] {
        add(format!("{op} 52"), op.to_string());
    }
    for op in ["RLC", "RRC", "RAL", "RAR", "HLT", "RET"] {
        add(op.to_string(), op.to_string());
    }
    for f in ["C", "Z", "S", "P"] {
        for t in ["F", "T"] {
            add(format!("R{t}{f}"), format!("R{t}{f}"));
            for k in ["J", "C"] {
                add(format!("{k}{t}{f} 0x1234"), format!("{k}{t}{f}"));
            }
        }
    }
    add("JMP 0x1234".into(), "JMP".into());
    add("CAL 0x1234".into(), "CAL".into());
    for p in 0..8 {
        add(format!("IN {p}"), format!("IN {p}"));
        add(format!("RST {p}"), format!("RST {p}"));
    }
    // F4 / #21760 (fixed by I8-06a): only these two ports assemble; the rest are refused
    // (checked in `assembler_to_table_...` below).
    for p in [17, 21] {
        add(format!("OUT {p}"), format!("OUT {p}"));
    }
    v
}

#[test]
fn assembler_to_table_agrees_except_for_the_pinned_findings() {
    let table = committed();
    let mut mismatches: Vec<(String, u8, String)> = Vec::new();
    let mut total = 0;
    for (src, means) in assembler_inputs() {
        total += 1;
        let b = first_byte(&src).unwrap_or_else(|e| panic!("{src}: {e}"));
        let row = table.row(b);
        let got = if row.defined {
            row.mnemonic.clone()
        } else {
            "UNDEFINED".to_string()
        };
        if got != means {
            mismatches.push((src, b, got));
        }
    }
    // 64 MOV + 8 MVI + 16 INR/DCR + 64 ALU + 8 ALUI + 6 (rotates, HLT, RET) + 8 returns + 16 jumps/calls
    // + 2 (JMP, CAL) + 8 IN + 8 RST + 2 OUT.
    assert_eq!(total, 210);

    let mut by_class: BTreeMap<String, usize> = BTreeMap::new();
    for (src, b, _) in &mismatches {
        let class = if src.starts_with("MOV") {
            format!("MOV -> {}", table.row(*b).class)
        } else if src.starts_with("OUT") {
            format!("OUT -> {}", table.row(*b).class)
        } else {
            src.clone()
        };
        *by_class.entry(class).or_default() += 1;
    }
    // F8: `MOV d,s` is `0x40 | d<<3 | s` for all 64 pairs, but only 37 are MOV. The other 27
    // become a conditional jump (8), a conditional call (8), an IN (8), or HLT, JMP, CAL
    // (`MOV M,M` = 0x76, `MOV A,H` = 0x7C, `MOV A,M` = 0x7E).
    assert_eq!(by_class.get("MOV -> JCC"), Some(&8));
    assert_eq!(by_class.get("MOV -> CCC"), Some(&8));
    assert_eq!(by_class.get("MOV -> IN"), Some(&8));
    assert_eq!(by_class.get("MOV -> HLT"), Some(&1));
    assert_eq!(by_class.get("MOV -> JMP"), Some(&1));
    assert_eq!(by_class.get("MOV -> CAL"), Some(&1));
    // F4 / #21760 (fixed by I8-06a): `OUT p` is the byte `p << 1`, and only p = 17 (0x22) and
    // p = 21 (0x2A) are an OUT in the oracles. The assembler now emits exactly those two and
    // refuses every other port, instead of emitting INR, DCR, rotates, returns, RST, MVI or an
    // undefined byte. Nothing in the assembler's inputs mismatches on OUT any more.
    let out_ok: Vec<u8> = (0..24u8)
        .filter(|p| table.row(p << 1).mnemonic == format!("OUT {p}"))
        .collect();
    assert_eq!(out_ok, vec![17, 21]);
    for p in 0..=40usize {
        let accepted = assemble(&format!("OUT {p}")).is_ok();
        assert_eq!(accepted, p == 17 || p == 21, "OUT {p}");
    }
    // What the refused ports' bytes (`p << 1`) are in the oracle table: the reason for refusing.
    let out_to: Vec<(u8, String)> = (0..24u8)
        .map(|p| {
            let r = table.row(p << 1);
            (
                p,
                if r.defined {
                    r.mnemonic.clone()
                } else {
                    "UNDEFINED".into()
                },
            )
        })
        .collect();
    let want: Vec<(u8, &str)> = vec![
        (0, "INR B"),
        (1, "RLC"),
        (2, "UNDEFINED"),
        (3, "MVI B"),
        (4, "INR C"),
        (5, "RRC"),
        (6, "UNDEFINED"),
        (7, "MVI C"),
        (8, "INR D"),
        (9, "RAL"),
        (10, "UNDEFINED"),
        (11, "MVI D"),
        (12, "INR E"),
        (13, "RAR"),
        (14, "UNDEFINED"),
        (15, "MVI E"),
        (16, "INR H"),
        (17, "OUT 17"),
        (18, "UNDEFINED"),
        (19, "MVI H"),
        (20, "INR L"),
        (21, "OUT 21"),
        (22, "UNDEFINED"),
        (23, "MVI L"),
    ];
    let want: Vec<(u8, String)> = want.into_iter().map(|(p, m)| (p, m.to_string())).collect();
    assert_eq!(out_to, want);
    // F7 / #21761 (fixed by I8-06a): the assembler's RET is 0x3F, the table's RET.
    assert_eq!(first_byte("RET"), Ok(0x3F));
    assert_eq!(table.row(0x3F).mnemonic, "RET");
    // Nothing else disagrees: only the 27 MOV (F8).
    assert_eq!(mismatches.len(), 27);
}

#[test]
fn the_encoder_agrees_with_the_table() {
    use intel8008_encoder::{encode_cal, encode_jmp, encode_mvi_a, CAL, HLT, JMP, MVI_A, RET};
    let table: IsaTable = committed();
    // Each constant is a first byte; its table row must be that mnemonic and length.
    for (byte, mnemonic, length) in [
        (HLT, "HLT", 1),
        (MVI_A, "MVI A", 2),
        (JMP, "JMP", 3),
        (CAL, "CAL", 3),
        (RET, "RET", 1),
    ] {
        let r = table.row(byte);
        assert!(r.defined, "{byte:#04x}");
        assert_eq!(
            (r.mnemonic.as_str(), r.length),
            (mnemonic, length),
            "{byte:#04x}"
        );
    }
    // F7 / #21761 (fixed by I8-06a): the encoder's `RET` was 0x07, which both oracles decode as
    // RTC, "return if carry SET". It is now 0x3F, the oracles' unconditional return, and the
    // same byte the assembler emits.
    assert_eq!(RET, 0x3F);
    assert_eq!(first_byte("RET"), Ok(RET));
    // The immediates and the 14-bit target: operand bytes follow the table's length.
    assert_eq!(encode_mvi_a(0x2A), [0x3E, 0x2A]);
    assert_eq!(encode_jmp(0x1234), [JMP, 0x34, 0x12]);
    assert_eq!(encode_cal(0x3FFF), [CAL, 0xFF, 0x3F]);
    // Bits 15:14 of the address are dropped (the oracles ignore the top two bits as well).
    assert_eq!(encode_jmp(0xD234), [JMP, 0x34, 0x12]);
    assert_eq!(encode_jmp(0x1234).len(), table.row(JMP).length);
}
