//! # Compiling a pattern finishes quickly
//!
//! A repetition can ask for a lot of copies of very little. The instruction cap
//! stops the ones that write instructions; these check the ones that write none,
//! or few, and that the answers stay right.
//!
//! The limit is wall-clock and deliberately generous: each case takes
//! milliseconds, and took from seconds to hours when bodies were recompiled.

use regex_engine::checked::{CheckedPattern, CompileLimits};
use regex_engine::{Regex, RegexBuilder};
use std::time::{Duration, Instant};

fn timed(pattern: &str) -> Result<Regex, regex_engine::Error> {
    let start = Instant::now();
    let result = Regex::new(pattern);
    let took = start.elapsed();
    assert!(
        took < Duration::from_secs(1),
        "{:.60} ({} bytes) took {took:?}",
        pattern,
        pattern.len()
    );
    result
}

#[test]
fn repeating_an_empty_body_is_not_work() {
    for pattern in [
        "(?:){100000}",
        "(?:){100000,}",
        "(?:){0,100000}",
        "(?:){100000,100000}",
        "(?:(?:){100000}){100000}",
        "(?:(?:(?:){100000}){100000}){100000}",
        "(?:(?:(?:)){100000}(?:)){100000}",
        "(?:a{0}){100000}",
        "(?:(?:x{100000}){0}){100000}",
        "(?i:(?:){100000}){100000}",
    ] {
        let regex = timed(pattern).unwrap_or_else(|error| panic!("{pattern}: {error}"));
        assert!(regex.is_match(""), "{pattern}");
        assert_eq!(regex.find("a").map(|m| m.end()), Some(0), "{pattern}");
    }
    // Many such repetitions side by side add up to nothing, too.
    assert!(timed(&"(?:){100000}".repeat(5_000)).is_ok());
    // A bound past the parser's limit is refused before anything is compiled.
    assert!(timed("(?:){4294967295}").is_err());
}

#[test]
fn a_large_body_that_writes_little_is_read_once() {
    let empties = "(?:)".repeat(16_000);
    for (pattern, text) in [
        (format!("^(?:a{empties}){{100000}}$"), "a".repeat(100_000)),
        (format!("^(?:{empties}){{0,100000}}$"), String::new()),
        (format!("^(?:a{empties}){{2,}}$"), "aaa".to_string()),
    ] {
        let regex = timed(&pattern).unwrap();
        // Matching is pattern x text, so only the short texts are run.
        if text.len() < 10 {
            assert!(regex.is_match(&text));
            assert!(!regex.is_match("b"));
        }
    }
}

/// An assertion writes an instruction per copy, so the instruction cap stops a
/// repetition of one.
#[test]
fn repeated_assertions_are_stopped_by_the_instruction_cap() {
    for pattern in [
        "(?:^){100000}",
        r"(?:\b){100000}",
        r"(?:\b){0,50000}",
        "(?:$){100000,}",
    ] {
        assert!(timed(pattern).is_ok(), "{pattern}");
    }
    for pattern in [
        "(?:(?:^){100000}){100000}",
        // A split and a `\b` per copy: just past the cap.
        r"(?:\b){0,100000}",
        r"(?:(?:\b){100000}){100000}",
        r"(?:(?:\b){0,100000}){100000}",
        "(?:(){100000}){100000}",
    ] {
        let error = timed(pattern).unwrap_err();
        assert!(error.0.contains("compiled program too large"), "{error}");
    }
}

#[test]
fn matching_is_unchanged() {
    let empty = Regex::new("(?:){3}").unwrap();
    assert!(empty.is_match("") && empty.is_match("a"));
    let start = Regex::new("(?:^){2}a").unwrap();
    assert!(start.is_match("ab") && !start.is_match("ba"));
    let boundary = Regex::new(r"(?:\b){3}cat").unwrap();
    assert!(boundary.is_match("a cat") && !boundary.is_match("concat"));

    // Copies carry their own jump targets, groups, classes and flags.
    let copies = Regex::new(r"^(?:(a|bc*)[0-9]){3}$").unwrap();
    let found = copies.captures("a1bcc2b3").unwrap();
    assert_eq!(found.get(1).unwrap().as_str(), "b");
    assert!(!copies.is_match("a1bcc2b"));
    let lazy = Regex::new("(?:x+?y?){2,4}?z").unwrap();
    assert_eq!(lazy.find("xxyxz").map(|m| m.as_str()), Some("xxyxz"));
    let folded = RegexBuilder::new("^(?:k|.){2,}$")
        .case_insensitive(true)
        .build()
        .unwrap();
    assert!(folded.is_match("kK\u{212A}") && !folded.is_match("k"));
}

/// The checked profile compiles through the same emitter, which must still
/// write exactly the instructions it counted beforehand.
#[test]
fn checked_profile_accepts_nested_repetitions() {
    for pattern in ["(a|bc*){3}", "((a?){2,4}b){3}", "(a{2,}|b){0,3}", "(^){3}a"] {
        assert!(
            CheckedPattern::compile(pattern, CompileLimits::default()).is_ok(),
            "{pattern}"
        );
    }
}
