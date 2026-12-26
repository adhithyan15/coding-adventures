//! MIC and key bytes must only be compared in constant time.
//!
//! `==` on two byte strings returns at the first difference, so response time
//! tells a forger how much of a MIC was right. A black-box test cannot see
//! that, so this reads the source.

/// The files that see MIC or key bytes (`counters.rs` and `fake.rs` hold
/// only counters).
const SOURCES: [&str; 2] = [
    include_str!("../src/lib.rs"),
    include_str!("../src/replay.rs"),
];

/// Names that hold MIC or key bytes.
const SECRETS: [&str; 6] = [
    "mic",
    "expected",
    "tag",
    "key",
    "bytes",
    "expose_for_crypto",
];

/// Code outside comments and the unit-test module.
fn code_lines(source: &str) -> impl Iterator<Item = &str> {
    source
        .split("#[cfg(test)]")
        .next()
        .unwrap()
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
}

fn compares_a_secret(line: &str) -> bool {
    // Lengths are public.
    let line = ["mic.len() != mic_len", "mic_len == 0", "mic_len != 0"]
        .iter()
        .fold(line.to_string(), |line, public| line.replace(public, ""));
    [
        "==",
        "!=",
        ".eq(",
        ".ne(",
        ".cmp(",
        "starts_with",
        "ends_with",
    ]
    .iter()
    .any(|op| line.contains(op))
        && line
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|word| SECRETS.contains(&word))
}

#[test]
fn the_mic_is_compared_with_ct_eq() {
    let calls = code_lines(SOURCES[0])
        .filter(|line| line.contains("!ct_eq(&expected, mic)"))
        .count();
    assert_eq!(calls, 1);
}

#[test]
fn no_secret_is_compared_with_an_ordinary_operator() {
    for source in SOURCES {
        let offending: Vec<&str> = code_lines(source)
            .filter(|line| compares_a_secret(line))
            .collect();
        assert!(offending.is_empty(), "{offending:#?}");
    }
}

#[test]
fn the_gate_catches_the_obvious_mistakes() {
    for line in [
        "if expected != mic {",
        "if expected.as_slice() == mic {",
        "if self.key.expose_for_crypto() == other {",
        "mic.eq(&expected)",
    ] {
        assert!(compares_a_secret(line), "{line}");
    }
    assert!(!compares_a_secret("if mic.len() != mic_len {"));
}
