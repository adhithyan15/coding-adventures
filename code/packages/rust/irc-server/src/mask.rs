//! Ban masks: `nick!user@host` patterns with `*` and `?`.
//!
//! ## Why not the obvious recursive matcher
//!
//! "`*` matches nothing, or one character and then `*` again" is four lines of
//! recursion, and exponential on a pattern like `*a*a*a*a*b`.  A channel
//! operator chooses the pattern and every `JOIN` runs it, so that is a denial
//! of service (CWE-1333).
//!
//! ## What is done instead
//!
//! The pattern is run as a small state machine that is in *several* states at
//! once.  State `i` means "the first `i` pattern characters can have matched
//! the text read so far".  A set of states is one bit each in a `u128`, so a
//! whole step is a few shifts and masks, whatever the pattern looks like.
//!
//! ```text
//!   pattern  a * b          states  0 -a-> 1 -(*)-> 2 -b-> 3
//!                                        star: state 1 may stay, or move on
//!   read ""      {0}
//!   read "a"     {1, 2}
//!   read "ax"    {1, 2}
//!   read "axb"   {1, 2, 3}  -> 3 is the end: a match
//! ```
//!
//! Building the machine is linear in the pattern, and each text character
//! costs the same small amount, so the total is linear in both.

use std::collections::HashMap;

/// Longest mask, in bytes of its lower-cased form.  One bit of the `u128` is
/// needed per pattern character, and one more for the end state.
pub const MAX_BAN_MASK_BYTES: usize = 127;

/// Fill in the parts of a mask that were left out, and lower-case it.
///
/// | typed     | stored      |
/// |-----------|-------------|
/// | `bob`     | `bob!*@*`   |
/// | `u@host`  | `*!u@host`  |
/// | `bob!u`   | `bob!u@*`   |
/// | `a!b@c`   | `a!b@c`     |
pub fn complete_mask(mask: &str) -> String {
    let mask = mask.to_lowercase();
    match (mask.contains('!'), mask.contains('@')) {
        (true, true) => mask,
        (true, false) => format!("{mask}@*"),
        (false, true) => format!("*!{mask}"),
        (false, false) => format!("{mask}!*@*"),
    }
}

/// Does `mask` match all of `subject`, ignoring letter case?
///
/// A mask too long for the matcher counts as matching: this decides who is
/// kept *out*.  `MODE` never stores one.
pub fn mask_matches(mask: &str, subject: &str) -> bool {
    // Bit i of `star` is set when pattern character i is `*`; `literal[c]`
    // has the bits where it is `c`; `any` the bits where it is `?`.
    let (mut star, mut any, mut len) = (0u128, 0u128, 0u32);
    let mut literal: HashMap<char, u128> = HashMap::new();
    let mut previous = None;
    for c in mask.to_lowercase().chars() {
        // `**` means the same as `*`, and one `*` needs only one empty step.
        if c == '*' && previous == Some('*') {
            continue;
        }
        previous = Some(c);
        if len == MAX_BAN_MASK_BYTES as u32 {
            return true;
        }
        match c {
            '*' => star |= 1 << len,
            '?' => any |= 1 << len,
            _ => *literal.entry(c).or_default() |= 1 << len,
        }
        len += 1;
    }

    // A `*` may match nothing, so reaching it also reaches what follows.
    let skip_stars = |states: u128| states | ((states & star) << 1);
    let mut states = skip_stars(1);
    for c in subject.to_lowercase().chars() {
        let advance = any | literal.get(&c).copied().unwrap_or(0);
        states = skip_stars(((states & advance) << 1) | (states & star));
        if states == 0 {
            return false;
        }
    }
    states & (1 << len) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The obvious definition, slow but plainly right: the test's oracle.
    fn oracle(mask: &[char], text: &[char]) -> bool {
        match mask.split_first() {
            None => text.is_empty(),
            Some(('*', rest)) => {
                oracle(rest, text) || (!text.is_empty() && oracle(mask, &text[1..]))
            }
            Some((&m, rest)) => match text.split_first() {
                Some((&t, tail)) => (m == '?' || m == t) && oracle(rest, tail),
                None => false,
            },
        }
    }

    #[test]
    fn examples() {
        for (mask, subject) in [
            ("", ""),
            ("*", ""),
            ("**", "anything"),
            ("a?c", "abc"),
            ("*!*@10.0.0.*", "bob!u@10.0.0.7"),
            ("BOB!*@*", "bob!u@h"),
            ("é?*", "Éx"),
        ] {
            assert!(mask_matches(mask, subject), "{mask} {subject}");
        }
        for (mask, subject) in [("", "a"), ("?", ""), ("a*b", "a"), ("*!*@h", "n!u@hh")] {
            assert!(!mask_matches(mask, subject), "{mask} {subject}");
        }
    }

    #[test]
    fn cwe1333_property_agrees_with_the_recursive_oracle_on_short_inputs() {
        let mut seed = 0x22884_u64;
        let mut word = |alphabet: &[char]| {
            let mut next = |bound: u64| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                seed % bound
            };
            (0..next(8))
                .map(|_| alphabet[next(alphabet.len() as u64) as usize])
                .collect::<Vec<char>>()
        };
        let mut matched = 0;
        for _ in 0..200_000 {
            let mask = word(&['a', 'b', '!', '*', '?']);
            let text = word(&['a', 'b', '!']);
            let expected = oracle(&mask, &text);
            matched += usize::from(expected);
            let mask: String = mask.iter().collect();
            let text: String = text.iter().collect();
            assert_eq!(mask_matches(&mask, &text), expected, "{mask:?} {text:?}");
        }
        // Both answers occur often, so the agreement means something.
        assert!(matched > 10_000 && matched < 190_000, "{matched}");
    }

    #[test]
    fn the_longest_mask_still_works_and_a_longer_one_fails_closed() {
        let longest = "a".repeat(MAX_BAN_MASK_BYTES);
        assert!(mask_matches(&longest, &longest));
        assert!(!mask_matches(&longest, &longest[1..]));
        assert!(mask_matches(&"a".repeat(MAX_BAN_MASK_BYTES + 1), "b"));
    }

    #[test]
    fn cwe1333_pathological_patterns_take_bounded_time() {
        // Exponential for a backtracking matcher: many stars, no final match.
        let mask = "*a".repeat(63) + "b";
        let subject = "a".repeat(100_000);
        let started = std::time::Instant::now();
        for _ in 0..20 {
            assert!(!mask_matches(&mask, &subject));
        }
        // Two million steps; generous for a slow, unoptimised build.
        assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
    }

    #[test]
    fn completion() {
        assert_eq!(complete_mask("Bob"), "bob!*@*");
        assert_eq!(complete_mask("u@h"), "*!u@h");
        assert_eq!(complete_mask("n!u"), "n!u@*");
        assert_eq!(complete_mask("a!b@c"), "a!b@c");
    }
}
