//! `hex_colour`: CSS Color 4 §5.2.
//! <https://www.w3.org/TR/css-color-4/#hex-notation>

mod support;

use support::{oracles::hex_colour as oracle, *};

/// The four lengths, with values from the examples of §5.2.
const ACCEPT: &[&str] = &[
    "#00ff00",
    "#0000ffcc",
    "#123",
    "#00f",
    "#f00a",
    "#FFFFFF",
    "#AbCdEf12",
    "#000",
];
const REJECT: &[&str] = &[
    "",
    "#",
    "#1",
    "#12",
    "#12345",
    "#1234567",
    "#123456789",
    "#ggg",
    "#12g",
    "123",
    "##123",
    "#123 ",
    " #123",
    "#123\n",
    "0x123456",
    "#-12",
    "#１２３",
    "＃123",
    "red",
];
const PIECES: &[&str] = &["#", "0", "9", "a", "f", "F", "g", "G", " ", "é", "12"];

#[test]
fn conformance() {
    vectors("hex_colour", oracle, ACCEPT, REJECT);
}

#[test]
fn agrees_with_the_oracle() {
    fn any_length(s: &str) -> bool {
        s.strip_prefix('#')
            .is_some_and(|h| (3..=8).contains(&h.len()) && h.bytes().all(|b| b.is_ascii_hexdigit()))
    }
    differential("hex_colour", oracle, any_length, ACCEPT, PIECES);
    exhaustive("hex_colour", oracle, &['#', 'a', '1', 'g'], 10);
}

#[test]
fn explains_as_unambiguous_and_linear() {
    explains_clean("hex_colour");
}

#[test]
fn hostile_inputs_stay_linear() {
    for (label, unit) in [
        ("hashes", "#"),
        ("hex", "#aaaaaaaaaaaaaaaa"),
        ("near", "#12"),
        ("non-ASCII", "é"),
    ] {
        linear(label, "hex_colour", |n| unit.repeat(n / unit.len()));
    }
}
