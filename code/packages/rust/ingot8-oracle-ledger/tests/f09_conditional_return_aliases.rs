//! # F9 — conditional returns alias
//!
//! **Spec text pinned** (ING07 section 3.4, F9): "`00 DDD 011` and `00 DDD 111` use `DDD & 3` as
//! the condition, so `0x23` is `RFC` as well as `0x03`; `0x3F` is the unconditional `RET`. 15
//! opcode bytes mean 'conditional return'."
//!
//! **The rule the oracles implement** (stated here, then checked against both):
//!
//! * `sss = 011` is a *false* form: return when the flag selected by `DDD & 3` is **clear**;
//! * `sss = 111` is a *true* form: return when that flag is **set**, except `0x3F` which always
//!   returns;
//! * the condition field is `DDD & 3` (`0 = CY, 1 = Z, 2 = S, 3 = P`), so bit 2 of `DDD` is
//!   ignored: `0x03`/`0x23`, `0x0B`/`0x2B`, ... are aliases.
//!
//! **Bytes and state.**  The same CAL / MVI / ADI frame as F7 (return address `0x0003`, byte under
//! test at `0x0014`).  The flag state is made by `ADI` (`A = 0x00` or `0xFF`, plus an immediate),
//! which sets all four flags; ten states are reachable: CY clear or set, crossed with results
//! `0x00 0x01 0x03 0x80 0x81` (`Z = 1` forces `S = 0, P = 1`, so only five result classes exist).
//!
//! **What each oracle does.**  Identical; each test runs on both.

use ingot8_oracle_ledger::{boot, for_each_oracle, probe, step_n, Flags, Oracle};

/// The 16 bytes `00 DDD 011` and `00 DDD 111`, with the mnemonic both oracles report.
const RETURN_BYTES: [(u8, &str); 16] = [
    (0x03, "RFC"),
    (0x0B, "RFZ"),
    (0x13, "RFS"),
    (0x1B, "RFP"),
    (0x23, "RFC"),
    (0x2B, "RFZ"),
    (0x33, "RFS"),
    (0x3B, "RFP"),
    (0x07, "RTC"),
    (0x0F, "RTZ"),
    (0x17, "RTS"),
    (0x1F, "RTP"),
    (0x27, "RTC"),
    (0x2F, "RTZ"),
    (0x37, "RTS"),
    (0x3F, "RET"),
];

/// Results reachable with `ADI` and the flags they produce besides carry: (result, Z, S, P).
const RESULTS: [(u8, bool, bool, bool); 5] = [
    (0x00, true, false, true),
    (0x01, false, false, false),
    (0x03, false, false, true),
    (0x80, false, true, false),
    (0x81, false, true, true),
];

/// Make `result` and `carry` with `MVI A,a ; ADI b`, run the return `byte`, report if taken.
fn run_case(o: &mut dyn Oracle, byte: u8, carry: bool, result: u8) -> (bool, Flags) {
    let (a, b) = if carry {
        (0xFF, result.wrapping_add(1))
    } else {
        (0x00, result)
    };
    boot(o, &[0x7E, 0x10, 0x00, 0xFF]);
    o.load_program(&[0x3E, a, 0xC4, b, byte, 0xFF], 0x10)
        .unwrap();
    step_n(o, 3);
    let flags = o.flags();
    o.step().unwrap();
    let taken = o.pc() == 3;
    if taken {
        assert_eq!(o.stack_depth(), 0, "{}: taken return pops", o.label());
    } else {
        assert_eq!(
            o.pc(),
            0x15,
            "{}: fall-through lands after the return byte",
            o.label()
        );
        assert_eq!(o.stack_depth(), 1, "{}: nothing popped", o.label());
    }
    (taken, flags)
}

/// The rule, restated independently of the oracles.
fn rule(byte: u8, f: Flags) -> bool {
    if byte == 0x3F {
        return true;
    }
    let ddd = (byte >> 3) & 7;
    let flag = [f.carry, f.zero, f.sign, f.parity][(ddd & 3) as usize];
    if byte & 7 == 7 {
        flag
    } else {
        !flag
    }
}

/// OBSERVED: the sixteen bytes, their names, and that exactly 15 of the 256 first bytes are
/// conditional returns (names `R[FT][CZSP]`) with `0x3F` the single unconditional `RET`.
#[test]
fn observed_f09_fifteen_conditional_return_bytes_plus_ret_0x3f() {
    for_each_oracle(|o| {
        let mut conditional = 0;
        let mut unconditional = vec![];
        for byte in 0..=255u8 {
            if let Ok(t) = probe(o, &[byte, 0, 0]) {
                let m = t.mnemonic.as_str();
                if m == "RET" {
                    unconditional.push(byte);
                } else if m.len() == 3
                    && m.starts_with('R')
                    && matches!(&m[1..2], "F" | "T")
                    && matches!(&m[2..3], "C" | "Z" | "S" | "P")
                {
                    conditional += 1;
                }
            }
        }
        assert_eq!(conditional, 15, "{}", o.label());
        assert_eq!(unconditional, vec![0x3F], "{}", o.label());
        for (byte, name) in RETURN_BYTES {
            assert_eq!(
                probe(o, &[byte, 0, 0]).unwrap().mnemonic,
                name,
                "{}: {byte:#04X}",
                o.label()
            );
        }
    });
}

/// OBSERVED: for all sixteen bytes and all ten reachable flag states, the return is taken exactly
/// as the rule says (a 160-cell table checked on each oracle).
#[test]
fn observed_f09_return_behaviour_matches_the_ddd_and_3_rule_everywhere() {
    for_each_oracle(|o| {
        for (byte, _) in RETURN_BYTES {
            for carry in [false, true] {
                for (result, z, s, p) in RESULTS {
                    let (taken, flags) = run_case(o, byte, carry, result);
                    assert_eq!(
                        flags,
                        Flags {
                            carry,
                            zero: z,
                            sign: s,
                            parity: p
                        },
                        "{}: setup {result:#04X} carry {carry}",
                        o.label()
                    );
                    assert_eq!(
                        taken,
                        rule(byte, flags),
                        "{}: byte {byte:#04X} carry {carry} result {result:#04X}",
                        o.label()
                    );
                }
            }
        }
    });
}

/// OBSERVED: the aliases really are identical in behaviour.  (This is redundant with the rule test
/// above, which already checks every byte against `rule`; it states the aliasing directly, and
/// compares each oracle's two bytes, not the oracles with each other.)  Pairs: `0x03`/`0x23`, `0x0B`/`0x2B`,
/// `0x13`/`0x33`, `0x1B`/`0x3B`, `0x07`/`0x27`, `0x0F`/`0x2F`, `0x17`/`0x37` (and `0x1F` has no
/// alias partner because its twin `0x3F` is the unconditional `RET`).
#[test]
fn observed_f09_bit_2_of_ddd_is_ignored_so_pairs_alias() {
    for_each_oracle(|o| {
        for low in [0x03u8, 0x0B, 0x13, 0x1B, 0x07, 0x0F, 0x17] {
            let twin = low | 0x20;
            for carry in [false, true] {
                for (result, ..) in RESULTS {
                    assert_eq!(
                        run_case(o, low, carry, result),
                        run_case(o, twin, carry, result),
                        "{}: {low:#04X} vs {twin:#04X}",
                        o.label()
                    );
                }
            }
        }
        // 0x1F and 0x3F differ: 0x1F is RTP (flag dependent), 0x3F always returns.
        assert!(
            !run_case(o, 0x1F, false, 0x01).0,
            "{}: RTP with P clear",
            o.label()
        );
        assert!(
            run_case(o, 0x3F, false, 0x01).0,
            "{}: RET with P clear",
            o.label()
        );
    });
}
