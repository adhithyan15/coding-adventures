//! # Relex rules — the F12 `relex:` section of a `.grammar` file.
//!
//! Some tokens cannot be read without knowing where the parser is. In
//! ECMAScript `/` starts a regular expression where an expression may begin
//! and is division everywhere else, and the lexer, which runs ahead of the
//! parser, has to guess. A relex rule tells the parser how to correct a
//! wrong guess ([F12](../../../specs/F12-parser-driven-lexical-goals.md)):
//!
//! ```text
//! relex:
//!   SLASH  from REGEX                 in mode div
//!   REGEX  from SLASH | SLASH_EQUALS  in mode default
//! ```
//!
//! The first line reads "when the grammar expects `SLASH` and finds a
//! `REGEX`, lex that token again in lexer mode `div`; if that gives a
//! `SLASH`, take it". Modes are the lexer's pattern groups (F04 / F10). The
//! rules name no language: they are grammar data, and the shared parser
//! applies them mechanically.
//!
//! # Why a side table and not a `ParserGrammar` field
//!
//! Every compiled grammar in the repository builds `ParserGrammar` with a
//! struct literal (`ParserGrammar { rules, version }`), and stable Rust has
//! no default field values. A new field would change all of them. So the
//! rules travel beside the grammar instead:
//! [`parse_parser_grammar_with_relex`](crate::parser_grammar::parse_parser_grammar_with_relex)
//! returns both, the compiler emits a separate `relex_rules()` function only
//! for a grammar that has the section, and the parser takes the rules as an
//! explicit argument. [`parse_parser_grammar`](crate::parser_grammar::parse_parser_grammar)
//! refuses a grammar with the section instead of silently dropping it.
//!
//! # Section syntax
//!
//! The section starts at a line that is exactly `relex:` (not indented) and
//! runs over the indented, blank and comment lines after it; the first
//! line at column 0 ends it. Its lines are blanked before the EBNF parser
//! runs, so every other line keeps its number.

use std::collections::{HashMap, HashSet};

use crate::parser_grammar::ParserGrammarError;
use crate::token_grammar::{token_names, TokenGrammar};

/// One line of a `relex:` section: when the grammar expects `target` and
/// the token found is one of `from`, re-lex it in lexer mode `mode`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelexRule {
    pub target: String,
    pub from: Vec<String>,
    pub mode: String,
    pub line_number: usize,
}

/// Most relex rules one grammar may declare (the F10 transition cap).
pub const MAX_RELEX_RULES: usize = 4096;

/// Most `from` terminals one relex rule may list.
pub const MAX_RELEX_FROM: usize = 64;

/// Longest relex line accepted, in bytes, checked before any splitting.
pub const MAX_RELEX_LINE: usize = 4096;

/// Token types a relex rule may not name: `EOF` ends the stream, and
/// `LEX_ERROR` (text that lexed as nothing) must never be accepted.
const RELEX_RESERVED: [&str; 2] = ["EOF", "LEX_ERROR"];

/// The refusal [`parse_parser_grammar`](crate::parser_grammar::parse_parser_grammar)
/// gives a grammar with a `relex:` section: that entry point has nowhere to
/// put the rules, and dropping them would silently change the language.
pub const RELEX_NEEDS_SIDE_TABLE_MESSAGE: &str =
    "this grammar has an F12 'relex:' section; read it with parse_parser_grammar_with_relex";

/// The start of every malformed-line message; the reason follows.
pub const MALFORMED_RELEX_MESSAGE: &str = "Malformed relex rule";

/// `TARGET` in a terminal position: `[A-Z_][A-Z0-9_]*`.
fn is_terminal(word: &str) -> bool {
    let mut chars = word.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_uppercase() || c == '_')
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// A mode name: `[A-Za-z_][A-Za-z0-9_]*`.
fn is_mode(word: &str) -> bool {
    let mut chars = word.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The 1-based line where a `relex:` section starts, if the source has one.
pub fn relex_section_line(source: &str) -> Option<usize> {
    source.split('\n').position(|line| line.trim_end() == "relex:").map(|i| i + 1)
}

/// Cut the `relex:` section out of a `.grammar` source.
///
/// Returns the source with the section's lines blanked (so the EBNF parser
/// still reports the right line numbers) and the rules, or `None` when the
/// file has no section, in which case the source is returned unchanged.
///
/// # Errors
///
/// A malformed line, a second section, a cap overrun, a rule whose target
/// is among its own sources, or two rules for one (target, source) pair,
/// which would make the mode depend on rule order.
pub fn extract_relex_section(
    source: &str,
) -> Result<(String, Option<Vec<RelexRule>>), ParserGrammarError> {
    // Fast path: no line is exactly `relex:`, so nothing changes.
    if relex_section_line(source).is_none() {
        return Ok((source.to_string(), None));
    }
    let error = |message: String, line_number: usize| ParserGrammarError { message, line_number };

    let mut lines: Vec<&str> = source.split('\n').collect();
    let mut rules: Vec<RelexRule> = Vec::new();
    let mut seen_section = false;
    let mut in_section = false;
    let mut seen_pairs: HashMap<(String, String), usize> = HashMap::new();

    for (i, raw) in lines.iter_mut().enumerate() {
        let line_number = i + 1;
        let line = raw.trim_end();
        if line == "relex:" {
            if seen_section {
                return Err(error("Duplicate 'relex:' section".to_string(), line_number));
            }
            seen_section = true;
            in_section = true;
            *raw = "";
            continue;
        }
        if !in_section {
            continue;
        }
        let stripped = line.trim();
        if stripped.is_empty() || stripped.starts_with('#') {
            *raw = "";
            continue;
        }
        if !line.starts_with([' ', '\t']) {
            in_section = false; // a rule at column 0 ends the section
            continue;
        }
        if stripped.len() > MAX_RELEX_LINE {
            return Err(error(
                format!("Relex rule longer than {MAX_RELEX_LINE} bytes"),
                line_number,
            ));
        }
        let body = stripped.split('#').next().unwrap_or("").trim();
        let rule = parse_relex_line(body, line_number)?;
        if rules.len() >= MAX_RELEX_RULES {
            return Err(error(
                format!("Too many relex rules (max {MAX_RELEX_RULES})"),
                line_number,
            ));
        }
        for from in &rule.from {
            let key = (rule.target.clone(), from.clone());
            if let Some(first) = seen_pairs.get(&key) {
                return Err(error(
                    format!(
                        "Relex rule for {} from {from} already declared on line {first}",
                        rule.target
                    ),
                    line_number,
                ));
            }
            seen_pairs.insert(key, line_number);
        }
        rules.push(rule);
        *raw = "";
    }
    Ok((lines.join("\n"), Some(rules)))
}

/// Parse `TARGET from A | B in mode MODE` (the comment already removed).
///
/// Splits on whitespace and `|` by hand: no regular expression, so no
/// backtracking on a hostile line.
fn parse_relex_line(body: &str, line_number: usize) -> Result<RelexRule, ParserGrammarError> {
    let bad = |why: String| ParserGrammarError {
        message: format!(
            "{MALFORMED_RELEX_MESSAGE} ({why}); expected 'TARGET from A | B in mode MODE'"
        ),
        line_number,
    };
    let spaced = body.replace('|', " | ");
    let words: Vec<&str> = spaced.split_whitespace().collect();
    if words.get(1) != Some(&"from") {
        return Err(bad("no 'from' after the target".to_string()));
    }
    let in_at = words.iter().rposition(|w| *w == "in").unwrap_or(0);
    if in_at < 3 || words.get(in_at + 1) != Some(&"mode") || words.len() != in_at + 3 {
        return Err(bad("no 'in mode MODE' at the end".to_string()));
    }
    let target = words[0];
    if !is_terminal(target) {
        return Err(bad(format!("'{target}' is not a terminal name")));
    }
    let mode = words[in_at + 2];
    if !is_mode(mode) {
        return Err(bad(format!("'{mode}' is not a mode name")));
    }

    let sources = &words[2..in_at];
    let mut from: Vec<String> = Vec::new();
    for (k, word) in sources.iter().enumerate() {
        if k % 2 == 1 {
            if *word != "|" {
                return Err(bad("sources must be separated by '|'".to_string()));
            }
            continue;
        }
        if !is_terminal(word) {
            return Err(bad(format!("'{word}' is not a terminal name")));
        }
        if from.iter().any(|f| f == word) {
            return Err(bad(format!("'{word}' is listed twice")));
        }
        from.push(word.to_string());
    }
    if sources.len().is_multiple_of(2) {
        return Err(bad("a source list cannot end with '|'".to_string()));
    }
    if from.len() > MAX_RELEX_FROM {
        return Err(bad(format!("more than {MAX_RELEX_FROM} sources")));
    }
    if from.iter().any(|f| f == target) {
        return Err(bad(format!("'{target}' cannot be re-read as itself")));
    }
    for name in std::iter::once(target).chain(from.iter().map(String::as_str)) {
        if RELEX_RESERVED.contains(&name) {
            return Err(bad(format!("'{name}' cannot take part in a relex rule")));
        }
    }
    Ok(RelexRule {
        target: target.to_string(),
        from,
        mode: mode.to_string(),
        line_number,
    })
}

/// Check that every terminal a relex rule names is a token of
/// `token_names` (the `.grammar`-only validation; modes need the `.tokens`
/// file, see [`cross_validate_relex`]).
pub fn validate_relex_rules(rules: &[RelexRule], token_names: &HashSet<String>) -> Vec<String> {
    let mut issues = Vec::new();
    for rule in rules {
        for name in std::iter::once(&rule.target).chain(&rule.from) {
            if !token_names.contains(name) {
                issues.push(format!(
                    "Line {}: Relex rule names undefined token '{name}'",
                    rule.line_number
                ));
            }
        }
    }
    issues
}

/// Check relex rules against the `.tokens` file: each terminal must be one
/// the lexer can produce, and each mode one of its pattern groups (or
/// `default`). A rule naming a missing mode would otherwise only fail when
/// a file first needs it.
pub fn cross_validate_relex(token_grammar: &TokenGrammar, rules: &[RelexRule]) -> Vec<String> {
    let defined = token_names(token_grammar);
    let mut issues = Vec::new();
    for rule in rules {
        for name in std::iter::once(&rule.target).chain(&rule.from) {
            if !defined.contains(name) {
                issues.push(format!(
                    "Error: Relex rule (line {}) names token '{name}' which is not defined in the tokens file",
                    rule.line_number
                ));
            }
        }
        if rule.mode != "default" && !token_grammar.groups.contains_key(&rule.mode) {
            issues.push(format!(
                "Error: Relex rule (line {}) names lexer mode '{}' which is not a group in the tokens file",
                rule.line_number, rule.mode
            ));
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::token_grammar::parse_token_grammar;

    fn rules(src: &str) -> Vec<RelexRule> {
        extract_relex_section(src).unwrap().1.unwrap()
    }

    fn refusal(src: &str) -> String {
        extract_relex_section(src).unwrap_err().to_string()
    }

    #[test]
    fn parses_rules_and_blanks_the_section_keeping_line_numbers() {
        let src = "relex:\n  SLASH from REGEX in mode div  # comment\n\n  # note\n  REGEX from SLASH|SLASH_EQUALS in mode default\nprog = NAME ;\n";
        let (rest, parsed) = extract_relex_section(src).unwrap();
        assert_eq!(rest, "\n\n\n\n\nprog = NAME ;\n");
        assert_eq!(
            parsed.unwrap(),
            vec![
                RelexRule {
                    target: "SLASH".into(),
                    from: vec!["REGEX".into()],
                    mode: "div".into(),
                    line_number: 2,
                },
                RelexRule {
                    target: "REGEX".into(),
                    from: vec!["SLASH".into(), "SLASH_EQUALS".into()],
                    mode: "default".into(),
                    line_number: 5,
                },
            ]
        );
    }

    #[test]
    fn a_source_without_the_section_is_returned_unchanged() {
        let src = "prog = NAME ;\n# relex: in a comment\n";
        assert_eq!(extract_relex_section(src).unwrap(), (src.to_string(), None));
        // An empty section is a section: Some(empty), not None.
        assert_eq!(rules("relex:\nprog = NAME ;"), Vec::<RelexRule>::new());
    }

    #[test]
    fn refuses_every_malformed_line() {
        for (line, why) in [
            ("SLASH REGEX in mode div", "no 'from'"),
            ("SLASH from REGEX in div", "no 'in mode MODE'"),
            ("SLASH from REGEX in mode div extra", "no 'in mode MODE'"),
            ("slash from REGEX in mode div", "'slash' is not a terminal"),
            ("SLASH from REGEX in mode d-v", "'d-v' is not a mode"),
            ("SLASH from REGEX NAME in mode div", "separated by '|'"),
            ("SLASH from REGEX | in mode div", "cannot end with '|'"),
            ("SLASH from REGEX | REGEX in mode div", "listed twice"),
            ("SLASH from SLASH in mode div", "re-read as itself"),
            ("EOF from SLASH in mode div", "'EOF' cannot take part"),
            ("SLASH from LEX_ERROR in mode div", "'LEX_ERROR' cannot take part"),
        ] {
            let message = refusal(&format!("relex:\n  {line}\n"));
            assert!(message.contains(MALFORMED_RELEX_MESSAGE) && message.contains(why), "{line}: {message}");
            assert!(message.starts_with("Line 2:"), "{message}");
        }
    }

    #[test]
    fn enforces_the_caps_and_pair_uniqueness() {
        let dup = refusal("relex:\n  A from B in mode m\n  A from C | B in mode n\n");
        assert!(dup.contains("A from B already declared on line 2"), "{dup}");
        assert!(refusal("relex:\n  A from B in mode m\nrelex:\n").contains("Duplicate"));
        assert!(refusal("relex:\n  A from B in mode m\nx = A ;\nrelex:\n").contains("Duplicate"));

        let sources: Vec<String> = (0..=MAX_RELEX_FROM).map(|i| format!("T{i}")).collect();
        let many = refusal(&format!("relex:\n  A from {} in mode m\n", sources.join(" | ")));
        assert!(many.contains("more than 64 sources"), "{many}");
        let long = refusal(&format!("relex:\n  A from B in mode m{}\n", "x".repeat(MAX_RELEX_LINE)));
        assert!(long.contains("longer than"), "{long}");

        let lines: String = (0..=MAX_RELEX_RULES).map(|i| format!("  A{i} from B in mode m\n")).collect();
        assert!(refusal(&format!("relex:\n{lines}")).contains("Too many relex rules"));
        // Negative control: exactly at the cap is accepted.
        let at_cap: String = (0..MAX_RELEX_RULES).map(|i| format!("  A{i} from B in mode m\n")).collect();
        assert_eq!(rules(&format!("relex:\n{at_cap}")).len(), MAX_RELEX_RULES);
    }

    #[test]
    fn the_plain_entry_point_refuses_the_section_and_the_relex_one_keeps_lines() {
        use crate::parser_grammar::{parse_parser_grammar, parse_parser_grammar_with_relex};
        let src = "# @version 3\nrelex:\n  A from B in mode m\nprog = A @bogus ;\n";
        let refused = parse_parser_grammar(src).unwrap_err();
        assert_eq!((refused.message.as_str(), refused.line_number), (RELEX_NEEDS_SIDE_TABLE_MESSAGE, 2));
        // The EBNF error after the section still reports its own line.
        assert_eq!(parse_parser_grammar_with_relex(src).unwrap_err().line_number, 4);
        let (grammar, relex) = parse_parser_grammar_with_relex(&src.replace(" @bogus", "")).unwrap();
        assert_eq!((grammar.version, grammar.rules[0].line_number), (3, 4));
        assert_eq!(relex.unwrap()[0].line_number, 3);
    }

    #[test]
    fn validates_tokens_and_modes() {
        let rules = rules("relex:\n  SLASH from REGEX | NOPE in mode div\n  REGEX from SLASH in mode nowhere\n");
        let names: HashSet<String> = ["SLASH", "REGEX"].iter().map(|s| s.to_string()).collect();
        assert_eq!(
            validate_relex_rules(&rules, &names),
            vec!["Line 2: Relex rule names undefined token 'NOPE'".to_string()]
        );
        let tokens = parse_token_grammar("REGEX = /x/\nSLASH = \"/\"\ngroup div:\n  SLASH = \"/\"\n").unwrap();
        let issues = cross_validate_relex(&tokens, &rules);
        assert_eq!(issues.len(), 2, "{issues:?}");
        assert!(issues[0].contains("token 'NOPE'"));
        assert!(issues[1].contains("mode 'nowhere'"));
        // `default` is always a mode.
        let ok = super::tests::rules("relex:\n  REGEX from SLASH in mode default\n");
        assert!(cross_validate_relex(&tokens, &ok).is_empty());
    }
}
