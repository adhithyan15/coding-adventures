//! `semantic_version`: SemVer 2.0.0 and its grammar.
//! <https://semver.org/spec/v2.0.0.html>

mod support;

use support::{oracles::semantic_version as oracle, *};

/// The examples of items 9, 10 and 11 of the specification, and the edges of
/// its grammar.
const ACCEPT: &[&str] = &[
    "0.0.0",
    "1.9.0",
    "1.10.0",
    "1.0.0-alpha",
    "1.0.0-alpha.1",
    "1.0.0-alpha.beta",
    "1.0.0-beta.2",
    "1.0.0-beta.11",
    "1.0.0-rc.1",
    "1.0.0-0.3.7",
    "1.0.0-x.7.z.92",
    "1.0.0-x-y-z.--",
    "1.0.0-alpha+001",
    "1.0.0+20130313144700",
    "1.0.0-beta+exp.sha.5114f85",
    "1.0.0+21AF26D3----117B344092BD",
    "1.0.0-01a",
    "1.0.0-0",
    "1.0.0--",
    "99999999999999999999999.0.0",
];
const REJECT: &[&str] = &[
    "",
    "1",
    "1.2",
    "1.2.3.4",
    "01.2.3",
    "1.02.3",
    "1.2.03",
    "v1.2.3",
    "1.2.3-",
    "1.2.3+",
    "1.2.3-01",
    "1.2.3-a..b",
    "1.2.3-.a",
    "1.2.3-a.",
    "1.2.3+a..b",
    "1.2.3+a+b",
    "1.2.3-a_b",
    "1.2.3-é",
    "-1.2.3",
    "1.2.-3",
    "1.2.3 ",
    "1.2.3\n",
    "1..3",
];
const PIECES: &[&str] = &[
    "0", "1", "9", "a", "Z", "-", "+", ".", ".", "01", " ", "_", "é",
];

#[test]
fn conformance() {
    for name in ["semantic_version", "semantic_version_text"] {
        vectors(name, oracle, ACCEPT, REJECT);
    }
}

#[test]
fn agrees_with_the_oracle() {
    // Control: a leading zero let through in a numeric pre-release identifier.
    fn zeros(s: &str) -> bool {
        let (head, build) = s.split_once('+').unwrap_or((s, "b"));
        let (core, pre) = head.split_once('-').unwrap_or((head, "p"));
        let word =
            |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        oracle(core) && pre.split('.').all(word) && build.split('.').all(word)
    }
    differential("semantic_version", oracle, zeros, ACCEPT, PIECES);
    exhaustive(
        "semantic_version",
        oracle,
        &['0', '1', 'a', '.', '-', '+'],
        8,
    );
}

#[test]
fn the_parts_are_captured() {
    let found = search("semantic_version")
        .replace(
            "1.22.333-rc.1+b.05",
            "{value.major}|{value.minor}|{value.patch}|{value.prerelease}|{value.build}",
        )
        .unwrap();
    assert_eq!(found, "1|22|333|rc.1|b.05");
}

#[test]
fn explains_as_unambiguous_and_linear() {
    explains_clean("semantic_version");
}

#[test]
fn hostile_inputs_stay_linear() {
    for (label, unit) in [
        ("digits", "1"),
        ("versions", "1.2.3 "),
        ("near", "1.2."),
        ("non-ASCII", "é"),
    ] {
        linear(label, "semantic_version", |n| unit.repeat(n / unit.len()));
    }
    // The classic backtracking shape: a long identifier that fails at the end.
    linear("long prerelease", "semantic_version", |n| {
        format!("1.0.0-{}!", "0".repeat(n))
    });
    linear("many identifiers", "semantic_version", |n| {
        format!("1.0.0-{}!", "0.".repeat(n / 2))
    });
}
