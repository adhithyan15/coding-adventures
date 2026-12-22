//! `assignment_expression` ordering (#22207).
//!
//! The grammar parser is an ordered-choice packrat PEG: an alternation
//! commits to the FIRST alternative that matches and never revisits that
//! choice when a later token fails. ts1.0, ts2.0, ts3.0, ts5.0 and ts5.8
//! listed `conditional_expression` first, so in `x = 5;` the conditional
//! matched `x`, the alternation was done, and the statement then failed at
//! `=`. The conditional also matches a prefix of `(a) => a` and `x as T`, so
//! arrows, `as` and `satisfies` were unreachable in ts3.0-ts5.8 (ts4.0
//! included).
//!
//! The grammars now list the assignment form first and the conditional
//! last. Which versions have which form:
//!
//! ```text
//! form                          versions
//! ----------------------------  ---------------
//! x = 5;  a.b = c;  ...         all six
//! x ??= y;                      ts5.0, ts5.8
//! (a) => a                      ts2.0 and later
//! async arrow, as, satisfies    ts3.0 and later
//! ```
//!
//! The negative control moves the conditional back to the front of each
//! compiled grammar and checks that `x = 5;` fails again.

use super::*;
use grammar_tools::parser_grammar::{GrammarElement, ParserGrammar};
use parser::grammar_parser::ASTNodeOrToken;

const VERSIONS: [&str; 6] = ["ts1.0", "ts2.0", "ts3.0", "ts4.0", "ts5.0", "ts5.8"];
const TS3_PLUS: [&str; 4] = ["ts3.0", "ts4.0", "ts5.0", "ts5.8"];

fn parse_ok(source: &str, version: &str) -> GrammarASTNode {
    parse_typescript(source, version)
        .unwrap_or_else(|e| panic!("{version}: {source:?} failed to parse: {e}"))
}

/// Every node in the tree whose rule is `rule_name`, depth first.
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

fn child_rule(node: &GrammarASTNode, index: usize) -> Option<&str> {
    match node.children.get(index) {
        Some(ASTNodeOrToken::Node(sub)) => Some(sub.rule_name.as_str()),
        _ => None,
    }
}

/// Every `assignment_expression` built by the assignment form, i.e. whose
/// first child is the `left_hand_side_expression`.
fn assignment_nodes(ast: &GrammarASTNode) -> Vec<&GrammarASTNode> {
    find_nodes(ast, "assignment_expression")
        .into_iter()
        .filter(|node| child_rule(node, 0) == Some("left_hand_side_expression"))
        .collect()
}

#[test]
fn assignments_parse_under_every_version() {
    let cases: [(&str, &[&str]); 5] = [
        ("x = 5;", &VERSIONS),
        ("a.b = c;", &VERSIONS),
        ("a[i] += 1;", &VERSIONS),
        ("x = y = z;", &VERSIONS),
        ("x ??= y;", &["ts5.0", "ts5.8"]),
    ];
    for (source, versions) in cases {
        for version in versions {
            let ast = parse_ok(source, version);
            let nodes = assignment_nodes(&ast);
            assert!(
                !nodes.is_empty(),
                "{version}: {source:?} is not an assignment"
            );
            assert_eq!(
                child_rule(nodes[0], 1),
                Some("assignment_operator"),
                "{version}: {source:?}"
            );
        }
    }
}

#[test]
fn chained_assignment_nests_right() {
    for version in VERSIONS {
        let ast = parse_ok("x = y = z;", version);
        let nodes = assignment_nodes(&ast);
        assert_eq!(nodes.len(), 2, "{version}");
        match &nodes[0].children[2] {
            ASTNodeOrToken::Node(right) => assert_eq!(right, nodes[1], "{version}"),
            other => panic!("{version}: right operand is {other:?}"),
        }
    }
}

#[test]
fn other_assignment_alternatives_still_parse() {
    let cases: [(&str, &str, &[&str]); 9] = [
        ("a ? b : c;", "conditional_expression", &VERSIONS),
        ("(a) => a;", "arrow_function", &VERSIONS[1..]),
        ("a => a;", "arrow_function", &VERSIONS[1..]),
        ("x = (a) => a;", "arrow_function", &VERSIONS[1..]),
        ("async (a) => a;", "async_arrow_function", &TS3_PLUS),
        ("function* g() { yield x; }", "yield_expression", &TS3_PLUS),
        ("x as T;", "ts_as_expression", &TS3_PLUS),
        ("x satisfies T;", "ts_satisfies_expression", &TS3_PLUS),
        ("x = y as T;", "ts_as_expression", &TS3_PLUS),
    ];
    for (source, rule, versions) in cases {
        for version in versions {
            let ast = parse_ok(source, version);
            assert!(
                !find_nodes(&ast, rule).is_empty(),
                "{version}: {source:?} has no {rule}"
            );
        }
    }
    // A conditional is not mistaken for an assignment.
    for version in VERSIONS {
        assert!(
            assignment_nodes(&parse_ok("a ? b : c;", version)).is_empty(),
            "{version}"
        );
    }
}

/// `grammar` with `conditional_expression` moved back to the front of
/// `assignment_expression`, the order ts5.8 had before #22207.
fn conditional_first(mut grammar: ParserGrammar) -> ParserGrammar {
    let rule = grammar
        .rules
        .iter_mut()
        .find(|rule| rule.name == "assignment_expression")
        .expect("assignment_expression rule");
    let GrammarElement::Alternation { choices } = &mut rule.body else {
        panic!(
            "assignment_expression is not an alternation: {:?}",
            rule.body
        );
    };
    let at = choices
        .iter()
        .position(|c| matches!(c, GrammarElement::RuleReference { name } if name == "conditional_expression"))
        .expect("conditional_expression alternative");
    let conditional = choices.remove(at);
    choices.insert(0, conditional);
    grammar
}

#[test]
fn negative_control_conditional_first_fails_assignment() {
    for version in VERSIONS {
        let legacy = conditional_first(_grammar::parser_grammar(version).expect("grammar"));
        let parses = |source: &str| {
            let tokens = tokenize_typescript(source, version).expect("tokenize");
            GrammarParser::new(tokens, legacy.clone())
                .with_max_depth(MAX_RULE_DEPTH)
                .parse()
                .is_ok()
        };
        assert!(
            !parses("x = 5;"),
            "{version}: conditional-first grammar parsed `x = 5;`"
        );
        // The rebuilt grammar is otherwise intact.
        assert!(
            parses("a ? b : c;"),
            "{version}: conditional-first grammar failed `a ? b : c;`"
        );
    }
}
