//! ts5.8 grammar gaps (#21879).
//!
//! The grammar parser is an ordered-choice packrat PEG: an alternation
//! commits to the FIRST alternative that matches and never comes back when a
//! later token fails. Contextual words such as `keyof`, `readonly`, `infer`,
//! `type` and `as` lex as NAME, so a rule that accepts a bare NAME matches a
//! prefix of the form that starts with the word. ts5.8.grammar had six gaps
//! of that kind or of plain omission; the `v_ts5_8` module of `_grammar.rs`
//! is regenerated from the fixed grammar:
//!
//! ```text
//! rule                  source that did not parse
//! --------------------  ------------------------------------
//! primary_type          keyof T, readonly T[], infer U
//! conditional_type      T extends U ? X : Y
//! import/export spec.   { type X }, { type X as Y }
//! typed_parameter_list  f(a, b,)
//! call_expression       super(1)
//! ts_as_expression      x as const, x as unknown as T
//! ```
//!
//! The second half checks the forms the new ordering must keep: `{ type }`
//! and `{ type as t }` still import a binding NAMED `type`, a rest parameter
//! still follows a comma, and generic array types and unions still parse.
//!
//! Slice B1 added five more forms:
//!
//! ```text
//! rule                      source that did not parse
//! ------------------------  ---------------------------------------
//! call / member_expression  f<T>(x), new Set<string>()
//! type_member               { a: string; b: number }, { a, b }
//! union / intersection      type X = | A | B
//! property_name, member     { default: 1 }, x.new, { new: number }
//! array_type                (typeof X)[number], T["k"], T[K][]
//! ```
//!
//! `a < b > (c)` is read as tsc reads it, a call with type argument `b`;
//! `a < b > c` and `a < b && c > (d)` stay comparisons.

use super::*;
use parser::grammar_parser::ASTNodeOrToken;

fn parse(source: &str) -> GrammarASTNode {
    parse_typescript(source, "ts5.8")
        .unwrap_or_else(|e| panic!("ts5.8: {source:?} failed to parse: {e}"))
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

/// The text of a token child, or `None` for a node child.
fn token_value(child: &ASTNodeOrToken) -> Option<&str> {
    match child {
        ASTNodeOrToken::Token(tok) => Some(tok.value.as_str()),
        ASTNodeOrToken::Node(_) => None,
    }
}

/// The values of `node`'s direct token children, joined by spaces.
fn tokens_of(node: &GrammarASTNode) -> String {
    node.children
        .iter()
        .filter_map(token_value)
        .collect::<Vec<_>>()
        .join(" ")
}

/// `tokens_of` for every `rule_name` node in `ast`.
fn all_tokens(ast: &GrammarASTNode, rule_name: &str) -> Vec<String> {
    find_nodes(ast, rule_name)
        .into_iter()
        .map(tokens_of)
        .collect()
}

/// True if some `rule_name` node's first child is the token `first`.
fn some_starts_with(ast: &GrammarASTNode, rule_name: &str, first: &str) -> bool {
    find_nodes(ast, rule_name)
        .into_iter()
        .any(|node| node.children.first().and_then(token_value) == Some(first))
}

// ── New forms ───────────────────────────────────────────────────────────────

#[test]
fn ts58_type_operators() {
    assert!(some_starts_with(
        &parse("let k: keyof T;"),
        "primary_type",
        "keyof"
    ));
    assert!(some_starts_with(
        &parse("let m: readonly number[];"),
        "primary_type",
        "readonly"
    ));
}

#[test]
fn ts58_conditional_type_with_infer() {
    let ast = parse("type A<T> = T extends Array<infer U> ? U : never;");
    let conditionals = all_tokens(&ast, "conditional_type");
    assert!(
        conditionals.iter().any(|t| t == "extends ? :"),
        "no extends-form conditional_type: {conditionals:?}"
    );
    assert!(all_tokens(&ast, "primary_type")
        .iter()
        .any(|t| t == "infer U"));
}

#[test]
fn ts58_type_only_specifiers() {
    assert_eq!(
        all_tokens(
            &parse(r#"import { type X, y } from "z";"#),
            "import_specifier"
        ),
        ["type X", "y"]
    );
    assert_eq!(
        all_tokens(
            &parse(r#"import { type X as Y } from "z";"#),
            "import_specifier"
        ),
        ["type X as Y"]
    );
    assert_eq!(
        all_tokens(&parse("export { type X, y };"), "export_specifier"),
        ["type X", "y"]
    );
}

#[test]
fn ts58_trailing_comma_in_typed_parameters() {
    let ast = parse("function f(a: number, b: string,) {}");
    let lists = find_nodes(&ast, "typed_parameter_list");
    assert_eq!(lists.len(), 1);
    assert_eq!(find_nodes(lists[0], "typed_parameter").len(), 2);
    assert_eq!(lists[0].children.last().and_then(token_value), Some(","));
}

#[test]
fn ts58_super_call() {
    let ast = parse("class A extends B { constructor() { super(1); } }");
    assert!(some_starts_with(&ast, "call_expression", "super"));
}

#[test]
fn ts58_as_const_and_chain() {
    assert_eq!(
        all_tokens(&parse("const a = [1, 2] as const;"), "ts_as_expression"),
        ["as const"]
    );
    let ast = parse("const a = b as unknown as C;");
    let nodes = find_nodes(&ast, "ts_as_expression");
    assert_eq!(nodes.len(), 1);
    assert_eq!(tokens_of(nodes[0]), "as as");
    let types = nodes[0]
        .children
        .iter()
        .filter(|c| matches!(c, ASTNodeOrToken::Node(n) if n.rule_name == "type_expression"))
        .count();
    assert_eq!(types, 2);
}

/// The rule names of `node`'s direct child nodes, in order.
fn child_rules(node: &GrammarASTNode) -> Vec<&str> {
    node.children
        .iter()
        .filter_map(|child| match child {
            ASTNodeOrToken::Node(sub) => Some(sub.rule_name.as_str()),
            ASTNodeOrToken::Token(_) => None,
        })
        .collect()
}

// ── New forms, slice B1 ─────────────────────────────────────────────────────

#[test]
fn ts58_type_arguments_on_new() {
    let ast = parse("new Set<string>();");
    assert!(find_nodes(&ast, "member_expression")
        .into_iter()
        .any(|node| {
            node.children.first().and_then(token_value) == Some("new")
                && child_rules(node).contains(&"type_arguments")
        }));
    let ast = parse("new Map<number, number>();");
    assert_eq!(find_nodes(&ast, "type_arguments").len(), 1);
    assert_eq!(all_tokens(&ast, "type_argument_list"), [","]);
}

#[test]
fn ts58_type_arguments_on_call() {
    let ast = parse("f<T>(x);");
    let calls = find_nodes(&ast, "call_expression");
    assert_eq!(calls.len(), 1);
    let rules = child_rules(calls[0]);
    assert_eq!(rules[rules.len() - 2..], ["type_arguments", "arguments"]);
}

#[test]
fn ts58_ambiguous_call_reads_as_tsc_does() {
    let ast = parse("a < b > (c);");
    let calls = find_nodes(&ast, "call_expression");
    assert_eq!(calls.len(), 1);
    assert!(child_rules(calls[0]).contains(&"type_arguments"));
    assert!(!all_tokens(&ast, "relational_expression")
        .iter()
        .any(|t| t == "< >"));
}

#[test]
fn ts58_type_member_separators() {
    assert_eq!(
        all_tokens(&parse("let t: { a: string; b: number };"), "type_member"),
        [";", ""]
    );
    assert_eq!(
        all_tokens(&parse("let u: { a: string, b: number };"), "type_member"),
        [",", ""]
    );
}

#[test]
fn ts58_leading_union_and_intersection_operator() {
    assert!(all_tokens(&parse("type X = | A | B;"), "union_type")
        .iter()
        .any(|t| t == "| |"));
    assert!(all_tokens(&parse("type Y = & A & B;"), "intersection_type")
        .iter()
        .any(|t| t == "& &"));
}

#[test]
fn ts58_reserved_word_property_names() {
    assert_eq!(
        all_tokens(
            &parse("let o = { default: false, new: 1 };"),
            "reserved_word"
        ),
        ["default", "new"]
    );
    assert_eq!(
        all_tokens(&parse("x.default; y.new;"), "reserved_word"),
        ["default", "new"]
    );
    assert_eq!(
        all_tokens(
            &parse("interface I { default: string; delete(): void }"),
            "reserved_word"
        ),
        ["default", "delete"]
    );
    let ast = parse("let t: { new: number };");
    assert_eq!(all_tokens(&ast, "reserved_word"), ["new"]);
    assert!(find_nodes(&ast, "construct_signature").is_empty());
}

#[test]
fn ts58_indexed_access_types() {
    let ast = parse("type A = (typeof X)[number];");
    let indexed: Vec<_> = find_nodes(&ast, "array_type")
        .into_iter()
        .filter(|node| child_rules(node).contains(&"type_expression"))
        .collect();
    assert_eq!(indexed.len(), 1);
    assert_eq!(tokens_of(indexed[0]), "[ ]");
    assert_eq!(
        find_nodes(&parse(r#"type B = T["k"];"#), "literal_type").len(),
        1
    );
    assert!(all_tokens(&parse("type C = T[K][];"), "array_type")
        .iter()
        .any(|t| t == "[ ] [ ]"));
}

#[test]
fn ts58_mapped_type_member_separator() {
    let ast = parse("type M = { [K in T]: X; };");
    let mapped = find_nodes(&ast, "mapped_type");
    assert_eq!(mapped.len(), 1);
    assert!(tokens_of(mapped[0]).ends_with("; }"));
    assert!(find_nodes(&ast, "object_type").is_empty());
}

// ── Kept forms ──────────────────────────────────────────────────────────────

#[test]
fn ts58_binding_named_type_still_imports() {
    assert_eq!(
        all_tokens(&parse(r#"import { type } from "z";"#), "import_specifier"),
        ["type"]
    );
    assert_eq!(
        all_tokens(
            &parse(r#"import { type as t } from "z";"#),
            "import_specifier"
        ),
        ["type as t"]
    );
}

#[test]
fn ts58_rest_parameter_after_comma() {
    let ast = parse("function f(a, ...r) {}");
    assert_eq!(find_nodes(&ast, "rest_typed_parameter").len(), 1);
}

#[test]
fn ts58_generic_array_and_union_types() {
    let ast = parse("let z: Foo<Bar>[];");
    let names: Vec<_> = find_nodes(&ast, "type_reference")
        .into_iter()
        .filter_map(|r| r.children.first().and_then(token_value))
        .collect();
    assert_eq!(names, ["Foo", "Bar"]);
    assert_eq!(find_nodes(&ast, "type_arguments").len(), 1);
    assert!(all_tokens(&parse("let u: A | B | C;"), "union_type")
        .iter()
        .any(|t| t == "| |"));
}

#[test]
fn ts58_comparisons_that_are_not_calls() {
    let ast = parse("a < b > c;");
    assert!(find_nodes(&ast, "type_arguments").is_empty());
    assert!(find_nodes(&ast, "call_expression").is_empty());
    assert!(all_tokens(&ast, "relational_expression")
        .iter()
        .any(|t| t == "< >"));
    assert!(find_nodes(&parse("a < b && c > (d);"), "type_arguments").is_empty());
}

#[test]
fn ts58_nested_generic_calls() {
    let ast = parse("f<Array<number> >(x);");
    assert_eq!(find_nodes(&ast, "type_arguments").len(), 2);
    let ast = parse("f<Map<string, Set<Array<T> > > >(x);");
    assert_eq!(find_nodes(&ast, "type_arguments").len(), 4);
    assert_eq!(find_nodes(&ast, "call_expression").len(), 1);
}

/// Flat lists of comparisons parse at any practical length. Each `a < b`
/// could start a type argument list, and without the grammar's fast-fail
/// check each later one nested inside the one before, so about 20 items
/// tripped `MAX_RULE_DEPTH`. `n` items must give `n` comparisons and no
/// type arguments; a chain of `n` names joined by `<` must give one
/// comparison with `n - 1` operators.
#[test]
fn ts58_flat_comparison_lists() {
    for n in [50, 200] {
        let items: Vec<String> = (0..n).map(|k| format!("i < {k}")).collect();
        for source in [
            format!("f({});", vec!["a < b"; n].join(", ")),
            format!("x = [{}];", items.join(", ")),
        ] {
            let ast = parse(&source);
            assert!(find_nodes(&ast, "type_arguments").is_empty());
            let comparisons = all_tokens(&ast, "relational_expression");
            assert_eq!(comparisons.iter().filter(|t| *t == "<").count(), n);
        }
        let ast = parse(&format!("x = {};", vec!["a"; n].join(" < ")));
        assert!(find_nodes(&ast, "type_arguments").is_empty());
        let chain = vec!["<"; n - 1].join(" ");
        assert!(all_tokens(&ast, "relational_expression").contains(&chain));
    }
}

// ── `>>` and `>>>` never close the type argument scan ─────────────────────
//
// This engine, alone among the ports, splits a `>>` or `>>>` token in place
// when the grammar asks for GREATER_THAN there (so that `Map<K, List<V>>`
// can close two levels in type positions). Every split, and every undo of
// one on backtrack, sweeps the whole packrat memo table, so its cost grows
// with how much has been parsed. The type argument scan,
// `call_type_arguments_ahead`, backtracks on every comparison it rules
// out. While it asked for a bare GREATER_THAN, each `a < b >> c` in a list
// split and unsplit the `>>` and swept the memo (16,000 items took 57 s in
// a release build instead of 1.6 s), and `f<a<b>>(` nested a dozen times
// went exponential (70 s). The scan now reads every `>` through
// `type_scan_close = !RIGHT_SHIFT !UNSIGNED_RIGHT_SHIFT GREATER_THAN`.
//
//   input            before (release)    after (release)
//   ---------------  ------------------  ---------------
//   16,000 x a<b>>c  57 s                1.8 s
//   f<a<b>>( x 12    70 s                13 ms

/// Every rule `call_type_arguments_ahead` can reach, in grammar order.
fn type_scan_rules() -> Vec<grammar_tools::parser_grammar::GrammarRule> {
    use grammar_tools::parser_grammar::GrammarElement as E;
    fn refs(element: &E, out: &mut Vec<String>) {
        match element {
            E::RuleReference { name } => out.push(name.clone()),
            E::TokenReference { .. }
            | E::Literal { .. }
            | E::AdjacencyPredicate { .. }
            | E::AutoInsert { .. } => {}
            E::Sequence { elements } => elements.iter().for_each(|e| refs(e, out)),
            E::Alternation { choices } => choices.iter().for_each(|e| refs(e, out)),
            E::Repetition { element }
            | E::Optional { element }
            | E::Group { element }
            | E::PositiveLookahead { element }
            | E::NegativeLookahead { element }
            | E::OneOrMore { element } => refs(element, out),
            E::SeparatedRepetition {
                element, separator, ..
            } => {
                refs(element, out);
                refs(separator, out);
            }
        }
    }
    let grammar = crate::_grammar::parser_grammar("ts5.8").expect("ts5.8 grammar");
    let mut wanted = vec!["call_type_arguments_ahead".to_string()];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(name) = wanted.pop() {
        if seen.insert(name.clone()) {
            let rule = grammar
                .rules
                .iter()
                .find(|r| r.name == name)
                .unwrap_or_else(|| panic!("ts5.8 has no rule {name}"));
            refs(&rule.body, &mut wanted);
        }
    }
    grammar
        .rules
        .into_iter()
        .filter(|r| seen.contains(&r.name))
        .collect()
}

/// The engine splits only when a TokenReference to GREATER_THAN meets a
/// RIGHT_SHIFT or UNSIGNED_RIGHT_SHIFT token. So the scan never splits if
/// its one GREATER_THAN reference sits in `type_scan_close`, behind
/// negative lookaheads for both merged tokens. The split count is not
/// observable from outside the engine, so this checks the compiled grammar
/// directly; `ts58_shift_lists_stay_linear` checks the cost.
#[test]
fn ts58_type_scan_never_asks_for_a_merged_closer() {
    use grammar_tools::parser_grammar::GrammarElement as E;
    fn greater_than_refs(element: &E) -> usize {
        match element {
            E::TokenReference { name } => usize::from(name == "GREATER_THAN"),
            E::RuleReference { .. }
            | E::Literal { .. }
            | E::AdjacencyPredicate { .. }
            | E::AutoInsert { .. } => 0,
            E::Sequence { elements } => elements.iter().map(greater_than_refs).sum(),
            E::Alternation { choices } => choices.iter().map(greater_than_refs).sum(),
            E::Repetition { element }
            | E::Optional { element }
            | E::Group { element }
            | E::PositiveLookahead { element }
            | E::NegativeLookahead { element }
            | E::OneOrMore { element } => greater_than_refs(element),
            E::SeparatedRepetition {
                element, separator, ..
            } => greater_than_refs(element) + greater_than_refs(separator),
        }
    }
    let rules = type_scan_rules();
    let names: Vec<&str> = rules.iter().map(|r| r.name.as_str()).collect();
    for expected in [
        "call_type_arguments_ahead",
        "type_scan_level_1",
        "type_scan_level_4",
        "type_scan_group_token",
        "type_scan_close",
    ] {
        assert!(
            names.contains(&expected),
            "{expected} not reached: {names:?}"
        );
    }
    for rule in &rules {
        let refs = greater_than_refs(&rule.body);
        if rule.name == "type_scan_close" {
            let token = |name: &str| E::TokenReference {
                name: name.to_string(),
            };
            assert_eq!(
                rule.body,
                E::Sequence {
                    elements: vec![
                        E::NegativeLookahead {
                            element: Box::new(token("RIGHT_SHIFT"))
                        },
                        E::NegativeLookahead {
                            element: Box::new(token("UNSIGNED_RIGHT_SHIFT"))
                        },
                        token("GREATER_THAN"),
                    ]
                }
            );
        } else {
            assert_eq!(
                refs, 0,
                "{} asks for GREATER_THAN directly; use type_scan_close",
                rule.name
            );
        }
    }
}

/// `>>` cannot close two type argument levels in an expression, as in the
/// Python and Go ports and as the spec says (nested generics that close
/// with `>>` are slice C). Before the fix this port read `f<A<B>>(x)` as a
/// call, because the split let `>>` close both levels.
#[test]
fn ts58_shift_closer_is_not_a_type_argument_closer() {
    for source in ["f<A<B>>(x);", "f<A<B<C>>>(x);", "new A<B<C>>(x);"] {
        let ast = parse(source);
        assert!(
            find_nodes(&ast, "type_arguments").is_empty(),
            "{source:?} read as a generic call"
        );
    }
    let ast = parse("f<A<B> >(x);");
    assert_eq!(find_nodes(&ast, "type_arguments").len(), 2);
    assert_eq!(find_nodes(&ast, "call_expression").len(), 1);
    for op in [">>", ">>>"] {
        let n = 50;
        for source in [
            format!("f({});", vec![format!("a < b {op} c"); n].join(", ")),
            format!("f({});", vec![format!("a < (b {op} c)"); n].join(", ")),
            format!("x = [{}];", vec![format!("a < b {op} (c)"); n].join(", ")),
        ] {
            let ast = parse(&source);
            assert!(find_nodes(&ast, "type_arguments").is_empty(), "{source}");
            let comparisons = all_tokens(&ast, "relational_expression");
            assert_eq!(comparisons.iter().filter(|t| *t == "<").count(), n);
            let shifts = all_tokens(&ast, "shift_expression");
            assert_eq!(shifts.iter().filter(|t| *t == op).count(), n);
        }
    }
}

/// The cost check behind `ts58_type_scan_never_asks_for_a_merged_closer`.
/// A list of `a < b >> c` must cost about what a list of `a < b` costs.
/// With the split, each item swept the memo table, so the shift list grew
/// quadratically: at 4,000 items in a debug build it took about ten times
/// as long as the plain list, and now about 1.5 times. The bound, four
/// times plus half a second, is generous so that a loaded machine does not
/// fail it, while the quadratic cost still does.
#[test]
fn ts58_shift_lists_stay_linear() {
    let n = 4000;
    let time = |item: &str| {
        let source = format!("f({});", vec![item; n].join(", "));
        let start = std::time::Instant::now();
        let ast = parse(&source);
        let elapsed = start.elapsed();
        assert!(find_nodes(&ast, "type_arguments").is_empty());
        elapsed
    };
    let plain = time("a < b");
    let shifted = time("a < b >> c");
    assert!(
        shifted < plain * 4 + std::time::Duration::from_millis(500),
        "{n} items of `a < b >> c` took {shifted:?}, against {plain:?} for `a < b`"
    );
}

/// `f<a<b>>(` nested twelve times went exponential with the split: each
/// level tried the scan, split `>>`, failed, unsplit it, and retried inside
/// the next attempt (70 s in a release build). It now ends at once: the
/// depth cap trips at seven levels, because without type arguments each
/// level is a parenthesised operand of a `>>`. Six levels parse as
/// comparisons, as in the Python and Go ports.
#[test]
fn ts58_nested_shift_closers_finish_quickly() {
    let nested = |n: usize| format!("{}x{};", "f<a<b>>(".repeat(n), ")".repeat(n));
    let start = std::time::Instant::now();
    let result = parse_typescript(&nested(12), "ts5.8");
    let elapsed = start.elapsed();
    assert!(
        elapsed < std::time::Duration::from_secs(10),
        "twelve nested `f<a<b>>(` took {elapsed:?}"
    );
    assert!(result.is_err(), "twelve levels should trip MAX_RULE_DEPTH");
    let ast = parse(&nested(6));
    assert!(find_nodes(&ast, "type_arguments").is_empty());
}

#[test]
fn ts58_mapped_type_without_separator() {
    let ast = parse("type M = { [K in T]: X };");
    assert_eq!(find_nodes(&ast, "mapped_type").len(), 1);
    assert!(find_nodes(&ast, "object_type").is_empty());
}

#[test]
fn ts58_quoted_property_name_stays_a_string() {
    let ast = parse(r#"x = { "default": 1 };"#);
    assert!(find_nodes(&ast, "reserved_word").is_empty());
    let names = find_nodes(&ast, "property_name");
    assert_eq!(names.len(), 1);
    match names[0].children.first() {
        Some(ASTNodeOrToken::Token(tok)) => assert_eq!(tok.effective_type_name(), "STRING"),
        other => panic!("property_name should start with a token, got {other:?}"),
    }
}

#[test]
fn ts58_still_rejects() {
    for source in ["let t: { a: string b: number };", r#"x."new";"#] {
        assert!(
            parse_typescript(source, "ts5.8").is_err(),
            "{source:?} should not parse"
        );
    }
}
