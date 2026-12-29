//! WebAssembly binding for the CSS parser: one function, source text in, the
//! syntax tree as JSON out.
//!
//! All the work and every error message are in `parse_to_json`, which is
//! plain Rust. [`parse`] only converts its error to a JavaScript value, which
//! can be built on `wasm32` and nowhere else.
//!
//! The source comes from the page, so every limit of the parser applies
//! unchanged: at most 2 MiB and 262144 tokens, and bounded nesting. Over a
//! limit is an error; nothing is truncated. An error gives a position and
//! never quotes the source.

#![forbid(unsafe_code)]

use grammar_wasm_support::ast_to_json_string;
use language_parser::{describe_parse_error, try_create_css_parser};
use wasm_bindgen::prelude::*;

/// Parse `source` and serialize the tree.
pub fn parse_to_json(source: &str) -> Result<String, String> {
    let mut parser =
        try_create_css_parser(source).map_err(|e| format!("CSS tokenization failed: {e}"))?;
    let ast = parser
        .parse()
        .map_err(|e| format!("CSS parse failed: {}", describe_parse_error(&e)))?;
    ast_to_json_string(ast).map_err(|e| e.to_string())
}

/// The JavaScript entry point. It throws the message of a failed parse.
#[wasm_bindgen]
pub fn parse(source: &str) -> Result<String, JsValue> {
    parse_to_json(source).map_err(|message| JsValue::from_str(&message))
}

#[cfg(not(target_arch = "wasm32"))]
#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::float_cmp,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::get_unwrap
)]
mod tests {
    use super::*;

    /// What the parser crate itself says, serialized the same way.
    fn expected(source: &str) -> Option<String> {
        let ast = try_create_css_parser(source).ok()?.parse().ok()?;
        ast_to_json_string(ast).ok()
    }

    #[test]
    fn wrapper_parses_to_json() {
        let json = parse("body { color: red }").unwrap();
        assert!(json.starts_with("{\"rule_name\":\"stylesheet\""), "{json}");
        assert_eq!(Some(json), expected("body { color: red }"));
    }

    #[test]
    fn each_failure_says_which_stage_refused() {
        let lexing = parse_to_json("p{} $").unwrap_err();
        assert!(lexing.starts_with("CSS tokenization failed: "), "{lexing}");
        assert!(lexing.contains("1:5"), "{lexing}");
        let grammar = parse_to_json("p{").unwrap_err();
        assert!(grammar.starts_with("CSS parse failed: "), "{grammar}");
    }

    #[test]
    fn the_parser_limits_apply() {
        let error = parse_to_json(&" ".repeat(2 * 1024 * 1024 + 1)).unwrap_err();
        assert!(error.contains("larger than the supported limit"), "{error}");
        assert!(parse_to_json(&" ".repeat(2 * 1024 * 1024)).is_ok());
        let error = parse_to_json(&";".repeat(256 * 1024 + 1)).unwrap_err();
        assert!(error.contains("more tokens than"), "{error}");
        let deep = format!("{}{}", "@media{".repeat(5_000), "}".repeat(5_000));
        let error = parse_to_json(&deep).unwrap_err();
        assert!(error.contains("nests deeper"), "{error}");
    }

    /// Seeded property and fuzz test: any input gives exactly the parser
    /// crate's tree or an error, small inputs and large.
    #[test]
    fn property_the_binding_adds_and_loses_nothing() {
        const PIECES: &[&str] = &[
            "a", ".b", " ", "{", "}", ":", ";", "(", ")", "@media", "\"s\"", "1px", "url(x)",
            "/*", "*/", "$", "\\", "é", "\u{0}", "\u{feff}",
        ];
        let mut state = 23_270u64;
        let mut below = |bound: usize| {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            ((state >> 33) as usize) % bound
        };
        for round in 0..300 {
            let length = if round % 100 == 99 { 20_000 } else { below(12) };
            let source: String = (0..length).map(|_| PIECES[below(PIECES.len())]).collect();
            assert_eq!(parse_to_json(&source).ok(), expected(&source), "{source:?}");
        }
        // Large and accepted.
        let sheet = ".a .b{c:d;e:f}".repeat(3_000);
        let json = parse_to_json(&sheet).expect("a large sheet parses");
        assert_eq!(Some(json), expected(&sheet));
    }

    // One attack per weakness class in
    // `code/specs/css-parser-wasm.hardening.json`, through the same function
    // the JavaScript entry point calls.

    /// A sheet with one of everything.
    const SHEET: &str = "\u{feff}@media screen { a.é > #b[c~=\"d\"]::e, f:g(2) h/**/.i /* j */ \
                         { k: 1e3px 50% url(l) m(n, 1) !important; --o: 'p'; q:r{s:t} } } @u v;";

    #[test]
    fn cwe_248_every_prefix_and_byte_mutation_returns() {
        let bytes = SHEET.as_bytes();
        for end in 0..=bytes.len() {
            let _ = parse_to_json(&String::from_utf8_lossy(&bytes[..end]));
        }
        for at in 0..bytes.len() {
            for value in [0, b'"', b'\\', b'/', b'*', b'(', b'{', b'}', b':', 0x80] {
                let mut mutated = bytes.to_vec();
                mutated[at] = value;
                let _ = parse_to_json(&String::from_utf8_lossy(&mutated));
            }
        }
    }

    #[test]
    fn cwe_190_columns_and_counts_past_sixteen_bits() {
        let padding = " ".repeat(70_000);
        let json = parse_to_json(&format!("{padding}a .b{{}}")).unwrap();
        assert!(json.contains("compound_selector"), "{json}");
        let error = parse_to_json(&format!("{padding}$")).unwrap_err();
        assert!(error.contains("1:70001"), "{error}");
    }

    #[test]
    fn cwe_197_a_long_position_is_reported_whole() {
        let lines = "\n".repeat(70_000);
        let error = parse_to_json(&format!("{lines}$")).unwrap_err();
        assert!(error.contains("70001:1"), "{error}");
    }

    #[test]
    fn cwe_1335_shift_sized_numbers_are_values() {
        for count in ["31", "32", "63", "64", "255"] {
            let json = parse_to_json(&format!("p{{a:{count}}}")).unwrap();
            assert!(json.contains(count), "{json}");
        }
    }

    #[test]
    fn cwe_369_zero_divisions_and_empty_input_are_total() {
        assert!(parse_to_json("").is_ok());
        assert!(parse_to_json("p{a:calc(1px / 0) 0%}").is_ok());
    }

    #[test]
    fn cwe_129_wide_characters_beside_comments_stay_in_bounds() {
        for source in ["é/**/.b{}", "é\r\n/**/.b{}", "\u{1f600}/**/\u{1f600}{}", "/**/"] {
            let _ = parse_to_json(source);
        }
        assert!(parse_to_json("\u{feff}é/*\né*/.b{}").is_ok());
    }

    /// The one argument is a string; every value of it is an answer or a
    /// named error.
    #[test]
    fn cwe_20_every_source_is_an_answer_or_a_named_error() {
        for source in ["", "\0", "\u{feff}", "}", "{", "$", "\"", "/*", "a{}"] {
            match parse_to_json(source) {
                Ok(json) => assert!(json.starts_with('{'), "{json}"),
                Err(error) => assert!(error.starts_with("CSS "), "{error}"),
            }
        }
    }

    #[test]
    fn cwe_400_the_byte_limit_is_exact() {
        for length in [2 * 1024 * 1024 - 1, 2 * 1024 * 1024] {
            assert!(parse_to_json(&" ".repeat(length)).is_ok());
        }
        let error = parse_to_json(&" ".repeat(2 * 1024 * 1024 + 1)).unwrap_err();
        assert!(error.contains("larger than the supported limit"), "{error}");
    }

    #[test]
    fn cwe_789_a_million_tiny_tokens_are_refused_whole() {
        let error = parse_to_json(&";".repeat(1_000_000)).unwrap_err();
        assert!(error.contains("more tokens than"), "{error}");
    }

    #[test]
    fn cwe_834_zero_width_constructs_terminate() {
        for source in [";;;;", "@a;@a;", "p{;;;}", "p{a:b{}}", ",,,"] {
            let _ = parse_to_json(source);
        }
        assert!(parse_to_json("p{;;;}").is_ok());
    }

    /// 1 MiB is the default stack of a `wasm32` build.
    #[test]
    fn cwe_674_hostile_nesting_returns_on_a_one_mebibyte_stack() {
        std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(|| {
                for (open, close) in [("@media{", "}"), ("a{", "}"), ("p{a:f(", ")}")] {
                    // 40,000 levels fit under the token limit, so only the
                    // depth guard stands between them and the stack.
                    for depth in [160, 40_000, 100_000] {
                        let _ = parse_to_json(&format!("{}{}", open.repeat(depth), close.repeat(depth)));
                    }
                }
                let deep = format!("{}{}", "@media{".repeat(5_000), "}".repeat(5_000));
                assert!(parse_to_json(&deep).unwrap_err().contains("nests deeper"));
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn cwe_407_unclosed_openers_are_not_rescanned() {
        let started = std::time::Instant::now();
        assert!(parse_to_json(&"/*a".repeat(100_000)).is_ok());
        assert!(parse_to_json(&"url(a ".repeat(40_000)).is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(60));
    }

    #[test]
    fn cwe_1333_an_unterminated_comment_is_one_dropped_match() {
        let closed = parse_to_json("a{} /* b */").unwrap();
        assert_eq!(parse_to_json("a{} /* b /* c").unwrap(), closed);
    }

    #[test]
    fn cwe_252_a_truncated_sheet_is_never_shortened_silently() {
        for source in ["a{b:c} d{e:f", "a{b:c /* d", "a{b:c} \"d", "a{b:c} @e"] {
            assert!(parse_to_json(source).is_err(), "{source:?}");
        }
    }

    #[test]
    fn cwe_209_errors_do_not_quote_the_source() {
        for source in ["a{} \"SECRET\"", "a{} SECRET", "a{b:\"SECRET", "a{} url(SECRET"] {
            let error = parse_to_json(source).unwrap_err();
            assert!(!error.contains("SECRET"), "{error}");
        }
    }

    #[test]
    fn cwe_409_the_json_does_not_amplify_without_bound() {
        let source = ".a b{c:d}".repeat(1_000);
        let json = parse_to_json(&source).unwrap();
        // Positions and rule names cost under 400 bytes a source byte.
        assert!(json.len() <= 400 * source.len(), "{}", json.len());
    }

    #[test]
    fn cwe_131_limits_count_bytes_of_wide_characters() {
        let wide = "é".repeat(1024 * 1024);
        assert!(!parse_to_json(&wide).unwrap_err().contains("larger than"));
        let over = format!("{wide}a");
        assert!(parse_to_json(&over).unwrap_err().contains("larger than"));
    }

    #[test]
    fn cwe_436_minified_and_spaced_sheets_name_the_same_rules() {
        let rules = |source: &str| {
            let json = parse_to_json(source).unwrap();
            json.matches("\"rule_name\"").count()
        };
        assert_eq!(rules("p{a:b}"), rules("p {\n  a : b ;\n}"));
        assert_eq!(rules(".a.b{}"), rules(".a/**/.b /* x */ {}"));
        assert_ne!(rules(".a.b{}"), rules(".a .b{}"));
    }

    #[test]
    fn cwe_172_byte_order_marks_nul_and_wide_text() {
        assert!(parse_to_json("\u{feff}é{}").is_ok());
        assert!(parse_to_json("a\0{}").is_err());
    }

    #[test]
    fn cwe_1287_a_string_does_not_open_a_block() {
        let json = parse_to_json("p{a:\"}{@media;\"}").unwrap();
        assert_eq!(json.matches("\"block\"").count(), 1, "{json}");
    }

    #[test]
    fn cwe_130_openers_without_closers_are_refused() {
        for source in ["a{", "a{b:f(", "@media{a{}", "a[b", "a{b:\"c"] {
            assert!(parse_to_json(source).is_err(), "{source:?}");
        }
        assert!(parse_to_json("a{b:f()}").is_ok());
        // A comment is the one opener that may stay open at the end.
        assert!(parse_to_json("a{}/*").is_ok());
    }

    #[test]
    fn cwe_682_huge_numbers_stay_text() {
        let json = parse_to_json("p{a:1e999999}").unwrap();
        assert!(json.contains("\"1e999999\""), "{json}");
    }

    #[test]
    fn cwe_776_references_and_imports_are_not_expanded() {
        let source = "@import \"file:///etc/passwd\"; :root{--a:var(--b) var(--b)}";
        let json = parse_to_json(source).unwrap();
        assert!(json.contains("file:///etc/passwd") && json.contains("var("));
        assert!(json.len() < 400 * source.len());
    }
}
