//! `unsigned_integer`, `integer`, `decimal_number`, `json_number`: RFC 8259
//! §6. <https://www.rfc-editor.org/rfc/rfc8259#section-6>

mod support;

use support::{oracles, *};

type Oracle = fn(&str) -> bool;

const ALL: [(&str, Oracle); 4] = [
    ("unsigned_integer", oracles::unsigned_integer),
    ("integer", oracles::integer),
    ("decimal_number", oracles::decimal_number),
    ("json_number", oracles::json_number),
];

/// Numbers, with the four answers in the order of [`ALL`]. The forms are those
/// of §6; the refused ones are the usual confusions.
const VECTORS: &[(&str, [bool; 4])] = &[
    ("0", [true, true, false, true]),
    ("7", [true, true, false, true]),
    (
        "1234567890123456789012345678901234567890",
        [true, true, false, true],
    ),
    ("-0", [false, true, false, true]),
    ("-42", [false, true, false, true]),
    ("0.0", [false, false, true, true]),
    ("-3.14", [false, false, true, true]),
    ("10.000", [false, false, true, true]),
    ("1e5", [false, false, false, true]),
    ("1E+05", [false, false, false, true]),
    ("-1.5e-10", [false, false, false, true]),
    ("", [false; 4]),
    ("-", [false; 4]),
    ("01", [false; 4]),
    ("00", [false; 4]),
    ("-01", [false; 4]),
    ("+1", [false; 4]),
    ("1.", [false; 4]),
    (".5", [false; 4]),
    ("1.2.3", [false; 4]),
    ("1e", [false; 4]),
    ("1e+", [false; 4]),
    ("e1", [false; 4]),
    ("1.e5", [false; 4]),
    ("1 ", [false; 4]),
    ("1\n", [false; 4]),
    ("- 1", [false; 4]),
    ("--1", [false; 4]),
    ("1_000", [false; 4]),
    ("1,5", [false; 4]),
    ("0x10", [false; 4]),
    ("NaN", [false; 4]),
    ("Infinity", [false; 4]),
    ("١", [false; 4]),
    ("−1", [false; 4]),
];
const PIECES: &[&str] = &["0", "0", "1", "9", ".", "-", "+", "e", "E", " ", "_", "١"];

fn seeds() -> Vec<&'static str> {
    VECTORS.iter().map(|(s, _)| *s).collect()
}

#[test]
fn conformance() {
    for (i, (name, oracle)) in ALL.into_iter().enumerate() {
        let (yes, no): (Vec<_>, Vec<_>) = VECTORS.iter().partition(|(_, a)| a[i]);
        let text = |v: Vec<&(&'static str, [bool; 4])>| v.iter().map(|v| v.0).collect::<Vec<_>>();
        vectors(name, oracle, &text(yes), &text(no));
    }
}

#[test]
fn agrees_with_the_oracle() {
    // Controls: each is another of the four, which differs.
    let wrong: [Oracle; 4] = [
        oracles::integer,
        oracles::unsigned_integer,
        oracles::json_number,
        oracles::decimal_number,
    ];
    for ((name, oracle), wrong) in ALL.into_iter().zip(wrong) {
        exhaustive(name, oracle, &['0', '1', '-', '+', '.', 'e'], 7);
        if name == "json_number" || name == "integer" {
            differential(name, oracle, wrong, &seeds(), PIECES);
        }
    }
}

/// One way against Rust's float parser, which takes more (`1.`, `+1`, `inf`):
/// whatever `json_number` accepts, it must parse.
#[test]
fn what_is_accepted_parses() {
    let pattern = whole("json_number");
    let mut rng = Rng(11);
    let seeds = seeds();
    let (mut yes, mut looser) = (0, 0);
    for _ in 0..60_000 {
        let text = generate(&mut rng, &seeds, PIECES);
        let parses = text.parse::<f64>().is_ok();
        if accepts(&pattern, &text) {
            assert!(parses, "{text:?}");
            yes += 1;
        } else {
            looser += u32::from(parses);
        }
    }
    assert!(yes > 1_000);
    println!("f64::from_str: {yes} accepted texts all parse; it takes {looser} more");
}

#[test]
fn explains_as_unambiguous_and_linear() {
    for (name, _) in ALL {
        explains_clean(name);
    }
}

#[test]
fn hostile_inputs_stay_linear() {
    for (label, unit) in [
        ("digits", "1"),
        ("zeros", "0"),
        ("near", "-1.5e+ "),
        ("non-ASCII", "é"),
    ] {
        for name in ["integer", "json_number"] {
            linear(label, name, |n| unit.repeat(n / unit.len()));
        }
    }
    linear("long then bad", "json_number", |n| {
        format!("{}x", "1".repeat(n))
    });
}
