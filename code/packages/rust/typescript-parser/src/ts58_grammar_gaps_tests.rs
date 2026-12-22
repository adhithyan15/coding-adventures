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
