//! TypeScript parser backed by compiled versioned parser grammars (ts1.0 through ts5.8).

use coding_adventures_typescript_lexer::tokenize_typescript;
use parser::grammar_parser::{GrammarASTNode, GrammarParser};

mod _grammar;

#[cfg(test)]
mod assignment_order_tests;

#[cfg(test)]
mod ts58_grammar_gaps_tests;

/// Recursion-depth cap for the TypeScript [`GrammarParser`] — see
/// [`GrammarParser::with_max_depth`] for why this guard exists at all (deep
/// recursion through `parse_rule` can overflow the *native* thread stack —
/// an uncatchable process abort — before this crate's own callers get a
/// chance to report anything). Before this constant was applied,
/// `create_typescript_parser` never called `with_max_depth` at all,
/// leaving every caller — for *any* of the 6 embedded grammar versions
/// (ts1.0 through ts5.8) `_grammar::parser_grammar(version)` can select —
/// exposed to a native-stack-overflow DoS from adversarial deeply-nested
/// input (e.g. `let x = (((...1...)));`).
///
/// **Not the shared engine's bare default** (see `csharp-parser`'s own
/// identically-named constant for why a blind `DEFAULT_MAX_RULE_DEPTH`
/// (128) is unsafe-for-usability on a rich general-purpose-language
/// grammar). Measured directly instead: for each input shape, a binary
/// search over candidate `with_max_depth` values against a fixed
/// 5000-level adversarial input, parsed on a default-~2MiB-stack worker
/// thread in a debug build (no `RUST_MIN_STACK` override or explicit
/// `Builder::stack_size`), against the **newest** embedded grammar
/// (`"ts5.8"`, the most feature-complete, expected to have the tightest
/// floor). The cap is safe up to the first value and the native stack
/// overflows at the second:
///
/// | shape (5000 levels)                  | example                    | safe at | crashes at |
/// |--------------------------------------|----------------------------|---------|------------|
/// | generic calls, comma before nesting  | `f<T>(1, f<T>(1, ... x))`  | **206** | 207        |
/// | calls, comma before nesting          | `f(1, f(1, ... x))`        | 206     | 207        |
/// | optional calls, comma first          | `a?.(1, a?.(1, ... x))`    | 206     | 207        |
/// | comma inside brackets                | `b[1, b[1, ... x]]`        | 206     | 207        |
/// | `new` with type arguments, comma     | `new A<T>(1, ... x)`       | 213     | 214        |
/// | tagged templates                     | `` t`${t`${... x}`}` ``    | 215     | 216        |
/// | plain calls                          | `f(f(... x))`              | 219     | 220        |
/// | nested generic calls                 | `f<T>(f<T>(... x))`        | 221     | 222        |
/// | indexed access in a `<`              | `x = a < b[b[... 0]] > d`  | 225     | 226        |
/// | parenthesised grouping               | `let x = (((... 1)));`     | 255     | 256        |
/// | parentheses after a `<`              | `x = a < (((... 1)));`     | 260     | 261        |
///
/// Different shapes put different native frames between two `parse_rule`
/// calls, so they overflow at different caps; the binding floor is the
/// lowest, **206**, for a nested call whose argument list has a comma
/// before the nested call (`f<T>(1, ...`, `f(1, ...`). The comma shapes
/// were added after a security review found them below the generic-call
/// shape this table used to call binding (221). An independent
/// measurement put the comma floors one level higher (207, and 214 for
/// `new`); the figures above are the lower ones. The floors were measured
/// again after the type argument scan's `>` was changed to
/// `type_scan_close` (#21879 slice B1 follow-up) and did not move.
/// (An earlier version of this comment measured parentheses alone and
/// reported a floor of 275; the paren floor has since fallen to 255 as
/// the grammar grew.) Spot-checked
/// against the **oldest** embedded grammar (`"ts1.0"`) too, with
/// parentheses only, since a single cap must be safe regardless of which
/// version a caller selects at runtime: `"ts1.0"`'s own floor is
/// dramatically higher (still safe at 500, not independently pinned down
/// further) — the much smaller TS 1.0 type-system surface has a
/// correspondingly shorter precedence cascade. The 4 intermediate versions
/// were not independently spot-checked; this is a disclosed scope
/// limitation, not a verified guarantee across all 6.
///
/// `MAX_RULE_DEPTH` is set to **175** — about 15% (31 levels) below the
/// binding 206 floor. That is less margin than `apl-parser`'s ~26.5%,
/// `j-parser`'s ~30% or `reduce-parser`'s ~28.5%, by choice: real code
/// needs nearly all the room left. In the repository's own TypeScript
/// (4,429 files), `cas-trig/tests/cas-trig.test.ts` needs a cap of 171 and
/// `nib-formatter/tests/nib-formatter.test.ts` needs 167; a cap of 152
/// (the ~31% margin this comment used to promise) would reject both, and
/// a cap of 175 parses every file that the uncapped parser parses. The
/// cap was 190 (only ~8% below the real floor) until the floors above
/// were measured.
///
/// Measured real-input headroom at `175` (against `"ts5.8"`): plain
/// parenthesised nesting parses to 25 levels (26 trips), nested generic
/// calls and the comma call shapes to 30, `new` with a comma and tagged
/// templates to 25, indexed access inside a `<` to 27. Flat lists do not use
/// up depth: `f(a < b, a < b, ...)`, `[i < 0, i < 1, ...]` and
/// `a < a < a < ...` parse at 1,000 items (until slice B1's follow-up fix
/// in the grammar, each item nested one level deeper, so about 20 items
/// tripped the cap). Thinner than the simpler grammars measured elsewhere
/// in this repo, a direct consequence of how long TypeScript's real
/// type/expression precedence cascade is, but still enough for ordinary
/// hand-written nesting.
///
/// Shapes not yet measured: nested arrow functions, nested type
/// literals, nested array/object literals, nested template literal types,
/// and the other 5 embedded versions, the way `css-parser`/`toml-parser`
/// measured *every* shape in their own (much smaller) grammars. That
/// fuller audit is a tracked follow-up. The test
/// `test_deeply_nested_input_does_not_overflow_on_default_stack` runs the
/// two binding comma shapes and three others above at 5000 levels on a
/// default-stack thread.
const MAX_RULE_DEPTH: usize = 175;

fn validate_version(version: &str) -> Result<&str, String> {
    if _grammar::SUPPORTED_VERSIONS.contains(&version) {
        Ok(version)
    } else {
        Err(format!(
            "Unknown TypeScript version '{version}'. Valid values: {}",
            _grammar::SUPPORTED_VERSIONS
                .iter()
                .map(|value| format!("\"{}\"", value))
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }
}

pub fn create_typescript_parser(source: &str, version: &str) -> Result<GrammarParser, String> {
    let version = validate_version(version)?;
    let tokens = tokenize_typescript(source, version)?;
    let grammar = _grammar::parser_grammar(version)
        .expect("compiled TypeScript parser grammar missing supported version");
    Ok(GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH))
}

pub fn parse_typescript(source: &str, version: &str) -> Result<GrammarASTNode, String> {
    let mut parser = create_typescript_parser(source, version)?;
    parser
        .parse()
        .map_err(|e| format!("TypeScript parse failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ts1_0_typescript() {
        let ast = parse_typescript("var x = 1;", "ts1.0").unwrap();
        assert_eq!(ast.rule_name, "program");
    }

    #[test]
    fn parses_versioned_typescript() {
        let ast = parse_typescript("let x = 1;", "ts5.8").unwrap();
        assert_eq!(ast.rule_name, "program");
    }

    #[test]
    fn all_supported_versions_load() {
        for version in _grammar::SUPPORTED_VERSIONS {
            let ast = parse_typescript("", version).unwrap();
            assert_eq!(ast.rule_name, "program", "version {version:?}");
        }
    }

    // -------------------------------------------------------------------
    // ts5.8 template literals
    //
    // The ts5.8 lexer uses lexer modes to split a template literal at each
    // `${ ... }` substitution:
    //
    //   source           tokens
    //   ---------------  ----------------------------------------------------
    //   `plain`          TEMPLATE_NO_SUB
    //   `a${b}c`         TEMPLATE_HEAD  b  TEMPLATE_TAIL
    //   `a${b}c${d}e`    TEMPLATE_HEAD  b  TEMPLATE_MIDDLE  d  TEMPLATE_TAIL
    //   `${a}${b}`       TEMPLATE_HEAD  a  TEMPLATE_MIDDLE  b  TEMPLATE_TAIL
    //
    // Every substitution is followed by MIDDLE or TAIL, so the grammar has
    // to read one more expression before the closing TEMPLATE_TAIL:
    //
    //   template_literal = TEMPLATE_NO_SUB
    //                    | TEMPLATE_HEAD { expression TEMPLATE_MIDDLE }
    //                      expression TEMPLATE_TAIL ;
    //
    // The old rule (`TEMPLATE_HEAD { template_span } TEMPLATE_TAIL`, with
    // `template_span = expression TEMPLATE_MIDDLE`) dropped that last
    // expression, so every template with a substitution failed to parse.
    // -------------------------------------------------------------------

    use parser::grammar_parser::ASTNodeOrToken;

    /// Every node in the tree whose rule is `rule_name`.
    fn find_nodes<'a>(node: &'a GrammarASTNode, rule_name: &str) -> Vec<&'a GrammarASTNode> {
        let mut found = Vec::new();
        if node.rule_name == rule_name {
            found.push(node);
        }
        for child in &node.children {
            if let ASTNodeOrToken::Node(sub) = child {
                found.extend(find_nodes(sub, rule_name));
            }
        }
        found
    }

    /// The type names of every token under `node`, in source order.
    fn token_types(node: &GrammarASTNode) -> Vec<String> {
        let mut types = Vec::new();
        for child in &node.children {
            match child {
                ASTNodeOrToken::Node(sub) => types.extend(token_types(sub)),
                ASTNodeOrToken::Token(token) => types.push(token.effective_type_name().to_string()),
            }
        }
        types
    }

    /// Parse `source` with ts5.8 and return the token types of its single
    /// `template_literal` node.
    fn ts58_template_tokens(source: &str) -> Vec<String> {
        let ast = parse_typescript(source, "ts5.8")
            .unwrap_or_else(|e| panic!("ts5.8 parse of {source:?} failed: {e}"));
        assert_eq!(ast.rule_name, "program");
        let templates = find_nodes(&ast, "template_literal");
        assert_eq!(templates.len(), 1, "template_literal nodes in {source:?}");
        token_types(templates[0])
    }

    #[test]
    fn ts58_template_with_one_substitution() {
        assert_eq!(
            ts58_template_tokens("let x = `a${b}c`;"),
            ["TEMPLATE_HEAD", "NAME", "TEMPLATE_TAIL"]
        );
    }

    #[test]
    fn ts58_template_with_two_substitutions() {
        assert_eq!(
            ts58_template_tokens("let y = `a${b}c${d}e`;"),
            [
                "TEMPLATE_HEAD",
                "NAME",
                "TEMPLATE_MIDDLE",
                "NAME",
                "TEMPLATE_TAIL"
            ]
        );
    }

    #[test]
    fn ts58_template_with_no_substitution() {
        assert_eq!(
            ts58_template_tokens("let z = `plain`;"),
            ["TEMPLATE_NO_SUB"]
        );
    }

    #[test]
    fn ts58_template_made_only_of_substitutions() {
        assert_eq!(
            ts58_template_tokens("let w = `${a}${b}`;"),
            [
                "TEMPLATE_HEAD",
                "NAME",
                "TEMPLATE_MIDDLE",
                "NAME",
                "TEMPLATE_TAIL"
            ]
        );
    }

    // -------------------------------------------------------------------
    // Recursion-depth guard (DoS hardening) -- see MAX_RULE_DEPTH's own
    // doc comment for the measurement.
    // -------------------------------------------------------------------

    fn nested_paren_source(n: usize) -> String {
        format!("let x = {}1{};", "(".repeat(n), ")".repeat(n))
    }

    fn nested_generic_call_source(n: usize) -> String {
        format!("{}x{};", "f<T>(".repeat(n), ")".repeat(n))
    }

    fn nested_generic_call_after_comma_source(n: usize) -> String {
        format!("{}x{};", "f<T>(1, ".repeat(n), ")".repeat(n))
    }

    fn nested_call_after_comma_source(n: usize) -> String {
        format!("{}x{};", "f(1, ".repeat(n), ")".repeat(n))
    }

    fn nested_index_in_comparison_source(n: usize) -> String {
        format!("x = a < {}0{} > d;", "b[".repeat(n), "]".repeat(n))
    }

    /// Deeply-nested input must not overflow the native stack on a
    /// default-stack thread -- the whole point of the guard. One input per
    /// measured shape: the two binding ones (a nested call after a comma,
    /// with and without type arguments, floor 206) and three above them.
    #[test]
    fn test_deeply_nested_input_does_not_overflow_on_default_stack() {
        for src in [
            nested_generic_call_after_comma_source(5000),
            nested_call_after_comma_source(5000),
            nested_paren_source(5000),
            nested_generic_call_source(5000),
            nested_index_in_comparison_source(5000),
        ] {
            let handle = std::thread::spawn(move || parse_typescript(&src, "ts5.8").is_err());
            let tripped = handle
                .join()
                .expect("MAX_RULE_DEPTH must trip BEFORE native overflow on the default stack");
            assert!(tripped, "5000 levels must trip the depth cap");
        }
    }

    /// Reasonable, hand-writable nesting stays well under the cap.
    #[test]
    fn test_reasonable_nesting_stays_under_the_cap() {
        assert!(parse_typescript(&nested_paren_source(7), "ts5.8").is_ok());
        assert!(parse_typescript(&nested_generic_call_source(20), "ts5.8").is_ok());
        assert!(parse_typescript(&nested_generic_call_after_comma_source(20), "ts5.8").is_ok());
        assert!(parse_typescript(&nested_call_after_comma_source(20), "ts5.8").is_ok());
        assert!(parse_typescript(&nested_index_in_comparison_source(20), "ts5.8").is_ok());
    }
}
