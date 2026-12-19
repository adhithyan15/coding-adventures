use regex_engine::checked::{
    CheckedPattern, CompileError, CompileLimits, DiagnosticId, MatchLimits, MatchMode, SourceSpan,
};
use std::time::Instant;

const SCALAR_TOTAL: u64 = 1_112_064;
const UTF8_WIDTH_TOTALS: [u64; 4] = [128, 1_920, 61_440, 1_048_576];
const MAX_WITNESSES: usize = 16;

#[derive(Default)]
struct Counts {
    scalars_visited: u64,
    scalars_complete: u64,
    utf8_widths: [u64; 4],
    compile_attempts: u64,
    compile_successes: u64,
    diagnostic_errors: u64,
    resource_errors: u64,
    unexpected_compile_errors: u64,
    boolean_calls: u64,
    boolean_completed: u64,
    offset_cases: u64,
    offset_passes: u64,
    mismatches: u64,
    witnesses: Vec<String>,
}

impl Counts {
    fn new() -> Self {
        Self {
            witnesses: Vec::with_capacity(MAX_WITNESSES),
            ..Self::default()
        }
    }

    fn issue(&mut self, scalar: Option<u32>, family: &'static str, detail: String) {
        self.mismatches = self
            .mismatches
            .checked_add(1)
            .expect("mismatch counter overflow");
        if self.witnesses.len() < MAX_WITNESSES {
            let scalar = scalar
                .map(|value| format!("U+{value:04X}"))
                .unwrap_or_else(|| "global".to_owned());
            self.witnesses.push(format!("{scalar} {family}: {detail}"));
        }
    }

    fn increment(counter: &mut u64) {
        *counter = counter
            .checked_add(1)
            .expect("qualification counter overflow");
    }
}

/// Independent outside-class SafeX source quoting. This is intentionally a
/// code-point table, not the production parser's escape helper.
fn quote_literal(scalar: char) -> String {
    let mut source = String::with_capacity(scalar.len_utf8() + 1);
    if matches!(
        scalar,
        '.' | '^' | '$' | '|' | '?' | '*' | '+' | '{' | '}' | '(' | ')' | '[' | ']' | '\\' | '-'
    ) {
        source.push('\\');
    }
    source.push(scalar);
    source
}

/// Independent class-item quoting for the exact standalone class escapes.
fn quote_class_item(scalar: char) -> String {
    let mut source = String::with_capacity(scalar.len_utf8() + 1);
    if matches!(scalar, ']' | '\\' | '-' | '^') {
        source.push('\\');
    }
    source.push(scalar);
    source
}

fn next_scalar(scalar: u32) -> char {
    let next = if scalar == 0x10_FFFF { 0 } else { scalar + 1 };
    let next = if next == 0xD800 { 0xE000 } else { next };
    char::from_u32(next).expect("next scalar skips the surrogate range")
}

fn candidate_agrees(expected: bool, actual: bool) -> bool {
    expected == actual
}

fn span_agrees(expected: SourceSpan, actual: SourceSpan) -> bool {
    expected == actual
}

fn compile(
    source: &str,
    scalar: u32,
    family: &'static str,
    counts: &mut Counts,
) -> Option<CheckedPattern> {
    Counts::increment(&mut counts.compile_attempts);
    match CheckedPattern::compile(source, CompileLimits::default()) {
        Ok(pattern) => {
            Counts::increment(&mut counts.compile_successes);
            Some(pattern)
        }
        Err(error) => {
            if matches!(error, CompileError::ResourceLimitExceeded { .. }) {
                Counts::increment(&mut counts.resource_errors);
            } else {
                Counts::increment(&mut counts.unexpected_compile_errors);
            }
            counts.issue(
                Some(scalar),
                family,
                format!("unexpected compile error: {error:?}"),
            );
            None
        }
    }
}

fn check_match(
    pattern: &CheckedPattern,
    text: &str,
    mode: MatchMode,
    expected: bool,
    scalar: u32,
    family: &'static str,
    counts: &mut Counts,
) {
    Counts::increment(&mut counts.boolean_calls);
    match pattern.is_match(text, mode, MatchLimits::default()) {
        Ok(actual) => {
            Counts::increment(&mut counts.boolean_completed);
            if !candidate_agrees(expected, actual) {
                counts.issue(
                    Some(scalar),
                    family,
                    format!("{mode:?} expected {expected}, got {actual}"),
                );
            }
        }
        Err(error) => {
            // All generated inputs are at most a few UTF-8 bytes, but every
            // unexpected runtime refusal remains a resource failure.
            Counts::increment(&mut counts.resource_errors);
            counts.issue(
                Some(scalar),
                family,
                format!("unexpected match error: {error:?}"),
            );
        }
    }
}

fn check_offset(source: &str, prefix_bytes: usize, scalar: u32, counts: &mut Counts) -> bool {
    Counts::increment(&mut counts.compile_attempts);
    Counts::increment(&mut counts.offset_cases);
    let result = CheckedPattern::compile(source, CompileLimits::default());
    let expected_span = SourceSpan {
        start_byte: prefix_bytes,
        end_byte: prefix_bytes + 2,
    };
    match result {
        Err(error) => {
            if matches!(error, CompileError::ResourceLimitExceeded { .. }) {
                Counts::increment(&mut counts.resource_errors);
                counts.issue(Some(scalar), "offset", format!("resource error: {error:?}"));
                return false;
            }
            Counts::increment(&mut counts.diagnostic_errors);
            let span = error.source_span();
            let marker_slice_matches = span.is_some_and(|span| {
                source.is_char_boundary(span.start_byte)
                    && source.is_char_boundary(span.end_byte)
                    && source.get(span.start_byte..span.end_byte) == Some(r"\q")
            });
            let matches_contract = matches!(error, CompileError::Unsupported { .. })
                && error.diagnostic_id() == DiagnosticId::UnsupportedEscape
                && span == Some(expected_span)
                && marker_slice_matches;
            if matches_contract {
                Counts::increment(&mut counts.offset_passes);
                true
            } else {
                counts.issue(
                    Some(scalar),
                    "offset",
                    format!(
                        "expected SFX-REJ-004 {expected_span:?}, got {} {span:?}",
                        error.diagnostic_id().as_str()
                    ),
                );
                false
            }
        }
        Ok(_) => {
            Counts::increment(&mut counts.compile_successes);
            counts.issue(Some(scalar), "offset", "marker source compiled".to_owned());
            false
        }
    }
}

fn in_domain(scalar: u32) -> bool {
    scalar <= 0x10_FFFF && !(0xD800..=0xDFFF).contains(&scalar)
}

fn run_scalar(scalar: u32, dot: &CheckedPattern, counts: &mut Counts) {
    let value = char::from_u32(scalar).expect("domain enumeration yields Unicode scalars");
    let different = next_scalar(scalar);
    let value_text = value.to_string();
    let different_text = different.to_string();
    let surrounding = format!("\n{value}\n");
    let literal_source = quote_literal(value);
    let class_item = quote_class_item(value);
    let positive_class_source = format!("[{class_item}]");
    let negative_class_source = format!("[^{class_item}]");
    let before_compile_successes = counts.compile_successes;
    let before_boolean_completed = counts.boolean_completed;
    let before_offset_passes = counts.offset_passes;

    if let Some(pattern) = compile(&literal_source, scalar, "literal", counts) {
        check_match(
            &pattern,
            &value_text,
            MatchMode::FullMatch,
            true,
            scalar,
            "literal",
            counts,
        );
        check_match(
            &pattern,
            &different_text,
            MatchMode::FullMatch,
            false,
            scalar,
            "literal",
            counts,
        );
        check_match(
            &pattern,
            &surrounding,
            MatchMode::Search,
            true,
            scalar,
            "literal",
            counts,
        );
        check_match(
            &pattern,
            &different_text,
            MatchMode::Search,
            false,
            scalar,
            "literal",
            counts,
        );
    }

    if let Some(pattern) = compile(&positive_class_source, scalar, "class", counts) {
        check_match(
            &pattern,
            &value_text,
            MatchMode::FullMatch,
            true,
            scalar,
            "class",
            counts,
        );
        check_match(
            &pattern,
            &different_text,
            MatchMode::FullMatch,
            false,
            scalar,
            "class",
            counts,
        );
        check_match(
            &pattern,
            &surrounding,
            MatchMode::Search,
            true,
            scalar,
            "class",
            counts,
        );
        check_match(
            &pattern,
            &different_text,
            MatchMode::Search,
            false,
            scalar,
            "class",
            counts,
        );
    }

    if let Some(pattern) = compile(&negative_class_source, scalar, "negated class", counts) {
        check_match(
            &pattern,
            &value_text,
            MatchMode::FullMatch,
            false,
            scalar,
            "negated class",
            counts,
        );
        check_match(
            &pattern,
            &different_text,
            MatchMode::FullMatch,
            true,
            scalar,
            "negated class",
            counts,
        );
        check_match(
            &pattern,
            &different_text,
            MatchMode::Search,
            true,
            scalar,
            "negated class",
            counts,
        );
    }

    let dot_expected = value != '\n';
    check_match(
        dot,
        &value_text,
        MatchMode::FullMatch,
        dot_expected,
        scalar,
        "dot",
        counts,
    );
    check_match(
        dot,
        &surrounding,
        MatchMode::Search,
        dot_expected,
        scalar,
        "dot",
        counts,
    );

    let offset_source = format!("{literal_source}\\q");
    let offset_ok = check_offset(&offset_source, literal_source.len(), scalar, counts);
    if counts.compile_successes - before_compile_successes == 3
        && counts.boolean_completed - before_boolean_completed == 13
        && counts.offset_passes - before_offset_passes == 1
        && offset_ok
    {
        Counts::increment(&mut counts.scalars_complete);
    }
}

fn print_report(counts: &Counts, elapsed_ms: u128) {
    println!(
        "SafeX Unicode scalar qualifier: scalars_visited={} scalars_complete={} utf8_widths={:?} compile_attempts={} compile_successes={} diagnostic_errors={} resource_errors={} unexpected_compile_errors={} boolean_calls={} boolean_completed={} offset_cases={} offset_passes={} mismatches={} elapsed_ms={elapsed_ms}",
        counts.scalars_visited,
        counts.scalars_complete,
        counts.utf8_widths,
        counts.compile_attempts,
        counts.compile_successes,
        counts.diagnostic_errors,
        counts.resource_errors,
        counts.unexpected_compile_errors,
        counts.boolean_calls,
        counts.boolean_completed,
        counts.offset_cases,
        counts.offset_passes,
        counts.mismatches,
    );
    for witness in &counts.witnesses {
        println!("witness: {witness}");
    }
}

fn assert_complete(counts: &Counts) {
    let expected_compile_successes = 3 * SCALAR_TOTAL + 1;
    let expected_compile_attempts = 4 * SCALAR_TOTAL + 1;
    let expected_boolean_calls = 13 * SCALAR_TOTAL;
    let problems = counts.mismatches != 0
        || counts.scalars_visited != SCALAR_TOTAL
        || counts.scalars_complete != SCALAR_TOTAL
        || counts.utf8_widths != UTF8_WIDTH_TOTALS
        || counts.compile_attempts != expected_compile_attempts
        || counts.compile_successes != expected_compile_successes
        || counts.diagnostic_errors != SCALAR_TOTAL
        || counts.resource_errors != 0
        || counts.unexpected_compile_errors != 0
        || counts.boolean_calls != expected_boolean_calls
        || counts.boolean_completed != expected_boolean_calls
        || counts.offset_cases != SCALAR_TOTAL
        || counts.offset_passes != SCALAR_TOTAL;
    if problems {
        panic!("Unicode scalar qualification FAILED; see observed counts/witnesses above");
    }
    println!("EXHAUSTIVE PASS: all Unicode scalar primitives and UTF-8 offsets agree");
}

#[test]
fn unicode_scalar_negative_controls_and_boundary_witnesses() {
    let dot_expected_for_lf = false;
    assert!(
        !candidate_agrees(dot_expected_for_lf, true),
        "wrong dot-LF candidate must be detected"
    );
    let singleton_expected_for_member = true;
    assert!(
        !candidate_agrees(singleton_expected_for_member, false),
        "wrong class membership must be detected"
    );
    let negated_expected_for_member = false;
    assert!(
        !candidate_agrees(negated_expected_for_member, true),
        "wrong negation result must be detected"
    );

    let expected_unicode_span = SourceSpan {
        start_byte: 2,
        end_byte: 4,
    };
    let wrong_scalar_index_span = SourceSpan {
        start_byte: 1,
        end_byte: 3,
    };
    assert!(!span_agrees(expected_unicode_span, wrong_scalar_index_span));
    let escaped_ascii_span = SourceSpan {
        start_byte: 2,
        end_byte: 4,
    };
    let wrong_unquoted_prefix_span = SourceSpan {
        start_byte: 1,
        end_byte: 3,
    };
    assert!(!span_agrees(escaped_ascii_span, wrong_unquoted_prefix_span));

    let witness_scalars = [
        0x0000, 0x000A, 0x007F, 0x0080, 0x07FF, 0x0800, 0xD7FF, 0xE000, 0xFDD0, 0xFFFF, 0x1FFFE,
        0x10000, 0x10FFFF, 0x002E, 0x005B, 0x005C, 0x005D, 0x005E, 0x002D,
    ];
    let limits = CompileLimits::default();
    let match_limits = MatchLimits::default();
    let dot = CheckedPattern::compile(".", limits).expect("dot is in checked SafeX v0");
    for scalar in witness_scalars {
        assert!(in_domain(scalar));
        let c = char::from_u32(scalar).unwrap();
        let d = next_scalar(scalar);
        let literal_source = quote_literal(c);
        let class_item = quote_class_item(c);
        let positive_class = format!("[{class_item}]");
        let negative_class = format!("[^{class_item}]");
        let c_text = c.to_string();
        let d_text = d.to_string();
        let padded = format!("\n{c}\n");

        let literal = CheckedPattern::compile(&literal_source, limits).unwrap();
        let class = CheckedPattern::compile(&positive_class, limits).unwrap();
        let not_class = CheckedPattern::compile(&negative_class, limits).unwrap();
        for (pattern, text, mode, expected) in [
            (&literal, &c_text, MatchMode::FullMatch, true),
            (&literal, &d_text, MatchMode::FullMatch, false),
            (&literal, &padded, MatchMode::Search, true),
            (&literal, &d_text, MatchMode::Search, false),
            (&class, &c_text, MatchMode::FullMatch, true),
            (&class, &d_text, MatchMode::FullMatch, false),
            (&class, &padded, MatchMode::Search, true),
            (&class, &d_text, MatchMode::Search, false),
            (&not_class, &c_text, MatchMode::FullMatch, false),
            (&not_class, &d_text, MatchMode::FullMatch, true),
            (&not_class, &d_text, MatchMode::Search, true),
            (&dot, &c_text, MatchMode::FullMatch, c != '\n'),
            (&dot, &padded, MatchMode::Search, c != '\n'),
        ] {
            assert_eq!(
                pattern.is_match(text, mode, match_limits).unwrap(),
                expected
            );
        }

        let offset_source = format!("{literal_source}\\q");
        let offset_error = CheckedPattern::compile(&offset_source, limits).unwrap_err();
        assert_eq!(
            offset_error.diagnostic_id(),
            DiagnosticId::UnsupportedEscape
        );
        let span = offset_error.source_span().unwrap();
        assert_eq!(
            span,
            SourceSpan {
                start_byte: literal_source.len(),
                end_byte: literal_source.len() + 2,
            }
        );
        assert_eq!(
            offset_source.get(span.start_byte..span.end_byte),
            Some(r"\q")
        );
    }

    let unicode_error = CheckedPattern::compile("é\\q", limits).unwrap_err();
    assert_eq!(
        unicode_error.source_span(),
        Some(expected_unicode_span),
        "UTF-8 prefix bytes must determine the marker offset"
    );
    let escaped_ascii_error = CheckedPattern::compile(r"\.\q", limits).unwrap_err();
    assert_eq!(
        escaped_ascii_error.source_span(),
        Some(escaped_ascii_span),
        "literal quoting bytes must count toward the marker offset"
    );
}

#[test]
#[ignore = "explicit full Unicode scalar and UTF-8 offset qualification"]
fn full_unicode_scalar_primitive_and_utf8_offset_qualification() {
    let started = Instant::now();
    let mut counts = Counts::new();
    let dot = match compile(".", 0, "dot", &mut counts) {
        Some(pattern) => pattern,
        None => {
            print_report(&counts, started.elapsed().as_millis());
            panic!("Unicode scalar qualification FAILED: dot did not compile");
        }
    };

    let mut scalar = 0u32;
    while scalar <= 0x10_FFFF {
        if (0xD800..=0xDFFF).contains(&scalar) {
            scalar = 0xE000;
            continue;
        }
        let c = char::from_u32(scalar).expect("enumerator skips non-scalars");
        Counts::increment(&mut counts.scalars_visited);
        Counts::increment(&mut counts.utf8_widths[c.len_utf8() - 1]);
        run_scalar(scalar, &dot, &mut counts);
        scalar += 1;
    }

    let elapsed_ms = started.elapsed().as_millis();
    print_report(&counts, elapsed_ms);
    assert_complete(&counts);
}
