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

/// Where the scan of a file stops.
const UNIT_TESTS: &str = "#[cfg(test)]\nmod tests {";

/// The part of a file before its unit-test module, or why the file cannot be
/// cut safely.
///
/// The cut is at the unit-test *module*, not at the first `#[cfg(test)]`: a
/// test-only statement inside a function must not hide what follows it. A text
/// match alone could be fooled into cutting too early, so the match must really
/// look like the module that ends the file:
///
/// * it appears at most once;
/// * after it, the only non-blank line starting in column 0 is the module's
///   closing `}`, and that is the last non-blank line. An early `mod tests`,
///   or the same text inside a block comment or a multi-line string, is
///   followed by more code and breaks this;
/// * the file has no block comment, which could hide the text with everything
///   after it indented.
///
/// This is a reading of the text, not a parser: it relies on the sources being
/// laid out as rustfmt lays them out.
fn production(source: &str) -> Result<&str, &'static str> {
    if source.contains("/*") {
        return Err("a block comment");
    }
    let mut parts = source.split(UNIT_TESTS);
    let before = parts.next().unwrap_or("");
    let Some(tests) = parts.next() else {
        return Ok(before);
    };
    if parts.next().is_some() {
        return Err("the unit-test marker appears twice");
    }
    let outdented: Vec<&str> = tests
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with(char::is_whitespace))
        .collect();
    let last = tests.lines().rfind(|line| !line.trim().is_empty());
    if outdented != ["}"] || last != Some("}") {
        return Err("the unit-test module does not end the file");
    }
    Ok(before)
}

/// Every line of code, outside comments and unit tests, that compares.
fn comparisons(source: &str) -> Result<Vec<&str>, &'static str> {
    Ok(production(source)?
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("//"))
        .filter(|line| OPERATORS.iter().any(|operator| line.contains(operator)))
        .collect())
}

#[test]
fn every_comparison_in_the_crate_has_been_reviewed() {
    let found: Vec<(&str, &str)> = SOURCES
        .iter()
        .flat_map(|&(file, source)| {
            let found = comparisons(source).unwrap_or_else(|why| panic!("{file}: {why}"));
            found.into_iter().map(move |line| (file, line))
        })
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
        let code = production(source).unwrap_or_else(|why| panic!("{file}: {why}"));
        assert!(!code.contains("ct_eq"), "{file}");
    }
}

/// Negative control: a test-only statement does not end the scan.
#[test]
fn an_inline_test_hook_does_not_hide_later_comparisons() {
    let source = "#[cfg(test)]\nhook();\nif a != b {\n#[cfg(test)]\nmod tests {\n    x == y\n}\n";
    assert_eq!(comparisons(source), Ok(vec!["if a != b {"]));
}

/// Negative controls: text that would cut the scan short is refused, whether it
/// is a real module that does not end the file or only looks like one.
#[test]
fn a_misplaced_unit_test_marker_is_refused() {
    let secret = "fn leak(a: &[u8], b: &[u8]) -> bool {\n    a == b\n}\n";
    let early = format!("#[cfg(test)]\nmod tests {{\n}}\n{secret}");
    let commented = format!("/*\n#[cfg(test)]\nmod tests {{\n*/\n{secret}");
    let quoted = format!("const S: &str = \"\n#[cfg(test)]\nmod tests {{\n\";\n{secret}");
    let twice = "#[cfg(test)]\nmod tests {\n}\n#[cfg(test)]\nmod tests {\n}\n";
    for bad in [&early, &commented, &quoted, twice] {
        assert!(comparisons(bad).is_err(), "accepted: {bad}");
    }
    // The block-comment rule alone, for a comment closed by an indented line.
    let indented = "impl X {\n/*\n#[cfg(test)]\nmod tests {\n    */\n    a == b\n}\n";
    assert_eq!(comparisons(indented), Err("a block comment"));
    // And the layout rule alone, without the block-comment one.
    for bad in [&early, &quoted] {
        assert_eq!(
            comparisons(bad),
            Err("the unit-test module does not end the file")
        );
    }
}

/// Negative control: renaming the operands does not get a comparison past.
#[test]
fn a_renamed_variable_does_not_evade_the_gate() {
    let bypass = "let a = &expected[..];\nlet b = received;\nif a != b {";
    assert_eq!(comparisons(bypass), Ok(vec!["if a != b {"]));
    assert_eq!(comparisons("x.iter().eq(y)"), Ok(vec!["x.iter().eq(y)"]));
}
