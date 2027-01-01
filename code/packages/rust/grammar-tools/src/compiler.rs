//! # Compiler — generate Rust source from parsed grammar objects.
//!
//! The grammar-tools library parses `.tokens` and `.grammar` files into
//! in-memory data structures.  This module adds the *compile* step: given
//! a parsed grammar object, generate Rust source code that instantiates
//! the grammar as native Rust structs — no file I/O or parsing at runtime.
//!
//! ## Why compile grammars?
//!
//! The default workflow reads `.tokens` and `.grammar` files at startup.
//! This has three costs that compilation eliminates:
//!
//! 1. **File I/O at startup** — every process must find and open the files.
//!    Packages walk up the directory tree to find `code/grammars/`, which
//!    couples them to the repo layout.
//!
//! 2. **Parse overhead at startup** — the grammar is re-parsed every run.
//!
//! 3. **Deployment coupling** — `.tokens` and `.grammar` files must ship
//!    alongside the compiled binary.
//!
//! The generated Rust file exposes a function (`pub fn token_grammar() ->
//! TokenGrammar`) that callers can invoke directly instead of calling
//! `parse_token_grammar`.  Functions are used (rather than `static`) because
//! `HashMap` cannot be initialized in a `const` or static context without
//! an external crate like `once_cell`.
//!
//! ## Generated output shape (json.tokens → json_tokens.rs)
//!
//! ```text
//! // AUTO-GENERATED FILE — DO NOT EDIT
//! // Source: json.tokens
//!
//! #[allow(unused_imports)]
//! use grammar_tools::token_grammar::{PatternGroup, TokenDefinition, TokenGrammar};
//! #[allow(unused_imports)]
//! use std::collections::HashMap;
//!
//! pub fn token_grammar() -> TokenGrammar {
//!     TokenGrammar {
//!         definitions: vec![
//!             TokenDefinition {
//!                 name: "STRING".to_string(),
//!                 pattern: r#"..."#.to_string(),
//!                 is_regex: true,
//!                 line_number: 1,
//!                 alias: None,
//!                 guard: Default::default(),
//!             },
//!         ],
//!         keywords: vec![],
//!         // ...
//!     }
//! }
//! ```

use crate::parser_grammar::{GrammarElement, GrammarRule, ParserGrammar};
use crate::relex::RelexRule;
use crate::token_grammar::{
    ModeTransition, PatternGroup, TokenDefinition, TokenGrammar, TokenGuard, TransitionAction,
    TransitionCondition,
};

// ===========================================================================
// Public API
// ===========================================================================

/// Generate Rust source code embedding a `TokenGrammar` as native data.
///
/// # Parameters
///
/// - `grammar`     — the `TokenGrammar` to compile.
/// - `source_file` — the original `.tokens` filename for the header comment.
///   Pass `""` to omit the Source line.
///
/// Returns a `String` of valid Rust source code.  Write it to a `.rs` file.
pub fn compile_token_grammar(grammar: &TokenGrammar, source_file: &str) -> String {
    // Strip newlines so a crafted filename cannot break out of the comment line
    // and inject arbitrary code into the generated file.
    let source_file = source_file.replace(['\n', '\r'], "_");
    let source_file = source_file.as_str();
    let source_line = if source_file.is_empty() {
        String::new()
    } else {
        format!("// Source: {}\n", source_file)
    };

    let defs_src = token_def_vec_src(&grammar.definitions, "        ");
    let skip_src = token_def_vec_src(&grammar.skip_definitions, "        ");
    let err_src = token_def_vec_src(&grammar.error_definitions, "        ");
    let groups_src = groups_src(&grammar.groups, "        ");
    let mode_src = option_str_src(&grammar.mode);
    let escapes_src = option_str_src(&grammar.escapes);

    format!(
        "\
// AUTO-GENERATED FILE \u{2014} DO NOT EDIT
{source_line}// Regenerate with: grammar-tools compile-tokens {source_file}
//
// This file embeds a TokenGrammar as native Rust data structures.
// Call `token_grammar()` instead of reading and parsing the .tokens file.

#[allow(unused_imports)]
use grammar_tools::token_grammar::{{ModeTransition, PatternGroup, TokenDefinition, TokenGrammar, TransitionAction}};
#[allow(unused_imports)]
use std::collections::HashMap;

pub fn token_grammar() -> TokenGrammar {{
    TokenGrammar {{
        definitions: {defs_src},
        keywords: {kw_src},
        mode: {mode_src},
        skip_definitions: {skip_src},
        reserved_keywords: {rk_src},
        escapes: {escapes_src},
        error_definitions: {err_src},
        groups: {groups_src},
        case_sensitive: {case_sensitive},
        version: {version},
        case_insensitive: {case_insensitive},
        context_keywords: {context_kw_src},
        soft_keywords: {soft_kw_src},
        layout_keywords: {layout_kw_src},
        start_mode: {start_mode_src},
        transitions: {transitions_src},
    }}
}}
",
        source_line = source_line,
        source_file = source_file,
        defs_src = defs_src,
        kw_src = string_vec_src(&grammar.keywords),
        mode_src = mode_src,
        skip_src = skip_src,
        rk_src = string_vec_src(&grammar.reserved_keywords),
        escapes_src = escapes_src,
        err_src = err_src,
        groups_src = groups_src,
        case_sensitive = grammar.case_sensitive,
        version = grammar.version,
        case_insensitive = grammar.case_insensitive,
        context_kw_src = string_vec_src(&grammar.context_keywords),
        soft_kw_src = string_vec_src(&grammar.soft_keywords),
        layout_kw_src = string_vec_src(&grammar.layout_keywords),
        start_mode_src = option_str_src(&grammar.start_mode),
        transitions_src = transitions_src(&grammar.transitions, "        "),
    )
}

/// Generate Rust source code embedding a `ParserGrammar` as native data.
///
/// # Parameters
///
/// - `grammar`     — the `ParserGrammar` to compile.
/// - `source_file` — the original `.grammar` filename for the header comment.
///
/// Returns a `String` of valid Rust source code.
pub fn compile_parser_grammar(grammar: &ParserGrammar, source_file: &str) -> String {
    // Strip newlines so a crafted filename cannot break out of the comment line.
    let source_file = source_file.replace(['\n', '\r'], "_");
    let source_file = source_file.as_str();
    let source_line = if source_file.is_empty() {
        String::new()
    } else {
        format!("// Source: {}\n", source_file)
    };

    let rules_src = if grammar.rules.is_empty() {
        "vec![]".to_string()
    } else {
        let rule_lines: Vec<String> = grammar
            .rules
            .iter()
            .map(|r| grammar_rule_src(r, "        "))
            .collect();
        format!("vec![\n{},\n    ]", rule_lines.join(",\n"))
    };

    format!(
        "\
// AUTO-GENERATED FILE \u{2014} DO NOT EDIT
{source_line}// Regenerate with: grammar-tools compile-grammar {source_file}
//
// This file embeds a ParserGrammar as native Rust data structures.
// Call `parser_grammar()` instead of reading and parsing the .grammar file.

use grammar_tools::parser_grammar::{{GrammarElement, GrammarRule, ParserGrammar}};

pub fn parser_grammar() -> ParserGrammar {{
    ParserGrammar {{
        rules: {rules_src},
        version: {version},
    }}
}}
",
        source_line = source_line,
        source_file = source_file,
        rules_src = rules_src,
        version = grammar.version,
    )
}

/// Compile a parser grammar and its F12 relex rules into Rust source code.
///
/// With `relex` `None` (the grammar has no `relex:` section) this returns
/// exactly what [`compile_parser_grammar`] returns, byte for byte, so every
/// existing generated module stays as it is. With `Some(rules)` the module
/// also imports [`RelexRule`](crate::relex::RelexRule) and gains
///
/// ```text
/// pub fn relex_rules() -> Vec<RelexRule> { vec![ RelexRule { … }, … ] }
/// ```
///
/// which a lazy parser takes beside `parser_grammar()`. Every string goes
/// through the same literal escaper as the rules, so the generated file
/// never depends on the parser having checked the names.
pub fn compile_parser_grammar_with_relex(
    grammar: &ParserGrammar,
    relex: Option<&[RelexRule]>,
    source_file: &str,
) -> String {
    let base = compile_parser_grammar(grammar, source_file);
    let Some(rules) = relex else { return base };
    let import = "use grammar_tools::parser_grammar::{GrammarElement, GrammarRule, ParserGrammar};\n";
    let base = base.replacen(
        import,
        &format!("{import}use grammar_tools::relex::RelexRule;\n"),
        1,
    );
    let items: Vec<String> = rules
        .iter()
        .map(|r| {
            format!(
                "        RelexRule {{\n            target: {}.to_string(),\n            from: {},\n            mode: {}.to_string(),\n            line_number: {},\n        }}",
                rust_string_lit(&r.target),
                string_vec_src(&r.from),
                rust_string_lit(&r.mode),
                r.line_number,
            )
        })
        .collect();
    let body = if items.is_empty() {
        "vec![]".to_string()
    } else {
        format!("vec![\n{},\n    ]", items.join(",\n"))
    };
    format!("{base}\npub fn relex_rules() -> Vec<RelexRule> {{\n    {body}\n}}\n")
}

// ===========================================================================
// Token grammar helpers
// ===========================================================================

/// Render a `String` as a Rust string literal.
///
/// Prefers a raw string literal (`` r#"..."# ``) to avoid backslash clutter
/// in patterns, but falls back to a regular string literal if the raw string
/// would be ambiguous (i.e. if the value contains `"#`).
fn rust_string_lit(s: &str) -> String {
    // Raw string r#"..."# is invalid when the content contains `"#`.
    if !s.contains("\"#") {
        format!("r#\"{}\"#", s)
    } else {
        // Escape the string the standard way.
        let escaped = s
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
            .replace('\t', "\\t");
        format!("\"{}\"", escaped)
    }
}

/// Render an `Option<String>` as a Rust expression (`None` or `Some(...)`).
fn option_str_src(opt: &Option<String>) -> String {
    match opt {
        None => "None".to_string(),
        Some(s) => format!("Some({}.to_string())", rust_string_lit(s)),
    }
}

/// Render a `Vec<String>` as a Rust `vec![...]` expression.
fn string_vec_src(v: &[String]) -> String {
    if v.is_empty() {
        return "vec![]".to_string();
    }
    let items: Vec<String> = v
        .iter()
        .map(|s| format!("{}.to_string()", rust_string_lit(s)))
        .collect();
    format!("vec![{}]", items.join(", "))
}

/// Render one `TokenDefinition` as a Rust struct expression.
fn token_def_src(defn: &TokenDefinition, indent: &str) -> String {
    let alias_src = match &defn.alias {
        None => "None".to_string(),
        Some(a) => format!("Some({}.to_string())", rust_string_lit(a)),
    };
    format!(
        "{indent}TokenDefinition {{\n\
         {indent}    name: {name}.to_string(),\n\
         {indent}    pattern: {pattern}.to_string(),\n\
         {indent}    is_regex: {is_regex},\n\
         {indent}    line_number: {line_number},\n\
         {indent}    alias: {alias},\n\
         {indent}    guard: {guard},\n\
         {indent}}}",
        indent = indent,
        name = rust_string_lit(&defn.name),
        pattern = rust_string_lit(&defn.pattern),
        is_regex = defn.is_regex,
        line_number = defn.line_number,
        alias = alias_src,
        guard = guard_src(defn.guard),
    )
}

/// Render a [`TokenGuard`] (LANG84 E1).
///
/// The unguarded case is `Default::default()`, which needs no import, so
/// generated files that predate E1 only gain this one line per definition.
/// A real guard is written with its full path for the same reason: the
/// generated `use` line stays what it was.
fn guard_src(guard: TokenGuard) -> &'static str {
    match guard {
        TokenGuard::None => "Default::default()",
        TokenGuard::LineStart => "grammar_tools::token_grammar::TokenGuard::LineStart",
        TokenGuard::InputStart => "grammar_tools::token_grammar::TokenGuard::InputStart",
    }
}

/// Render a transition rule's `if` list (LANG84 E8), fully qualified for the
/// same reason as [`guard_src`].
fn conditions_src(conditions: &[TransitionCondition]) -> String {
    let items: Vec<String> = conditions
        .iter()
        .map(|c| format!("grammar_tools::token_grammar::TransitionCondition::{:?}", c))
        .collect();
    format!("vec![{}]", items.join(", "))
}

/// Render a `Vec<TokenDefinition>` as a Rust `vec![...]` expression.
fn token_def_vec_src(defs: &[TokenDefinition], indent: &str) -> String {
    if defs.is_empty() {
        return "vec![]".to_string();
    }
    let inner = format!("{}    ", indent);
    let items: Vec<String> = defs.iter().map(|d| token_def_src(d, &inner)).collect();
    format!("vec![\n{},\n{}]", items.join(",\n"), indent)
}

/// Render a `HashMap<String, PatternGroup>` as a Rust expression.
fn groups_src(groups: &std::collections::HashMap<String, PatternGroup>, indent: &str) -> String {
    if groups.is_empty() {
        return "HashMap::new()".to_string();
    }
    let inner = format!("{}    ", indent);
    let inner2 = format!("{}        ", indent);
    let mut entries: Vec<String> = groups
        .iter()
        .map(|(name, group)| {
            let defs_lit = token_def_vec_src(&group.definitions, &inner2);
            // Sanitize the group name to a valid Rust identifier fragment:
            // keep only ASCII alphanumeric chars and underscores, replace all
            // others with '_'.  This prevents a crafted group name from
            // breaking out of the `let mut __g_<safe>` identifier context.
            let safe: String = name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
                .collect();
            format!(
                "{inner}let mut __g_{safe} = PatternGroup {{ name: {name}.to_string(), definitions: {defs} }};\n\
                 {inner}__map.insert({name}.to_string(), __g_{safe});",
                inner = inner,
                safe = safe,
                name = rust_string_lit(name),
                defs = defs_lit,
            )
        })
        .collect();
    // Sort for determinism
    entries.sort();
    format!(
        "{{\n\
         {inner}    let mut __map: HashMap<String, PatternGroup> = HashMap::new();\n\
         {entries}\n\
         {inner}    __map\n\
         {indent}}}",
        inner = indent,
        entries = entries.join("\n"),
        indent = indent,
    )
}

/// Render a `Vec<ModeTransition>` (F10) as a Rust `vec![...]` expression.
///
/// Emitted in source order — the slice is already ordered and order is
/// semantically meaningful (first-matching-rule-wins), so no sort (unlike
/// `groups_src`, which orders a HashMap for determinism).
fn transitions_src(ts: &[ModeTransition], indent: &str) -> String {
    if ts.is_empty() {
        return "vec![]".to_string();
    }
    let inner = format!("{}    ", indent);
    let items: Vec<String> = ts.iter().map(|t| transition_src(t, &inner)).collect();
    format!("vec![\n{},\n{}]", items.join(",\n"), indent)
}

/// Render one `ModeTransition` as a Rust struct expression.
fn transition_src(t: &ModeTransition, indent: &str) -> String {
    let on_tokens = string_vec_src(&t.on_tokens);
    let on_value = option_str_src(&t.on_value);
    let in_mode = option_str_src(&t.in_mode);
    let actions = if t.actions.is_empty() {
        "vec![]".to_string()
    } else {
        let items: Vec<String> = t.actions.iter().map(action_src).collect();
        format!("vec![{}]", items.join(", "))
    };
    format!(
        "{indent}ModeTransition {{\n\
         {indent}    on_tokens: {on_tokens},\n\
         {indent}    on_value: {on_value},\n\
         {indent}    in_mode: {in_mode},\n\
         {indent}    conditions: {conditions},\n\
         {indent}    actions: {actions},\n\
         {indent}    line_number: {line_number},\n\
         {indent}}}",
        indent = indent,
        on_tokens = on_tokens,
        on_value = on_value,
        in_mode = in_mode,
        conditions = conditions_src(&t.conditions),
        actions = actions,
        line_number = t.line_number,
    )
}

/// Render one `TransitionAction` as a Rust expression.
fn action_src(a: &TransitionAction) -> String {
    match a {
        TransitionAction::SetMode(m) => {
            format!("TransitionAction::SetMode({}.to_string())", rust_string_lit(m))
        }
        TransitionAction::Push(g) => {
            format!("TransitionAction::Push({}.to_string())", rust_string_lit(g))
        }
        TransitionAction::Pop => "TransitionAction::Pop".to_string(),
        TransitionAction::EnableSkip => "TransitionAction::EnableSkip".to_string(),
        TransitionAction::DisableSkip => "TransitionAction::DisableSkip".to_string(),
        TransitionAction::Refuse => "TransitionAction::Refuse".to_string(),
    }
}

// ===========================================================================
// Parser grammar helpers
// ===========================================================================

/// Render one `GrammarRule` as a Rust struct expression.
fn grammar_rule_src(rule: &GrammarRule, indent: &str) -> String {
    let body_src = element_src(&rule.body, &format!("{}    ", indent));
    format!(
        "{indent}GrammarRule {{\n\
         {indent}    name: {name}.to_string(),\n\
         {indent}    body: {body},\n\
         {indent}    line_number: {line_number},\n\
         {indent}}}",
        indent = indent,
        name = rust_string_lit(&rule.name),
        body = body_src,
        line_number = rule.line_number,
    )
}

/// Recursively render a `GrammarElement` as a Rust enum constructor expression.
///
/// Rust's enum variants carry their own data, so there is no need for a
/// `type:` discriminant field — we just write the variant name directly.
fn element_src(element: &GrammarElement, indent: &str) -> String {
    let i = format!("{}    ", indent);
    match element {
        GrammarElement::RuleReference { name } => {
            format!(
                "GrammarElement::RuleReference {{ name: {}.to_string() }}",
                rust_string_lit(name)
            )
        }
        GrammarElement::TokenReference { name } => {
            format!(
                "GrammarElement::TokenReference {{ name: {}.to_string() }}",
                rust_string_lit(name)
            )
        }
        GrammarElement::Literal { value } => {
            format!(
                "GrammarElement::Literal {{ value: {}.to_string() }}",
                rust_string_lit(value)
            )
        }
        GrammarElement::Sequence { elements } => {
            let items: Vec<String> = elements
                .iter()
                .map(|e| format!("{}{}", i, element_src(e, &i)))
                .collect();
            format!(
                "GrammarElement::Sequence {{ elements: vec![\n{},\n{}] }}",
                items.join(",\n"),
                indent
            )
        }
        GrammarElement::Alternation { choices } => {
            let items: Vec<String> = choices
                .iter()
                .map(|c| format!("{}{}", i, element_src(c, &i)))
                .collect();
            format!(
                "GrammarElement::Alternation {{ choices: vec![\n{},\n{}] }}",
                items.join(",\n"),
                indent
            )
        }
        GrammarElement::Repetition { element } => {
            let child = element_src(element, &i);
            format!(
                "GrammarElement::Repetition {{ element: Box::new({}) }}",
                child
            )
        }
        GrammarElement::Optional { element } => {
            let child = element_src(element, &i);
            format!(
                "GrammarElement::Optional {{ element: Box::new({}) }}",
                child
            )
        }
        GrammarElement::Group { element } => {
            let child = element_src(element, &i);
            format!("GrammarElement::Group {{ element: Box::new({}) }}", child)
        }
        GrammarElement::PositiveLookahead { element } => {
            let child = element_src(element, &i);
            format!(
                "GrammarElement::PositiveLookahead {{ element: Box::new({}) }}",
                child
            )
        }
        GrammarElement::NegativeLookahead { element } => {
            let child = element_src(element, &i);
            format!(
                "GrammarElement::NegativeLookahead {{ element: Box::new({}) }}",
                child
            )
        }
        GrammarElement::OneOrMore { element } => {
            let child = element_src(element, &i);
            format!(
                "GrammarElement::OneOrMore {{ element: Box::new({}) }}",
                child
            )
        }
        GrammarElement::SeparatedRepetition {
            element,
            separator,
            at_least_one,
        } => {
            let elem_child = element_src(element, &i);
            let sep_child = element_src(separator, &i);
            format!(
                "GrammarElement::SeparatedRepetition {{ element: Box::new({}), separator: Box::new({}), at_least_one: {} }}",
                elem_child, sep_child, at_least_one
            )
        }
        // F11 adjacency predicate. The enum is written with its fully
        // qualified path so the generated file's `use` line stays exactly as
        // it is for grammars without predicates (no regeneration churn).
        GrammarElement::AdjacencyPredicate { predicate } => {
            format!(
                "GrammarElement::AdjacencyPredicate {{ predicate: grammar_tools::parser_grammar::AdjacencyPredicate::{} }}",
                predicate.variant_name()
            )
        }
        // F11 automatic insertion: the inserted token and the closers, as
        // plain string literals (no new `use` needed).
        GrammarElement::AutoInsert { token, closers } => {
            let closers: Vec<String> = closers
                .iter()
                .map(|c| format!("{}.to_string()", rust_string_lit(c)))
                .collect();
            format!(
                "GrammarElement::AutoInsert {{ token: {}.to_string(), closers: vec![{}] }}",
                rust_string_lit(token),
                closers.join(", ")
            )
        }
    }
}

// ===========================================================================
// Tests
// ===========================================================================

/// Compile a token grammar and a parser grammar into ONE Rust module.
///
/// The three Mosaic language compilers (`mosmodel-compiler`,
/// `moslayout-compiler`, `mosstyle-compiler`) keep both grammars in a single
/// `src/_grammar.rs` exposing `token_grammar()` and `parser_grammar()`. They are
/// `*-compiler` crates rather than the `*-lexer` / `*-parser` pair the rest of
/// the repository uses, which is why `generate-rust-compiled-grammars` — which
/// walks only those two suffixes — never covered them. Of 88 `_grammar.rs`
/// files, those three were the only ones nothing could regenerate (#14067).
///
/// This deliberately *reuses* [`compile_token_grammar`] and
/// [`compile_parser_grammar`] and splices their function bodies under one
/// header, rather than re-implementing the body emitters. Duplicating them
/// would let the combined output drift from the split output silently, which is
/// the exact class of bug this function exists to end.
pub fn compile_combined_grammar(
    tokens: &TokenGrammar,
    parser: &ParserGrammar,
    tokens_file: &str,
    grammar_file: &str,
) -> String {
    // Same injection guard the split emitters apply: a crafted filename must
    // not be able to break out of the comment line.
    let tokens_file = tokens_file.replace(['\n', '\r'], "_");
    let grammar_file = grammar_file.replace(['\n', '\r'], "_");

    let tokens_src = compile_token_grammar(tokens, &tokens_file);
    let parser_src = compile_parser_grammar(parser, &grammar_file);

    // Take each generated module from its `pub fn` onward, discarding the
    // per-file header and imports, which the combined header replaces.
    let body = |src: &str, marker: &str| -> String {
        match src.find(marker) {
            Some(i) => src[i..].trim_end().to_string(),
            // Unreachable in practice: both emitters always emit their marker.
            // Falling back to the whole module keeps this total rather than
            // panicking inside a code generator.
            None => src.trim_end().to_string(),
        }
    };
    let token_body = body(&tokens_src, "pub fn token_grammar()");
    let parser_body = body(&parser_src, "pub fn parser_grammar()");

    format!(
        "\
// AUTO-GENERATED FILE \u{2014} DO NOT EDIT
// Source: {tokens_file} + {grammar_file}
// Regenerate with: grammar-tools compile-combined {tokens_file} {grammar_file}
//
// This file embeds both the token grammar and the parser grammar as native
// Rust data structures.  Call `token_grammar()` or `parser_grammar()` instead
// of reading and parsing the .tokens / .grammar files at runtime.

#[allow(unused_imports)]
use grammar_tools::token_grammar::{{ModeTransition, PatternGroup, TokenDefinition, TokenGrammar, TransitionAction}};
#[allow(unused_imports)]
use grammar_tools::parser_grammar::{{GrammarElement, GrammarRule, ParserGrammar}};
#[allow(unused_imports)]
use std::collections::HashMap;

// ===========================================================================
// Token grammar (from {tokens_file})
// ===========================================================================

{token_body}

// ===========================================================================
// Parser grammar (from {grammar_file})
// ===========================================================================

{parser_body}
"
    )
}

#[cfg(test)]
mod tests {
    // --- Combined output (#14067) -------------------------------------------

    /// The combined module exposes BOTH entry points under one header, which is
    /// the shape the three Mosaic `*-compiler` crates consume.
    #[test]
    fn combined_grammar_emits_both_entry_points() {
        let tokens = crate::token_grammar::parse_token_grammar(
            "keywords:\n  slot\n\nNAME = /[a-z]+/\n",
        )
        .expect("tokens should parse");
        let parser = crate::parser_grammar::parse_parser_grammar("file = KEYWORD NAME ;\n")
            .expect("grammar should parse");

        let code = super::compile_combined_grammar(&tokens, &parser, "t.tokens", "g.grammar");

        assert!(code.contains("pub fn token_grammar() -> TokenGrammar"));
        assert!(code.contains("pub fn parser_grammar() -> ParserGrammar"));
        assert!(code.contains("use grammar_tools::token_grammar::"));
        assert!(code.contains("use grammar_tools::parser_grammar::"));
        // One header for the pair, naming both sources.
        assert_eq!(code.matches("AUTO-GENERATED FILE").count(), 1);
        assert!(code.contains("t.tokens + g.grammar"));
    }

    /// The combined emitter must not re-implement the body emitters: its
    /// function bodies have to be exactly what the split commands produce, or
    /// the two paths can drift apart silently.
    #[test]
    fn combined_bodies_match_the_split_emitters() {
        let tokens = crate::token_grammar::parse_token_grammar(
            "keywords:\n  part\n\nNAME = /[a-z]+/\n",
        )
        .expect("tokens should parse");
        let parser = crate::parser_grammar::parse_parser_grammar("file = KEYWORD ;\n")
            .expect("grammar should parse");

        let combined = super::compile_combined_grammar(&tokens, &parser, "a.tokens", "b.grammar");
        let split_t = super::compile_token_grammar(&tokens, "a.tokens");
        let split_p = super::compile_parser_grammar(&parser, "b.grammar");

        let body = |s: &str, marker: &str| s[s.find(marker).expect("marker")..].trim_end().to_string();
        assert_eq!(
            body(&combined, "pub fn token_grammar()")
                .split("// =")
                .next()
                .unwrap()
                .trim_end(),
            body(&split_t, "pub fn token_grammar()").trim_end()
        );
        assert_eq!(
            body(&combined, "pub fn parser_grammar()").trim_end(),
            body(&split_p, "pub fn parser_grammar()").trim_end()
        );
    }


    use super::*;
    use crate::parser_grammar::parse_parser_grammar;

    // --- F12 relex rules ------------------------------------------------------

    /// Without a `relex:` section the output is byte-identical to
    /// `compile_parser_grammar`: no existing generated module changes.
    #[test]
    fn relex_free_grammars_compile_byte_identically() {
        let src = "expr = NAME { SLASH NAME } ;";
        let (grammar, relex) = crate::parser_grammar::parse_parser_grammar_with_relex(src).unwrap();
        assert!(relex.is_none());
        assert_eq!(
            compile_parser_grammar_with_relex(&grammar, None, "x.grammar"),
            compile_parser_grammar(&grammar, "x.grammar")
        );
    }

    #[test]
    fn relex_rules_compile_into_their_own_function() {
        let src = "relex:\n  SLASH from REGEX | X in mode div\nexpr = NAME { SLASH NAME } ;";
        let (grammar, relex) = crate::parser_grammar::parse_parser_grammar_with_relex(src).unwrap();
        let code = compile_parser_grammar_with_relex(&grammar, relex.as_deref(), "x.grammar");
        let plain = compile_parser_grammar(&grammar, "x.grammar");
        assert!(code.contains("use grammar_tools::relex::RelexRule;\n"));
        assert!(code.contains(
            "pub fn relex_rules() -> Vec<RelexRule> {\n    vec![\n        RelexRule {\n            target: r#\"SLASH\"#.to_string(),\n            from: vec![r#\"REGEX\"#.to_string(), r#\"X\"#.to_string()],\n            mode: r#\"div\"#.to_string(),\n            line_number: 2,\n        },\n    ]\n}\n"
        ), "{code}");
        // The grammar part is the plain module's, apart from the import.
        assert!(code.starts_with(&plain.replace(
            "ParserGrammar};\n",
            "ParserGrammar};\nuse grammar_tools::relex::RelexRule;\n"
        )));
        let empty = compile_parser_grammar_with_relex(&grammar, Some(&[]), "x.grammar");
        assert!(empty.ends_with("pub fn relex_rules() -> Vec<RelexRule> {\n    vec![]\n}\n"));
    }
    use crate::token_grammar::parse_token_grammar;

    // -----------------------------------------------------------------------
    // compile_token_grammar — output structure checks
    // -----------------------------------------------------------------------

    #[test]
    fn token_grammar_do_not_edit_header() {
        let g = parse_token_grammar("").unwrap();
        let code = compile_token_grammar(&g, "");
        assert!(code.contains("DO NOT EDIT"));
    }

    #[test]
    fn token_grammar_source_line_present() {
        let g = parse_token_grammar("").unwrap();
        let code = compile_token_grammar(&g, "json.tokens");
        assert!(code.contains("json.tokens"));
    }

    #[test]
    fn token_grammar_source_line_omitted_when_empty() {
        let g = parse_token_grammar("").unwrap();
        let code = compile_token_grammar(&g, "");
        assert!(!code.contains("// Source:"));
    }

    #[test]
    fn e1_guards_and_e8_rules_are_emitted() {
        let g = parse_token_grammar(
            "EMBDOC = /=begin/ @line_start\nSHEBANG = /#!/ @input_start\nNAME = /[a-z]+/\n\
             transitions:\n  on NAME if space_before && !line_start -> refuse\n",
        )
        .unwrap();
        let code = compile_token_grammar(&g, "t.tokens");
        assert!(code.contains("guard: grammar_tools::token_grammar::TokenGuard::LineStart,"));
        assert!(code.contains("guard: grammar_tools::token_grammar::TokenGuard::InputStart,"));
        assert!(code.contains("guard: Default::default(),"));
        assert!(code.contains(
            "conditions: vec![grammar_tools::token_grammar::TransitionCondition::SpaceBefore, \
             grammar_tools::token_grammar::TransitionCondition::NotLineStart],"
        ));
        assert!(code.contains("actions: vec![TransitionAction::Refuse],"));
    }

    #[test]
    fn an_unguarded_definition_gains_exactly_one_line() {
        // Committed generated files that predate E1 were updated by inserting
        // this line after each `alias:` field; the emitter must agree.
        let g = parse_token_grammar("NAME = /[a-z]+/\ntransitions:\n  on NAME -> pop\n").unwrap();
        let code = compile_token_grammar(&g, "t.tokens");
        assert!(code.contains("alias: None,\n                guard: Default::default(),\n            }"));
        assert!(code.contains("in_mode: None,\n                conditions: vec![],\n                actions:"));
    }

    #[test]
    fn token_grammar_includes_use_statement() {
        let g = parse_token_grammar("").unwrap();
        let code = compile_token_grammar(&g, "");
        assert!(code.contains("use grammar_tools::token_grammar"));
    }

    #[test]
    fn token_grammar_function_name() {
        let g = parse_token_grammar("").unwrap();
        let code = compile_token_grammar(&g, "");
        assert!(code.contains("pub fn token_grammar()"));
    }

    // -----------------------------------------------------------------------
    // compile_token_grammar — field content checks
    // -----------------------------------------------------------------------

    #[test]
    fn token_grammar_regex_token_name_and_pattern() {
        let g = parse_token_grammar("NUMBER = /[0-9]+/").unwrap();
        let code = compile_token_grammar(&g, "");
        assert!(code.contains("NUMBER"));
        assert!(code.contains("[0-9]+"));
        assert!(code.contains("is_regex: true"));
    }

    #[test]
    fn token_grammar_literal_token() {
        let g = parse_token_grammar(r#"PLUS = "+""#).unwrap();
        let code = compile_token_grammar(&g, "");
        assert!(code.contains("PLUS"));
        assert!(code.contains('+'));
        assert!(code.contains("is_regex: false"));
    }

    #[test]
    fn token_grammar_alias() {
        let g = parse_token_grammar(r#"STRING_DQ = /"[^"]*"/ -> STRING"#).unwrap();
        let code = compile_token_grammar(&g, "");
        assert!(code.contains("STRING"));
    }

    #[test]
    fn token_grammar_keywords() {
        let source = "NAME = /[a-z]+/\nkeywords:\n  if\n  else\n";
        let g = parse_token_grammar(source).unwrap();
        let code = compile_token_grammar(&g, "");
        assert!(code.contains("if"));
        assert!(code.contains("else"));
    }

    #[test]
    fn token_grammar_skip_definitions() {
        let source = "NAME = /[a-z]+/\nskip:\n  WHITESPACE = /[ \\t]+/\n";
        let g = parse_token_grammar(source).unwrap();
        let code = compile_token_grammar(&g, "");
        assert!(code.contains("WHITESPACE"));
    }

    #[test]
    fn token_grammar_version() {
        let source = "# @version 5\nNAME = /[a-z]+/";
        let g = parse_token_grammar(source).unwrap();
        let code = compile_token_grammar(&g, "");
        assert!(code.contains("version: 5"));
    }

    #[test]
    fn token_grammar_case_insensitive() {
        let source = "# @case_insensitive true\nNAME = /[a-z]+/";
        let g = parse_token_grammar(source).unwrap();
        let code = compile_token_grammar(&g, "");
        assert!(code.contains("case_insensitive: true"));
    }

    #[test]
    fn token_grammar_groups() {
        let source = "TEXT = /[^<]+/\ngroup tag:\n  ATTR = /[a-z]+/\n";
        let g = parse_token_grammar(source).unwrap();
        let code = compile_token_grammar(&g, "");
        assert!(code.contains("tag"));
        assert!(code.contains("ATTR"));
    }

    // -----------------------------------------------------------------------
    // compile_parser_grammar — output structure checks
    // -----------------------------------------------------------------------

    #[test]
    fn parser_grammar_do_not_edit_header() {
        let g = parse_parser_grammar("").unwrap();
        let code = compile_parser_grammar(&g, "");
        assert!(code.contains("DO NOT EDIT"));
    }

    #[test]
    fn parser_grammar_function_name() {
        let g = parse_parser_grammar("").unwrap();
        let code = compile_parser_grammar(&g, "");
        assert!(code.contains("pub fn parser_grammar()"));
    }

    #[test]
    fn parser_grammar_includes_use_statement() {
        let g = parse_parser_grammar("").unwrap();
        let code = compile_parser_grammar(&g, "");
        assert!(code.contains("use grammar_tools::parser_grammar"));
    }

    // -----------------------------------------------------------------------
    // compile_parser_grammar — element type checks
    // -----------------------------------------------------------------------

    #[test]
    fn parser_grammar_token_reference() {
        let g = parse_parser_grammar("value = NUMBER ;").unwrap();
        let code = compile_parser_grammar(&g, "");
        assert!(code.contains("TokenReference"));
        assert!(code.contains("NUMBER"));
    }

    #[test]
    fn parser_grammar_rule_reference() {
        let g = parse_parser_grammar("program = expr ;\nexpr = NUMBER ;").unwrap();
        let code = compile_parser_grammar(&g, "");
        assert!(code.contains("RuleReference"));
        assert!(code.contains("expr"));
    }

    #[test]
    fn parser_grammar_alternation() {
        let g = parse_parser_grammar("value = A | B | C ;").unwrap();
        let code = compile_parser_grammar(&g, "");
        assert!(code.contains("Alternation"));
    }

    #[test]
    fn parser_grammar_sequence() {
        let g = parse_parser_grammar("pair = KEY COLON VALUE ;").unwrap();
        let code = compile_parser_grammar(&g, "");
        assert!(code.contains("Sequence"));
    }

    #[test]
    fn parser_grammar_repetition() {
        let g = parse_parser_grammar("stmts = { stmt } ;").unwrap();
        let code = compile_parser_grammar(&g, "");
        assert!(code.contains("Repetition"));
    }

    #[test]
    fn parser_grammar_optional() {
        let g = parse_parser_grammar("expr = NUMBER [ PLUS NUMBER ] ;").unwrap();
        let code = compile_parser_grammar(&g, "");
        assert!(code.contains("Optional"));
    }

    #[test]
    fn parser_grammar_literal() {
        let g = parse_parser_grammar(r#"start = "hello" ;"#).unwrap();
        let code = compile_parser_grammar(&g, "");
        assert!(code.contains("Literal"));
        assert!(code.contains("hello"));
    }

    #[test]
    fn parser_grammar_group() {
        let g = parse_parser_grammar("expr = ( A | B ) ;").unwrap();
        let code = compile_parser_grammar(&g, "");
        assert!(code.contains("Group"));
    }

    #[test]
    fn parser_grammar_version() {
        let g = parse_parser_grammar("# @version 4\nvalue = NUMBER ;").unwrap();
        let code = compile_parser_grammar(&g, "");
        assert!(code.contains("version: 4"));
    }

    #[test]
    fn token_grammar_no_transitions_emits_empty_defaults() {
        // Backward compat: a grammar without F10 sections emits the two new
        // fields as trivial defaults.
        let g = crate::token_grammar::parse_token_grammar("NUMBER = /[0-9]+/").unwrap();
        let code = compile_token_grammar(&g, "n.tokens");
        assert!(code.contains("start_mode: None"));
        assert!(code.contains("transitions: vec![]"));
    }

    #[test]
    fn token_grammar_emits_transition_table() {
        let source = "\
NAME = /[a-z]+/
start_mode: div
group div:
  SLASH = \"/\"
transitions:
  on (NAME | RPAREN) -> set-mode div
  on KEYWORD=\"return\" -> set-mode default
";
        let g = crate::token_grammar::parse_token_grammar(source).unwrap();
        let code = compile_token_grammar(&g, "js.tokens");
        // start_mode threads through.
        assert!(code.contains(r#"start_mode: Some(r#"div"#));
        // The emitted table references the real types and variants.
        assert!(code.contains("ModeTransition {"));
        assert!(code.contains("TransitionAction::SetMode(r#\"div\"#.to_string())"));
        // on_value guard for the keyword rule.
        assert!(code.contains(r#"on_value: Some(r#"return"#));
        // The emitted import line carries the new types.
        assert!(code.contains("ModeTransition") && code.contains("TransitionAction"));
    }

    // --- F11 adjacency predicates ------------------------------------------

    #[test]
    fn parser_grammar_adjacency_predicates_use_qualified_paths() {
        let g = parse_parser_grammar(
            "r = @space_before @no_space_before @newline_before @no_newline_before \
             @space_after_next !@no_space_after_next NAME ;",
        )
        .unwrap();
        let code = compile_parser_grammar(&g, "adj.grammar");
        for variant in [
            "SpaceBefore",
            "NoSpaceBefore",
            "NewlineBefore",
            "NoNewlineBefore",
            "SpaceAfterNext",
            "NoSpaceAfterNext",
        ] {
            let emitted = format!(
                "GrammarElement::AdjacencyPredicate {{ predicate: grammar_tools::parser_grammar::AdjacencyPredicate::{} }}",
                variant
            );
            assert!(code.contains(&emitted), "missing {}", emitted);
        }
        // The `use` line is the same one a predicate-free grammar gets.
        assert!(code.contains(
            "use grammar_tools::parser_grammar::{GrammarElement, GrammarRule, ParserGrammar};"
        ));
    }

    #[test]
    fn parser_grammar_without_predicates_never_mentions_them() {
        let g = parse_parser_grammar("r = NAME { COMMA NAME } [ \"x\" ] !SEMI ;").unwrap();
        let code = compile_parser_grammar(&g, "plain.grammar");
        assert!(!code.contains("AdjacencyPredicate"));
        assert!(!code.contains("AutoInsert"));
    }

    // --- F11 automatic insertion -------------------------------------------

    #[test]
    fn parser_grammar_auto_insert_emits_token_and_closers() {
        let g = parse_parser_grammar(
            "end = SEMI | @asi(SEMI, RBRACE, RPAREN) ;\nlast = @asi(SEMI) ;",
        )
        .unwrap();
        let code = compile_parser_grammar(&g, "asi.grammar");
        assert!(code.contains(
            "GrammarElement::AutoInsert { token: r#\"SEMI\"#.to_string(), closers: \
             vec![r#\"RBRACE\"#.to_string(), r#\"RPAREN\"#.to_string()] }"
        ));
        assert!(code.contains(
            "GrammarElement::AutoInsert { token: r#\"SEMI\"#.to_string(), closers: vec![] }"
        ));
        // Same `use` line as a grammar without the element.
        assert!(code.contains(
            "use grammar_tools::parser_grammar::{GrammarElement, GrammarRule, ParserGrammar};"
        ));
    }
}
