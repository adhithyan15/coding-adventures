//! # F4 — `out(port, v)` executes as a different instruction
//!
//! **Spec text pinned** (ING07 section 3.4, F4): "Both the Python and the Rust assembler encode
//! `OUT p` as the byte `p << 1`. Both oracles decode `OUT` only for `00 DDD 010` with
//! `DDD >= 4`, with port `(opcode >> 1) & 0x1F`; so only **ports 17 (`0x22`) and 21 (`0x2A`)** are
//! reachable (25 and 29 decode but fall outside the 24 latches and write nothing)."  Tracked as
//! #21760.  The Python assembler is out of scope for this Rust-only ledger.
//!
//! **Why it is a finding.**  The byte the oracles decode as `OUT` is not `p << 1`, yet that is
//! what the assembler emits.  For most ports that byte is *another instruction*.  This file pins
//! what the byte is, on both oracles, for every port the assembler *used to* accept (0 to 23).
//!
//! **Fixed by I8-06a.**  The assembler now emits `OUT p` only for ports 17 and 21 and refuses the
//! rest, so the assembler tests assert the agreement; the oracle-decode tests are unchanged.
//!
//! **Bytes and state.**  Each probe is `[p << 1, 0x42, 0x00]` at address 0 on a freshly reset
//! machine (the `0x42` is what an accidental `MVI` would swallow).  The writing-port test first
//! executes `MVI A,0x5A` (`3E 5A`).
//!
//! **What each oracle does.**  They *agree* on everything here; each test runs on both and asserts
//! the same literal.  These are `OBSERVED:` tests: they record behaviour, bug included.

use ingot8_oracle_ledger::{boot, for_each_oracle, probe, step_n, Intel8008Error};
use intel_8008_assembler::assemble;

/// The decode of the byte `port << 1`, for every port 0..=23, as both oracles report it
/// (`None` means `UnknownOpcode`).  `0x42` follows the opcode, so `MVI` shows `0x42`.
const DECODE_OF_PORT_SHL_1: [(u8, Option<&str>); 24] = [
    (0x00, Some("INR B")),       // port 0  : corrupts B, the constant-zero register
    (0x02, Some("RLC")),         // port 1  : rotates A
    (0x04, None),                // port 2  : undefined byte
    (0x06, Some("MVI B, 0x42")), // port 3  : swallows the next byte
    (0x08, Some("INR C")),       // port 4
    (0x0A, Some("RRC")),         // port 5
    (0x0C, None),                // port 6  : undefined byte
    (0x0E, Some("MVI C, 0x42")), // port 7
    (0x10, Some("INR D")),       // port 8  : (the corpus uses it)
    (0x12, Some("RAL")),         // port 9
    (0x14, None),                // port 10 : undefined byte
    (0x16, Some("MVI D, 0x42")), // port 11
    (0x18, Some("INR E")),       // port 12
    (0x1A, Some("RAR")),         // port 13
    (0x1C, None),                // port 14 : undefined byte
    (0x1E, Some("MVI E, 0x42")), // port 15
    (0x20, Some("INR H")),       // port 16
    (0x22, Some("OUT 17")),      // port 17 : decodes as OUT, but as port 17
    (0x24, None),                // port 18 : undefined byte
    (0x26, Some("MVI H, 0x42")), // port 19
    (0x28, Some("INR L")),       // port 20
    (0x2A, Some("OUT 21")),      // port 21 : decodes as OUT, but as port 21
    (0x2C, None),                // port 22 : undefined byte
    (0x2E, Some("MVI L, 0x42")), // port 23
];

/// FIXED (I8-06a, #21760, Q1): the Rust assembler no longer turns every `OUT p` into `p << 1`.
/// Only ports 17 and 21 assemble (to `0x22` and `0x2A`); every other port, in or out of the old
/// 0..=23 range, is a typed error instead of a silently different instruction.
#[test]
fn fixed_f04_rust_assembler_encodes_out_17_and_21_and_refuses_every_other_port() {
    assert_eq!(assemble("OUT 17").unwrap(), vec![0x22]);
    assert_eq!(assemble("OUT 21").unwrap(), vec![0x2A]);
    for port in (0..=40usize).filter(|p| *p != 17 && *p != 21) {
        let err = assemble(&format!("OUT {port}")).unwrap_err();
        assert!(
            err.to_string().contains("not encodable"),
            "OUT {port} must be refused: {err}"
        );
    }
}

/// FIXED (I8-06a): the round trip the finding asked for.  `OUT 17` / `OUT 21` assemble, both
/// oracles decode the byte as that same port, and executing it writes the accumulator to that
/// port's latch and no other.
#[test]
fn fixed_f04_out_17_and_21_round_trip_assembler_to_oracle_decode() {
    for_each_oracle(|o| {
        for port in [17usize, 21] {
            let mut image = vec![0x3E, 0x5A]; // MVI A,0x5A
            image.extend(assemble(&format!("OUT {port}")).unwrap());
            boot(o, &image);
            step_n(o, 1);
            let trace = o.step().unwrap();
            assert_eq!(trace.mnemonic, format!("OUT {port}"), "{}", o.label());
            for p in 0..24 {
                let want = if p == port { 0x5A } else { 0x00 };
                assert_eq!(
                    o.get_output_port(p).unwrap(),
                    want,
                    "{}: latch {p}",
                    o.label()
                );
            }
        }
    });
}

/// OBSERVED: what both oracles make of each of those 24 bytes.  Only two of them (`0x22`, `0x2A`)
/// are an `OUT`; six are undefined opcodes; the rest are other instructions.
#[test]
fn observed_f04_both_oracles_decode_the_shifted_bytes_as_other_instructions() {
    for_each_oracle(|o| {
        for (port, (byte, expected)) in DECODE_OF_PORT_SHL_1.iter().enumerate() {
            let got = probe(o, &[*byte, 0x42, 0x00]);
            match expected {
                Some(text) => {
                    let trace = got.unwrap_or_else(|e| {
                        panic!("{}: port {port} byte {byte:#04X} errored: {e:?}", o.label())
                    });
                    assert_eq!(
                        trace.mnemonic,
                        *text,
                        "{}: port {port} byte {byte:#04X}",
                        o.label()
                    );
                }
                None => assert_eq!(
                    got.unwrap_err(),
                    Intel8008Error::UnknownOpcode {
                        address: 0,
                        opcode: *byte
                    },
                    "{}: port {port} byte {byte:#04X}",
                    o.label()
                ),
            }
        }
    });
}

/// OBSERVED: the four `OUT` opcodes are `0x22 0x2A 0x32 0x3A` (ports 17, 21, 25, 29).  Ports 17
/// and 21 write the accumulator into their latch; ports 25 and 29 decode (the mnemonic says
/// `OUT 25`) but are outside the 24 latches, so they write nothing at all.
#[test]
fn observed_f04_only_ports_17_and_21_reach_a_latch() {
    for_each_oracle(|o| {
        for (byte, port, writes) in [
            (0x22u8, 17usize, true),
            (0x2A, 21, true),
            (0x32, 25, false),
            (0x3A, 29, false),
        ] {
            // MVI A,0x5A ; OUT-byte
            boot(o, &[0x3E, 0x5A, byte]);
            step_n(o, 1);
            let trace = o.step().unwrap();
            assert_eq!(
                trace.mnemonic,
                format!("OUT {port}"),
                "{}: byte {byte:#04X} decodes as OUT {port}",
                o.label()
            );
            let latches: Vec<u8> = (0..24).map(|p| o.get_output_port(p).unwrap()).collect();
            for (p, v) in latches.iter().enumerate() {
                let expected = if writes && p == port { 0x5A } else { 0x00 };
                assert_eq!(*v, expected, "{}: byte {byte:#04X}, latch {p}", o.label());
            }
        }
    });
}

/// OBSERVED: three of the corpus' port numbers become these side effects when the byte `p << 1`
/// is executed (the finding's list: `OUT 0` is `INR B`, `OUT 1` is `RLC`, `OUT 3` is
/// `MVI B,imm`).  The assembler no longer emits these bytes (see the `fixed_` tests above), so
/// they are written out literally: this still records what the oracles do with them.
#[test]
fn observed_f04_corpus_ports_0_1_3_corrupt_registers_instead_of_writing() {
    for_each_oracle(|o| {
        // OUT 0 -> 0x00 = INR B: B (the constant-zero register of the Oct codegen) becomes 1.
        boot(o, &[0x00]);
        assert_eq!(o.b(), 0, "{}", o.label());
        step_n(o, 1);
        assert_eq!(o.b(), 1, "{}: OUT 0 is INR B", o.label());

        // OUT 1 -> 0x02 = RLC: A = 0x81 rotates to 0x03 and CY takes the bit that moved.
        let mut image = vec![0x3E, 0x81];
        image.push(0x02);
        boot(o, &image);
        step_n(o, 2);
        assert_eq!(o.a(), 0x03, "{}: OUT 1 is RLC", o.label());
        assert!(o.flags().carry, "{}: RLC sets CY", o.label());

        // OUT 3 -> 0x06 = MVI B,imm: the *next byte of the program* is eaten as data.
        let mut image = vec![0x06];
        image.push(0x42);
        boot(o, &image);
        step_n(o, 1);
        assert_eq!(o.b(), 0x42, "{}: OUT 3 swallows the next byte", o.label());
        assert_eq!(o.pc(), 2, "{}", o.label());
        for p in 0..24 {
            assert_eq!(
                o.get_output_port(p).unwrap(),
                0,
                "{}: no latch written",
                o.label()
            );
        }
    });
}
