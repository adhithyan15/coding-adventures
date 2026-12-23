//! `host_name`: RFC 1123 §2.1 with the lengths of RFC 1035 §2.3.4.
//! <https://www.rfc-editor.org/rfc/rfc1123#section-2.1>

mod support;

use support::{oracles::host_name as oracle, *};

/// A name of `n` characters made of labels of at most 32.
fn name_of(n: usize) -> String {
    (0..n)
        .map(|i| if i % 32 == 31 && i + 1 < n { '.' } else { 'a' })
        .collect()
}

const ACCEPT: &[&str] = &[
    "a",
    "example",
    "example.com",
    "a.b.c.d.e",
    "3com.com",
    "xn--bcher-kva.example",
    "a-b.c--d",
    "A.EXAMPLE",
    "1.2.3.4",
    "localhost",
];
const REJECT: &[&str] = &[
    "", ".", "-host", "host-", "a.-b", "a-.b", ".a", "a.", "a..b", "a_b", "a b", "a/b", "a:80",
    "é.com", "a。b", "a\n",
];
const PIECES: &[&str] = &[
    "a",
    "b",
    "1",
    "-",
    ".",
    ".",
    "_",
    " ",
    "é",
    "abcdefghijklmnop",
];

#[test]
fn conformance() {
    vectors("host_name", oracle, ACCEPT, REJECT);
}

#[test]
fn the_limits_at_their_edges() {
    let pattern = whole("host_name");
    for n in 1..=130 {
        let l = "a".repeat(n);
        for text in [l.clone(), format!("{l}.b"), format!("b.{l}")] {
            assert_eq!(accepts(&pattern, &text), n <= 63, "label of {n}");
        }
    }
    for n in 1..=600 {
        let text = name_of(n);
        assert_eq!(accepts(&pattern, &text), n <= 253, "name of {n}");
        assert_eq!(oracle(&text), n <= 253, "oracle, {n}");
    }
}

#[test]
fn agrees_with_the_oracle() {
    // Control: no limit on the whole name.
    fn no_total(s: &str) -> bool {
        s.split('.').all(oracle)
    }
    let long = [name_of(250), name_of(253), name_of(255), "a".repeat(62)];
    let mut seeds: Vec<&str> = ACCEPT.to_vec();
    seeds.extend(long.iter().map(String::as_str));
    differential("host_name", oracle, no_total, &seeds, PIECES);
    exhaustive("host_name", oracle, &['a', '-', '.', '_'], 9);
}

/// The documented limit of a search: the look-ahead refuses a long run at its
/// start, and a later part of it still matches.
#[test]
fn a_search_can_match_the_tail_of_a_long_run() {
    let found = search("host_name").find(&name_of(300)).unwrap().unwrap();
    assert_eq!(found.span, 47..300);
}

#[test]
fn explains_as_unambiguous_and_linear() {
    explains_clean("host_name");
}

/// The look-ahead costs up to 254 characters at each start, so a search is
/// linear with a large factor and can reach its step budget, which is then a
/// typed error.
#[test]
fn hostile_inputs_stay_linear() {
    for (label, unit) in [
        ("letters", "a"),
        ("labels", "a."),
        ("names", "example.com "),
        ("hyphens", "a-"),
        ("non-ASCII", "é"),
    ] {
        linear(label, "host_name", |n| unit.repeat(n / unit.len()));
    }
}
