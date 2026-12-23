//! `ipv4_address`: RFC 3986 §3.2.2, `IPv4address` and `dec-octet`.
//! <https://www.rfc-editor.org/rfc/rfc3986#section-3.2.2>

mod support;

use std::net::Ipv4Addr;
use support::{oracles::ipv4_address as oracle, *};

/// RFC 3986 gives no test suite. The accepted ones cover each line of the
/// `dec-octet` rule at both ends; the addresses are those of RFC 5737 and the
/// special ones.
const ACCEPT: &[&str] = &[
    "0.0.0.0",
    "255.255.255.255",
    "127.0.0.1",
    "192.0.2.1",
    "198.51.100.10",
    "203.0.113.99",
    "9.10.99.100",
    "199.200.249.250",
];
const REJECT: &[&str] = &[
    "",
    "256.1.1.1",
    "1.1.1.256",
    "300.1.1.1",
    "999.999.999.999",
    "01.2.3.4",
    "1.02.3.4",
    "1.2.3.04",
    "00.0.0.0",
    "1.2.3",
    "1.2.3.4.5",
    "1.2.3.4.",
    ".1.2.3.4",
    "1..2.3",
    "1.2.3.4 ",
    " 1.2.3.4",
    "1.2.3.4\n",
    "1.2.3.-4",
    "+1.2.3.4",
    "1,2,3,4",
    "0x7f.0.0.1",
    "127.1",
    "2130706433",
    "١.2.3.4",
    "１.2.3.4",
    "1.2.3.4/24",
];
const PIECES: &[&str] = &[
    "0", "1", "2", "4", "5", "6", "9", ".", ".", "25", " ", "x", "٠",
];

/// The control: leading zeros let through.
fn leading_zeros_allowed(s: &str) -> bool {
    s.split('.').count() == 4
        && s.split('.')
            .all(|o| o.len() <= 3 && o.parse::<u8>().is_ok())
}

#[test]
fn conformance() {
    vectors("ipv4_address", oracle, ACCEPT, REJECT);
}

#[test]
fn agrees_with_the_oracle() {
    differential(
        "ipv4_address",
        oracle,
        leading_zeros_allowed,
        ACCEPT,
        PIECES,
    );
    exhaustive("ipv4_address", oracle, &['0', '1', '2', '5', '.'], 9);
}

/// Every octet value and spelling to three digits (and four), in each place.
#[test]
fn every_octet() {
    let pattern = whole("ipv4_address");
    let mut accepted = 0;
    for width in 1..=4 {
        for n in 0..10_u32.pow(width) {
            let o = format!("{n:0width$}", width = width as usize);
            for place in 0..4 {
                let mut parts = ["1", "1", "1", "1"];
                parts[place] = &o;
                let text = parts.join(".");
                let expected = n <= 255 && o == n.to_string();
                assert_eq!(accepts(&pattern, &text), expected, "{text}");
                accepted += u32::from(expected);
            }
        }
    }
    assert_eq!(accepted, 256 * 4);
}

/// A second, independent oracle: Rust's `Ipv4Addr` parser, which also wants
/// four decimal octets without leading zeros. No difference is expected.
#[test]
fn agrees_with_std_ipv4addr() {
    let pattern = whole("ipv4_address");
    let mut rng = Rng(7);
    let (mut yes, mut all) = (0, 0);
    for _ in 0..60_000 {
        let text = generate(&mut rng, ACCEPT, PIECES);
        let found = accepts(&pattern, &text);
        assert_eq!(found, text.parse::<Ipv4Addr>().is_ok(), "{text:?}");
        yes += usize::from(found);
        all += 1;
    }
    assert!(yes > 1_000);
    println!("std::net::Ipv4Addr: {all} texts, {yes} accepted, 0 disagreements");
}

#[test]
fn explains_as_unambiguous_and_linear() {
    explains_clean("ipv4_address");
}

/// A snippet has no scope: a search finds the form inside a longer run. This
/// is the documented behaviour, pinned here so that it cannot surprise.
#[test]
fn a_search_finds_the_form_inside_longer_text() {
    let library = safex_std::StdLoader::new();
    let source = "use ipv4_address from \"safex-std/ipv4\"\n\npattern p:\n    anywhere in the text\n    capture found: ipv4_address\n";
    let pattern = safex_lang::compile_with(
        source,
        None,
        &Default::default(),
        &Default::default(),
        &safex_lang::Modules::from_loader(&library),
    )
    .unwrap();
    let found = pattern.find("256.1.1.1").unwrap().unwrap();
    assert_eq!(found.span, 1..9);
}

#[test]
fn hostile_inputs_stay_linear() {
    for (label, unit) in [
        ("digits", "1"),
        ("dots", "1."),
        ("near", "255.255.255."),
        ("matches", "1.2.3.4 "),
        ("non-ASCII", "é"),
    ] {
        linear(label, "ipv4_address", |n| unit.repeat(n / unit.len()));
    }
}
