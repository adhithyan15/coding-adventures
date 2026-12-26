//! WebAssembly binding for the CSS parser: one function, source text in, the
//! syntax tree as JSON out.
//!
//! All the work and every error message are in `parse_to_json`, which is
//! plain Rust. [`parse`] only converts its error to a JavaScript value, which
//! can be built on `wasm32` and nowhere else.
//!
//! The source comes from the page, so every limit of the parser applies
//! unchanged: at most 2 MiB and 262144 tokens, and bounded nesting. Over a
//! limit is an error; nothing is truncated.

use grammar_wasm_support::ast_to_json_string;
use language_parser::try_create_css_parser;
use wasm_bindgen::prelude::*;

/// Parse `source` and serialize the tree.
fn parse_to_json(source: &str) -> Result<String, String> {
    let mut parser =
        try_create_css_parser(source).map_err(|e| format!("CSS tokenization failed: {e}"))?;
    let ast = parser.parse().map_err(|e| format!("CSS parse failed: {e}"))?;
    ast_to_json_string(ast).map_err(|e| e.to_string())
}

/// The JavaScript entry point. It throws the message of a failed parse.
#[wasm_bindgen]
pub fn parse(source: &str) -> Result<String, JsValue> {
    parse_to_json(source).map_err(|message| JsValue::from_str(&message))
}

#[cfg(not(target_arch = "wasm32"))]
#[cfg(test)]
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
}
