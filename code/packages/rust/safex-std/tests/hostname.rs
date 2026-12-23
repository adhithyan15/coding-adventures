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
    "localhost",
    "a.b1",
    "1.2.3.a",
    "xn--p1ai",
    "0x7f000001.example",
];
const REJECT: &[&str] = &[
    "",
    ".",
    "-host",
    "host-",
    "a.-b",
    "a-.b",
    ".a",
    "a.",
    "a..b",
    "a_b",
    "a b",
    "a/b",
    "a:80",
    "é.com",
    "a。b",
    "a\n",
    // IP address forms. RFC 1123 §2.1: "a valid host name can never have the
    // dotted-decimal form #.#.#.#"; a WHATWG URL parser also reads the last
    // two shapes as 127.0.0.1.
    "1.2.3.4",
    "127.0.0.1",
    "169.254.169.254",
    "999.999.999.999",
    "999",
    "2130706433",
    "010.010.010.010",
    "0x7f.0.0.1",
    "0x7f000001",
    "a.1b",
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
    // Controls: no limit on the whole name; and a last label that need only
    // *hold* a letter, which would let `0x7f000001` through.
    fn no_total(s: &str) -> bool {
        s.split('.').all(oracle)
    }
    fn any_letter_last(s: &str) -> bool {
        oracle(s)
            || oracle(&format!("{s}.a"))
                && s.rsplit('.')
                    .next()
                    .is_some_and(|l| l.bytes().any(|b| b.is_ascii_alphabetic()))
    }
    let long = [name_of(250), name_of(253), name_of(255), "a".repeat(62)];
    let mut seeds: Vec<&str> = ACCEPT.to_vec();
    seeds.extend(long.iter().map(String::as_str));
    differential("host_name", oracle, no_total, &seeds, PIECES);
    differential("host_name", oracle, any_letter_last, &seeds, PIECES);
    exhaustive("host_name", oracle, &['a', '1', '-', '.', '_'], 9);
    // The shapes of a hexadecimal or octal address.
    exhaustive("host_name", oracle, &['0', '7', 'x', 'f', '.'], 9);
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

/// The figures the README gives for a search over a long run of name
/// characters: about 1,274 metered steps a byte, so about 157,000 bytes
/// complete under the default budgets. Here 147,456 bytes do and 163,840 do
/// not; `tests/costs.rs` pins the boundary more closely.
#[test]
fn the_cost_of_a_search_over_a_long_run() {
    let pattern = search("host_name");
    let text = "a".repeat(147_456);
    let (_, usage) = pattern.checked.find_all_with_usage(&text).unwrap();
    let per_byte = usage.steps / text.len() as u64;
    assert!((1_250..=1_300).contains(&per_byte), "{per_byte}");
    assert!(pattern.find_all(&"a".repeat(163_840)).is_err());
}

/// The 253 limit is a look-ahead over name characters, so text that follows
/// the name and is made of them counts against it.
#[test]
fn the_limit_counts_name_characters_after_the_name() {
    let source = "use host_name from \"safex-std/hostname\"\n\n\
                  pattern p:\n    whole text\n    host_name\n    \".z\"\n";
    let library = safex_std::StdLoader::new();
    let pattern = safex_lang::compile_with(
        source,
        None,
        &Default::default(),
        &Default::default(),
        &safex_lang::Modules::from_loader(&library),
    )
    .unwrap();
    // A name of 251 and ".z" make 253; a name of 252 is refused.
    for (name, expected) in [(251, true), (252, false), (253, false)] {
        let text = format!("{}.z", name_of(name));
        assert!(accepts(&whole("host_name"), &name_of(name)));
        assert_eq!(accepts(&pattern, &text), expected, "{name}");
    }
}
