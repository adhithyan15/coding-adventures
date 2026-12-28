//! Curated compatibility checks for the merged SAFEX13 diagnostic contract.
//!
//! These rows cover only the named-backreference discriminator and the
//! distinction between an ASCII digit escape and a literal U+0000 scalar.
//! They do not establish exact diagnostics for the full SAFEX10 source domain.

use regex_engine::checked::{
    CheckedPattern, CompileError, CompileLimits, DiagnosticId, SourceSpan,
};

#[derive(Clone, Copy)]
struct RejectedCase {
    name: &'static str,
    source: &'static str,
    expected_span: SourceSpan,
}

#[test]
fn curated_diagnostics_follow_the_public_safex13_discriminators() {
    // SAFEX13 § Deterministic recognition and precedence fixes `\k<` at the
    // three-scalar discriminator boundary and ASCII `\0` at two scalars.
    // Expectations here are normative constants; no production parser result
    // is used to calculate an ID or source span.
    let rejected_cases = [
        RejectedCase {
            name: "named backreference discriminator",
            source: r"\k<name>",
            expected_span: SourceSpan {
                start_byte: 0,
                end_byte: 3,
            },
        },
        RejectedCase {
            name: "ASCII zero escape",
            source: r"\0",
            expected_span: SourceSpan {
                start_byte: 0,
                end_byte: 2,
            },
        },
    ];

    for case in rejected_cases {
        let error =
            CheckedPattern::compile(case.source, CompileLimits::default()).expect_err(case.name);
        assert!(
            matches!(error, CompileError::Unsupported { .. }),
            "{}: expected Unsupported, got {error:?}",
            case.name
        );
        assert_eq!(
            error.diagnostic_id().as_str(),
            "SFX-REJ-001",
            "{}",
            case.name
        );
        assert_eq!(
            error.source_span(),
            Some(case.expected_span),
            "{}",
            case.name
        );
    }

    // SAFEX13 § ID mapping distinguishes a literal U+0000 scalar from the
    // rejected two-scalar `\0` spelling. Keep the source as an explicit scalar
    // so this positive control cannot be confused with escape syntax.
    let literal_nul = String::from('\u{0000}');
    let compiled = CheckedPattern::compile(&literal_nul, CompileLimits::default())
        .expect("literal U+0000 is a Unicode scalar literal");
    assert_eq!(
        compiled.is_match(
            &literal_nul,
            regex_engine::checked::MatchMode::FullMatch,
            Default::default()
        ),
        Ok(true)
    );

    // Keep the ID available in the fixture's public type vocabulary as well as
    // checking its stable wire spelling above.
    assert_eq!(
        DiagnosticId::UnsupportedBackreference.as_str(),
        "SFX-REJ-001"
    );
}
