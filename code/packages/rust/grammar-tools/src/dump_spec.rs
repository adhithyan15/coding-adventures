//! # `dump_spec` — emit a single-source-of-truth language spec as JSON.
//!
//! ## Why this module exists
//!
//! Every language built on the LANG-VM pipeline declares its lexical and
//! syntactic structure in a `.tokens` and `.grammar` file pair under
//! `code/grammars/`.  Several downstream tools want to consume parts of
//! that declaration:
//!
//! - The Rust lexer generator (`compile_token_grammar`).
//! - The Rust parser generator (`compile_parser_grammar`).
//! - The LSP server framework (`grammar-lsp-bridge::LanguageSpec`).
//! - The VS Code extension generator (`vscode-lang-extension-generator`).
//! - Any future editor integration (Neovim, Emacs, Zed, …).
//!
//! Without a shared serialisation format these tools either re-parse the
//! files independently — duplicating work and risking drift — or hard-code
//! values like keyword lists into per-language Rust crates and manually
//! synchronise them.  The `twig-lsp-bridge` source comment says it
//! plainly:
//!
//! > "This list MUST stay in sync with the `keywords:` section of
//! > `twig.tokens`."
//!
//! That's a smell.  `dump_spec` is the antidote: emit the language's
//! structural facts as a stable JSON document, and have every downstream
//! tool consume that document instead of redeclaring.
//!
//! ## What this module produces
//!
//! Given a parsed `.tokens` file, an optional parsed `.grammar` file, and
//! a small bag of caller-supplied metadata (language id, display name,
//! file extensions, etc.), [`dump_language_spec`] returns a [`LanguageSpec`],
//! which writes itself as a JSON document with [`LanguageSpec::to_json`] or
//! [`LanguageSpec::to_json_pretty`].  The schema lives in this file's
//! doc-comment and is checked by tests; bumping `$schemaVersion` is required
//! when breaking changes ship.
//!
//! ## Schema (v1)
//!
//! ```json
//! {
//!   "$schemaVersion": 1,
//!   "languageId":    "twig",
//!   "languageName":  "Twig",
//!   "fileExtensions": ["twig", "tw"],
//!   "keywords":         ["define", "if", ...],
//!   "reservedKeywords": [],
//!   "contextKeywords":  [],
//!   "lineComment":      ";",
//!   "blockComment":     null,                // or ["/*", "*/"]
//!   "brackets":         [["(", ")"]],
//!   "rules":            ["program", "expression", ...],
//!   "declarationRules": ["define", "module_form"],
//!   "caseSensitive":    true
//! }
//! ```
//!
//! Fields without a natural source (file extensions, declaration rule
//! names, line/block comment markers) are passed in via `SpecMetadata`.
//! Everything else is derived directly from the parsed token/grammar
//! structures, so re-running the dumper on an evolved `.tokens` file
//! automatically picks up new keywords and bracket pairs.
//!
//! ## Writing the JSON by hand
//!
//! This module used to build a `serde_json::Value`.  It now has its own small
//! writer (the [`Json`] enum at the bottom of the file), so that the crate
//! needs no third-party JSON library.  The bytes are the same as before, and
//! `tests/dump_spec_golden.rs` pins them.  The rules:
//!
//! | rule            | example                                             |
//! |-----------------|-----------------------------------------------------|
//! | member order    | ascending by name, so `$schemaVersion` comes first  |
//! | compact form    | `{"a":[1,2]}`, no spaces at all                     |
//! | pretty form     | two-space indent, `"a": 1`, one item per line       |
//! | empty array     | `[]` in both forms                                  |
//! | short escapes   | `\"` `\\` `\b` `\t` `\n` `\f` `\r`                     |
//! | other controls  | U+0000..U+001F as `\u00xx`, lower-case hex          |
//! | everything else | written as itself, including `/`, DEL, non-ASCII    |

use crate::parser_grammar::ParserGrammar;
use crate::token_grammar::TokenGrammar;
use std::fmt::Write as _;

/// Caller-supplied metadata that isn't intrinsic to the `.tokens` /
/// `.grammar` files themselves.  These exist so the dumper can produce
/// a complete `LanguageSpec` JSON document without per-language Rust
/// glue code.
#[derive(Clone, Debug, Default)]
pub struct SpecMetadata {
    /// Slug used internally (`"twig"`).  Required.
    pub language_id: String,

    /// Human-readable display name (`"Twig"`).  Required.
    pub language_name: String,

    /// File extensions *without* a leading dot (`["twig", "tw"]`).
    /// Required.
    pub file_extensions: Vec<String>,

    /// Single-line comment prefix, e.g. `";"` or `"//"`.  Empty means
    /// "no line-comment markers in the emitted spec".
    pub line_comment: String,

    /// Block-comment delimiters, e.g. `("/*", "*/")`.  Both empty means
    /// "no block-comment in the emitted spec".  Both populated means
    /// emit them; supplying only one is invalid and treated as none.
    pub block_comment_start: String,

    /// See [`SpecMetadata::block_comment_start`].
    pub block_comment_end: String,

    /// Names of grammar rules that represent top-level declarations the
    /// LSP "document symbols" feature should surface (e.g. `["define",
    /// "module_form"]` for Twig).  Empty is fine.
    pub declaration_rules: Vec<String>,
}

/// Bracket pair token-name conventions used by `infer_brackets`.  We
/// recognise the standard pairs; languages that use unusual brackets
/// can add their own pairs by listing additional tokens with these
/// names.
const BRACKET_PAIRS: &[(&str, &str, &str, &str)] = &[
    ("LPAREN", "RPAREN", "(", ")"),
    ("LBRACE", "RBRACE", "{", "}"),
    ("LBRACKET", "RBRACKET", "[", "]"),
    ("LANGLE", "RANGLE", "<", ">"),
];

/// Return the bracket pairs declared in the token grammar.
///
/// We look for the conventional names `LPAREN`/`RPAREN`,
/// `LBRACE`/`RBRACE`, `LBRACKET`/`RBRACKET`, `LANGLE`/`RANGLE`.  For
/// each pair where *both* tokens are defined, we emit the corresponding
/// literal pair.  The order in `BRACKET_PAIRS` is preserved.
///
/// This is deliberately convention-driven rather than parsing the token
/// patterns — using regex on the `pattern` field would conflate tokens
/// that happen to start with `(` (like comment delimiters) with actual
/// brackets.  The naming convention is the cleaner signal.
pub fn infer_brackets(tg: &TokenGrammar) -> Vec<(String, String)> {
    let names: std::collections::HashSet<&str> =
        tg.definitions.iter().map(|d| d.name.as_str()).collect();
    BRACKET_PAIRS
        .iter()
        .filter_map(|(open_name, close_name, open_lit, close_lit)| {
            if names.contains(open_name) && names.contains(close_name) {
                Some((open_lit.to_string(), close_lit.to_string()))
            } else {
                None
            }
        })
        .collect()
}

/// The language description that [`dump_language_spec`] produces.
///
/// The fields mirror the JSON schema one for one, so callers can inspect the
/// facts directly, and [`LanguageSpec::to_json`] /
/// [`LanguageSpec::to_json_pretty`] turn them into the document.  `None` in an
/// optional field is written as JSON `null`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageSpec {
    /// `languageId`: the slug, e.g. `"twig"`.
    pub language_id: String,
    /// `languageName`: the display name, e.g. `"Twig"`.
    pub language_name: String,
    /// `fileExtensions`: without leading dots.
    pub file_extensions: Vec<String>,
    /// `keywords`, in the order the `.tokens` file lists them.
    pub keywords: Vec<String>,
    /// `reservedKeywords`, in source order.
    pub reserved_keywords: Vec<String>,
    /// `contextKeywords`, in source order.
    pub context_keywords: Vec<String>,
    /// `lineComment`, or `None` when the language has no line comment.
    pub line_comment: Option<String>,
    /// `blockComment` as `(open, close)`, or `None`.
    pub block_comment: Option<(String, String)>,
    /// `brackets`, as `(open, close)` literals; see [`infer_brackets`].
    pub brackets: Vec<(String, String)>,
    /// `rules`: grammar rule names in source order.
    pub rules: Vec<String>,
    /// `declarationRules`: rules that declare top-level names.
    pub declaration_rules: Vec<String>,
    /// `caseSensitive`.
    pub case_sensitive: bool,
}

impl LanguageSpec {
    /// The value of `$schemaVersion` this crate writes.
    pub const SCHEMA_VERSION: u32 = 1;

    /// The document on one line, with no spaces between tokens.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        self.as_json().write(&mut out, None);
        out
    }

    /// The document indented by two spaces, without a trailing newline.
    pub fn to_json_pretty(&self) -> String {
        let mut out = String::new();
        self.as_json().write(&mut out, Some(0));
        out
    }

    /// Lay the fields out as a JSON tree.
    ///
    /// The members are listed here in the order they are written, which is
    /// ascending byte order of the names.  Keep it that way when adding one;
    /// a test checks it.
    fn as_json(&self) -> Json<'_> {
        /// `["a", "b"]`
        fn list(items: &[String]) -> Json<'_> {
            Json::Array(items.iter().map(|s| Json::Str(s)).collect())
        }
        /// `["open", "close"]`
        fn pair((open, close): &(String, String)) -> Json<'_> {
            Json::Array(vec![Json::Str(open), Json::Str(close)])
        }

        Json::Object(vec![
            ("$schemaVersion", Json::Number(Self::SCHEMA_VERSION)),
            (
                "blockComment",
                self.block_comment.as_ref().map_or(Json::Null, pair),
            ),
            (
                "brackets",
                Json::Array(self.brackets.iter().map(pair).collect()),
            ),
            ("caseSensitive", Json::Bool(self.case_sensitive)),
            ("contextKeywords", list(&self.context_keywords)),
            ("declarationRules", list(&self.declaration_rules)),
            ("fileExtensions", list(&self.file_extensions)),
            ("keywords", list(&self.keywords)),
            ("languageId", Json::Str(&self.language_id)),
            ("languageName", Json::Str(&self.language_name)),
            (
                "lineComment",
                self.line_comment.as_deref().map_or(Json::Null, Json::Str),
            ),
            ("reservedKeywords", list(&self.reserved_keywords)),
            ("rules", list(&self.rules)),
        ])
    }
}

/// Build the [`LanguageSpec`] for a parsed (`.tokens`, `.grammar`) pair plus
/// caller-supplied metadata.
///
/// The grammar argument is optional — passing `None` produces a spec
/// with `"rules"` empty.  This is useful when only the lexical level is
/// needed (some editor integrations don't care about parser rules).
pub fn dump_language_spec(
    tg: &TokenGrammar,
    pg: Option<&ParserGrammar>,
    meta: &SpecMetadata,
) -> LanguageSpec {
    // Rule names from the grammar, if supplied.  We preserve the source
    // order rather than sorting so consumers can spot which rule the
    // grammar treats as the entry point (typically the first rule).
    let rules: Vec<String> = pg
        .map(|g| g.rules.iter().map(|r| r.name.clone()).collect())
        .unwrap_or_default();

    // Block comment is emitted only when both delimiters are non-empty.
    // If either is missing the field is null, signalling "no block
    // comment configured".  Half-configured input is treated as none.
    let block_comment =
        (!meta.block_comment_start.is_empty() && !meta.block_comment_end.is_empty()).then(|| {
            (
                meta.block_comment_start.clone(),
                meta.block_comment_end.clone(),
            )
        });

    let line_comment = (!meta.line_comment.is_empty()).then(|| meta.line_comment.clone());

    LanguageSpec {
        language_id: meta.language_id.clone(),
        language_name: meta.language_name.clone(),
        file_extensions: meta.file_extensions.clone(),
        keywords: tg.keywords.clone(),
        reserved_keywords: tg.reserved_keywords.clone(),
        context_keywords: tg.context_keywords.clone(),
        line_comment,
        block_comment,
        brackets: infer_brackets(tg),
        rules,
        declaration_rules: meta.declaration_rules.clone(),
        case_sensitive: tg.case_sensitive,
    }
}

// ---------------------------------------------------------------------------
// The JSON writer
// ---------------------------------------------------------------------------

/// Just enough of JSON to write a [`LanguageSpec`]: it borrows its strings
/// and is never parsed back, so there are no floats, no negative numbers and
/// no maps.  The tree is at most three levels deep, so the recursion in
/// [`Json::write`] is bounded by construction, whatever the input.
enum Json<'a> {
    Null,
    Bool(bool),
    Number(u32),
    Str(&'a str),
    Array(Vec<Json<'a>>),
    Object(Vec<(&'static str, Json<'a>)>),
}

impl Json<'_> {
    /// Append this value to `out`.
    ///
    /// `indent` selects the layout: `None` is compact, `Some(n)` is pretty
    /// with the current value sitting `n` levels deep.
    fn write(&self, out: &mut String, indent: Option<usize>) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            // Writing to a `String` cannot fail.
            Json::Number(n) => {
                let _ = write!(out, "{n}");
            }
            Json::Str(s) => write_string(out, s),
            Json::Array(items) => {
                write_sequence(out, indent, '[', ']', items, |out, item, inner| {
                    item.write(out, inner)
                })
            }
            Json::Object(members) => write_sequence(
                out,
                indent,
                '{',
                '}',
                members,
                |out, (name, value), inner| {
                    write_string(out, name);
                    out.push_str(if inner.is_some() { ": " } else { ":" });
                    value.write(out, inner);
                },
            ),
        }
    }
}

/// The layout arrays and objects share: brackets around comma-separated
/// items, each on its own line in pretty form.  An empty sequence has no
/// line break inside it: `[]`, `{}`.
fn write_sequence<T>(
    out: &mut String,
    indent: Option<usize>,
    open: char,
    close: char,
    items: &[T],
    mut item: impl FnMut(&mut String, &T, Option<usize>),
) {
    /// A newline followed by `level` steps of two spaces.
    fn new_line(out: &mut String, level: usize) {
        out.push('\n');
        for _ in 0..level {
            out.push_str("  ");
        }
    }

    out.push(open);
    let inner = indent.map(|level| level + 1);
    for (i, element) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if let Some(level) = inner {
            new_line(out, level);
        }
        item(out, element, inner);
    }
    if !items.is_empty() {
        if let Some(level) = indent {
            new_line(out, level);
        }
    }
    out.push(close);
}

/// Append `s` as a quoted JSON string.
///
/// RFC 8259 requires escaping only the quote, the backslash and the controls
/// below U+0020.  Five controls have a two-character form; the rest use
/// `\u00xx`.  Everything else is copied through unchanged.
fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if c < '\u{20}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser_grammar::parse_parser_grammar;
    use crate::token_grammar::parse_token_grammar;

    /// Tiny tokens fixture covering brackets, keywords, and a comment.
    const SAMPLE_TOKENS: &str = r#"
LPAREN     = "("
RPAREN     = ")"
NAME       = /[a-z][a-z0-9_]*/
NUMBER     = /[0-9]+/
keywords:
    define
    let
    if
skip:
    WHITESPACE = /\s+/
    COMMENT    = /;[^\n]*/
"#;

    const SAMPLE_GRAMMAR: &str = r#"
program     = { expression } ;
expression  = LPAREN NAME { expression } RPAREN | NAME | NUMBER ;
"#;

    fn meta() -> SpecMetadata {
        SpecMetadata {
            language_id: "twig".into(),
            language_name: "Twig".into(),
            file_extensions: vec!["twig".into(), "tw".into()],
            line_comment: ";".into(),
            block_comment_start: "".into(),
            block_comment_end: "".into(),
            declaration_rules: vec![],
        }
    }

    #[test]
    fn dump_spec_emits_keywords_in_source_order() {
        let tg = parse_token_grammar(SAMPLE_TOKENS).expect("tokens parse");
        let v = dump_language_spec(&tg, None, &meta());
        assert_eq!(v.keywords, ["define", "let", "if"]);
    }

    #[test]
    fn dump_spec_includes_metadata_fields() {
        let tg = parse_token_grammar(SAMPLE_TOKENS).expect("tokens parse");
        let v = dump_language_spec(&tg, None, &meta());
        assert_eq!(v.language_id, "twig");
        assert_eq!(v.language_name, "Twig");
        assert_eq!(v.file_extensions, ["twig", "tw"]);
        assert_eq!(v.line_comment.as_deref(), Some(";"));
        assert!(v.case_sensitive);
    }

    #[test]
    fn dump_spec_infers_brackets_from_token_names() {
        let tg = parse_token_grammar(SAMPLE_TOKENS).expect("tokens parse");
        let v = dump_language_spec(&tg, None, &meta());
        assert_eq!(v.brackets, [("(".into(), ")".into())]);
    }

    #[test]
    fn dump_spec_block_comment_is_null_when_absent() {
        let tg = parse_token_grammar(SAMPLE_TOKENS).expect("tokens parse");
        let v = dump_language_spec(&tg, None, &meta());
        assert!(v.block_comment.is_none());
    }

    #[test]
    fn dump_spec_block_comment_present_when_both_supplied() {
        let tg = parse_token_grammar(SAMPLE_TOKENS).expect("tokens parse");
        let mut m = meta();
        m.block_comment_start = "/*".into();
        m.block_comment_end = "*/".into();
        let v = dump_language_spec(&tg, None, &m);
        assert_eq!(v.block_comment, Some(("/*".into(), "*/".into())));
    }

    #[test]
    fn dump_spec_block_comment_null_when_only_one_supplied() {
        let tg = parse_token_grammar(SAMPLE_TOKENS).expect("tokens parse");
        let mut m = meta();
        m.block_comment_start = "/*".into();
        // missing end
        let v = dump_language_spec(&tg, None, &m);
        assert!(v.block_comment.is_none());
    }

    #[test]
    fn dump_spec_includes_grammar_rules_when_provided() {
        let tg = parse_token_grammar(SAMPLE_TOKENS).expect("tokens parse");
        let pg = parse_parser_grammar(SAMPLE_GRAMMAR).expect("grammar parse");
        let v = dump_language_spec(&tg, Some(&pg), &meta());
        assert_eq!(v.rules, ["program", "expression"]);
    }

    #[test]
    fn dump_spec_rules_empty_when_grammar_omitted() {
        let tg = parse_token_grammar(SAMPLE_TOKENS).expect("tokens parse");
        let v = dump_language_spec(&tg, None, &meta());
        assert!(v.rules.is_empty());
    }

    #[test]
    fn dump_spec_declaration_rules_passthrough() {
        let tg = parse_token_grammar(SAMPLE_TOKENS).expect("tokens parse");
        let mut m = meta();
        m.declaration_rules = vec!["define".into(), "module_form".into()];
        let v = dump_language_spec(&tg, None, &m);
        assert_eq!(v.declaration_rules, ["define", "module_form"]);
    }

    #[test]
    fn dump_spec_schema_version_is_1() {
        let tg = parse_token_grammar(SAMPLE_TOKENS).expect("tokens parse");
        let v = dump_language_spec(&tg, None, &meta());
        assert!(v.to_json().starts_with(r#"{"$schemaVersion":1,"#));
    }

    #[test]
    fn members_are_written_in_name_order() {
        let tg = parse_token_grammar(SAMPLE_TOKENS).expect("tokens parse");
        let v = dump_language_spec(&tg, None, &meta());
        let Json::Object(members) = v.as_json() else {
            panic!("the document is an object");
        };
        let names: Vec<&str> = members.iter().map(|(name, _)| *name).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
    }

    #[test]
    fn strings_escape_quotes_backslashes_and_controls_only() {
        let mut out = String::new();
        write_string(&mut out, "\"\\/\u{0}\u{8}\t\n\u{b}\u{c}\r\u{1f}\u{7f}é😀");
        assert_eq!(
            out,
            "\"\\\"\\\\/\\u0000\\b\\t\\n\\u000b\\f\\r\\u001f\u{7f}é😀\""
        );
    }

    #[test]
    fn empty_containers_have_no_inner_line_break() {
        for indent in [None, Some(0)] {
            let mut out = String::new();
            Json::Array(vec![]).write(&mut out, indent);
            Json::Object(vec![]).write(&mut out, indent);
            assert_eq!(out, "[]{}");
        }
    }

    #[test]
    fn infer_brackets_returns_empty_when_no_pairs() {
        let tokens = "FOO = \"foo\"\nBAR = \"bar\"\n";
        let tg = parse_token_grammar(tokens).expect("tokens parse");
        assert!(infer_brackets(&tg).is_empty());
    }

    #[test]
    fn infer_brackets_returns_only_complete_pairs() {
        // LPAREN without RPAREN should not produce a bracket pair.
        let tokens = "LPAREN = \"(\"\nNAME = /[a-z]+/\n";
        let tg = parse_token_grammar(tokens).expect("tokens parse");
        assert!(infer_brackets(&tg).is_empty());
    }

    #[test]
    fn infer_brackets_recognises_multiple_pairs() {
        let tokens = "
LPAREN   = \"(\"
RPAREN   = \")\"
LBRACE   = \"{\"
RBRACE   = \"}\"
LBRACKET = \"[\"
RBRACKET = \"]\"
NAME     = /[a-z]+/
";
        let tg = parse_token_grammar(tokens).expect("tokens parse");
        let brackets = infer_brackets(&tg);
        assert_eq!(
            brackets,
            vec![
                ("(".into(), ")".into()),
                ("{".into(), "}".into()),
                ("[".into(), "]".into()),
            ]
        );
    }
}
