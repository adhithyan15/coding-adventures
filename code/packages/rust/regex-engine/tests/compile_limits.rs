//! # The legacy profile's compile limits, at their edges
//!
//! | limit               | value                   |
//! |---------------------|-------------------------|
//! | pattern length      | 65,536 bytes of UTF-8   |
//! | instructions        | 200,000                 |
//! | class ranges        | 4,194,304               |
//!
//! The memory they buy is measured in `compile_memory.rs`.

use regex_engine::checked::{CheckedPattern, CompileLimits};
use regex_engine::{Regex, RegexBuilder};

const LENGTH_LIMIT: usize = 64 * 1024;
const RANGE_LIMIT: usize = 1 << 22;

#[test]
fn pattern_length_is_limited_in_bytes() {
    // Alternation of one literal keeps the program within its own cap.
    let exact = format!("{}(?:)", "a".repeat(LENGTH_LIMIT - 4));
    assert_eq!(exact.len(), LENGTH_LIMIT);
    assert!(Regex::new(&exact).is_ok());

    // `é` is two bytes: the limit is on bytes, not characters.
    for over in [format!("{exact}a"), "é".repeat(LENGTH_LIMIT / 2 + 1)] {
        let error = Regex::new(&over).unwrap_err();
        assert_eq!(error.0, "pattern too large (> 65536 bytes)");
        assert!(RegexBuilder::new(&over)
            .case_insensitive(true)
            .build()
            .is_err());
    }

    // The checked profile takes its source limit from the caller, as before.
    let limits = CompileLimits::default();
    assert!(CheckedPattern::compile("a", limits).is_ok());
}

/// How many ranges `atom` holds, found from the limit itself: the largest
/// number of copies that compiles.
fn most_copies(atom: &str) -> usize {
    let (mut low, mut high) = (1, LENGTH_LIMIT / atom.len());
    while low < high {
        let middle = low + (high - low).div_ceil(2);
        if Regex::new(&atom.repeat(middle)).is_ok() {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}

#[test]
fn class_ranges_are_limited_per_written_atom() {
    // `[acegikmo]` is 8 ranges that cannot merge, so 2^22 / 8 copies would fit,
    // but the length limit comes first. A shorthand is what reaches the limit.
    let copies = most_copies(r"\w");
    let ranges_each = RANGE_LIMIT / copies;
    assert!((600..2_000).contains(&ranges_each), "{ranges_each}");

    let over = r"\w".repeat(copies + 1);
    assert_eq!(
        Regex::new(&over).unwrap_err().0,
        "regex parse error: compiled program too large (> 4194304 character-class ranges)"
    );
    // The same atom inside groups, under flags, or repeated zero times is still
    // written in the pattern, so it still counts.
    for wrapped in [
        format!("(?:{over})"),
        format!("(?i){over}"),
        format!("x(?i){over}"),
        format!("(?:{over}){{0}}"),
    ] {
        assert!(Regex::new(&wrapped).is_err());
    }
    // Repeating does not count again.
    assert!(Regex::new(r"\w{100000}").is_ok());
}

/// Merging a long class while it is read must not change what it matches.
#[test]
fn a_very_long_class_matches_like_its_short_form() {
    let samples: Vec<char> = (0u32..0x3_0000)
        .step_by(7)
        .chain([0x10_FFFF, 'a' as u32, '_' as u32, ' ' as u32, 0x301])
        .filter_map(char::from_u32)
        .collect();
    for (long_item, short) in [
        (r"\w", r"[\w]"),
        (r"\W0-9", r"[\W0-9]"),
        (r"\P{M}\s", r"[\P{M}\s]"),
    ] {
        for negate in ["", "^"] {
            // Far past the 65,536 ranges at which merging starts.
            let long = format!("[{negate}{}]", long_item.repeat(400));
            let short = short.replacen('[', &format!("[{negate}"), 1);
            let (long, short) = (Regex::new(&long).unwrap(), Regex::new(&short).unwrap());
            for c in &samples {
                let text = c.to_string();
                assert_eq!(long.is_match(&text), short.is_match(&text), "{c:?}");
            }
        }
    }
}

/// A repeated class keeps each copy's own `negated` and case settings.
#[test]
fn shared_tables_keep_per_instruction_settings() {
    let regex = Regex::new(r"^(?:[a-c](?i:[a-c])[^a-c]){3}$").unwrap();
    assert!(regex.is_match("aAxbBycCz"));
    assert!(!regex.is_match("AaxbBycCz"));
    assert!(!regex.is_match("aAxbBycCa"));
}
