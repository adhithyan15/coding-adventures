//! [`TokenizerLimits`]: how much input is accepted and how many diagnostics
//! are kept.

// Test code may relax the library's no-panic and numeric sets (BR10 §3.9).
#![allow(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::panic,
    clippy::string_slice,
    clippy::unwrap_used
)]

mod support;

use state_machine_tokenizer::{
    Diagnostic, Tokenizer, TokenizerError, TokenizerLimits, DEFAULT_MAX_DIAGNOSTICS,
    DEFAULT_MAX_INPUT_BYTES,
};
use support::markup_machine;

fn limited(max_input_bytes: usize, max_diagnostics: usize) -> Tokenizer {
    Tokenizer::new(markup_machine()).with_limits(TokenizerLimits {
        max_input_bytes,
        max_diagnostics,
    })
}

#[test]
fn the_defaults_are_the_documented_ones() {
    let limits = Tokenizer::new(markup_machine()).limits();
    assert_eq!(limits, TokenizerLimits::default());
    assert_eq!(limits.max_input_bytes, 64 * 1024 * 1024);
    assert_eq!(limits.max_input_bytes, DEFAULT_MAX_INPUT_BYTES);
    assert_eq!(limits.max_diagnostics, 4096);
    assert_eq!(limits.max_diagnostics, DEFAULT_MAX_DIAGNOSTICS);
}

/// CWE-400: the input a stream may hold is exact, counted in bytes across
/// chunks, and a refused chunk changes nothing.
#[test]
fn cwe_400_input_is_accepted_to_the_limit_and_not_past_it() {
    let refused = Err(TokenizerError::LimitExceeded { max_input_bytes: 6 });

    // Exactly the limit, in one chunk and in three; `é` is two bytes.
    assert_eq!(limited(6, 0).push("abcdef"), Ok(()));
    let mut tokenizer = limited(6, 0);
    for chunk in ["ab", "é", "cd", ""] {
        assert_eq!(tokenizer.push(chunk), Ok(()), "{chunk}");
    }
    // One past it.
    assert_eq!(tokenizer.push("x"), refused);
    assert_eq!(limited(6, 0).push("abcdefg"), refused);
    assert_eq!(limited(6, 0).push("abcdé\u{e9}"), refused);

    // Nothing of a refused chunk was read, and the stream can still end.
    let position = tokenizer.position();
    assert_eq!(tokenizer.push("<a>"), refused);
    assert_eq!(tokenizer.position(), position);
    assert_eq!(tokenizer.finish(), Ok(()));
    assert_eq!(tokenizer.drain_tokens().len(), 2);

    // `reset` starts a new stream.
    tokenizer.reset();
    assert_eq!(tokenizer.push("abcdef"), Ok(()));

    // A refusal sticks: a later chunk that would fit is refused too, so the
    // stream cannot continue with a hole in it.
    let mut tokenizer = limited(6, 0);
    assert_eq!(tokenizer.push("abc"), Ok(()));
    assert_eq!(tokenizer.push("defg"), refused);
    for chunk in ["d", ""] {
        assert_eq!(tokenizer.push(chunk), refused, "{chunk}");
    }
    tokenizer.reset();
    assert_eq!(tokenizer.push("d"), Ok(()));

    // Zero refuses every non-empty chunk.
    assert_eq!(limited(0, 0).push(""), Ok(()));
    assert_eq!(
        limited(0, 0).push("a"),
        Err(TokenizerError::LimitExceeded { max_input_bytes: 0 })
    );
    assert_eq!(
        TokenizerError::LimitExceeded { max_input_bytes: 6 }.to_string(),
        "input exceeds the limit of 6 bytes"
    );

    // Control: with the limit raised, the same input is accepted.
    assert_eq!(limited(7, 0).push("abcdefg"), Ok(()));
}

/// CWE-770: diagnostics past the cap are counted, not stored. Both kinds of
/// site are covered: a definition's `parse_error` and the runtime's own
/// duplicate-attribute report.
#[test]
fn cwe_770_diagnostics_past_the_cap_are_counted_and_not_stored() {
    let lex = |cap: usize, nuls: usize| {
        let mut tokenizer = limited(usize::MAX, cap);
        tokenizer.push(&"\0".repeat(nuls)).expect("accepted");
        tokenizer.push("<a k k>").expect("accepted");
        tokenizer.finish().expect("finished");
        tokenizer
    };
    for (cap, nuls) in [(0, 3), (3, 1), (3, 2), (3, 3), (3, 1_000)] {
        let mut tokenizer = lex(cap, nuls);
        let reported = nuls + 1;
        assert_eq!(tokenizer.diagnostics().len(), reported.min(cap));
        assert_eq!(
            tokenizer.diagnostics_dropped(),
            reported.saturating_sub(cap)
        );
        assert_eq!(
            tokenizer.diagnostic_count("unexpected-null-character"),
            nuls
        );
        assert_eq!(tokenizer.diagnostic_count("duplicate-attribute"), 1);
        assert_eq!(tokenizer.diagnostic_count("never-reported"), 0);
        tokenizer.reset();
        assert_eq!(tokenizer.diagnostics_dropped(), 0);
        assert_eq!(tokenizer.diagnostic_count("duplicate-attribute"), 0);
    }
    // The tokens do not depend on the cap.
    assert_eq!(
        lex(0, 50).drain_tokens(),
        lex(usize::MAX, 50).drain_tokens()
    );

    // Control: with the cap raised, every one is stored.
    assert_eq!(lex(usize::MAX, 1_000).diagnostics().len(), 1_001);
}

/// CWE-789: the limits are a caller's numbers; neither is reserved up front.
#[test]
fn cwe_789_enormous_limits_reserve_nothing() {
    // Control: reserving such a cap cannot succeed.
    assert!(Vec::<Diagnostic>::new().try_reserve(usize::MAX).is_err());
    assert!(String::new().try_reserve(usize::MAX).is_err());

    let mut tokenizer = limited(usize::MAX, usize::MAX);
    tokenizer.push("a\0").expect("accepted");
    assert_eq!(tokenizer.finish(), Ok(()));
    assert_eq!(tokenizer.diagnostics().len(), 1);
}
