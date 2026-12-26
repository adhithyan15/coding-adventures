//! MIC and key bytes must only be compared in constant time.
//!
//! `==` returns at the first difference, so response time tells a forger how
//! much of a MIC was right. A black-box test cannot see that.
//!
//! A rule that looks for suspicious *names* is beaten by renaming a variable.
//! So this does not look at names: **every** comparison in the crate's code
//! must be on the list below, each of which was reviewed to compare only public
//! values. A new or changed comparison fails until someone adds it here.

const SOURCES: [(&str, &str); 6] = [
    ("counters.rs", include_str!("../src/counters.rs")),
    ("testing.rs", include_str!("../src/testing.rs")),
    ("hazmat.rs", include_str!("../src/hazmat.rs")),
    ("lib.rs", include_str!("../src/lib.rs")),
    ("replay.rs", include_str!("../src/replay.rs")),
    ("seal.rs", include_str!("../src/seal.rs")),
];

const OPERATORS: [&str; 10] = [
    "==",
    "!=",
    ".eq(",
    ".ne(",
    "eq_by(",
    ".cmp(",
    "starts_with",
    "ends_with",
    "strip_prefix",
    "contains(",
];

/// Lengths, counters, levels and flags. No MIC and no key bytes.
const REVIEWED: &[(&str, &str)] = &[
    (
        "counters.rs",
        "Ok(Some(stored)) if stored == value => Ok(()),",
    ),
    ("testing.rs", "if current != expected {"),
    ("hazmat.rs", "if security_level.mic_len() == 0 {"),
    ("lib.rs", "if self.context.security_level.mic_len() == 0 {"),
    ("lib.rs", "if self.context.security_level.mic_len() != 0 {"),
    ("lib.rs", "if mic.len() != mic_len {"),
    ("lib.rs", "let outcome = if mic_len == 0 {"),
    ("lib.rs", "if security_level.mic_len() == 0 {"),
    ("lib.rs", "self.key_count == 0"),
    (
        "lib.rs",
        "if frame_control & frame_reserved != 0 || security_control & security_reserved != 0 {",
    ),
    ("replay.rs", "if level.mic_len() == 0 {"),
    ("seal.rs", "if level.mic_len() == 0 {"),
    (
        "seal.rs",
        "if header.destination.is_some() != header.destination_pan_id.is_some() {",
    ),
    (
        "seal.rs",
        "let network_key = security_control & KEY_IDENTIFIER_MASK == NETWORK_KEY;",
    ),
    ("seal.rs", "if security_control & EXTENDED_NONCE == 0"),
    ("seal.rs", "|| security_control & RESERVED_MASK != 0"),
    ("seal.rs", "|| network_key != key_sequence.is_some()"),
];

/// Every line of code, outside comments and unit tests, that compares.
///
/// The cut is at the unit-test *module*, not at the first `#[cfg(test)]`: a
/// test-only statement inside a function must not hide what follows it.
fn comparisons(source: &str) -> Vec<&str> {
    source
        .split("#[cfg(test)]\nmod tests {")
        .next()
        .unwrap()
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("//"))
        .filter(|line| OPERATORS.iter().any(|operator| line.contains(operator)))
        .collect()
}

#[test]
fn every_comparison_in_the_crate_has_been_reviewed() {
    let found: Vec<(&str, &str)> = SOURCES
        .iter()
        .flat_map(|&(file, source)| comparisons(source).into_iter().map(move |l| (file, l)))
        .collect();
    assert_eq!(found, REVIEWED);
}

/// The MIC is checked by the `aes-ccm` brick, in constant time (it has its own
/// gate for that). This crate must not compare one itself: it hands the
/// received MIC to `open_level`, once, and computes none to compare against.
#[test]
fn the_mic_is_checked_by_the_ccm_brick() {
    let lib = SOURCES[3].1;
    assert_eq!(lib.matches(".open_level(").count(), 1);
    for (file, source) in SOURCES {
        let code = source.split("#[cfg(test)]\nmod tests {").next().unwrap();
        assert!(!code.contains("ct_eq"), "{file}");
    }
}

/// Negative control: a test-only statement does not end the scan.
#[test]
fn an_inline_test_hook_does_not_hide_later_comparisons() {
    let source = "#[cfg(test)]\nhook();\nif a != b {\n#[cfg(test)]\nmod tests {\nx == y";
    assert_eq!(comparisons(source), ["if a != b {"]);
}

/// Negative control: renaming the operands does not get a comparison past.
#[test]
fn a_renamed_variable_does_not_evade_the_gate() {
    let bypass = "let a = &expected[..];\nlet b = received;\nif a != b {";
    assert_eq!(comparisons(bypass), ["if a != b {"]);
    assert_eq!(comparisons("x.iter().eq(y)"), ["x.iter().eq(y)"]);
}
