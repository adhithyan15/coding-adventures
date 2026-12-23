//! `email_address`: WHATWG HTML, "valid email address".
//! <https://html.spec.whatwg.org/multipage/input.html#valid-e-mail-address>

mod support;

use support::{oracles, *};

const L63: &str = "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz0123456789a";

fn accepted() -> Vec<String> {
    let mut all: Vec<String> = [
        "a@b",
        "john.doe@example.com",
        "user+tag@sub.example.co",
        "!#$%&'*+-/=?^_`{|}~@example.org",
        "UPPER@EXAMPLE.ORG",
        "a@127.0.0.1",
        "a@xn--bcher-kva.example",
        "a@a-b.c--d",
    ]
    .map(String::from)
    .to_vec();
    all.push(format!("a@{L63}.{L63}"));
    all.push(format!("{}@example.org", "l".repeat(200)));
    all
}
/// The grammar accepts these; RFC 5322's `dot-atom` does not.
const DOTTED: &[&str] = &[".a@b.co", "a.@b.co", "a..b@c.co", ".@b"];

fn rejected() -> Vec<String> {
    let mut all: Vec<String> = [
        "",
        "@",
        "a@",
        "@b",
        "ab",
        "a@@b",
        "a@b@c",
        "a b@c",
        "a@b c",
        "a@.b",
        "a@b.",
        "a@b..c",
        "a@-b",
        "a@b-",
        "a@b.-c",
        "a@b_c",
        "\"a\"@b",
        "a(comment)@b",
        "a@[127.0.0.1]",
        "é@b.co",
        "a@é.co",
        "a@b\n",
        " a@b",
        "a,b@c",
        "a@b,c",
    ]
    .map(String::from)
    .to_vec();
    all.push(format!("a@{L63}x"));
    all.push(format!("a@ok.{L63}x.ok"));
    all
}

const PIECES: &[&str] = &[
    "a", "b", "1", ".", ".", "-", "@", "+", "_", " ", "\"", "é", "..", "abcdefgh",
];

fn borrowed(all: &[String]) -> Vec<&str> {
    all.iter().map(String::as_str).collect()
}

#[test]
fn conformance() {
    assert_eq!(L63.len(), 63);
    let (yes, no) = (accepted(), rejected());
    let mut with_dots = borrowed(&yes);
    with_dots.extend(DOTTED);
    vectors(
        "email_address",
        oracles::email_address,
        &with_dots,
        &borrowed(&no),
    );
    let mut without = borrowed(&no);
    without.extend(DOTTED);
    vectors(
        "dot_atom_email_address",
        oracles::dot_atom_email_address,
        &borrowed(&yes),
        &without,
    );
    // The capture-free variants: the same vectors.
    vectors(
        "email_address_text",
        oracles::email_address,
        &with_dots,
        &borrowed(&no),
    );
    vectors(
        "dot_atom_email_address_text",
        oracles::dot_atom_email_address,
        &borrowed(&yes),
        &without,
    );
}

#[test]
fn agrees_with_the_oracle() {
    let yes = accepted();
    let mut seeds = borrowed(&yes);
    seeds.extend(DOTTED);
    // Controls: the dot rule dropped, and added.
    differential(
        "email_address",
        oracles::email_address,
        oracles::dot_atom_email_address,
        &seeds,
        PIECES,
    );
    differential(
        "dot_atom_email_address",
        oracles::dot_atom_email_address,
        oracles::email_address,
        &seeds,
        PIECES,
    );
    for (name, oracle) in [
        ("email_address", oracles::email_address as fn(&str) -> bool),
        ("dot_atom_email_address", oracles::dot_atom_email_address),
    ] {
        exhaustive(name, oracle, &['a', '.', '-', '@'], 9);
    }
}

#[test]
fn label_limit_is_63_in_every_place() {
    let pattern = whole("email_address");
    for n in 1..=130 {
        let l = "a".repeat(n);
        for text in [format!("a@{l}"), format!("a@{l}.b"), format!("a@b.{l}")] {
            assert_eq!(accepts(&pattern, &text), n <= 63, "{n}");
        }
    }
}

#[test]
fn the_parts_are_captured() {
    let found = search("email_address")
        .replace("john.doe@example.com", "{value.domain} {value.local}")
        .unwrap();
    assert_eq!(found, "example.com john.doe");
}

#[test]
fn explains_as_unambiguous_and_linear() {
    explains_clean("email_address");
    explains_clean("dot_atom_email_address");
}

#[test]
fn hostile_inputs_stay_linear() {
    for name in ["email_address", "dot_atom_email_address"] {
        for (label, unit) in [
            ("letters", "a"),
            ("labels", "a."),
            ("ats", "a@"),
            ("hyphens", "a-"),
            ("non-ASCII", "é"),
        ] {
            linear(label, name, |n| unit.repeat(n / unit.len()));
        }
        linear("one long domain", name, |n| {
            format!("a@{}", "a.".repeat(n / 2))
        });
    }
}
