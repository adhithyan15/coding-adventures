//! # F10 — `IN` and `OUT` are port-decoded in the opcode
//!
//! **Spec text pinned** (ING07 section 3.4, F10): "`IN` has 8 opcodes (ports 0..7), `OUT` 4 (17,
//! 21, 25, 29), of which two write a latch. Ports are *environment*, not CPU."
//!
//! **Bytes and state.**  `IN p` is the byte `0x41 + 8p` (`01 PPP 001`).  Input latch `i` is set to
//! `0xA0 + i` before each probe.  The `OUT` half (which ports write) is pinned in
//! `f04_out_encoding.rs`; here the *environment* half: the latch arrays, their bounds and the
//! initial values.
//!
//! **What each oracle does.**  Identical; each test runs on both.

use ingot8_oracle_ledger::{for_each_oracle, probe, Intel8008Error};

/// OBSERVED: `IN p` is `0x41 + 8p`, loads `A` from input latch `p`, and the opcode map holds
/// exactly eight `IN` and four `OUT` mnemonics.
#[test]
fn observed_f10_in_has_8_opcodes_out_has_4_and_in_loads_the_latch() {
    for_each_oracle(|o| {
        let mut ins = vec![];
        let mut outs = vec![];
        let mut out_names = vec![];
        for byte in 0..=255u8 {
            if let Ok(t) = probe(o, &[byte, 0, 0]) {
                if t.mnemonic.starts_with("IN ") {
                    ins.push(byte);
                } else if t.mnemonic.starts_with("OUT ") {
                    outs.push(byte);
                    out_names.push(t.mnemonic.clone());
                }
            }
        }
        assert_eq!(
            ins,
            (0..8).map(|p| 0x41 + 8 * p).collect::<Vec<u8>>(),
            "{}",
            o.label()
        );
        assert_eq!(outs, vec![0x22, 0x2A, 0x32, 0x3A], "{}", o.label());

        assert_eq!(
            out_names,
            vec!["OUT 17", "OUT 21", "OUT 25", "OUT 29"],
            "{}",
            o.label()
        );

        for port in 0..8usize {
            for i in 0..8 {
                o.set_input_port(i, 0xA0 + i as u8).unwrap();
            }
            let t = probe(o, &[0x41 + 8 * port as u8, 0, 0]).unwrap();
            assert_eq!(t.mnemonic, format!("IN {port}"), "{}", o.label());
            assert_eq!(o.a(), 0xA0 + port as u8, "{}: IN {port}", o.label());
        }
    });
}

/// OBSERVED: the latches belong to the environment: 8 input latches (set from outside, range
/// checked), 24 output latches (read from outside, range checked), and a fresh CPU has all of
/// them zero.
#[test]
fn observed_f10_ports_are_environment_latches_with_checked_bounds() {
    for_each_oracle(|o| {
        let s = o.snapshot();
        assert_eq!(s.input_ports, [0; 8], "{}", o.label());
        assert_eq!(s.output_ports, [0; 24], "{}", o.label());

        assert_eq!(o.set_input_port(7, 1), Ok(()));
        assert_eq!(
            o.set_input_port(8, 1),
            Err(Intel8008Error::InputPortOutOfRange { port: 8 }),
            "{}",
            o.label()
        );
        assert_eq!(o.get_output_port(23), Ok(0));
        assert_eq!(
            o.get_output_port(24),
            Err(Intel8008Error::OutputPortOutOfRange { port: 24 }),
            "{}",
            o.label()
        );
    });
}
