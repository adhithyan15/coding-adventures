//! Hostile editor input for the generic LSP bridge (issue #21872, slice LP-3
//! of the lexer/parser hostile-input epic #21869).
//!
//! The bridge runs inside a language server, so one panic takes the whole
//! editor integration down.  Two kinds of input reach it:
//!
//! 1. **The text being edited** (any bytes a user can type), through
//!    `tokenize`, `parse` and the AST-driven features.  Pass: `Ok`/`Err` or a
//!    diagnostic, never a panic or stack overflow.
//! 2. **The positions an LSP client sends** (`hover` takes a line from the
//!    wire, so `i32::MAX` and negative lines are possible).
//!
//! A third case concerns the grammar itself: a `LanguageSpec` whose token
//! regex the lexer engine cannot compile.  `GrammarLanguageBridge::try_new`
//! returns that as an `Err`, and a bridge built some other way surfaces it
//! as a diagnostic from `parse` -- exercised through the lexer's fallible
//! constructor, which `parse` calls.
//!
//! Debug-build wall clocks are not asserted anywhere; sizes are chosen so a
//! super-linear algorithm could not finish.

use coding_adventures_ls00::language_bridge::LanguageBridge;
use coding_adventures_ls00::types::Position;
use grammar_lsp_bridge::{GrammarLanguageBridge, LanguageSpec, LspSemanticTokenType};

const TOKENS: &str = concat!(
    "LPAREN = \"(\"\n",
    "RPAREN = \")\"\n",
    "NUMBER = /[0-9]+/\n",
    "NAME   = /[a-z][a-z0-9_]*/\n",
    "skip:\n",
    "  WHITESPACE = /[ \\t\\n\\r]+/\n",
);
const GRAMMAR: &str = concat!(
    "program = { form } ;\n",
    "form    = list | atom ;\n",
    "list    = LPAREN { form } RPAREN ;\n",
    "atom    = NAME | NUMBER ;\n",
);

static SPEC: LanguageSpec = LanguageSpec {
    name: "toy",
    file_extensions: &["toy"],
    tokens_source: TOKENS,
    grammar_source: GRAMMAR,
    token_kind_map: &[("NUMBER", LspSemanticTokenType::Number)],
    declaration_rules: &["list"],
    keyword_names: &["define"],
    format_fn: None,
    symbol_table_fn: None,
};

static LOOKAHEAD_SPEC: LanguageSpec = LanguageSpec {
    name: "lookahead",
    file_extensions: &["la"],
    tokens_source: "NAME = /_(?![a-z])/\n",
    grammar_source: "program = { NAME } ;\n",
    token_kind_map: &[],
    declaration_rules: &[],
    keyword_names: &[],
    format_fn: None,
    symbol_table_fn: None,
};

/// Run every bridge entry point over `source`; only reaching the end matters.
fn exercise(bridge: &GrammarLanguageBridge, source: &str) {
    let _ = bridge.tokenize(source);
    if let Ok((ast, _diags)) = bridge.parse(source) {
        let _ = bridge.document_symbols(ast.as_ref());
        let _ = bridge.folding_ranges(ast.as_ref());
        let _ = bridge.completion(ast.as_ref(), Position { line: 0, character: 0 });
        for line in [-1, 0, 1, i32::MAX, i32::MIN] {
            for character in [-1, 0, i32::MAX, i32::MIN] {
                let _ = bridge.hover(ast.as_ref(), Position { line, character });
            }
        }
    }
}

#[test]
fn every_prefix_of_a_real_program_is_handled() {
    let bridge = GrammarLanguageBridge::new(&SPEC);
    let program = "(define (f x)\n  (g 12 x))\r\n(h \u{e9} 3)\n";
    for (cut, _) in program.char_indices().chain(std::iter::once((program.len(), ' '))) {
        exercise(&bridge, &program[..cut]);
    }
}

#[test]
fn unbalanced_deep_and_odd_text_is_handled() {
    let bridge = GrammarLanguageBridge::new(&SPEC);
    let n = 100_000;
    for source in [
        "(".repeat(n),
        ")".repeat(n),
        format!("{}x{}", "(".repeat(n), ")".repeat(n)),
        "x ".repeat(n),
        "\0\0\0".to_string(),
        "\u{feff}(a)".to_string(),
        "(a)\r\n\r\n\r".to_string(),
        "\u{1f600}".repeat(1000),
        "a".repeat(1_000_000),
        String::new(),
    ] {
        exercise(&bridge, &source);
    }
}

#[test]
fn deep_nesting_is_a_diagnostic_not_an_overflow() {
    let bridge = GrammarLanguageBridge::new(&SPEC);
    let source = format!("{}x{}", "(".repeat(100_000), ")".repeat(100_000));
    let (_, diags) = bridge.parse(&source).expect("parse returns Ok with diagnostics");
    assert!(!diags.is_empty());
}

#[test]
fn hover_with_hostile_line_numbers_does_not_overflow() {
    let bridge = GrammarLanguageBridge::new(&SPEC);
    let (ast, _) = bridge.parse("(a)").unwrap();
    for line in [i32::MAX, i32::MIN, -1] {
        let r = bridge.hover(ast.as_ref(), Position { line, character: 0 });
        assert!(matches!(r, None | Some(Ok(None))), "line {line}");
    }
}

#[test]
fn a_spec_with_an_uncompilable_token_regex_is_an_err_not_a_panic() {
    let err = GrammarLanguageBridge::try_new(&LOOKAHEAD_SPEC)
        .err()
        .expect("look-ahead is not supported by the lexer engine");
    assert!(err.contains("lookahead") && err.contains("NAME"), "{err}");
    assert!(GrammarLanguageBridge::try_new(&SPEC).is_ok());
}
