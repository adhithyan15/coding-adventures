//! S3: malformed-netlist suite for `spice-netlist-parser`.
//!
//! The 16K-line happy-path suite had exactly two err-assertions. This
//! file pins rejection arms (message substrings — the error type is an
//! opaque string), documents lenient accepts, and proves hostile inputs
//! never panic. Spec: `/tmp/s3-malformed-netlist-spec.md`.

use spice_netlist_parser::{parse_netlist, parse_value};

// ------------------------------------------------------------------
// Part 1: rejection arms (deck -> pinned message substring).
// ------------------------------------------------------------------

const REJECT_ARMS: &[(&str, &str, &str)] = &[
    (
        "garbage-first-line",
        "zzz not a deck\nR1 1 0 1k\n.end\n",
        "unsupported element \"zzz\"",
    ),
    (
        "unknown-element-letter",
        "Z1 1 0 1k\n.end\n",
        "unsupported element \"Z1\"",
    ),
    (
        "too-few-fields",
        "R1 1\n.end\n",
        "resistor expects 4 fields, got 2",
    ),
    (
        "wrong-field-count-bjt",
        "Q1 1 0 1k\n.end\n",
        "BJT expects 5 fields, got 4",
    ),
    (
        "unknown-subckt",
        "X1 1 0 nosuch\n.end\n",
        "unknown subcircuit \"nosuch\"",
    ),
    (
        "subckt-pin-mismatch",
        ".subckt A 1\nX1 1 0 A\n.ends\nX1 1 0 A\n.end\n",
        "expects 1 pins, got 2",
    ),
    (
        "ends-without-subckt",
        "R1 1 0 1k\n.ends\n.end\n",
        ".ends without matching .subckt",
    ),
    (
        "duplicate-subckt",
        ".subckt A 1\nR1 1 0 1k\n.ends\n.subckt A 1\nR2 1 0 2k\n.ends\nX1 1 0 A\n.end\n",
        "duplicate .subckt definition \"A\"",
    ),
    (
        "self-cycle",
        ".subckt A p q\nX1 p q A\n.ends\nXtop 1 0 A\n.end\n",
        "recursive subcircuit expansion is not supported: a -> a",
    ),
    (
        "indirect-cycle",
        ".subckt A p q\nX1 p q B\n.ends\n.subckt B p q\nX1 p q A\n.ends\nXtop 1 0 A\n.end\n",
        "recursive subcircuit expansion is not supported: a -> b -> a",
    ),
    (
        "nul-byte",
        "R1 1 0 1k\x00\n.end\n",
        "expected numeric value",
    ),
    (
        "lone-cr-endings",
        "R1 1 0 1k\r.end\r",
        "resistor expects 4 fields, got 5",
    ),
    (
        "tran-bad-number",
        ".tran foo 1m\n.end\n",
        "expected numeric value, got \"foo\"",
    ),
    (
        "unmatched-rparen",
        "* t\nR1 1 0 1k)\n.end\n",
        "SPICE_SYNTAX_UNMATCHED_RPAREN",
    ),
    // S3 regression: a lone `}` used to hang tokenize_card forever
    // (no `}` arm while read_atom_end breaks on `}`). Minimized from
    // mutation deck=2 round=53 (`.subckt}DIV p q`).
    (
        "unmatched-rbrace-subckt",
        "* subckt\n.subckt}DIV p q\nR1 p q 1k\n.ends\nX1 1 0 DIV\n.end\n",
        "SPICE_SYNTAX_UNMATCHED_RBRACE",
    ),
    (
        "unmatched-rbrace-tail",
        "* t\nR1 1 0 1k}\n.end\n",
        "SPICE_SYNTAX_UNMATCHED_RBRACE",
    ),
];

const REJECT_VALUES: &[(&str, &str)] = &[
    ("empty", ""),
    ("double-dot", "1.2.3"),
    ("bare-suffix", "k"),
    ("double-sign", "--5"),
];

#[test]
fn malformed_decks_are_rejected_with_stable_messages() {
    for (name, deck, needle) in REJECT_ARMS {
        let err = parse_netlist(deck)
            .err()
            .unwrap_or_else(|| panic!("{name}: deck must be rejected"));
        assert!(
            err.to_string().contains(needle),
            "{name}: message {:?} lacks {needle:?}",
            err.to_string(),
        );
    }
}

#[test]
fn malformed_values_are_rejected_with_stable_messages() {
    for (name, token) in REJECT_VALUES {
        let err = parse_value(token)
            .err()
            .unwrap_or_else(|| panic!("{name}: value must be rejected"));
        assert!(
            err.to_string().contains("expected numeric value"),
            "{name}: message {:?} lacks the marker",
            err.to_string(),
        );
    }
}

// ------------------------------------------------------------------
// Leniency pins: accepted inputs that LOOK malformed. These pin
// current behavior so a future strictness change is deliberate.
// ------------------------------------------------------------------

#[test]
fn lenient_accepts_are_pinned() {
    // First line is the title; a deck may carry no elements and no .end.
    assert!(parse_netlist("").is_ok(), "empty deck");
    assert!(parse_netlist("   \n\t\n").is_ok(), "whitespace-only deck");
    assert!(parse_netlist("R1 1 0 1k\n").is_ok(), "missing .end");
    assert!(
        parse_netlist(".control\nrun\n.end\n").is_ok(),
        "unterminated .control"
    );
    // Spellings the value reader accepts.
    assert_eq!(parse_value("1k").unwrap(), 1000.0);
    assert_eq!(parse_value("1meg").unwrap(), 1_000_000.0);
    assert_eq!(parse_value("1u").unwrap(), 0.000_001);
    assert_eq!(parse_value("-3.3").unwrap(), -3.3);
    assert!(parse_value("nan").unwrap().is_nan(), "nan spells NaN");
}

// ------------------------------------------------------------------
// Part 2: no-panic hostile corpus (truncations + seeded mutations).
// ------------------------------------------------------------------

/// Std-only xorshift64* (H2 pattern): deterministic, no new deps.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

const SEED_DECKS: &[&str] = &[
    "* op\nR1 1 0 1k\nV1 1 0 dc 5\n.op\n.end\n",
    "* tran\nR1 1 0 1k\nC1 1 0 1u\n.tran 1u 1m\n.end\n",
    "* subckt\n.subckt DIV p q\nR1 p m 1k\nR2 m q 1k\n.ends\nX1 1 0 DIV\n.end\n",
];

fn assert_no_panic_on(input: &[u8], case: &str) {
    // Non-UTF8 truncations are skipped: the &str API cannot take them
    // (hostile BYTES are a follow-up, not this suite).
    let Ok(text) = std::str::from_utf8(input) else {
        return;
    };
    let owned = text.to_owned();
    let outcome = std::panic::catch_unwind(|| parse_netlist(&owned));
    assert!(outcome.is_ok(), "{case}: parser panicked");
}

#[test]
fn hostile_truncations_never_panic() {
    for (deck_no, deck) in SEED_DECKS.iter().enumerate() {
        for len in 0..=deck.len() {
            assert_no_panic_on(
                &deck.as_bytes()[..len],
                &format!("deck {deck_no} truncation {len}"),
            );
        }
    }
}

#[test]
fn hostile_mutations_never_panic() {
    let mut rng = Rng(0x5EED_2026_1218);
    for (deck_no, deck) in SEED_DECKS.iter().enumerate() {
        let bytes = deck.as_bytes();
        for round in 0..200 {
            let mut mutated = bytes.to_vec();
            // 1-3 byte substitutions at random positions.
            for _ in 0..1 + rng.next() % 3 {
                let at = (rng.next() as usize) % mutated.len();
                mutated[at] = (rng.next() & 0xFF) as u8;
            }
            assert_no_panic_on(&mutated, &format!("deck {deck_no} mutation {round}"));
        }
    }
}

// ------------------------------------------------------------------
// Part 3: subckt shape pins (safe depths only; no depth cap exists
// and the overflow threshold is deliberately NOT probed — see spec).
// ------------------------------------------------------------------

#[test]
fn two_hundred_deep_chain_expands() {
    let mut deck = String::from("* chain\n");
    for i in 0..200 {
        deck.push_str(&format!(".subckt S{i} p q\nX1 p q S{}\n.ends\n", i + 1));
    }
    deck.push_str(".subckt S200 p q\nR1 p q 1k\n.ends\nXtop 1 0 S0\n.end\n");
    assert!(parse_netlist(&deck).is_ok(), "200-deep chain must expand");
}

#[test]
fn megabyte_single_line_stays_linear() {
    let big = format!("R1 1 0 1k{}\n.end\n", " ".repeat(1_000_000));
    let start = std::time::Instant::now();
    assert!(parse_netlist(&big).is_ok());
    assert!(
        start.elapsed().as_secs() < 5,
        "1MB line must parse in linear time"
    );
}
