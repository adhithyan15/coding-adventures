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
