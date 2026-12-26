//! CSS error recovery (issue #23270): one construct the grammar refuses is
//! dropped alone.
//!
//! The helper writes a recovered tree back as compact rules, so a test reads
//! as "this went in, that survived".

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used)]

use coding_adventures_css_parser::{
    parse_css_recovering, parse_css_recovering_with_options, CssParserOptions, DroppedKind,
    RecoveredStylesheet,
};
use lexer::token::TokenType;
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};

fn parse(source: &str) -> RecoveredStylesheet {
    parse_css_recovering(source).unwrap_or_else(|e| panic!("{source:?}: {e}"))
}

/// Every token of `node`, one space between.
fn text(node: &GrammarASTNode, out: &mut Vec<String>) {
    for child in &node.children {
        match child {
            ASTNodeOrToken::Node(node) => text(node, out),
            ASTNodeOrToken::Token(token) if token.type_ != TokenType::Eof => {
                out.push(token.value.clone());
            }
            ASTNodeOrToken::Token(_) => {}
        }
    }
}

/// The top-level rules, each as its tokens run together.
fn rules_of(sheet: &RecoveredStylesheet) -> Vec<String> {
    sheet
        .stylesheet
        .children
        .iter()
        .filter_map(|child| match child {
            ASTNodeOrToken::Node(node) => {
                let mut out = Vec::new();
                text(node, &mut out);
                Some(out.concat())
            }
            ASTNodeOrToken::Token(_) => None,
        })
        .collect()
}

fn rules(source: &str) -> Vec<String> {
    rules_of(&parse(source))
}

/// Each case: a sheet, and what survives of it. `p{c:d}` follows every broken
/// construct, so none of them may take the sheet with it.
#[test]
fn a_bad_construct_is_dropped_alone() {
    for (broken, survives) in [
        // Declarations.
        ("a{b:$;e:f}", "a{e:f;}"),
        ("a{b c;e:f}", "a{e:f;}"),
        ("a{*zoom:1;e:f}", "a{e:f;}"),
        ("a{color:;e:f}", "a{e:f;}"),
        ("a{e:f;g}", "a{e:f;}"),
        ("a{:x;e:f}", "a{e:f;}"),
        ("a{b:1 !nope;e:f}", "a{e:f;}"),
        ("a{b:\"open\ne:f;g:h}", "a{g:h}"),
        ("a{b:url(x(y);e:f}", "a{e:f}"),
        ("a{b:);e:f}", "a{e:f}"),
        ("a{b:[;];e:f}", "a{e:f}"),
        ("a{b:{;};e:f}", "a{e:f}"),
        ("a{--x:{y:z};e:f}", "a{e:f}"),
        // Nested rules and at-rules.
        ("a{% {x:y} e:f}", "a{e:f}"),
        ("a{@media ^{x:y} e:f}", "a{e:f}"),
        ("a{@media ^;e:f}", "a{e:f}"),
        // Rules.
        ("% {x:y}", ""),
        ("a..b{x:y}", ""),
        ("a,{x:y}", ""),
        ("{x:y}", ""),
        ("@media ^{a{b:c}}", ""),
        ("@import ^;", ""),
    ] {
        let source = format!("{broken}p{{c:d}}");
        let sheet = parse(&source);
        let mut expected: Vec<String> = Vec::new();
        if !survives.is_empty() {
            expected.push(survives.to_string());
        }
        expected.push("p{c:d}".to_string());
        let found: Vec<String> = rules_of(&sheet);
        let squash = |rules: &[String]| rules.iter().map(|r| r.replace(';', "")).collect::<Vec<_>>();
        assert_eq!(squash(&found), squash(&expected), "{source:?}");
        assert!(!sheet.dropped.is_empty(), "{source:?}");
    }
}

/// A `;` or a `}` at the top level is part of the next rule's selector, so
/// that rule is what is dropped (CSS Syntax "consume a qualified rule").
#[test]
fn stray_punctuation_at_the_top_level_costs_the_next_rule_only() {
    for stray in [";", "}", ")", "]", "color:red;", "%"] {
        let source = format!("a{{b:c}}{stray}p{{c:d}}q{{e:f}}");
        assert_eq!(rules(&source), ["a{b:c}", "q{e:f}"], "{source:?}");
    }
    assert_eq!(rules("a{b:c}}}} q{e:f}"), ["a{b:c}"]);
    assert_eq!(rules("a{b:c} d e f"), ["a{b:c}"]);
}

/// End of input closes blocks, functions, brackets, at-rules and comments.
#[test]
fn end_of_input_closes_everything() {
    for (source, expected) in [
        ("a{b:c", "a{b:c}"),
        ("a{b:c;", "a{b:c;}"),
        ("@media screen{a{b:c", "@mediascreen{a{b:c}}"),
        ("a{w:calc(1px", "a{w:calc(1px)}"),
        ("a{w:x(y(z", "a{w:x(y(z))}"),
        ("@import \"z\"", "@importz;"),
        ("@u (a", "@u(a);"),
        ("@media screen{@x y}", "@mediascreen{@xy;}"),
        ("a{b:c}/* open", "a{b:c}"),
        ("a{", "a{}"),
    ] {
        let sheet = parse(source);
        assert_eq!(sheet.dropped, [], "{source:?}");
        assert_eq!(rules_of(&sheet), [expected], "{source:?}");
    }
    // Junk that nothing closes takes the rest of its block, and nothing more.
    assert_eq!(rules("a{b:c;d:[;e:f}g{h:i}"), ["a{b:c;}"]);
    assert_eq!(rules("a{b:c}d[{e:f}"), ["a{b:c}"]);
    assert_eq!(rules("a{b:c}[e:f"), ["a{b:c}"]);
}

#[test]
fn html_comment_delimiters_are_skipped_between_rules() {
    let sheet = parse("<!-- a{b:c} --> <!--d{e:f}-->");
    assert_eq!(sheet.dropped, []);
    assert_eq!(rules_of(&sheet), ["a{b:c}", "d{e:f}"]);
}

#[test]
fn dropped_constructs_are_reported_by_kind_and_place() {
    let sheet = parse("a{\n b:$;}\n% {}\n@media ^{}");
    let found: Vec<_> = sheet
        .dropped
        .iter()
        .map(|d| (d.kind, d.line, d.column, d.too_deep))
        .collect();
    assert_eq!(
        found,
        [
            (DroppedKind::Declaration, 2, 2, false),
            (DroppedKind::QualifiedRule, 3, 1, false),
            (DroppedKind::AtRule, 4, 1, false),
        ]
    );
}

/// Descendant selectors are split, and comments are not gaps, on the
/// recovering path as on the strict one.
#[test]
fn selectors_are_split_on_the_recovering_path() {
    let sheet = parse("$ {} .a .b, .c/**/.d{}");
    fn count(node: &GrammarASTNode) -> usize {
        usize::from(node.rule_name == "compound_selector")
            + node
                .children
                .iter()
                .map(|child| match child {
                    ASTNodeOrToken::Node(node) => count(node),
                    ASTNodeOrToken::Token(_) => 0,
                })
                .sum::<usize>()
    }
    assert_eq!(sheet.dropped.len(), 1);
    assert_eq!(count(&sheet.stylesheet), 3);
}

// ---------------------------------------------------------------------------
// Properties: what lies outside the garbage's scope survives.
// ---------------------------------------------------------------------------

struct Seeded(u64);

impl Seeded {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((self.0 >> 33) as usize) % bound
    }
}

/// Rules that together hold every construct. Each begins and ends a top-level
/// rule.
const RULES: &[&str] = &[
    "a{b:c;d:e;}",
    ".f .g>h{i:j(k,l) !important;}",
    "@media screen{m{n:o;}p{q:r;}}",
    "@import \"s\";",
    "t{u:v;& w{x:y;}z:1px;}",
    "[aa]::before,:hover{--bb:cc;}",
    "@font-face{dd:\"ee\";}",
];

/// Text without brackets or quotes, so it cannot open anything.
const FLAT: &[&str] = &[
    "$", "`", "<", "?", "^", "%", "#", "@", "!", ":", ",", ".", "|", "=", "ident", "1px", " ",
    "\\\n", "--v", "@k", "50%", "é", "\u{0}", "<!--", "-->",
];

/// Anything, unbalanced or not.
const WILD: &[&str] = &[
    "{", "}", "(", ")", "[", "]", ";", "\"", "'", "/*", "*/", "url(", "f(", "\\", "$", "a", " ",
    "\n", ":", "@media",
];

fn garbage(random: &mut Seeded, from: &[&str]) -> String {
    (0..1 + random.below(6))
        .map(|_| from[random.below(from.len())])
        .collect()
}

fn sheet_of(random: &mut Seeded) -> Vec<&'static str> {
    (0..2 + random.below(5))
        .map(|_| RULES[random.below(RULES.len())])
        .collect()
}

/// The expected summary of rules with nothing broken in them.
fn expected(parts: &[&str]) -> Vec<String> {
    let sheet = parse(&parts.concat());
    assert_eq!(sheet.dropped, []);
    rules_of(&sheet)
}

/// Garbage ended by `;`, put where a declaration may start, costs nothing
/// that was written.
#[test]
fn garbage_between_declarations_costs_nothing_else() {
    let mut random = Seeded(1);
    for _ in 0..600 {
        let parts = sheet_of(&mut random);
        let source = parts.concat();
        let spots: Vec<usize> = source
            .match_indices(['{', ';'])
            .map(|(at, _)| at + 1)
            // Not the `;` of a top-level at-rule, nor an at-rule's `{` when
            // its block holds rules.
            .filter(|&at| {
                let before = &source[..at];
                let depth = before.matches('{').count() - before.matches('}').count();
                let inside_media = before
                    .rfind("@media")
                    .is_some_and(|m| before[m..].matches('{').count() == 1 && depth == 1);
                depth > 0 && !inside_media
            })
            .collect();
        if spots.is_empty() {
            continue;
        }
        let at = spots[random.below(spots.len())];
        let junk = format!("{};", garbage(&mut random, FLAT));
        let broken = format!("{}{junk}{}", &source[..at], &source[at..]);
        let survived = rules(&broken);
        let clean = expected(&parts);
        // The junk may itself be a valid statement; what was written is kept.
        assert_eq!(survived.len(), clean.len(), "{broken:?}");
        for (found, written) in survived.iter().zip(&clean) {
            let mut rest = found.chars();
            assert!(
                written.chars().all(|c| rest.any(|f| f == c)),
                "{broken:?}: {written:?} is not within {found:?}"
            );
        }
    }
}

/// A bad rule put between rules costs nothing.
#[test]
fn a_bad_rule_between_rules_costs_nothing_else() {
    let mut random = Seeded(2);
    for _ in 0..600 {
        let parts = sheet_of(&mut random);
        let at = random.below(parts.len() + 1);
        let junk = format!("% {} {{x:y}}", garbage(&mut random, FLAT));
        let broken = format!("{}{junk}{}", parts[..at].concat(), parts[at..].concat());
        if junk.contains("\\\n") {
            continue;
        }
        assert_eq!(rules(&broken), expected(&parts), "{broken:?}");
    }
}

/// Whatever is inserted at whatever position, every rule that ended before it
/// is kept exactly.
#[test]
fn everything_before_the_garbage_survives() {
    let mut random = Seeded(3);
    for _ in 0..1_500 {
        let parts = sheet_of(&mut random);
        let source = parts.concat();
        let mut at = random.below(source.len() + 1);
        while !source.is_char_boundary(at) {
            at -= 1;
        }
        let broken = format!("{}{}{}", &source[..at], garbage(&mut random, WILD), &source[at..]);
        let mut whole = 0;
        let mut end = 0;
        for part in &parts {
            end += part.len();
            if end > at {
                break;
            }
            whole += 1;
        }
        let survived = rules(&broken);
        let clean = expected(&parts[..whole]);
        assert!(survived.starts_with(&clean), "{broken:?}: {survived:?} {clean:?}");
    }
}

/// Balanced garbage inside one rule leaves the rules after it alone too.
#[test]
fn balanced_garbage_stays_inside_its_rule() {
    let mut random = Seeded(4);
    for _ in 0..800 {
        let parts = sheet_of(&mut random);
        let inner = random.below(parts.len());
        let rule = parts[inner];
        // Just inside the rule's outer block.
        let Some(open) = rule.find('{') else { continue };
        let junk = format!("({});", garbage(&mut random, FLAT));
        if junk.contains("\\\n") {
            continue;
        }
        let damaged = format!("{}{junk}{}", &rule[..=open], &rule[open + 1..]);
        let before = parts[..inner].concat();
        let after = parts[inner + 1..].concat();
        let survived = rules(&format!("{before}{damaged}{after}"));
        assert!(survived.starts_with(&expected(&parts[..inner])), "{damaged:?}");
        assert!(survived.ends_with(&expected(&parts[inner + 1..])), "{damaged:?}");
    }
}

/// Totality over arbitrary text.
#[test]
fn cwe_248_any_text_within_the_limits_gives_a_stylesheet() {
    let mut random = Seeded(248);
    for round in 0..1_500 {
        let length = if round % 500 == 499 { 5_000 } else { random.below(16) };
        let source: String = (0..length)
            .map(|_| {
                let pool = if random.below(2) == 0 { WILD } else { FLAT };
                pool[random.below(pool.len())]
            })
            .collect();
        let sheet = parse(&source);
        assert_eq!(sheet.stylesheet.rule_name, "stylesheet", "{source:?}");
    }
}

/// The position is reported, the text never.
#[test]
fn cwe_209_what_was_dropped_is_not_quoted() {
    let sheet = parse("a{b:url(https://u:SECRET@h/(x)}");
    assert_eq!(sheet.dropped.len(), 1);
    assert!(!format!("{:?}", sheet.dropped).contains("SECRET"));
}

#[test]
fn cwe_400_the_size_limits_still_refuse_the_whole_source() {
    let options = CssParserOptions {
        max_source_bytes: 8,
        max_tokens: 3,
    };
    for source in ["$$$$$$$$$", "$$$$"] {
        assert!(parse_css_recovering_with_options(source, &options).is_err());
    }
    assert!(parse_css_recovering_with_options("$$$", &options).is_ok());
}

/// Far past the depth limit, on a 1 MiB stack, in either profile: the walk
/// returns, and where the deep construct is closed the rule after it is kept.
#[test]
fn cwe_674_hostile_nesting_is_dropped_on_a_one_mebibyte_stack() {
    let worker = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            // (before, opener, middle, closer, after)
            for (before, open, middle, close, after) in [
                ("", ".a{", "c:d", "}", ""),
                ("", "@media{", "a{c:d}", "}", ""),
                ("a{w:", "f(", "1", ")", "}"),
                ("a{w:calc(", "(", "1", ")", ")}"),
                ("a{w:", "f(", "1", "", ""),
                ("", ":not(", "a", ")", "{}"),
                ("", "::a(", "a", ")", "{}"),
                ("@supports ", "(", "a:1", ")", "{}"),
                ("", "(", "1", "", ""),
                ("", "[", "1", "]", "{}"),
                ("", "{", "1", "}", ""),
                ("", "@x{", "@y;", "}", ""),
                ("a{--x:", "{", "1", "}", "}"),
            ] {
                for levels in [130, 20_000] {
                    // `$` forces the recovering walk.
                    let source = format!(
                        "${{}}{before}{}{middle}{}{after} z{{}}",
                        open.repeat(levels),
                        close.repeat(levels)
                    );
                    let sheet = parse(&source);
                    // The `$` rule, and something of the deep construct.
                    assert!(sheet.dropped.len() >= 2 || close.is_empty(), "{open:?} {levels}");
                    if !close.is_empty() {
                        let last = rules_of(&sheet).pop();
                        assert_eq!(last.as_deref(), Some("z{}"), "{open:?} {levels}");
                    }
                }
            }
        })
        .unwrap();
    worker.join().unwrap();
}

/// Junk of the kinds that leave a construct unfinished: each token is in one
/// piece, so there is at most one dropped construct per byte.
#[test]
fn dropped_constructs_are_bounded_by_the_source() {
    for source in [
        "a{".repeat(50_000),
        "@m ".repeat(50_000),
        "a(".repeat(50_000),
        "x:y;".repeat(20_000),
        "}".repeat(100_000),
        format!("a{{{}}}", "b c;".repeat(20_000)),
    ] {
        let sheet = parse(&source);
        assert!(sheet.dropped.len() <= source.len(), "{:?}", &source[..8]);
    }
}

/// The `recover_css` examples of `code/specs/css-parser.warrant`.
#[test]
fn the_warrant_examples_hold() {
    for (source, kept, dropped) in [
        ("", 0, 0),
        ("a{b:}", 1, 1),
        ("a{b:c}a{:}", 2, 1),
        ("a{b:c", 1, 0),
        ("a{}}", 1, 1),
        ("a{}$", 1, 1),
    ] {
        let sheet = parse(source);
        let found = (sheet.stylesheet.children.len(), sheet.dropped.len());
        assert_eq!(found, (kept, dropped), "{source:?}");
    }
}
