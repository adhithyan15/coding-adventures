//! # Adapter — generic GrammarASTNode → typed `ast::Program`.
//!
//! The grammar-driven parser produces a generic tree of
//! [`GrammarASTNode`]s and [`Token`]s. The lowerer (`lower.rs`)
//! consumes a typed [`crate::ast::Program`] with semantically rich
//! variants. This module bridges the two.
//!
//! The mapping is mechanical: each rule in `adj_lang.grammar` has
//! one matching variant in the typed AST. The adapter walks the
//! parse tree by rule name, extracting tokens and child rule nodes
//! by structural position.
//!
//! ## Why a typed AST at all
//!
//! Keeping the lowerer's input typed has two benefits:
//!
//! 1. **Lowering stays small.** Walking a generic AST by
//!    `node.rule_name == "prior_decl"` works but is fragile;
//!    matching on `Statement::Prior { … }` is checked by the
//!    compiler.
//! 2. **The typed AST is reusable.** Other Rust consumers (an
//!    LSP, a formatter, a documentation generator) can build on
//!    `Statement` / `Term` without re-implementing the adapter.
//!
//! The adapter is small (~250 LOC) and shares the failure modes of
//! the generic parser: if the grammar accepts an input but the
//! adapter can't map it, that's an adapter bug, not a malformed
//! program.

use lexer::token::TokenType;
use math_frontend::{BigOp, BinOp, Func, MathExpr, Number, RelOp as MathRelOp, UnaryOp};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};

use crate::ast::{
    AggOp, Annotation, ArithOp, BinFn, CmpOp, Define, DefineKind, Evidence, ExitDef, ExprAst,
    FormulaDef, NamedFn, NumLit, OptDir, Program, RelOp, RuleLiteral, SmAction, SmGuard, StateDef,
    Statement, SymbolicDef, Term, TransitionDef,
};
use bignum_core::BigDecimal;
use std::str::FromStr;

/// Errors raised while adapting a generic AST to the typed AST.
///
/// These are *structural* — they fire when the parse tree doesn't
/// match the shape the adapter expects from the grammar. In
/// practice, a `Mismatch` indicates a divergence between
/// `adj_lang.grammar` and this adapter; a `MissingChild` indicates
/// an empty production where the grammar guarantees at least one
/// element.
#[derive(Debug, Clone, PartialEq)]
pub enum AdapterError {
    /// The parse tree's root rule was not `program`.
    NotProgram { actual: String },
    /// A node had a rule name the adapter did not expect at this
    /// position. Carries the expected name(s) for debugging.
    UnexpectedRule {
        expected: &'static str,
        actual: String,
    },
    /// A node was missing a required child element. `position` is a
    /// human-readable description of the slot.
    MissingChild {
        rule: String,
        position: &'static str,
    },
    /// A token had an unexpected type or shape (e.g. a NUMBER token
    /// whose `value` does not parse as `f64`).
    BadToken {
        rule: String,
        kind: TokenType,
        value: String,
        reason: &'static str,
    },
    /// A `latex "<math>"` expression or `constrain latex "<equation>"`
    /// could not be parsed by the repo's LaTeX MathFrontend.
    LatexParse { source: String, detail: String },
    /// An `asciimath "<math>"` expression could not be parsed by the repo's
    /// AsciiMath MathFrontend. AsciiMath is a SECOND math frontend that lowers
    /// through the same neutral `MathExpr` pipeline as `latex`; only the parse
    /// step is frontend-specific, so this is its counterpart to
    /// [`AdapterError::LatexParse`]. Once parsed, an unsupported node still
    /// surfaces as [`AdapterError::UnsupportedLatexMath`] — the shared
    /// neutral-tree lowering names its errors after that first frontend.
    AsciiMathParse { source: String, detail: String },
    /// A `mathml "<math>"` expression could not be parsed by the repo's MathML
    /// MathFrontend. MathML is a THIRD math frontend that lowers through the same
    /// neutral `MathExpr` pipeline as `latex`/`asciimath`; only the parse step is
    /// frontend-specific, so this is its counterpart to
    /// [`AdapterError::LatexParse`]. Once parsed, an unsupported node still
    /// surfaces as [`AdapterError::UnsupportedLatexMath`] — the shared
    /// neutral-tree lowering names its errors after that first frontend.
    MathMlParse { source: String, detail: String },
    /// A `unicodemath "<math>"` expression could not be parsed by the repo's
    /// Unicode-math MathFrontend. Unicode-math is a FOURTH math frontend that
    /// lowers through the same neutral `MathExpr` pipeline as
    /// `latex`/`asciimath`/`mathml`; only the parse step is frontend-specific, so
    /// this is its counterpart to [`AdapterError::LatexParse`]. Once parsed, an
    /// unsupported node still surfaces as [`AdapterError::UnsupportedLatexMath`] —
    /// the shared neutral-tree lowering names its errors after that first frontend.
    UnicodeMathParse { source: String, detail: String },
    /// LaTeX parsed successfully, but used math outside the ADJ arithmetic /
    /// constraint subset this surface can lower faithfully.
    UnsupportedLatexMath { source: String, detail: String },
    /// A native arithmetic expression exceeded the construction-depth budget.
    /// The adapter enforces this while folding operator spines so rejecting an
    /// adversarial input never leaves a recursively dropped, unbounded AST.
    ExpressionTooDeep { limit: usize },
}

/// Adapt the root `program` node.
pub fn adapt_program(root: &GrammarASTNode) -> Result<Program, AdapterError> {
    if root.rule_name != "program" {
        return Err(AdapterError::NotProgram {
            actual: root.rule_name.clone(),
        });
    }
    let mut statements = Vec::new();
    for child in &root.children {
        if let ASTNodeOrToken::Node(node) = child {
            // The `program` rule produces `statement` children plus
            // a trailing EOF token (which is `ASTNodeOrToken::Token`,
            // not a Node, so it skips this branch).
            if node.rule_name == "statement" {
                statements.push(adapt_statement(node)?);
            }
        }
    }
    Ok(Program { statements })
}

fn adapt_statement(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    if node.rule_name != "statement" {
        return Err(AdapterError::UnexpectedRule {
            expected: "statement",
            actual: node.rule_name.clone(),
        });
    }
    let child = first_child_node(node, "statement", "decl")?;
    match child.rule_name.as_str() {
        "prior_decl" => adapt_prior(child),
        "contributes_decl" => adapt_contributes(child),
        "interacts_decl" => adapt_interacts(child),
        "uncertain_decl" => adapt_uncertain(child),
        "observe_decl" => adapt_observe(child),
        "relate_decl" => adapt_relate(child),
        "rule_decl" => adapt_rule(child),
        "functional_decl" => adapt_functional(child),
        "context_order_decl" => adapt_context_order(child),
        "query_decl" => adapt_query(child),
        "let_decl" => adapt_let(child),
        "symbol_decl" => adapt_symbol(child),
        "constrain_latex_decl" => adapt_constrain_latex(child),
        "constrain_asciimath_decl" => adapt_constrain_asciimath(child),
        "constrain_decl" => adapt_constrain(child),
        "solve_decl" => adapt_solve(child),
        "check_decl" => Ok(Statement::Check),
        "optimize_decl" => adapt_optimize(child),
        "dictionary_decl" => adapt_dictionary(child),
        "define_decl" => adapt_define(child).map(Statement::Define),
        "rulebook_decl" => adapt_rulebook(child),
        "formulabook_decl" => adapt_formulabook(child),
        "table_decl" => adapt_table(child),
        "statemachine_decl" => adapt_statemachine(child),
        "argument_decl" => adapt_argument(child),
        "use_decl" => adapt_use(child),
        "import_decl" => adapt_import(child),
        other => Err(AdapterError::UnexpectedRule {
            expected: "one of prior_decl / contributes_decl / interacts_decl / uncertain_decl / observe_decl / query_decl / let_decl / symbol_decl / constrain_latex_decl / constrain_asciimath_decl / constrain_decl / solve_decl / check_decl / optimize_decl / dictionary_decl / define_decl / rulebook_decl / use_decl / import_decl",
            actual: other.to_string(),
        }),
    }
}

fn adapt_prior(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // prior_decl = "prior" NUMBER "for" term { annotation }
    let probability = expect_number_at(node, 1)?;
    let conclusion = expect_term_child(node, "prior_decl")?;
    let annotations = collect_annotations(node)?;
    Ok(Statement::Prior {
        probability,
        conclusion,
        annotations,
    })
}

fn adapt_contributes(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // contributes_decl = "contributes" NUMBER "from" evidence "to" term { annotation }
    //
    // The LR is the only NUMBER token that is a *direct* child of
    // contributes_decl: a predicate's threshold lives inside the nested
    // `evidence`/`predicate` node, so `expect_number_at(node, 1)` is
    // unambiguous. Likewise the conclusion is the only *direct* `term`
    // child — term-shaped evidence is nested inside the `evidence` node.
    let lr = expect_number_at(node, 1)?;
    let evidence_node = node
        .children
        .iter()
        .find_map(|c| match c {
            ASTNodeOrToken::Node(n) if n.rule_name == "evidence" => Some(n),
            _ => None,
        })
        .ok_or(AdapterError::MissingChild {
            rule: "contributes_decl".into(),
            position: "evidence",
        })?;
    let evidence = adapt_evidence(evidence_node)?;
    let conclusion =
        collect_term_children(node)
            .into_iter()
            .next()
            .ok_or(AdapterError::MissingChild {
                rule: "contributes_decl".into(),
                position: "conclusion term",
            })?;
    let annotations = collect_annotations(node)?;
    Ok(Statement::Contributes {
        lr,
        evidence,
        conclusion,
        annotations,
    })
}

fn adapt_evidence(node: &GrammarASTNode) -> Result<Evidence, AdapterError> {
    // evidence = predicate | term
    //
    // The matched alternative is flattened into `evidence`'s children
    // (grammar groups/alternations don't introduce wrapper nodes), so
    // the first child node is either a `predicate` or a `term`.
    let child = first_child_node(node, "evidence", "predicate or term")?;
    match child.rule_name.as_str() {
        "predicate" => adapt_predicate(child),
        "term" => Ok(Evidence::Term(adapt_term(child)?)),
        other => Err(AdapterError::UnexpectedRule {
            expected: "predicate or term",
            actual: other.to_string(),
        }),
    }
}

fn adapt_predicate(node: &GrammarASTNode) -> Result<Evidence, AdapterError> {
    // predicate = ( apply | IDENT ) ( GE | LE | GT | LT | EQEQ ) expr
    //
    // The LHS is either a bare slot IDENT or (RS-1) a FORMULA APPLICATION.
    //   - A bare slot appears as a direct `Name` token that is NOT one of the five
    //     comparison operators (operators are also lexed as Name, distinguished by
    //     value).
    //   - A formula application appears as an `apply` CHILD NODE (its own IDENT is
    //     nested inside, so it is never mistaken for the bare slot).
    // The RHS is the (single) direct `expr` child node.
    let mut slot: Option<String> = None;
    let mut op: Option<CmpOp> = None;
    for c in &node.children {
        if let ASTNodeOrToken::Token(t) = c {
            match t.value.as_str() {
                ">=" => op = Some(CmpOp::Ge),
                "<=" => op = Some(CmpOp::Le),
                ">" => op = Some(CmpOp::Gt),
                "<" => op = Some(CmpOp::Lt),
                "==" => op = Some(CmpOp::Eq),
                _ if t.type_ == TokenType::Name && slot.is_none() => {
                    slot = Some(t.value.clone());
                }
                _ => {}
            }
        }
    }
    // The LHS: a formula application if an `apply` node is present, else the bare
    // slot reference. (An application has no bare slot Name at this level, so the
    // two are mutually exclusive.)
    let lhs = if let Some(app) = first_named_child(node, "apply") {
        adapt_apply(app)?
    } else {
        ExprAst::Ref(slot.ok_or(AdapterError::MissingChild {
            rule: "predicate".into(),
            position: "slot identifier or formula application",
        })?)
    };
    let op = op.ok_or(AdapterError::MissingChild {
        rule: "predicate".into(),
        position: "comparison operator",
    })?;
    let rhs = if let Some(expr) = first_named_child(node, "expr") {
        adapt_expr(expr)?
    } else {
        // Bootstrap compatibility while regenerating from the previous grammar,
        // whose predicate RHS was a direct NUMBER token.
        node.children
            .iter()
            .find_map(|c| match c {
                ASTNodeOrToken::Token(t) if t.type_ == TokenType::Number => {
                    Some(parse_expr_numlit(&t.value, t.type_, "predicate").map(ExprAst::ExactLit))
                }
                _ => None,
            })
            .transpose()?
            .ok_or(AdapterError::MissingChild {
                rule: "predicate".into(),
                position: "right-hand expression",
            })?
    };
    Ok(Evidence::Predicate { lhs, op, rhs })
}

fn adapt_interacts(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // interacts_decl = "interacts" NUMBER "when" term "and" term { "and" term } "for" term { annotation }
    let lr = expect_number_at(node, 1)?;
    let terms = collect_term_children(node);
    if terms.len() < 3 {
        return Err(AdapterError::MissingChild {
            rule: "interacts_decl".into(),
            position: "at least two evidence terms + one conclusion",
        });
    }
    let conclusion = terms.last().cloned().unwrap();
    let evidence_set: Vec<Term> = terms[..terms.len() - 1].to_vec();
    let annotations = collect_annotations(node)?;
    Ok(Statement::Interacts {
        lr,
        evidence_set,
        conclusion,
        annotations,
    })
}

fn adapt_uncertain(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // uncertain_decl = "uncertain" LBRACE term { COMMA term } RBRACE "for" term { annotation }
    //
    // The grammar guarantees: 1+ domain terms inside the braces,
    // then 1 conclusion term after `for`. So `collect_term_children`
    // returns N+1 terms where the last one is the conclusion and
    // the first N are the domain.
    let terms = collect_term_children(node);
    if terms.len() < 2 {
        return Err(AdapterError::MissingChild {
            rule: "uncertain_decl".into(),
            position: "at least one domain term + one conclusion",
        });
    }
    let conclusion = terms.last().cloned().unwrap();
    let domain: Vec<Term> = terms[..terms.len() - 1].to_vec();
    let annotations = collect_annotations(node)?;
    Ok(Statement::Uncertain {
        domain,
        conclusion,
        annotations,
    })
}

fn adapt_observe(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // observe_decl = "observe" term { annotation }
    let term = expect_term_child(node, "observe_decl")?;
    let annotations = collect_annotations(node)?;
    Ok(Statement::Observe { term, annotations })
}

fn adapt_relate(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // relate_decl = "relate" term { annotation }
    // The edge is the single direct `term` child (its functor is the relation).
    let edge = expect_term_child(node, "relate_decl")?;
    let annotations = collect_annotations(node)?;
    Ok(Statement::Relate { edge, annotations })
}

fn adapt_rule(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // rule_decl = "rule" "{" "head" ":" term "when" ":" body_literal {"," body_literal}
    //             { annotation } "}"
    // The HEAD is the single direct `term` child (body terms nest under body_literal).
    let head = expect_term_child(node, "rule_decl")?;
    let mut body = Vec::new();
    for child in &node.children {
        if let ASTNodeOrToken::Node(n) = child {
            if n.rule_name == "body_literal" {
                // body_literal = [ "not" ] term — negation-as-failure when `not` present.
                let negated = n.children.iter().any(|c| {
                    matches!(c, ASTNodeOrToken::Token(t)
                        if t.type_ == TokenType::Name && t.value == "not")
                });
                let term = expect_term_child(n, "body_literal")?;
                body.push(RuleLiteral { negated, term });
            }
        }
    }
    if body.is_empty() {
        return Err(AdapterError::MissingChild {
            rule: "rule_decl".into(),
            position: "when: body literal",
        });
    }
    let annotations = collect_annotations(node)?;
    // ADJ73: optional trailing `priority: <tier>` (PR-C) and `context: <name>` (PR-B). Each
    // value is the first Name token AFTER its keyword literal (the COLON is a separate token).
    // Only structural Name tokens appear at the rule_decl level (head/when/priority/context +
    // the two values); body/head TERMS are Nodes, so they cannot be mistaken for a value.
    let priority = ident_after_keyword(node, "priority");
    let context = ident_after_keyword(node, "context");
    Ok(Statement::Rule {
        head,
        body,
        annotations,
        priority,
        context,
    })
}

/// The IDENT token that immediately follows the keyword literal `keyword` among a node's direct
/// token children (e.g. the tier after `priority`, the context after `context`). `None` if the
/// keyword is absent.
fn ident_after_keyword(node: &GrammarASTNode, keyword: &str) -> Option<String> {
    let mut seen = false;
    for child in &node.children {
        if let ASTNodeOrToken::Token(t) = child {
            if t.type_ == TokenType::Name && t.value == keyword {
                seen = true;
            } else if seen && t.type_ == TokenType::Name {
                return Some(t.value.clone());
            }
        }
    }
    None
}

fn adapt_context_order(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // context_order_decl = "context_order" "{" IDENT ">" IDENT { "," IDENT ">" IDENT } "}"
    // The IDENT tokens come in (higher, lower) pairs. Collect the Name tokens in order and pair
    // them up, skipping the `context_order` keyword and the `>` operator (the lexer surfaces GT
    // as a Name token whose value is ">"). Commas/braces are non-Name tokens, already excluded.
    let idents: Vec<String> = node
        .children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Token(t)
                if t.type_ == TokenType::Name && t.value != "context_order" && t.value != ">" =>
            {
                Some(t.value.clone())
            }
            _ => None,
        })
        .collect();
    if idents.is_empty() || !idents.len().is_multiple_of(2) {
        return Err(AdapterError::MissingChild {
            rule: "context_order_decl".into(),
            position: "higher > lower context pairs",
        });
    }
    let edges = idents
        .as_chunks::<2>().0.iter()
        .map(|p| (p[0].clone(), p[1].clone()))
        .collect();
    Ok(Statement::ContextOrder { edges })
}

fn adapt_functional(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // functional_decl = "functional" term — declare a predicate functional on its last
    // argument. Only the functor + arity of the term matter (arg names are placeholders).
    let term = expect_term_child(node, "functional_decl")?;
    let (functor, arity) = match &term {
        Term::Compound { functor, args } => (functor.clone(), args.len()),
        Term::Atom(name) => (name.clone(), 0),
        _ => {
            return Err(AdapterError::MissingChild {
                rule: "functional_decl".into(),
                position: "predicate term (compound or atom)",
            })
        }
    };
    Ok(Statement::Functional { functor, arity })
}

fn adapt_query(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // query_decl = QUESTION ( lookup_expr | term )
    //
    // A `lookup_expr` child is the RANGE / BRACKET lookup form (ADJ-TABLES RS-5c);
    // otherwise the query is the ordinary exact term goal (`? relation(k, $V)`).
    if let Some(lookup) = first_named_child(node, "lookup_expr") {
        return adapt_lookup(lookup);
    }
    let conclusion = expect_term_child(node, "query_decl")?;
    Ok(Statement::Query { conclusion })
}

fn adapt_lookup(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // lookup_expr   = "lookup" IDENT IDENT EQUALS signed_number "mode" IDENT "give" IDENT
    // signed_number = [ MINUS ] NUMBER
    //
    // The `lookup`/`mode`/`give` literals are IDENT-matched keywords, so they
    // surface as Name tokens interleaved with the table/column/mode identifiers.
    // The EQUALS token and the `signed_number` node sit BETWEEN key_col and the
    // `mode` literal, so the seven direct Name tokens are exactly, in order:
    //   [ "lookup", <table>, <key_col>, "mode", <mode>, "give", <value_col> ]
    // We bind by POSITION (not by value) so a column legitimately named "mode" or
    // "give" is never mistaken for a keyword.
    let names: Vec<&str> = node
        .children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name => Some(t.value.as_str()),
            _ => None,
        })
        .collect();
    if names.len() != 7 {
        return Err(AdapterError::MissingChild {
            rule: "lookup_expr".into(),
            position: "lookup <table> <key_col> = <n> mode <mode> give <value_col>",
        });
    }
    let table = names[1].to_string();
    let key_col = names[2].to_string();
    let mode = names[4].to_string();
    let value_col = names[6].to_string();
    let key_value = adapt_signed_number(
        first_named_child(node, "signed_number").ok_or(AdapterError::MissingChild {
            rule: "lookup_expr".into(),
            position: "signed_number (the query value)",
        })?,
    )?;
    Ok(Statement::RangeLookup {
        table,
        key_col,
        key_value,
        mode,
        value_col,
    })
}

fn adapt_signed_number(node: &GrammarASTNode) -> Result<NumLit, AdapterError> {
    // signed_number = [ MINUS ] NUMBER — an optional leading MINUS then a NUMBER.
    // A leading MINUS folds into the parsed literal by prefixing the raw text, so
    // the exact value is negated with no digit loss (parse handles "-").
    let mut negative = false;
    let mut raw: Option<&str> = None;
    for c in &node.children {
        if let ASTNodeOrToken::Token(t) = c {
            match t.type_ {
                TokenType::Minus => negative = true,
                TokenType::Number => raw = Some(t.value.as_str()),
                _ => {}
            }
        }
    }
    let raw = raw.ok_or(AdapterError::MissingChild {
        rule: "signed_number".into(),
        position: "NUMBER",
    })?;
    let owned;
    let text = if negative {
        owned = format!("-{raw}");
        owned.as_str()
    } else {
        raw
    };
    parse_numlit(text, TokenType::Number, "signed_number")
}

fn adapt_let(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // let_decl = "let" IDENT EQUALS expr
    //
    // Two Name tokens are direct children: the `let` keyword and the
    // binding name. `let` is not a reserved keyword (it lexes as a plain
    // Name), so we take the first Name token whose value isn't "let".
    let name = node
        .children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name && t.value != "let" => {
                Some(t.value.clone())
            }
            _ => None,
        })
        .next()
        .ok_or(AdapterError::MissingChild {
            rule: "let_decl".into(),
            position: "binding name",
        })?;
    let expr_node = first_named_child(node, "expr").ok_or(AdapterError::MissingChild {
        rule: "let_decl".into(),
        position: "expr",
    })?;
    let expr = adapt_expr(expr_node)?;
    Ok(Statement::Let { name, expr })
}

fn adapt_symbol(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // symbol_decl = "symbol" IDENT COLON term
    // The name is the first Name token that isn't the `symbol` keyword; the
    // sort is the (only) direct `term` child.
    let name = node
        .children
        .iter()
        .find_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name && t.value != "symbol" => {
                Some(t.value.clone())
            }
            _ => None,
        })
        .ok_or(AdapterError::MissingChild {
            rule: "symbol_decl".into(),
            position: "symbol name",
        })?;
    let sort = expect_term_child(node, "symbol_decl")?;
    Ok(Statement::Symbol { name, sort })
}

fn adapt_constrain(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // constrain_decl = "constrain" expr relop expr
    let exprs: Vec<&GrammarASTNode> = node
        .children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Node(n) if n.rule_name == "expr" => Some(n),
            _ => None,
        })
        .collect();
    let lhs = adapt_expr(exprs.first().ok_or(AdapterError::MissingChild {
        rule: "constrain_decl".into(),
        position: "left-hand expr",
    })?)?;
    let rhs = adapt_expr(exprs.get(1).ok_or(AdapterError::MissingChild {
        rule: "constrain_decl".into(),
        position: "right-hand expr",
    })?)?;
    let relop_node = first_named_child(node, "relop").ok_or(AdapterError::MissingChild {
        rule: "constrain_decl".into(),
        position: "relop",
    })?;
    let op = rel_op_from_node(relop_node)?;
    Ok(Statement::Constrain { lhs, op, rhs })
}

/// `formula_relation = expr [ relop expr ]` (FL-8) — a formula's final body.
/// One `expr` child ⇒ plain arithmetic, returned as-is. Two `expr` children
/// (with a `relop` between them) ⇒ `ExprAst::Compare`. Mirrors
/// [`adapt_constrain`]'s child-collection shape exactly, since both rules
/// have the identical `expr relop expr` structure — only the destination
/// (a statement there, an expression here) differs.
fn adapt_formula_relation(node: &GrammarASTNode) -> Result<ExprAst, AdapterError> {
    let exprs: Vec<&GrammarASTNode> = node
        .children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Node(n) if n.rule_name == "expr" => Some(n),
            _ => None,
        })
        .collect();
    let lhs = adapt_expr(exprs.first().ok_or(AdapterError::MissingChild {
        rule: "formula_relation".into(),
        position: "left-hand expr",
    })?)?;
    match exprs.get(1) {
        None => Ok(lhs),
        Some(rhs_node) => {
            let rhs = adapt_expr(rhs_node)?;
            let relop_node =
                first_named_child(node, "relop").ok_or(AdapterError::MissingChild {
                    rule: "formula_relation".into(),
                    position: "relop",
                })?;
            let op = rel_op_from_node(relop_node)?;
            Ok(ExprAst::Compare(op, Box::new(lhs), Box::new(rhs)))
        }
    }
}

fn adapt_constrain_latex(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // constrain_latex_decl = "constrain" latex_relation
    // latex_relation = "latex" STRING
    let relation = first_named_child(node, "latex_relation").ok_or(AdapterError::MissingChild {
        rule: "constrain_latex_decl".into(),
        position: "latex relation",
    })?;
    let source = latex_string_from_node(relation, "latex_relation")?;
    let math = parse_latex_math(&source)?;
    let MathExpr::Rel(op, lhs, rhs) = &math else {
        return Err(AdapterError::UnsupportedLatexMath {
            source,
            detail: "expected a LaTeX relation such as x^2 = 4".into(),
        });
    };
    let op = lower_latex_relop(*op, &source)?;
    Ok(Statement::Constrain {
        lhs: latex_math_to_expr_ast(lhs, &source)?,
        op,
        rhs: latex_math_to_expr_ast(rhs, &source)?,
    })
}

/// Lower `constrain asciimath "x^2 = 4"` to a `Statement::Constrain`.
///
/// This is the exact mirror of [`adapt_constrain_latex`]: the ONLY difference is
/// which frontend parses the string. The AsciiMath frontend yields the SAME
/// neutral `MathExpr::Rel(op, lhs, rhs)`, so the relation operator lowers through
/// the same `lower_latex_relop` and both sides through the same
/// `latex_math_to_expr_ast` used by every other math surface. No new relation
/// semantics, no new tree-walker — one constraint code path, one frontend swap.
fn adapt_constrain_asciimath(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // constrain_asciimath_decl = "constrain" asciimath_relation
    // asciimath_relation = "asciimath" STRING
    let relation =
        first_named_child(node, "asciimath_relation").ok_or(AdapterError::MissingChild {
            rule: "constrain_asciimath_decl".into(),
            position: "asciimath relation",
        })?;
    let source = latex_string_from_node(relation, "asciimath_relation")?;
    let math = parse_asciimath_math(&source)?;
    let MathExpr::Rel(op, lhs, rhs) = &math else {
        return Err(AdapterError::UnsupportedLatexMath {
            source,
            detail: "expected an AsciiMath relation such as x^2 = 4".into(),
        });
    };
    let op = lower_latex_relop(*op, &source)?;
    Ok(Statement::Constrain {
        lhs: latex_math_to_expr_ast(lhs, &source)?,
        op,
        rhs: latex_math_to_expr_ast(rhs, &source)?,
    })
}

fn adapt_solve(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // solve_decl = "solve" "for" LBRACE IDENT { COMMA IDENT } RBRACE
    // Every Name token except the `solve` / `for` keywords is a target.
    let names: Vec<String> = node
        .children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Token(t)
                if t.type_ == TokenType::Name && t.value != "solve" && t.value != "for" =>
            {
                Some(t.value.clone())
            }
            _ => None,
        })
        .collect();
    if names.is_empty() {
        return Err(AdapterError::MissingChild {
            rule: "solve_decl".into(),
            position: "at least one target symbol",
        });
    }
    Ok(Statement::SolveFor { names })
}

fn adapt_optimize(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // optimize_decl = ( "minimize" | "maximize" ) expr
    // The direction is the leading Name token ("minimize"/"maximize", both
    // IDENT-matched literals); the objective is the `expr` child.
    let dir = node
        .children
        .iter()
        .find_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name && t.value == "minimize" => {
                Some(OptDir::Minimize)
            }
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name && t.value == "maximize" => {
                Some(OptDir::Maximize)
            }
            _ => None,
        })
        .ok_or(AdapterError::MissingChild {
            rule: "optimize_decl".into(),
            position: "minimize / maximize keyword",
        })?;
    let expr_node = first_named_child(node, "expr").ok_or(AdapterError::MissingChild {
        rule: "optimize_decl".into(),
        position: "objective expr",
    })?;
    let objective = adapt_expr(expr_node)?;
    Ok(Statement::Optimize { dir, objective })
}

/// The first `TokenType::Name` token whose value isn't `keyword`. Used to pull a
/// declaration's name out from beside its leading keyword.
fn first_name_not<'a>(node: &'a GrammarASTNode, keyword: &str) -> Option<&'a str> {
    node.children.iter().find_map(|c| match c {
        ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name && t.value != keyword => {
            Some(t.value.as_str())
        }
        _ => None,
    })
}

fn adapt_dictionary(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // dictionary_decl = "dictionary" IDENT LBRACE { define_decl } RBRACE
    let name = first_name_not(node, "dictionary")
        .ok_or(AdapterError::MissingChild {
            rule: "dictionary_decl".into(),
            position: "dictionary name",
        })?
        .to_string();
    let defines = node
        .children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Node(n) if n.rule_name == "define_decl" => Some(adapt_define(n)),
            _ => None,
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Statement::Dictionary { name, defines })
}

fn adapt_define(node: &GrammarASTNode) -> Result<Define, AdapterError> {
    // define_decl = "define" IDENT COLON define_kind { surface_clause }
    let name = first_name_not(node, "define")
        .ok_or(AdapterError::MissingChild {
            rule: "define_decl".into(),
            position: "term name",
        })?
        .to_string();
    let kind_node = first_named_child(node, "define_kind").ok_or(AdapterError::MissingChild {
        rule: "define_decl".into(),
        position: "define_kind",
    })?;
    let kind = adapt_define_kind(kind_node)?;
    let mut surfaces = Vec::new();
    for c in &node.children {
        if let ASTNodeOrToken::Node(n) = c {
            if n.rule_name == "surface_clause" {
                for sc in &n.children {
                    if let ASTNodeOrToken::Token(t) = sc {
                        if t.type_ == TokenType::String {
                            surfaces.push(unquote_string(&t.value));
                        }
                    }
                }
            }
        }
    }
    Ok(Define {
        name,
        kind,
        surfaces,
    })
}

fn adapt_define_kind(node: &GrammarASTNode) -> Result<DefineKind, AdapterError> {
    // define_kind = "hypothesis"
    //             | "finding" [ "values" LBRACK IDENT {COMMA IDENT} RBRACK ]
    //             | "entity"
    //             | "relation" "from" IDENT "to" IDENT
    // hypothesis/finding/values/entity/relation are IDENT-matched literals, so
    // they surface as Name tokens; `from`/`to` are lexer keywords (Keyword
    // tokens), so they do NOT appear in this Name list. The first Name selects
    // the kind; the rest are the value names (finding) or domain/range (relation).
    let names: Vec<&str> = node
        .children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name => Some(t.value.as_str()),
            _ => None,
        })
        .collect();
    match names.first().copied() {
        Some("hypothesis") => Ok(DefineKind::Hypothesis),
        Some("entity") => Ok(DefineKind::Entity),
        Some("relation") => {
            // "relation" "from" IDENT "to" IDENT. The `from`/`to` structural words
            // surface as Name tokens too, so exclude them by value; the two
            // remaining names are the domain and range entity kinds.
            let entities: Vec<&str> = names
                .iter()
                .skip(1)
                .filter(|v| !matches!(**v, "from" | "to"))
                .copied()
                .collect();
            let from = entities
                .first()
                .ok_or(AdapterError::MissingChild {
                    rule: "define_kind".into(),
                    position: "relation domain (from)",
                })?
                .to_string();
            let to = entities
                .get(1)
                .ok_or(AdapterError::MissingChild {
                    rule: "define_kind".into(),
                    position: "relation range (to)",
                })?
                .to_string();
            Ok(DefineKind::Relation { from, to })
        }
        Some("finding") => {
            // The remaining Name tokens are the value names. `values` and the
            // brackets/comma are structural; exclude them by value.
            let values = names
                .iter()
                .skip(1)
                .filter(|v| !matches!(**v, "values" | "[" | "]" | ","))
                .map(|v| v.to_string())
                .collect();
            Ok(DefineKind::Finding { values })
        }
        _ => Err(AdapterError::MissingChild {
            rule: "define_kind".into(),
            position: "`hypothesis` / `finding` / `entity` / `relation`",
        }),
    }
}

fn adapt_rulebook(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // rulebook_decl = "rulebook" IDENT LBRACE { statement } RBRACE
    let name = first_name_not(node, "rulebook")
        .ok_or(AdapterError::MissingChild {
            rule: "rulebook_decl".into(),
            position: "rulebook name",
        })?
        .to_string();
    // The body is a sequence of `statement` nodes — adapt each through the
    // same dispatcher, so a rulebook may hold any clause (and its own `use`).
    let statements = node
        .children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Node(n) if n.rule_name == "statement" => Some(adapt_statement(n)),
            _ => None,
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Statement::Rulebook { name, statements })
}

fn adapt_formulabook(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // formulabook_decl = "formulabook" IDENT LBRACE { formulabook_item } RBRACE
    // The name is the first Name token that isn't the `formulabook` keyword; each
    // `formulabook_item` wraps a `use_decl` (a vocabulary binding), a `formula_decl`
    // (a definition), or (FL-10) a `symbolic_decl` (a solved equation).
    let name = first_name_not(node, "formulabook")
        .ok_or(AdapterError::MissingChild {
            rule: "formulabook_decl".into(),
            position: "formulabook name",
        })?
        .to_string();
    let mut uses = Vec::new();
    let mut formulas = Vec::new();
    let mut symbolics = Vec::new();
    for c in &node.children {
        if let ASTNodeOrToken::Node(item) = c {
            if item.rule_name == "formulabook_item" {
                let inner = first_child_node(
                    item,
                    "formulabook_item",
                    "use_decl, formula_decl, or symbolic_decl",
                )?;
                match inner.rule_name.as_str() {
                    "use_decl" => {
                        if let Statement::Use(u) = adapt_use(inner)? {
                            uses.push(u);
                        }
                    }
                    "formula_decl" => formulas.push(adapt_formula(inner)?),
                    "symbolic_decl" => symbolics.push(adapt_symbolic(inner)?),
                    other => {
                        return Err(AdapterError::UnexpectedRule {
                            expected: "use_decl, formula_decl, or symbolic_decl",
                            actual: other.to_string(),
                        })
                    }
                }
            }
        }
    }
    Ok(Statement::Formulabook {
        name,
        symbolics,
        uses,
        formulas,
    })
}

fn adapt_formula(node: &GrammarASTNode) -> Result<FormulaDef, AdapterError> {
    // formula_decl = "formula" IDENT LPAREN [ formula_params ] RPAREN
    //                formula_body [ formula_requires ] { annotation }
    //
    // The name is the first Name token that isn't the `formula` keyword (the
    // parameter Name tokens live INSIDE the nested `formula_params` node, so they
    // are not direct children and cannot be mistaken for the name).
    let name = first_name_not(node, "formula")
        .ok_or(AdapterError::MissingChild {
            rule: "formula_decl".into(),
            position: "formula name",
        })?
        .to_string();
    // formula_params = IDENT { COMMA IDENT } — the parameter names are the Name
    // tokens of the `formula_params` child (COMMA is a punctuation token). Absent
    // (a zero-parameter formula) yields an empty vector.
    let params = first_named_child(node, "formula_params")
        .map(|p| {
            p.children
                .iter()
                .filter_map(|c| match c {
                    ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name => Some(t.value.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    // formula_body = EQUALS formula_relation | LBRACE { formula_step } formula_relation RBRACE
    // Both forms wrap the body in a `formula_body` node. The single-expression
    // sugar leaves `steps` empty and `body` = the sole formula_relation; the
    // block form collects each `let`-step (in source order) and takes the
    // FINAL formula_relation (the direct `formula_relation` child of
    // `formula_body` — a step's own expr is nested one level deeper, inside
    // its `formula_step` node, so it is not mistaken for the body). RS-2.
    let body_node = first_named_child(node, "formula_body").ok_or(AdapterError::MissingChild {
        rule: "formula_decl".into(),
        position: "formula_body",
    })?;
    let mut steps = Vec::new();
    for child in &body_node.children {
        if let ASTNodeOrToken::Node(step_node) = child {
            if step_node.rule_name == "formula_step" {
                // formula_step = "let" IDENT EQUALS expr
                let step_name = first_name_not(step_node, "let")
                    .ok_or(AdapterError::MissingChild {
                        rule: "formula_step".into(),
                        position: "step name",
                    })?
                    .to_string();
                let step_expr_node =
                    first_named_child(step_node, "expr").ok_or(AdapterError::MissingChild {
                        rule: "formula_step".into(),
                        position: "step expr",
                    })?;
                steps.push(crate::ast::FormulaStep {
                    name: step_name,
                    expr: adapt_expr(step_expr_node)?,
                });
            }
        }
    }
    // The FINAL body node — `formula_relation = expr [ relop expr ]` (FL-8).
    // ONE `expr` child ⇒ the existing plain-arithmetic body, unchanged. TWO
    // `expr` children (with a `relop` between them) ⇒ a comparison formula;
    // built the exact same way `adapt_constrain` builds `Statement::Constrain`
    // (collect the `expr` children in source order, resolve the `relop`
    // child), just yielding an `ExprAst::Compare` instead of a statement.
    let relation_node =
        first_named_child(body_node, "formula_relation").ok_or(AdapterError::MissingChild {
            rule: "formula_decl".into(),
            position: "formula_relation",
        })?;
    let body = adapt_formula_relation(relation_node)?;
    // Preserve precondition and argument order exactly. Predicate semantics and
    // arity are deliberately a lowering concern.
    let mut preconditions = Vec::new();
    if let Some(requires) = first_named_child(node, "formula_requires") {
        for child in &requires.children {
            let ASTNodeOrToken::Node(precondition) = child else {
                continue;
            };
            if precondition.rule_name != "formula_precondition" {
                continue;
            }
            let predicate = precondition
                .children
                .iter()
                .find_map(|child| match child {
                    ASTNodeOrToken::Token(token) if token.type_ == TokenType::Name => {
                        Some(token.value.clone())
                    }
                    _ => None,
                })
                .ok_or(AdapterError::MissingChild {
                    rule: "formula_precondition".into(),
                    position: "predicate name",
                })?;
            let arguments = precondition
                .children
                .iter()
                .filter_map(|child| match child {
                    ASTNodeOrToken::Node(expr) if expr.rule_name == "expr" => Some(expr),
                    _ => None,
                })
                .map(adapt_expr)
                .collect::<Result<Vec<_>, _>>()?;
            preconditions.push(crate::ast::FormulaPrecondition {
                predicate,
                arguments,
            });
        }
    }
    // Same provenance envelope as every grounded clause (`{ annotation }`).
    let annotations = collect_annotations(node)?;
    Ok(FormulaDef {
        name,
        params,
        steps,
        body,
        preconditions,
        annotations,
    })
}

/// `symbolic_decl = "symbolic" IDENT LPAREN [ formula_params ] RPAREN
///                   LBRACE expr EQEQ expr RBRACE
///                   "for" IDENT
///                   { annotation }` (ADJ-FORMULA-LIBRARIES FL-10).
///
/// `for` is a lexer keyword (see `adj_lang.tokens`), so — unlike `symbolic`,
/// which is an IDENT-matched literal — it never surfaces as a `Name` token.
/// [`direct_name_tokens`] therefore yields exactly `["symbolic", <name>,
/// <solve_for>]` in source order (parameter names live inside the nested
/// `formula_params` node, exactly as in [`adapt_formula`], so they never
/// pollute this list). The name is the first entry that isn't `symbolic`;
/// the solve-for target is the last entry overall, since it is the only Name
/// token that follows the `{ expr == expr }` block.
fn adapt_symbolic(node: &GrammarASTNode) -> Result<SymbolicDef, AdapterError> {
    let name = first_name_not(node, "symbolic")
        .ok_or(AdapterError::MissingChild {
            rule: "symbolic_decl".into(),
            position: "symbolic name",
        })?
        .to_string();
    let solve_for = direct_name_tokens(node)
        .last()
        .cloned()
        .ok_or(AdapterError::MissingChild {
            rule: "symbolic_decl".into(),
            position: "solve-for target",
        })?;
    // formula_params = IDENT { COMMA IDENT } — identical extraction to
    // adapt_formula's own params handling; absent (zero-parameter) yields [].
    let params = first_named_child(node, "formula_params")
        .map(|p| {
            p.children
                .iter()
                .filter_map(|c| match c {
                    ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name => Some(t.value.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    // The `{ expr == expr }` block has the same `expr relop expr` child shape
    // as `constrain_decl`/`formula_relation` (relop is always EQEQ here, so
    // it isn't re-extracted) — collect the two direct `expr` children in
    // source order, mirroring `adapt_constrain` exactly.
    let exprs: Vec<&GrammarASTNode> = node
        .children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Node(n) if n.rule_name == "expr" => Some(n),
            _ => None,
        })
        .collect();
    let lhs = adapt_expr(exprs.first().ok_or(AdapterError::MissingChild {
        rule: "symbolic_decl".into(),
        position: "left-hand expr",
    })?)?;
    let rhs = adapt_expr(exprs.get(1).ok_or(AdapterError::MissingChild {
        rule: "symbolic_decl".into(),
        position: "right-hand expr",
    })?)?;
    let annotations = collect_annotations(node)?;
    Ok(SymbolicDef {
        name,
        params,
        lhs,
        rhs,
        solve_for,
        annotations,
    })
}

// ---------------------------------------------------------------------------
// Argument graph (ADJ-ARGUMENT-IR ADR-2). Modelled on `table`/`statemachine`:
// `argument`/`premise`/`infer`/`conclude`/`from` are IDENT-matched literals that
// surface as `Name` tokens; premises, inferences, and `from` references are nested
// nodes (`arg_premise`/`arg_infer`/`arg_ref`). The adapter faithfully carries the
// STRUCTURE; the well-formedness checks (known premise kind, resolvable `from`
// references, unique names) are the lowerer's job (§2.3).
// ---------------------------------------------------------------------------

/// The direct `Name`-token values of a node, in source order. The IDENT-matched
/// keyword literals surface here alongside the user's identifiers, so a caller reads
/// them off by position against the fixed grammar shape.
fn direct_name_tokens(node: &GrammarASTNode) -> Vec<String> {
    node.children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name => Some(t.value.clone()),
            _ => None,
        })
        .collect()
}

fn adapt_argument(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // argument_decl = "argument" IDENT LBRACE { arg_premise } { arg_infer } RBRACE
    // The name is the only direct Name token that isn't the `argument` keyword (every
    // premise/inference identifier lives inside a nested node).
    let name = first_name_not(node, "argument")
        .ok_or(AdapterError::MissingChild {
            rule: "argument_decl".into(),
            position: "argument name",
        })?
        .to_string();
    let mut premises = Vec::new();
    let mut inferences = Vec::new();
    for c in &node.children {
        if let ASTNodeOrToken::Node(item) = c {
            match item.rule_name.as_str() {
                "arg_premise" => premises.push(adapt_arg_premise(item)?),
                "arg_infer" => inferences.push(adapt_arg_inference(item)?),
                _ => {}
            }
        }
    }
    Ok(Statement::Argument {
        name,
        premises,
        inferences,
    })
}

fn adapt_arg_premise(node: &GrammarASTNode) -> Result<crate::ast::ArgPremise, AdapterError> {
    // arg_premise = "premise" IDENT COLON IDENT term { annotation }
    // Direct Name tokens are exactly [premise, <name>, <kind>] (the claim's functor is
    // nested in the `term` node, so it is never a direct token here).
    let names = direct_name_tokens(node);
    let name = names.get(1).cloned().ok_or(AdapterError::MissingChild {
        rule: "arg_premise".into(),
        position: "premise name",
    })?;
    let kind = names.get(2).cloned().ok_or(AdapterError::MissingChild {
        rule: "arg_premise".into(),
        position: "premise kind",
    })?;
    let claim = expect_term_child(node, "arg_premise")?;
    let annotations = collect_annotations(node)?;
    Ok(crate::ast::ArgPremise {
        name,
        kind,
        claim,
        annotations,
    })
}

fn adapt_arg_inference(node: &GrammarASTNode) -> Result<crate::ast::ArgInference, AdapterError> {
    // arg_infer = "infer" IDENT COLON IDENT "conclude" term "from" arg_ref {COMMA arg_ref} {ann}
    // Direct Name tokens are [infer, <name>, <connective>, conclude, from] — the `from`
    // references are `arg_ref` NODES (not direct tokens), so name/connective sit at the
    // fixed positions 1 and 2 regardless of what the author named them.
    let names = direct_name_tokens(node);
    let name = names.get(1).cloned().ok_or(AdapterError::MissingChild {
        rule: "arg_infer".into(),
        position: "inference name",
    })?;
    let connective = names.get(2).cloned().ok_or(AdapterError::MissingChild {
        rule: "arg_infer".into(),
        position: "inference connective",
    })?;
    // `conclude <term>` is the only `term` child; the references are `arg_ref` nodes.
    let conclusion = expect_term_child(node, "arg_infer")?;
    let mut from = Vec::new();
    for c in &node.children {
        if let ASTNodeOrToken::Node(r) = c {
            if r.rule_name == "arg_ref" {
                let refname = direct_name_tokens(r).into_iter().next().ok_or({
                    AdapterError::MissingChild {
                        rule: "arg_ref".into(),
                        position: "reference name",
                    }
                })?;
                from.push(refname);
            }
        }
    }
    // AR-3 UNDERCUT — the optional `unless <defeater> { , <defeater> }` wraps its
    // defeater terms in an `arg_unless` node, so they are cleanly separable from the
    // single `conclude` term (which `expect_term_child` already picked above).
    let mut unless = Vec::new();
    for c in &node.children {
        if let ASTNodeOrToken::Node(u) = c {
            if u.rule_name == "arg_unless" {
                for gc in &u.children {
                    if let ASTNodeOrToken::Node(t) = gc {
                        if t.rule_name == "term" {
                            unless.push(adapt_term(t)?);
                        }
                    }
                }
            }
        }
    }
    // AR-3 REBUT — the optional trailing `context: <name>`, the first Name token after
    // the `context` keyword literal (same extraction as `rule_decl`'s `context:`).
    let context = ident_after_keyword(node, "context");
    let annotations = collect_annotations(node)?;
    Ok(crate::ast::ArgInference {
        name,
        connective,
        conclusion,
        from,
        unless,
        context,
        annotations,
    })
}

fn adapt_table(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // table_decl = "table" IDENT LBRACE { use_decl } columns_decl { table_row } { annotation } RBRACE
    //
    // The name is the first Name token that isn't the `table` keyword (the
    // `columns`/`row` structural literals and every column/cell identifier live
    // INSIDE nested nodes, so they cannot be mistaken for the table name).
    let name = first_name_not(node, "table")
        .ok_or(AdapterError::MissingChild {
            rule: "table_decl".into(),
            position: "table name",
        })?
        .to_string();
    // `{ use_decl }` — the vocabulary bindings appear as direct `use_decl`
    // children (not wrapped, unlike a formulabook's `formulabook_item`).
    let mut uses = Vec::new();
    for c in &node.children {
        if let ASTNodeOrToken::Node(item) = c {
            if item.rule_name == "use_decl" {
                if let Statement::Use(u) = adapt_use(item)? {
                    uses.push(u);
                }
            }
        }
    }
    // columns_decl = "columns" IDENT { COMMA IDENT } — the column names are the
    // Name tokens of the `columns_decl` child other than the `columns` literal
    // itself (which is an IDENT-matched keyword, so it surfaces as a Name token
    // with value "columns"). COMMA is punctuation and is skipped.
    let columns_node =
        first_named_child(node, "columns_decl").ok_or(AdapterError::MissingChild {
            rule: "table_decl".into(),
            position: "columns_decl",
        })?;
    let columns: Vec<String> = columns_node
        .children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name && t.value != "columns" => {
                Some(t.value.clone())
            }
            _ => None,
        })
        .collect();
    // { table_row } — each `table_row` node holds the `row` literal plus one
    // `row_item` node per cell (in source order). A row's arity is NOT checked
    // here (that is the lowerer's job, against `columns`); the adapter only
    // faithfully carries the cells.
    let mut rows = Vec::new();
    for c in &node.children {
        if let ASTNodeOrToken::Node(row_node) = c {
            if row_node.rule_name == "table_row" {
                let mut cells = Vec::new();
                for rc in &row_node.children {
                    if let ASTNodeOrToken::Node(item) = rc {
                        if item.rule_name == "row_item" {
                            cells.push(adapt_row_item(item)?);
                        }
                    }
                }
                // ADJ-TABLES RS-5e: the row's OWN `{ … }` provenance block, if it
                // wrote one. `collect_annotations` walks this row node's direct
                // `annotation` children — the braces keep them scoped to the row,
                // so the table's trailing envelope is never absorbed here.
                let annotations = collect_annotations(row_node)?;
                rows.push(crate::ast::TableRow { cells, annotations });
            }
        }
    }
    // Same provenance envelope as every grounded clause (`{ annotation }`).
    let annotations = collect_annotations(node)?;
    Ok(Statement::Table {
        name,
        uses,
        columns,
        rows,
        annotations,
    })
}

fn adapt_row_item(node: &GrammarASTNode) -> Result<crate::ast::TableCell, AdapterError> {
    // row_item = NUMBER | IDENT | STRING — a single-token alternation that
    // surfaces as a `row_item` node wrapping exactly one token. Map that token
    // to the matching ground cell kind.
    for c in &node.children {
        if let ASTNodeOrToken::Token(t) = c {
            match t.type_ {
                TokenType::Number => {
                    return Ok(crate::ast::TableCell::Number(parse_numlit(
                        &t.value, t.type_, "row_item",
                    )?));
                }
                TokenType::String => {
                    return Ok(crate::ast::TableCell::Text(unquote_string(&t.value)));
                }
                TokenType::Name => {
                    return Ok(crate::ast::TableCell::Atom(t.value.clone()));
                }
                _ => {}
            }
        }
    }
    Err(AdapterError::MissingChild {
        rule: "row_item".into(),
        position: "cell token (NUMBER | IDENT | STRING)",
    })
}

// ---------------------------------------------------------------------------
// State machine (ADJ-STATEMACHINE RS-3b). A `statemachine` is a sibling top-level
// declaration modelled on `table`: its keywords are IDENT-matched literals, so
// they surface as `Name` tokens (value `"statemachine"`/`"initial"`/`"state"`/…)
// and its structural pieces (states, transitions, exits) are nested nodes. The
// adapter faithfully carries the STRUCTURE; every well-formedness check (initial
// present, ≥ 1 exit, budget ≥ 1, declared targets, non-empty source) is the
// lowerer's job.
// ---------------------------------------------------------------------------

fn adapt_statemachine(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // statemachine_decl = "statemachine" IDENT LBRACE { use_decl } "initial" IDENT
    //                     { sm_state } { sm_exit } "budget" NUMBER "steps" { annotation } RBRACE
    //
    // The machine name is the first `Name` token that isn't the `statemachine`
    // keyword — every other identifier (the initial-state name, the `budget`/
    // `steps` literals) is preceded by its own keyword or lives inside a nested
    // node, so it cannot be mistaken for the name here.
    let name = first_name_not(node, "statemachine")
        .ok_or(AdapterError::MissingChild {
            rule: "statemachine_decl".into(),
            position: "machine name",
        })?
        .to_string();
    // `{ use_decl }` — the vocabulary bindings appear as direct `use_decl` children
    // (identical to a `table`'s `use` handling).
    let mut uses = Vec::new();
    for c in &node.children {
        if let ASTNodeOrToken::Node(item) = c {
            if item.rule_name == "use_decl" {
                if let Statement::Use(u) = adapt_use(item)? {
                    uses.push(u);
                }
            }
        }
    }
    // `initial IDENT` — the state name is the `Name` token immediately following
    // the `initial` literal token (the only place a bare state IDENT sits directly
    // under `statemachine_decl` before the states themselves nest).
    let initial = name_after_keyword(node, "initial").ok_or(AdapterError::MissingChild {
        rule: "statemachine_decl".into(),
        position: "initial state name (after `initial`)",
    })?;
    // `budget NUMBER steps` — the single direct NUMBER token (guard/exit numbers
    // live inside nested `sm_*` nodes, so it is unambiguous). Parsed to `u64`; a
    // non-positive budget is a `LowerError::SmBudgetNotPositive`, checked later.
    let budget_raw = node
        .children
        .iter()
        .find_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Number => Some(t.value.clone()),
            _ => None,
        })
        .ok_or(AdapterError::MissingChild {
            rule: "statemachine_decl".into(),
            position: "budget NUMBER",
        })?;
    let budget = parse_budget_u64(&budget_raw);
    // `{ sm_state }` and `{ sm_exit }` — each a nested node, in source order.
    let mut states = Vec::new();
    let mut exits = Vec::new();
    for c in &node.children {
        if let ASTNodeOrToken::Node(n) = c {
            match n.rule_name.as_str() {
                "sm_state" => states.push(adapt_sm_state(n)?),
                "sm_exit" => exits.push(adapt_sm_exit(n)?),
                _ => {}
            }
        }
    }
    // Same provenance envelope as every grounded clause (`{ annotation }`).
    let annotations = collect_annotations(node)?;
    Ok(Statement::StateMachine {
        name,
        uses,
        initial,
        states,
        exits,
        budget,
        annotations,
    })
}

/// A `budget N steps` count → `u64`. A plain integer parses directly; a
/// fractional or negative literal (a modeller error the grammar's `NUMBER` still
/// admits) folds to `0`, which the lowerer rejects as
/// [`crate::LowerError::SmBudgetNotPositive`] — never a silent default budget.
fn parse_budget_u64(raw: &str) -> u64 {
    raw.parse::<u64>().unwrap_or_else(|_| {
        raw.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| v as u64)
            .unwrap_or(0)
    })
}

fn adapt_sm_state(node: &GrammarASTNode) -> Result<StateDef, AdapterError> {
    // sm_state = "state" IDENT LBRACE { sm_transition } RBRACE
    let name = first_name_not(node, "state")
        .ok_or(AdapterError::MissingChild {
            rule: "sm_state".into(),
            position: "state name",
        })?
        .to_string();
    let mut transitions = Vec::new();
    for c in &node.children {
        if let ASTNodeOrToken::Node(n) = c {
            if n.rule_name == "sm_transition" {
                transitions.push(adapt_sm_transition(n)?);
            }
        }
    }
    Ok(StateDef { name, transitions })
}

fn adapt_sm_transition(node: &GrammarASTNode) -> Result<TransitionDef, AdapterError> {
    // sm_transition = "transition" "on" sm_guard "to" IDENT [ "do" sm_action { COMMA sm_action } ]
    let guard_node = first_named_child(node, "sm_guard").ok_or(AdapterError::MissingChild {
        rule: "sm_transition".into(),
        position: "guard",
    })?;
    let guard = adapt_sm_guard(guard_node)?;
    // The target is the `Name` token after the `to` literal (the guard's own IDENT
    // is nested inside the `sm_guard` node, so it is not a direct child here).
    let target = name_after_keyword(node, "to").ok_or(AdapterError::MissingChild {
        rule: "sm_transition".into(),
        position: "target state (after `to`)",
    })?;
    let mut actions = Vec::new();
    for c in &node.children {
        if let ASTNodeOrToken::Node(n) = c {
            if n.rule_name == "sm_action" {
                actions.push(adapt_sm_action(n)?);
            }
        }
    }
    Ok(TransitionDef {
        guard,
        target,
        actions,
    })
}

fn adapt_sm_exit(node: &GrammarASTNode) -> Result<ExitDef, AdapterError> {
    // sm_exit = "exit" "when" sm_guard "yield" expr
    let guard_node = first_named_child(node, "sm_guard").ok_or(AdapterError::MissingChild {
        rule: "sm_exit".into(),
        position: "guard",
    })?;
    let guard = adapt_sm_guard(guard_node)?;
    let expr_node = first_named_child(node, "expr").ok_or(AdapterError::MissingChild {
        rule: "sm_exit".into(),
        position: "yield expression",
    })?;
    let yield_expr = adapt_expr(expr_node)?;
    Ok(ExitDef { guard, yield_expr })
}

fn adapt_sm_guard(node: &GrammarASTNode) -> Result<SmGuard, AdapterError> {
    // sm_guard = ( apply | IDENT ) [ ( GE | LE | GT | LT | EQEQ ) expr ]
    //
    // The subject is a formula APPLICATION if an `apply` child node is present,
    // else the bare slot/finding IDENT (the first `Name` token that is not a
    // comparison operator). The optional comparison mirrors `adapt_predicate`'s
    // operator mapping exactly.
    let subject = if let Some(app) = first_named_child(node, "apply") {
        apply_node_to_term(app)?
    } else {
        let name = node
            .children
            .iter()
            .find_map(|c| match c {
                ASTNodeOrToken::Token(t)
                    if t.type_ == TokenType::Name && sm_relop_from_value(&t.value).is_none() =>
                {
                    Some(t.value.clone())
                }
                _ => None,
            })
            .ok_or(AdapterError::MissingChild {
                rule: "sm_guard".into(),
                position: "subject identifier or application",
            })?;
        Term::Atom(name)
    };
    // The optional comparison: a relop token + an `expr` child. Absent ⇒ a bare
    // presence guard (`None`).
    let op = node
        .children
        .iter()
        .find_map(|c| match c {
            ASTNodeOrToken::Token(t) => sm_relop_from_value(&t.value),
            _ => None,
        });
    let comparison = match op {
        Some(op) => {
            let expr_node = first_named_child(node, "expr").ok_or(AdapterError::MissingChild {
                rule: "sm_guard".into(),
                position: "comparison right-hand expression",
            })?;
            Some((op, adapt_expr(expr_node)?))
        }
        None => None,
    };
    Ok(SmGuard {
        subject,
        comparison,
    })
}

/// Map a guard's comparison operator token value to a [`CmpOp`] — the same five
/// operators `adapt_predicate` recognises (`>=`, `<=`, `>`, `<`, `==`). Returns
/// `None` for any non-operator token (so a bare subject IDENT is never mistaken
/// for an operator).
fn sm_relop_from_value(v: &str) -> Option<CmpOp> {
    match v {
        ">=" => Some(CmpOp::Ge),
        "<=" => Some(CmpOp::Le),
        ">" => Some(CmpOp::Gt),
        "<" => Some(CmpOp::Lt),
        "==" => Some(CmpOp::Eq),
        _ => None,
    }
}

fn adapt_sm_action(node: &GrammarASTNode) -> Result<SmAction, AdapterError> {
    // sm_action = "assert" term — the single `term` child is the fact to assert.
    let term_node = first_named_child(node, "term").ok_or(AdapterError::MissingChild {
        rule: "sm_action".into(),
        position: "asserted term",
    })?;
    Ok(SmAction::Assert(adapt_term(term_node)?))
}

/// Convert an `apply` grammar node (`IDENT LPAREN [ expr { COMMA expr } ] RPAREN`)
/// into a [`Term`] for use as a guard subject — a [`Term::Atom`] when it has no
/// arguments, a [`Term::Compound`] otherwise. Its argument `expr`s are lowered to
/// terms via [`expr_ast_to_term`]. (This is the deferred *formula-valued guard*
/// shape; the RS-3b minimal subset uses a bare IDENT subject.)
fn apply_node_to_term(node: &GrammarASTNode) -> Result<Term, AdapterError> {
    let functor = node
        .children
        .iter()
        .find_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name => Some(t.value.clone()),
            _ => None,
        })
        .ok_or(AdapterError::MissingChild {
            rule: "apply".into(),
            position: "formula name",
        })?;
    let mut args = Vec::new();
    for c in &node.children {
        if let ASTNodeOrToken::Node(n) = c {
            if n.rule_name == "expr" {
                args.push(expr_ast_to_term(&adapt_expr(n)?));
            }
        }
    }
    if args.is_empty() {
        Ok(Term::Atom(functor))
    } else {
        Ok(Term::Compound { functor, args })
    }
}

/// Best-effort conversion of a (guard-application argument) [`ExprAst`] to a
/// [`Term`]. A slot reference becomes an atom, a nested application a compound,
/// and a numeric literal a `Num` (integral part; a fractional literal argument is
/// outside the RS-3b minimal subset). Any richer arithmetic argument — which the
/// minimal subset does not use — degrades to an atom of its debug form rather
/// than failing, so no shape is ever silently discarded.
fn expr_ast_to_term(e: &ExprAst) -> Term {
    match e {
        ExprAst::Ref(s) => Term::Atom(s.clone()),
        ExprAst::Apply(f, args) => Term::Compound {
            functor: f.clone(),
            args: args.iter().map(expr_ast_to_term).collect(),
        },
        ExprAst::Lit(x) => Term::Num(NumLit::Int(*x as i64)),
        ExprAst::ExactLit(x) => Term::Num(x.clone()),
        other => Term::Atom(format!("{other:?}")),
    }
}

/// Return the first `Name` token that appears *after* the first `Name` token
/// whose value equals `keyword`. Used to read the IDENT that follows an
/// IDENT-matched literal keyword (`initial <state>`, `to <target>`) — robust to
/// the keyword literals surfacing as ordinary `Name` tokens.
fn name_after_keyword(node: &GrammarASTNode, keyword: &str) -> Option<String> {
    let mut seen_keyword = false;
    for c in &node.children {
        if let ASTNodeOrToken::Token(t) = c {
            if t.type_ == TokenType::Name {
                if seen_keyword {
                    return Some(t.value.clone());
                }
                if t.value == keyword {
                    seen_keyword = true;
                }
            }
        }
    }
    None
}

fn adapt_use(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // use_decl = "use" IDENT
    let name = first_name_not(node, "use")
        .ok_or(AdapterError::MissingChild {
            rule: "use_decl".into(),
            position: "dictionary name",
        })?
        .to_string();
    Ok(Statement::Use(name))
}

fn adapt_import(node: &GrammarASTNode) -> Result<Statement, AdapterError> {
    // import_decl = "import" STRING
    let path = node
        .children
        .iter()
        .find_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::String => {
                Some(unquote_string(&t.value))
            }
            _ => None,
        })
        .ok_or(AdapterError::MissingChild {
            rule: "import_decl".into(),
            position: "import path string",
        })?;
    Ok(Statement::Import(path))
}

/// `relop = GE | LE | GT | LT | EQEQ | EQUALS | NE` — distinguish by the
/// operator's literal value.
fn rel_op_from_node(node: &GrammarASTNode) -> Result<RelOp, AdapterError> {
    node.children
        .iter()
        .find_map(|c| match c {
            ASTNodeOrToken::Token(t) => match t.value.as_str() {
                ">=" => Some(RelOp::Ge),
                "<=" => Some(RelOp::Le),
                ">" => Some(RelOp::Gt),
                "<" => Some(RelOp::Lt),
                "==" | "=" => Some(RelOp::Eq),
                "!=" => Some(RelOp::Ne),
                _ => None,
            },
            _ => None,
        })
        .ok_or(AdapterError::MissingChild {
            rule: "relop".into(),
            position: "relational operator",
        })
}

/// `expr = term_expr { ( PLUS | MINUS ) term_expr }` — left-associative
/// fold over `+`/`-`, looser than `*`/`/`.
fn adapt_expr(node: &GrammarASTNode) -> Result<ExprAst, AdapterError> {
    fold_binary(node, "expr", "term_expr", adapt_term_expr)
}

/// `term_expr = factor { ( STAR | SLASH ) factor }` — left-associative
/// fold over `*`/`/`.
fn adapt_term_expr(node: &GrammarASTNode) -> Result<ExprAst, AdapterError> {
    fold_binary(node, "term_expr", "factor", adapt_factor)
}

const MAX_ADAPTED_EXPR_DEPTH: usize = 96;

fn adapted_expr_depth(expr: &ExprAst) -> Result<usize, AdapterError> {
    let mut maximum = 0;
    let mut pending = vec![(expr, 1_usize)];
    while let Some((node, depth)) = pending.pop() {
        if depth > MAX_ADAPTED_EXPR_DEPTH {
            return Err(AdapterError::ExpressionTooDeep {
                limit: MAX_ADAPTED_EXPR_DEPTH,
            });
        }
        maximum = maximum.max(depth);
        let next = depth + 1;
        match node {
            ExprAst::Bin(_, left, right)
            | ExprAst::Call2(_, left, right)
            | ExprAst::Compare(_, left, right) => {
                pending.push((right, next));
                pending.push((left, next));
            }
            ExprAst::Abs(inner)
            | ExprAst::Floor(inner)
            | ExprAst::Ceil(inner)
            | ExprAst::Round(inner)
            | ExprAst::RoundTo(inner, _)
            | ExprAst::ToScientific(inner, _)
            | ExprAst::ToPercent(inner, _)
            | ExprAst::ToCurrency(inner, _, _)
            | ExprAst::Trunc(inner)
            | ExprAst::Sign(inner)
            | ExprAst::Call(_, inner) => pending.push((inner, next)),
            ExprAst::Apply(_, arguments) => {
                pending.extend(arguments.iter().rev().map(|argument| (argument, next)));
            }
            ExprAst::Ref(_) | ExprAst::Lit(_) | ExprAst::ExactLit(_) | ExprAst::Agg(_, _) => {}
        }
    }
    Ok(maximum)
}

/// Shared left-fold for the two binary-precedence levels: walk the
/// node's children in source order, building `Bin(op, acc, rhs)` as each
/// `(operator-token, operand)` pair appears. The operands are child
/// nodes named `operand_rule`, adapted by `adapt_operand`.
fn fold_binary(
    node: &GrammarASTNode,
    rule: &'static str,
    operand_rule: &'static str,
    adapt_operand: fn(&GrammarASTNode) -> Result<ExprAst, AdapterError>,
) -> Result<ExprAst, AdapterError> {
    let mut acc: Option<ExprAst> = None;
    let mut acc_depth = 0_usize;
    let mut pending_op: Option<ArithOp> = None;
    for c in &node.children {
        match c {
            ASTNodeOrToken::Node(n) if n.rule_name == operand_rule => {
                let operand = adapt_operand(n)?;
                let operand_depth = adapted_expr_depth(&operand)?;
                acc = Some(match (acc.take(), pending_op.take()) {
                    (None, _) => {
                        acc_depth = operand_depth;
                        operand
                    }
                    (Some(lhs), Some(op)) => {
                        let combined_depth = 1 + acc_depth.max(operand_depth);
                        if combined_depth > MAX_ADAPTED_EXPR_DEPTH {
                            return Err(AdapterError::ExpressionTooDeep {
                                limit: MAX_ADAPTED_EXPR_DEPTH,
                            });
                        }
                        acc_depth = combined_depth;
                        ExprAst::Bin(op, Box::new(lhs), Box::new(operand))
                    }
                    (Some(lhs), None) => lhs, // defensive: two operands, no op
                });
            }
            ASTNodeOrToken::Token(t) => {
                if let Some(op) = arith_op_from_value(&t.value) {
                    pending_op = Some(op);
                }
            }
            _ => {}
        }
    }
    acc.ok_or(AdapterError::MissingChild {
        rule: rule.into(),
        position: "at least one operand",
    })
}

/// `factor = agg | NUMBER | IDENT | LPAREN expr RPAREN`.
fn adapt_factor(node: &GrammarASTNode) -> Result<ExprAst, AdapterError> {
    // A parsed `agg` or parenthesised `expr` appears as a named child node;
    // a bare NUMBER or IDENT appears as a token. Check nodes first.
    if let Some(latex) = first_named_child(node, "latex_expr") {
        let source = latex_string_from_node(latex, "latex_expr")?;
        let math = parse_latex_math(&source)?;
        return latex_math_to_expr_ast(&math, &source);
    }
    // A SECOND math frontend on the same factor position: `asciimath "..."`.
    // Only the parse step differs — the resulting neutral `MathExpr` flows
    // through the identical `latex_math_to_expr_ast` lowering, so the whole
    // arithmetic + named-function surface is available for free (PFE01).
    if let Some(am) = first_named_child(node, "asciimath_expr") {
        let source = latex_string_from_node(am, "asciimath_expr")?;
        let math = parse_asciimath_math(&source)?;
        return latex_math_to_expr_ast(&math, &source);
    }
    // A THIRD math frontend on the same factor position: `mathml "<...>"`.
    // Same story — only the parse step differs; the neutral `MathExpr` flows
    // through the identical `latex_math_to_expr_ast` lowering (PFE01).
    if let Some(mm) = first_named_child(node, "mathml_expr") {
        let source = latex_string_from_node(mm, "mathml_expr")?;
        let math = parse_mathml_math(&source)?;
        return latex_math_to_expr_ast(&math, &source);
    }
    // A FOURTH math frontend on the same factor position: `unicodemath "<...>"`.
    // Same story — only the parse step differs; the neutral `MathExpr` flows
    // through the identical `latex_math_to_expr_ast` lowering (PFE01).
    if let Some(um) = first_named_child(node, "unicodemath_expr") {
        let source = latex_string_from_node(um, "unicodemath_expr")?;
        let math = parse_unicodemath_math(&source)?;
        return latex_math_to_expr_ast(&math, &source);
    }
    if let Some(agg) = first_named_child(node, "agg") {
        return adapt_agg(agg);
    }
    // ADJ-RULE-SUBSTRATE RS-1: a FORMULA APPLICATION as a sub-expression,
    // `name(arg, …)`. Checked after `agg` (so `sum(slot)` stays an aggregation)
    // and before the bare-IDENT / parenthesised-`expr` fallbacks. The application's
    // argument `expr` nodes live INSIDE the `apply` node, so they are not mistaken
    // for a parenthesised `expr` factor here.
    if let Some(app) = first_named_child(node, "apply") {
        return adapt_apply(app);
    }
    if let Some(inner) = first_named_child(node, "expr") {
        return adapt_expr(inner);
    }
    for c in &node.children {
        if let ASTNodeOrToken::Token(t) = c {
            if t.type_ == TokenType::Number {
                return Ok(ExprAst::ExactLit(parse_expr_numlit(
                    &t.value, t.type_, "factor",
                )?));
            }
            if t.type_ == TokenType::Name {
                return Ok(ExprAst::Ref(t.value.clone()));
            }
        }
    }
    Err(AdapterError::MissingChild {
        rule: "factor".into(),
        position: "latex / agg / number / identifier / parenthesised expr",
    })
}

fn latex_string_from_node(node: &GrammarASTNode, rule: &str) -> Result<String, AdapterError> {
    node.children
        .iter()
        .find_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::String => {
                Some(unquote_latex_string(&t.value))
            }
            _ => None,
        })
        .ok_or(AdapterError::MissingChild {
            rule: rule.into(),
            position: "STRING",
        })
}

fn parse_latex_math(source: &str) -> Result<MathExpr, AdapterError> {
    let math = strip_math_delimiters(source);
    let registry = latex::registry();
    registry
        .parse("latex", math)
        .map_err(|e| AdapterError::LatexParse {
            source: source.to_string(),
            detail: e.message,
        })
}

/// Parse an `asciimath "..."` string with the repo's AsciiMath `MathFrontend`.
///
/// This is the AsciiMath counterpart to [`parse_latex_math`] — the ONLY
/// frontend-specific step in the pipeline. Its output is the same neutral
/// [`MathExpr`] the LaTeX frontend produces, which the caller lowers with the
/// shared [`latex_math_to_expr_ast`]. (We strip `$…$`-style math delimiters
/// first, harmlessly: AsciiMath does not use them, but a model may wrap either
/// dialect in them, and stripping keeps the two surfaces symmetric.)
///
/// The AsciiMath parser lives in its own crate and owns its own recursion/DoS
/// discipline; this adapter adds no new tree-walker, so it introduces no new
/// stack-overflow surface here.
fn parse_asciimath_math(source: &str) -> Result<MathExpr, AdapterError> {
    use math_frontend::MathFrontend;
    let math = strip_math_delimiters(source);
    asciimath::AsciiMath
        .parse(math)
        .map_err(|e| AdapterError::AsciiMathParse {
            source: source.to_string(),
            detail: e.message,
        })
}

/// Parse a `mathml "..."` string with the repo's MathML `MathFrontend`.
///
/// The MathML counterpart to [`parse_latex_math`]/[`parse_asciimath_math`] — the
/// only frontend-specific step. Its output is the same neutral [`MathExpr`] the
/// LaTeX frontend produces, lowered by the shared [`latex_math_to_expr_ast`].
/// (We reuse `strip_math_delimiters` for symmetry with the other two surfaces;
/// presentation MathML never carries `$…$`-style delimiters, so it is a no-op.)
///
/// The MathML parser lives in its own crate with its own recursion guard
/// (`MAX_DEPTH`) and `#![forbid(unsafe_code)]`; this adapter adds no new
/// tree-walker, so it introduces no new stack-overflow surface here.
fn parse_mathml_math(source: &str) -> Result<MathExpr, AdapterError> {
    use math_frontend::MathFrontend;
    let math = strip_math_delimiters(source);
    mathml::MathMl
        .parse(math)
        .map_err(|e| AdapterError::MathMlParse {
            source: source.to_string(),
            detail: e.message,
        })
}

/// Parse a `unicodemath "..."` string with the repo's Unicode-math `MathFrontend`.
///
/// The Unicode-math counterpart to the other `parse_*_math` helpers — the only
/// frontend-specific step. Its output is the same neutral [`MathExpr`] the LaTeX
/// frontend produces, lowered by the shared [`latex_math_to_expr_ast`]. (We reuse
/// `strip_math_delimiters` for symmetry with the sibling surfaces; raw Unicode
/// math never carries `$…$`-style delimiters, so it is a no-op.)
///
/// The Unicode-math parser lives in its own crate with its own recursion guard
/// (`MAX_DEPTH`) and `#![forbid(unsafe_code)]`; this adapter adds no new
/// tree-walker, so it introduces no new stack-overflow surface here.
fn parse_unicodemath_math(source: &str) -> Result<MathExpr, AdapterError> {
    use math_frontend::MathFrontend;
    let math = strip_math_delimiters(source);
    unicode_math::UnicodeMath
        .parse(math)
        .map_err(|e| AdapterError::UnicodeMathParse {
            source: source.to_string(),
            detail: e.message,
        })
}

// The `\(…\)`, `\[…\]` and `$$…$$` branches intentionally share the same body
// (`&s[2..len-2]`): they are distinct delimiter pairs of equal width, kept
// separate for readability rather than merged into one `||` condition.
#[allow(clippy::if_same_then_else)]
fn strip_math_delimiters(source: &str) -> &str {
    let mut s = source.trim();
    loop {
        let next = if s.starts_with("\\(") && s.ends_with("\\)") && s.len() >= 4 {
            Some(&s[2..s.len() - 2])
        } else if s.starts_with("\\[") && s.ends_with("\\]") && s.len() >= 4 {
            Some(&s[2..s.len() - 2])
        } else if s.starts_with("$$") && s.ends_with("$$") && s.len() >= 4 {
            Some(&s[2..s.len() - 2])
        } else if s.starts_with('$') && s.ends_with('$') && s.len() >= 2 {
            Some(&s[1..s.len() - 1])
        } else {
            None
        };
        match next {
            Some(inner) => s = inner.trim(),
            None => return s,
        }
    }
}

// Takes `&MathExpr` (not by value): the neutral `MathExpr` now implements `Drop` (so it is
// safe to free at any depth), and a type with an explicit `Drop` cannot have its fields moved
// out of a `match`. Borrowing and recursing on the references — cloning only the small leaves
// we keep — is the idiomatic way to consume it, and avoids E0509.
fn latex_math_to_expr_ast(expr: &MathExpr, source: &str) -> Result<ExprAst, AdapterError> {
    match expr {
        MathExpr::Number(n) => number_to_lit(n, source),
        MathExpr::Symbol(name) => Ok(ExprAst::Ref(name.clone())),
        // `x_i` / `x_1` / `V_{max}` — a SUBSCRIPTED variable. A subscript does not compute:
        // `x_1` and `x_2` are two DISTINCT observed quantities, and `V_{max}` / `C_{peak}` are
        // named readings, not `V` times something. So the adapter mangles the subscript into a
        // single flat identifier `base_sub` (`x_i` -> `Ref("x_i")`, `V_{max}` -> `Ref("V_max")`),
        // which binds to a matching `observe x_i(...)` / `observe V_max(...)` exactly like any
        // underscored name (`tidal_volume`). The frontend parses the subscript body per its own
        // rules — a single letter/number is a `Symbol`/`Number`, but a BRACED multi-letter
        // subscript `{max}` becomes a juxtaposition chain of single-letter `Symbol`s
        // (`Bin(Mul, Bin(Mul, m, a), x)`) — so `subscript_ident_part` flattens either shape back
        // into the word it spells. Anything the helper cannot name (e.g. an arithmetic subscript
        // `x_{i+1}`) returns an explicit `UnsupportedLatexMath` — never a silent mis-binding.
        MathExpr::Subscript(base, sub) => {
            let base_name = subscript_ident_part(base).ok_or_else(|| {
                AdapterError::UnsupportedLatexMath {
                    source: source.to_string(),
                    detail: "subscript base is not a plain identifier".to_string(),
                }
            })?;
            let sub_name = subscript_ident_part(sub).ok_or_else(|| {
                AdapterError::UnsupportedLatexMath {
                    source: source.to_string(),
                    detail: "subscript index is not a plain identifier or number".to_string(),
                }
            })?;
            Ok(ExprAst::Ref(format!("{base_name}_{sub_name}")))
        }
        MathExpr::Group(inner) => latex_math_to_expr_ast(inner, source),
        // A delimited group (`(x)`, `[x]`, `|x|`) unwraps the same as a plain group for arithmetic
        // lowering — the fence delimiters are presentation, not an operation. (latex now lowers a
        // single-body fence to `Fenced` carrying its delimiters instead of the delimiter-less
        // `Group`; this arm keeps the arithmetic meaning identical.)
        // A `|x|` / `\left|x\right|` fence is an ABSOLUTE VALUE — it lowers to the
        // native `ComputeOp::Abs` (dimension-preserving), NOT to a bare `x`. Any
        // OTHER delimiter pair (`(x)`, `[x]`, `\langle x\rangle`) is presentation
        // grouping and unwraps to the body's arithmetic, exactly as before. (Before
        // this arm, `|x|` silently dropped its bars and computed `x` — a quiet
        // wrong answer; now the absolute value is honoured.)
        MathExpr::Fenced { open, body, close } if open == "|" && close == "|" => Ok(ExprAst::Abs(
            Box::new(latex_math_to_expr_ast(body, source)?),
        )),
        // A `\left\lfloor x\right\rfloor` fence is a FLOOR, `\left\lceil x\right\rceil`
        // a CEILING — each lowers to its native dimension-preserving unary op, NOT to
        // a bare `x`. The latex frontend carries the control-word delimiters verbatim
        // (`\lfloor`/`\rfloor`, `\lceil`/`\rceil`), exactly as it carries `|` for abs,
        // so we match on those delimiter strings. Any OTHER pair falls through to the
        // presentation-grouping arm below.
        MathExpr::Fenced { open, body, close } if open == "\\lfloor" && close == "\\rfloor" => {
            Ok(ExprAst::Floor(Box::new(latex_math_to_expr_ast(body, source)?)))
        }
        MathExpr::Fenced { open, body, close } if open == "\\lceil" && close == "\\rceil" => {
            Ok(ExprAst::Ceil(Box::new(latex_math_to_expr_ast(body, source)?)))
        }
        // The standard NEAREST-INTEGER fence is asymmetric — floor on the left,
        // ceiling on the right — `\left\lfloor x\right\rceil`. It rounds to the
        // nearest integer (ties away from zero) and lowers to `ComputeOp::Round`.
        // Its distinct closing delimiter (`\rceil`, not `\rfloor`) keeps it separate
        // from the plain floor arm above.
        MathExpr::Fenced { open, body, close } if open == "\\lfloor" && close == "\\rceil" => {
            Ok(ExprAst::Round(Box::new(latex_math_to_expr_ast(body, source)?)))
        }
        MathExpr::Fenced { body, .. } => latex_math_to_expr_ast(body, source),
        MathExpr::Unary(UnaryOp::Pos, inner) => latex_math_to_expr_ast(inner, source),
        MathExpr::Unary(UnaryOp::Neg, inner) => Ok(ExprAst::Bin(
            ArithOp::Sub,
            Box::new(ExprAst::Lit(0.0)),
            Box::new(latex_math_to_expr_ast(inner, source)?),
        )),
        MathExpr::Bin(BinOp::Add, lhs, rhs) => latex_bin(ArithOp::Add, lhs, rhs, source),
        MathExpr::Bin(BinOp::Sub, lhs, rhs) => latex_bin(ArithOp::Sub, lhs, rhs, source),
        // `\operatorname{trunc}(x)` — truncation toward zero. `\operatorname{…}` is a
        // TEXT command (like `\text`/`\mathrm`), so the frontend parses
        // `\operatorname{trunc}(x)` NOT as a function call but as an *implicit
        // multiplication* (juxtaposition) of the operator name `Text("trunc")` and its
        // parenthesised argument: `Bin(Mul, Text("trunc"), (x))`. We recognise that
        // exact shape here — the operator-name juxtaposition path — and lower it to the
        // dimension-preserving `ComputeOp::Trunc` (via `ExprAst::Trunc`). This arm sits
        // ABOVE the general `Bin(Mul, …)` so a genuine product (`2x`) still multiplies;
        // only a `trunc`-named text factor is intercepted, and only when it is the LEFT
        // operand of the juxtaposition (`\operatorname{trunc}(x)` itself). Anything else
        // named (`\operatorname{sgn}(x)`) falls through to the general Mul arm, where the
        // bare `Text` factor is an explicit `UnsupportedLatexMath` — never a mis-lowering.
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if operator_name_is(lhs, "trunc") => {
            Ok(ExprAst::Trunc(Box::new(latex_math_to_expr_ast(rhs, source)?)))
        }
        // `\operatorname{sgn}(x)` — the sign function. Same operator-name-juxtaposition
        // shape as `\operatorname{trunc}` above (`\operatorname{…}` is a TEXT command,
        // so `\operatorname{sgn}(x)` parses as `Bin(Mul, Text("sgn"), (x))`). Lowers to
        // the native `ComputeOp::Sign` (via `ExprAst::Sign`), which collapses the result
        // to a dimensionless `Scalar` (a sign is ±1/0) while accepting a dimensioned
        // operand — so `\operatorname{sgn}(a - b)` (the sign of a net quantity) computes.
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if operator_name_is(lhs, "sgn") => {
            Ok(ExprAst::Sign(Box::new(latex_math_to_expr_ast(rhs, source)?)))
        }
        // `\operatorname{floor}(x)` / `\operatorname{ceil}(x)` / `\operatorname{round}(x)` —
        // the word-spelled roundings. These are the operator-name twins of the Unicode-
        // bracket forms already lowered elsewhere (`⌊x⌋` → `ExprAst::Floor`, `⌈x⌉` →
        // `ExprAst::Ceil`, `⌊x⌉` → `ExprAst::Round`): a model that writes the *name* instead
        // of the bracket should reach the SAME `ComputeOp`. `\operatorname{…}` is a TEXT
        // command, so — exactly like `\operatorname{trunc}`/`\operatorname{sgn}` above —
        // `\operatorname{floor}(x)` parses as the juxtaposition `Bin(Mul, Text("floor"), (x))`.
        // We intercept that shape here, ABOVE the general `Bin(Mul, …)` product arm, so a
        // genuine product (`2x`) still multiplies; only a `floor`/`ceil`/`round`-named text
        // LEFT factor is captured, and each maps to its existing dimension-preserving
        // `ExprAst` node (no engine/AST/lowering change — pure adapter recognition).
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if operator_name_is(lhs, "floor") => {
            Ok(ExprAst::Floor(Box::new(latex_math_to_expr_ast(rhs, source)?)))
        }
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if operator_name_is(lhs, "ceil") => {
            Ok(ExprAst::Ceil(Box::new(latex_math_to_expr_ast(rhs, source)?)))
        }
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if operator_name_is(lhs, "round") => {
            Ok(ExprAst::Round(Box::new(latex_math_to_expr_ast(rhs, source)?)))
        }
        // `\operatorname{abs}(x)` / `\operatorname{exp}(x)` / `\operatorname{log}(x)` /
        // `\operatorname{ln}(x)` — the operator-name spellings of single-argument unary
        // functions that ALREADY have a native op. `\exp`/`\ln`/`\log` lower in the `Call`
        // arm below (`Func::Exp`/`Ln`/`Log` → the matching `NamedFn`), and `|x|` lowers to
        // `ExprAst::Abs` via the absolute-value `Fenced` arm; a model that writes the
        // operator *name* — `\operatorname{abs}(x)`, `\operatorname{exp}(x)` — should reach
        // the SAME node. But `\operatorname{…}` is a TEXT command, so — exactly like the
        // `\operatorname{floor}`/`sgn`/`trunc` roundings above — these parse NOT as a `Call`
        // but as the operator-name juxtaposition `Bin(Mul, Text("exp"), (x))`. We recognise
        // that shape here, ABOVE the general product arm, and lower to the existing node:
        // `abs` → `ExprAst::Abs` (dimension-preserving), `exp`/`log`/`ln` →
        // `ExprAst::Call(NamedFn::…)` (transcendental, Scalar→Scalar). Pure adapter
        // recognition: no engine, AST, or lowering change.
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if operator_name_is(lhs, "abs") => {
            Ok(ExprAst::Abs(Box::new(latex_math_to_expr_ast(rhs, source)?)))
        }
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if operator_name_is(lhs, "exp") => {
            Ok(ExprAst::Call(
                NamedFn::Exp,
                Box::new(latex_math_to_expr_ast(rhs, source)?),
            ))
        }
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if operator_name_is(lhs, "log") => {
            Ok(ExprAst::Call(
                NamedFn::Log,
                Box::new(latex_math_to_expr_ast(rhs, source)?),
            ))
        }
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if operator_name_is(lhs, "ln") => {
            Ok(ExprAst::Call(
                NamedFn::Ln,
                Box::new(latex_math_to_expr_ast(rhs, source)?),
            ))
        }
        // `\operatorname{sin}(x)` / `\operatorname{cos}(x)` / … — the operator-name spellings
        // of the whole trigonometric family (direct sin/cos/tan/cot/sec/csc, inverse
        // asin/acos/atan and their `arc…` aliases, hyperbolic sinh/cosh/tanh). The
        // backslash-macro spellings (`\sin(x)`, `\arctan(x)`) already lower in the `Call`
        // arm below via `Func::Sin`/`Atan`/…; a model that writes the operator *name* should
        // reach the SAME native `NamedFn`. But `\operatorname{…}` is a TEXT command, so —
        // exactly like `\operatorname{exp}`/`floor`/`sgn` above — `\operatorname{sin}(x)`
        // parses NOT as a `Call` but as the operator-name juxtaposition
        // `Bin(Mul, Text("sin"), (x))`. One consolidated arm handles the family: the
        // `operator_name_trig_fn` helper maps the text name (trimmed) to its `NamedFn`, and
        // we lower to `ExprAst::Call` (transcendental, Scalar→Scalar) — the same node the
        // macro path produces. Pure adapter recognition: no engine, AST, or lowering change.
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if operator_name_trig_fn(lhs).is_some() => {
            let named = operator_name_trig_fn(lhs).expect("guard guarantees Some");
            Ok(ExprAst::Call(
                named,
                Box::new(latex_math_to_expr_ast(rhs, source)?),
            ))
        }
        // `\operatorname{min}(a, b)` / `\operatorname{max}(…)` / `\operatorname{gcd}(…)` /
        // `\operatorname{lcm}(…)` — the operator-name spellings of the variadic binary
        // functions. The function-call spellings (`\min(a, b)`, `\gcd(a, b, c)`) already
        // lower in the `Call` arm below via `Func::Min`/`Max`/`Gcd`/`Lcm`; a model that
        // writes `\operatorname{gcd}` instead of `\gcd` should reach the SAME native op.
        // But `\operatorname{…}` is a TEXT command, so — exactly like the single-argument
        // `\operatorname{floor}`/`\operatorname{sgn}` above — `\operatorname{gcd}(a, b)`
        // does NOT parse as a `Call`; it parses as the juxtaposition
        // `Bin(Mul, Text("gcd"), (a, b))`, whose right factor is the parenthesised
        // comma-list. We recognise that exact shape here, ABOVE the general product arm, and
        // reuse the SAME `latex_nary_fold` that the `Call` arm uses: the argument sequence
        // left-folds into a chain of the binary `Call2` op (`gcd(a, b, c)` →
        // `gcd(gcd(a, b), c)`), so no engine/AST/lowering change — pure adapter recognition.
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if operator_name_is(lhs, "min") => {
            latex_nary_fold(rhs, source, BinFn::Min, "min")
        }
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if operator_name_is(lhs, "max") => {
            latex_nary_fold(rhs, source, BinFn::Max, "max")
        }
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if operator_name_is(lhs, "gcd") => {
            latex_nary_fold(rhs, source, BinFn::Gcd, "gcd")
        }
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if operator_name_is(lhs, "lcm") => {
            latex_nary_fold(rhs, source, BinFn::Lcm, "lcm")
        }
        // `a \bmod b` / `a \pmod{b}` — the modulo operator. `\bmod`/`\pmod` are not in
        // the frontend's operator tables, so they lower to a bare `Symbol("bmod")` /
        // `Symbol("pmod")` and the whole expression parses as a LEFT-associated implicit
        // multiplication (juxtaposition): `a \bmod b` → `Bin(Mul, Bin(Mul, a, bmod), b)`.
        // We recognise that exact shape — the operator-name-juxtaposition path, just like
        // `\operatorname{trunc}(x)` above — and lower it to `ArithOp::Mod` (→
        // `ComputeOp::Mod`): `real_lhs mod rhs`. This arm sits ABOVE the general
        // `Bin(Mul, …)` so a genuine product (`2x`) still multiplies; only the
        // `bmod`/`pmod` marker as the RIGHT factor of the LEFT operand is intercepted.
        // (The congruence form `x \equiv y \pmod{n}` parses as a `Rel(Equiv, …)`, which
        // the ADJ arithmetic subset rejects — so only the direct `a \bmod b` /
        // `a \pmod{b}` remainder computes, never a mis-lowered congruence.)
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if mod_juxtaposition_lhs(lhs).is_some() => {
            let real_lhs = mod_juxtaposition_lhs(lhs).expect("guard checked Some");
            Ok(ExprAst::Bin(
                ArithOp::Mod,
                Box::new(latex_math_to_expr_ast(real_lhs, source)?),
                Box::new(latex_math_to_expr_ast(rhs, source)?),
            ))
        }
        // `\coth(x)` / `\sech(x)` / `\csch(x)` — the reciprocal hyperbolic functions. The frontend
        // has `Func` variants for `\sinh`/`\cosh`/`\tanh` (they lower in the `Call` arm) but NOT for
        // their reciprocals, so `\coth` is an UNKNOWN control sequence: it lowers to a bare
        // `Symbol("coth")` and the whole `\coth(x)` parses as the operator-name juxtaposition
        // `Bin(Mul, Symbol("coth"), (x))` — exactly the shape `\operatorname{trunc}(x)` /
        // `\operatorname{sinh}(x)` take (those arrive as `Bin(Mul, Text("…"), (x))`). A bare
        // `Symbol("coth")` can ONLY come from the `\coth` macro (plain `coth` in math mode is the
        // product `c·o·t·h`), so matching it is unambiguous. There is no dedicated engine op, but
        // each reciprocal hyperbolic is the EXACT reciprocal of a hyperbolic `NamedFn` that IS
        // wired — coth = 1/tanh, sech = 1/cosh, csch = 1/sinh — so we compose `1 / f(x)` from the
        // existing `Tanh`/`Cosh`/`Sinh` calls. Pure adapter recognition: no engine, AST, or lowering
        // change (the argument recurses through the SAME `latex_math_to_expr_ast` the `\sin`/`\exp`
        // arms use — no new tree-walk). Handles both the bare-macro (`\coth(x)`) and operator-name
        // (`\operatorname{coth}(x)`) spellings. This closes the trig/hyperbolic symmetry: the
        // circular reciprocals `cot`/`sec`/`csc` already lower (in the `Call` arm); their hyperbolic
        // twins now do too.
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if reciprocal_hyperbolic_den(lhs).is_some() => {
            let den = reciprocal_hyperbolic_den(lhs).expect("guard guarantees Some");
            Ok(ExprAst::Bin(
                ArithOp::Div,
                Box::new(ExprAst::Lit(1.0)),
                Box::new(ExprAst::Call(
                    den,
                    Box::new(latex_math_to_expr_ast(rhs, source)?),
                )),
            ))
        }
        // `\operatorname{arsinh}(x)` / `\operatorname{arcosh}(x)` / `\operatorname{artanh}(x)` — the
        // INVERSE hyperbolic (area-hyperbolic) functions, the mirror of the reciprocal-hyperbolic arm
        // just above. Like `\coth` these have no dedicated engine op, and like `\coth` they arrive as
        // an operator-name juxtaposition — `Bin(Mul, Text("arsinh"), (x))` for the `\operatorname{…}`
        // spelling, or `Bin(Mul, Symbol("arsinh"), (x))` for the bare `\arsinh` macro (an unknown
        // control sequence). But each inverse hyperbolic has a closed-form LOGARITHM identity built
        // from primitives the engine ALREADY has — the natural log (`NamedFn::Ln`), the power op
        // (`ArithOp::Pow`, used here for both squaring `^2` and the square root `^0.5`), and plain
        // arithmetic — so we compose the identity directly, no engine/AST/lowering change (exactly the
        // `\coth = 1/tanh` trick, one level richer). The identities:
        //   arsinh(x) = ln( x + (x^2 + 1)^0.5 )   [ all real x ]
        //   arcosh(x) = ln( x + (x^2 - 1)^0.5 )   [ x >= 1; the engine yields NaN below, matching the
        //                                           real-valued function's domain ]
        //   artanh(x) = 0.5 * ln( (1 + x) / (1 - x) )   [ |x| < 1 ]
        // The argument recurses through the SAME `latex_math_to_expr_ast` the `\sin`/`\coth` arms use
        // (no new tree-walk, so no new stack-overflow surface), then is CLONED where the identity names
        // `x` more than once — cloning an already-lowered, already-bounded `ExprAst` adds no recursion.
        // Common spellings are all accepted (`arsinh`/`arcsinh`/`asinh`, etc.); see
        // `inverse_hyperbolic_kind`. This finishes the hyperbolic family: direct (`sinh`/`cosh`/`tanh`),
        // reciprocal (`coth`/`sech`/`csch`), and now inverse (`arsinh`/`arcosh`/`artanh`) all lower.
        MathExpr::Bin(BinOp::Mul, lhs, rhs) if inverse_hyperbolic_kind(lhs).is_some() => {
            let kind = inverse_hyperbolic_kind(lhs).expect("guard guarantees Some");
            let arg = latex_math_to_expr_ast(rhs, source)?;
            Ok(lower_inverse_hyperbolic(kind, arg))
        }
        MathExpr::Bin(BinOp::Mul, lhs, rhs) => latex_bin(ArithOp::Mul, lhs, rhs, source),
        MathExpr::Bin(BinOp::Div, lhs, rhs) | MathExpr::Frac(lhs, rhs) => {
            latex_bin(ArithOp::Div, lhs, rhs, source)
        }
        MathExpr::Bin(BinOp::Pow, base, exponent) => {
            // `x^n` lowers to a single native power node (`ArithOp::Pow` →
            // `ComputeOp::Pow`), not the old parse-time `x*x*…` expansion — so
            // there is no integer-exponent cap and the derivation tree shows one
            // `^` step. BOTH the base AND the exponent lower as general expressions,
            // so the exponent may be a literal (`x^{2}`), a SYMBOLIC/observed value
            // (`x^y` with `y` observed → `x` raised to `y`), or itself computed
            // (`x^{a+b}`). The engine's `ComputeOp::Pow` evaluates the exponent at
            // run time and enforces its own rules — the exponent must be
            // dimensionless (you cannot raise to a `3 dollars` power) and finite,
            // and a non-integer exponent on a dimensioned base is rejected (no
            // fractional dimension) — so a symbolic exponent computes for the
            // dimensionless (Scalar) case and is cleanly rejected otherwise, with no
            // adapter-side literal restriction.
            Ok(ExprAst::Bin(
                ArithOp::Pow,
                Box::new(latex_math_to_expr_ast(base, source)?),
                Box::new(latex_math_to_expr_ast(exponent, source)?),
            ))
        }
        // A square root `\sqrt{x}` (a `Root` with no explicit degree) lowers to
        // `x ^ 0.5`, reusing the native `ComputeOp::Pow`. The engine computes it
        // for a dimensionless (Scalar) base — `√9 = 3` — and cleanly rejects a
        // dimensioned base (a `√dollars` has no representable half-dimension), so
        // no new engine op is needed.
        MathExpr::Root {
            degree: None,
            radicand,
        } => Ok(ExprAst::Bin(
            ArithOp::Pow,
            Box::new(latex_math_to_expr_ast(radicand, source)?),
            Box::new(ExprAst::Lit(0.5)),
        )),
        // An nth root `\sqrt[n]{x}` (degree present) lowers to `x ^ (1/n)`, again
        // reusing the native `ComputeOp::Pow` — the cube root `\sqrt[3]{27}`
        // computes `27 ^ (1/3) = 3`. The degree `n` must be a *positive integer*
        // literal (`\sqrt[3]{…}`, `\sqrt[4]{…}`); a symbolic degree (`\sqrt[k]{…}`)
        // and a non-positive degree are rejected. The fractional exponent `1/n` is
        // computed once at adapt time and emitted as a single `Lit`, so — exactly
        // like the square root — the engine sees one `Pow` node and applies its own
        // dimensional rule (a fractional power of a dimensioned base has no
        // representable dimension and is rejected; a Scalar base computes cleanly).
        MathExpr::Root {
            degree: Some(degree),
            radicand,
        } => {
            let n = latex_root_degree(degree, source)?;
            Ok(ExprAst::Bin(
                ArithOp::Pow,
                Box::new(latex_math_to_expr_ast(radicand, source)?),
                Box::new(ExprAst::Lit(1.0 / n)),
            ))
        }
        // A named-function call. The single-argument transcendental set
        // (`\sin(x)`, `\ln(x)`, `\exp(x)`, …) lowers to the matching native
        // transcendental op via `ExprAst::Call`; the variadic `\min` / `\max` /
        // `\gcd` / `\lcm` (`\min(a, b)`, `\max(a, b, c)`, …) left-fold their
        // two-or-more comma-separated operands into a chain of the native binary op
        // via `ExprAst::Call2` (the argument is a `Sequence`, usually inside the
        // call's parentheses). (`\operatorname{trunc}(x)` is NOT a `Call` — an
        // operator name is text, so it arrives as a `Bin(Mul, Text("trunc"), (x))`
        // juxtaposition handled in the `Bin` arm above.) The remaining `Func` variants
        // (`det` and an unknown `Other`) have no lowering yet and are a clean, explicit
        // error rather than a silent mis-lowering.
        MathExpr::Call { func, arg } => {
            // Binary functions first — their argument is a comma-list, not a scalar.
            let binfn = match func {
                Func::Min => Some(BinFn::Min),
                Func::Max => Some(BinFn::Max),
                Func::Gcd => Some(BinFn::Gcd),
                Func::Lcm => Some(BinFn::Lcm),
                _ => None,
            };
            if let Some(bin) = binfn {
                // Two OR MORE comma-separated arguments. `min`/`max`/`gcd`/`lcm` are
                // associative, so an n-ary call left-folds into a chain of the binary
                // `Call2` node — `min(a, b, c)` becomes `min(min(a, b), c)` — which is
                // exact and needs no n-ary engine op (the fold reuses `ComputeOp::Min2`
                // /`Max2`/`Gcd`/`Lcm`). A two-arg call folds to a single `Call2`,
                // identical to before. `latex_nary_fold` does the same work for the
                // `\operatorname{min}(…)` operator-name spelling in the `Bin` arm above.
                return latex_nary_fold(arg, source, bin, &format!("{func:?}"));
            }
            let named = match func {
                Func::Sin => NamedFn::Sin,
                Func::Cos => NamedFn::Cos,
                Func::Tan => NamedFn::Tan,
                Func::Ln => NamedFn::Ln,
                Func::Log => NamedFn::Log,
                Func::Exp => NamedFn::Exp,
                Func::Asin => NamedFn::Asin,
                Func::Acos => NamedFn::Acos,
                Func::Atan => NamedFn::Atan,
                Func::Sinh => NamedFn::Sinh,
                Func::Cosh => NamedFn::Cosh,
                Func::Tanh => NamedFn::Tanh,
                Func::Cot => NamedFn::Cot,
                Func::Sec => NamedFn::Sec,
                Func::Csc => NamedFn::Csc,
                other => {
                    return Err(AdapterError::UnsupportedLatexMath {
                        source: source.to_string(),
                        detail: format!(
                            "named function not yet supported in ADJ arithmetic: {other:?}"
                        ),
                    })
                }
            };
            Ok(ExprAst::Call(
                named,
                Box::new(latex_math_to_expr_ast(arg, source)?),
            ))
        }
        // `\hat{x}` / `\bar{x}` / `\vec{x}` / `\tilde{x}` / … — an accent over an operand. In
        // arithmetic an accent is a NOTATIONAL decoration, not an operation: a model that writes a
        // statistics formula like `\hat{p}(1 - \hat{p})` (estimated-variance numerator) or
        // `\bar{x} - \bar{y}` (difference of means) means the accented symbol to carry the value of
        // its operand — the hat/bar just marks it as an estimate/mean in prose. So we lower an
        // `Accent` TRANSPARENTLY to its inner body: `\hat{a}(b - \hat{a})` computes as `a·(b − a)`,
        // dimension and value flowing through the decoration unchanged. Pure adapter recognition:
        // no engine, AST, or lowering change — the accent simply disappears at adapt time.
        MathExpr::Accent { body, .. } => latex_math_to_expr_ast(body, source),
        // `\overset{note}{base}` / `\underset{note}{base}` (and `\overbrace{base}` /
        // `\underbrace{base}`, which parse as an `Overset`/`Underset` whose mark is a brace symbol) —
        // an annotation placed OVER or UNDER a base. Like an accent, an over/under annotation is a
        // NOTATIONAL decoration, not an operation: `\overbrace{a + b}^{\text{sum}}` labels the sum
        // in prose but computes `a + b`, and `\underset{x \to 0}{\lim}`-style marks annotate without
        // changing the base's value. So we lower `Overset`/`Underset` TRANSPARENTLY to the `base`,
        // discarding the `over`/`under` mark — exactly as the `Accent` arm above drops its diacritic.
        // The value and dimension flow through the annotation unchanged. Pure adapter recognition: no
        // engine/AST/lowering change, and (like the accent arm) it recurses into a single strict
        // sub-node, so no new deep-walk vector.
        MathExpr::Overset { base, .. } | MathExpr::Underset { base, .. } => {
            latex_math_to_expr_ast(base, source)
        }
        // `\sum_{i=1}^{3} body` / `\prod_{k=1}^{4} body` — a big operator with CONCRETE finite
        // integer bounds. A summation/product isn't a single arithmetic op; it iterates the body
        // over the index. We handle the decidable case — both bounds concrete integers — by
        // UNROLLING: substitute `i := lo, lo+1, …, hi` into the body and fold the resulting terms
        // with `+` (sum) or `·` (product). Composes with subscripts: `\sum_{i=1}^{3} x_i` expands to
        // `x_1 + x_2 + x_3` (each `x_k` then binds to its own `observe`). A symbolic bound
        // (`\sum_{i=1}^{n}`), an integral (`\int`), or an over-large range is an explicit
        // `UnsupportedLatexMath` — never a guess. See `lower_bigop`.
        MathExpr::BigOp {
            op,
            lower,
            upper,
            body,
        } => lower_bigop(op, lower.as_deref(), upper.as_deref(), body, source),
        // `\binom{n}{k}` / `\dbinom{n}{k}` / `\tbinom{n}{k}` — a binomial coefficient "n choose k"
        // (the frontend lowers all three spellings to `MathExpr::Binom`). This is DISTINCT from
        // `\frac{n}{k}`: it denotes the COUNT C(n, k) = n! / (k!·(n−k)!), not the ratio n/k. A
        // binomial is not a single arithmetic op, so — mirroring the finite-`\sum`/`\prod` arm above
        // — we evaluate the decidable case (both arguments CONCRETE non-negative integers with
        // k ≤ n ≤ cap) to its exact integer value via a bounded product loop, and reject a symbolic,
        // negative, out-of-order, oversized, or too-large-to-represent binomial as an explicit
        // `UnsupportedLatexMath`. See `lower_binom`.
        MathExpr::Binom(n, k) => lower_binom(n, k, source),
        MathExpr::Rel(_, _, _) => Err(AdapterError::UnsupportedLatexMath {
            source: source.to_string(),
            detail: "relation-valued LaTeX is only valid in `constrain latex`".into(),
        }),
        other => Err(AdapterError::UnsupportedLatexMath {
            source: source.to_string(),
            detail: format!("unsupported ADJ arithmetic subset: {other:?}"),
        }),
    }
}

/// If `expr` names a reciprocal hyperbolic function (`\coth`/`\sech`/`\csch`), return the
/// hyperbolic [`NamedFn`] it is the reciprocal OF, so the caller can compose `1 / f(x)`:
/// coth = 1/tanh → [`NamedFn::Tanh`], sech = 1/cosh → [`NamedFn::Cosh`], csch = 1/sinh →
/// [`NamedFn::Sinh`]. Matches the bare-macro spelling (`\coth` → `Symbol("coth")`, an unknown
/// control sequence — and a `Symbol` named exactly `coth` can ONLY arise from that macro) and the
/// operator-name spelling (`\operatorname{coth}` / `\mathrm{coth}` → `Text("coth")`). Returns
/// `None` for anything else, so a genuine product (`2x`) or an unrelated symbol falls through to
/// the general multiplication arm.
fn reciprocal_hyperbolic_den(expr: &MathExpr) -> Option<NamedFn> {
    let name = match expr {
        MathExpr::Symbol(s) => s.as_str(),
        MathExpr::Text(s) => s.trim(),
        _ => return None,
    };
    match name {
        "coth" => Some(NamedFn::Tanh),
        "sech" => Some(NamedFn::Cosh),
        "csch" => Some(NamedFn::Sinh),
        _ => None,
    }
}

/// Which inverse hyperbolic (area-hyperbolic) function `expr` names, if any. Recognised so the
/// caller can compose the closed-form logarithm identity (see `lower_inverse_hyperbolic`). Matches
/// the same two spellings the reciprocal-hyperbolic arm handles — the bare macro (`\arsinh` →
/// `Symbol("arsinh")`, an unknown control sequence) and the operator name (`\operatorname{arsinh}`
/// / `\mathrm{arsinh}` → `Text("arsinh")`) — across the three common surface spellings of each: the
/// ISO/area form (`arsinh`), the inverse-notation form (`arcsinh`), and the terse form (`asinh`).
/// Returns `None` for anything else, so a genuine product falls through to the general
/// multiplication arm.
fn inverse_hyperbolic_kind(expr: &MathExpr) -> Option<InverseHyperbolic> {
    let name = match expr {
        MathExpr::Symbol(s) => s.as_str(),
        MathExpr::Text(s) => s.trim(),
        _ => return None,
    };
    match name {
        "arsinh" | "arcsinh" | "asinh" => Some(InverseHyperbolic::ArSinh),
        "arcosh" | "arccosh" | "acosh" => Some(InverseHyperbolic::ArCosh),
        "artanh" | "arctanh" | "atanh" => Some(InverseHyperbolic::ArTanh),
        _ => None,
    }
}

/// The three inverse hyperbolic functions the adapter lowers via logarithm identities.
// The shared `Ar` prefix is the standard mathematical spelling
// (arsinh/arcosh/artanh), not an accidental naming collision.
#[allow(clippy::enum_variant_names)]
#[derive(Clone, Copy)]
enum InverseHyperbolic {
    /// `arsinh(x) = ln(x + (x^2 + 1)^0.5)`.
    ArSinh,
    /// `arcosh(x) = ln(x + (x^2 - 1)^0.5)`.
    ArCosh,
    /// `artanh(x) = 0.5 * ln((1 + x) / (1 - x))`.
    ArTanh,
}

/// Compose an inverse hyperbolic function from its closed-form logarithm identity, using only
/// primitives the engine already evaluates — `NamedFn::Ln`, `ArithOp::Pow` (squaring and square
/// root), and plain arithmetic. `arg` is the ALREADY-lowered argument expression; it is cloned
/// where the identity names `x` more than once (arsinh/arcosh use it twice, artanh twice). Cloning
/// a bounded `ExprAst` introduces no recursion, so this adds no stack-overflow surface. The results
/// evaluate to the standard real-valued branch, and to NaN outside each function's real domain
/// (arcosh below 1, artanh at/outside ±1) — the same as the underlying `ln`/root would give.
fn lower_inverse_hyperbolic(kind: InverseHyperbolic, arg: ExprAst) -> ExprAst {
    // Small constructors keep the identity trees readable.
    fn lit(v: f64) -> Box<ExprAst> {
        Box::new(ExprAst::Lit(v))
    }
    fn bin(op: ArithOp, a: Box<ExprAst>, b: Box<ExprAst>) -> Box<ExprAst> {
        Box::new(ExprAst::Bin(op, a, b))
    }
    match kind {
        // ln( x + (x^2 + 1)^0.5 )
        InverseHyperbolic::ArSinh => {
            let x_squared = bin(ArithOp::Pow, Box::new(arg.clone()), lit(2.0));
            let radicand = bin(ArithOp::Add, x_squared, lit(1.0));
            let root = bin(ArithOp::Pow, radicand, lit(0.5));
            let sum = bin(ArithOp::Add, Box::new(arg), root);
            ExprAst::Call(NamedFn::Ln, sum)
        }
        // ln( x + (x^2 - 1)^0.5 )
        InverseHyperbolic::ArCosh => {
            let x_squared = bin(ArithOp::Pow, Box::new(arg.clone()), lit(2.0));
            let radicand = bin(ArithOp::Sub, x_squared, lit(1.0));
            let root = bin(ArithOp::Pow, radicand, lit(0.5));
            let sum = bin(ArithOp::Add, Box::new(arg), root);
            ExprAst::Call(NamedFn::Ln, sum)
        }
        // 0.5 * ln( (1 + x) / (1 - x) )
        InverseHyperbolic::ArTanh => {
            let numerator = bin(ArithOp::Add, lit(1.0), Box::new(arg.clone()));
            let denominator = bin(ArithOp::Sub, lit(1.0), Box::new(arg));
            let ratio = bin(ArithOp::Div, numerator, denominator);
            let log = Box::new(ExprAst::Call(NamedFn::Ln, ratio));
            ExprAst::Bin(ArithOp::Mul, lit(0.5), log)
        }
    }
}

/// Is `expr` an operator-name text (`\operatorname{name}`, `\mathrm{name}`, `\text{name}`)
/// whose content equals `name`? The frontend lowers all of these to `MathExpr::Text`, so a
/// juxtaposed `\operatorname{trunc}(x)` arrives as `Bin(Mul, Text("trunc"), (x))`. We match
/// on the trimmed content (the raw text group can carry surrounding spaces) so
/// `\operatorname{trunc}` and `\operatorname{ trunc }` both count.
fn operator_name_is(expr: &MathExpr, name: &str) -> bool {
    matches!(expr, MathExpr::Text(s) if s.trim() == name)
}

/// Flatten a subscript base or index `MathExpr` into the identifier fragment it names, or `None`
/// if it is not a plain name/number. Used by the `MathExpr::Subscript` arm to mangle `x_i` /
/// `V_{max}` into a single `base_sub` identifier. A single-letter subscript is a `Symbol` and a
/// digit subscript a `Number` (`x_1` -> `"1"` via `as_written`), while a BRACED multi-letter
/// subscript `{max}` is parsed by the frontend as a juxtaposition chain of single-letter `Symbol`s
/// (`Bin(Mul, Bin(Mul, m, a), x)`), so the `Bin(Mul, ..)` arm concatenates the fragments back into
/// the word ("max") — no separator, since juxtaposed letters spell ONE name. A nested subscript
/// (`x_{i_j}`) joins with `_`. Anything else (an arithmetic subscript like `x_{i+1}`, a fraction, …)
/// returns `None`, so the caller reports `UnsupportedLatexMath` rather than inventing a binding.
///
/// **Iterative, not recursive, on purpose.** A subscript body can be an ARBITRARILY deep
/// left-associative `Bin(Mul)` spine: the frontend builds juxtaposition chains (`x_{aaaa…a}`) in a
/// loop that does NOT charge the latex parser's `MAX_DEPTH`, so the tree depth is unbounded by input
/// length (the `latex` crate parses 50 000-term chains in its own tests). A naive recursion here
/// would overflow the thread stack on adversarial input — an *uncatchable* abort (a DoS). So we
/// walk the tree with an explicit heap work-stack (mirroring the `latex` crate's own iterative
/// `lower`): stack depth is heap-bounded by input length, call depth is O(1).
fn subscript_ident_part(expr: &MathExpr) -> Option<String> {
    // A work item is either a subtree still to flatten, or a literal separator to emit. We push
    // children in REVERSE so the LIFO stack pops them left-to-right.
    enum Work<'a> {
        Node(&'a MathExpr),
        Sep,
    }
    let mut out = String::new();
    let mut stack: Vec<Work> = vec![Work::Node(expr)];
    while let Some(item) = stack.pop() {
        match item {
            Work::Sep => out.push('_'),
            Work::Node(node) => match node {
                MathExpr::Symbol(s) => out.push_str(s),
                MathExpr::Text(s) => out.push_str(s.trim()),
                MathExpr::Number(n) => out.push_str(n.as_written()),
                MathExpr::Group(inner) => stack.push(Work::Node(inner)),
                // `{max}` -> juxtaposed letters spell ONE word: emit left then right, no separator.
                MathExpr::Bin(BinOp::Mul, l, r) => {
                    stack.push(Work::Node(r));
                    stack.push(Work::Node(l));
                }
                // Nested subscript `x_{i_j}` -> base `_` index.
                MathExpr::Subscript(b, s) => {
                    stack.push(Work::Node(s));
                    stack.push(Work::Sep);
                    stack.push(Work::Node(b));
                }
                // Anything else is not a plain name — abort the whole flatten (the caller then
                // reports `UnsupportedLatexMath`, never inventing a partial binding).
                _ => return None,
            },
        }
    }
    Some(out)
}

/// The largest number of terms a `\sum`/`\prod` may unroll to. A finite summation is expanded into
/// that many `+`/`·` operands; the cap bounds the work (and the emitted AST size) so an adversarial
/// `\sum_{i=1}^{100000000}` is rejected rather than exploded.
const BIGOP_UNROLL_CAP: i64 = 256;

/// The recursion budget for `substitute_index`. A subscript/juxtaposition body can be an arbitrarily
/// deep `Bin` spine that the latex parser's `MAX_DEPTH` does NOT bound, so the substitution walker is
/// depth-budgeted: it returns `None` (→ `UnsupportedLatexMath`) rather than recursing without limit
/// and overflowing the stack. 96 comfortably covers any realistic summation body.
const SUBST_DEPTH_BUDGET: u32 = 96;

/// Cap on a binomial's upper argument `n` in `\binom{n}{k}`. The evaluation loop runs at most
/// `min(k, n-k) <= n/2 <= BINOM_N_CAP/2` steps, so this bounds the work; a binomial with `n` beyond
/// the cap is rejected as `UnsupportedLatexMath` rather than looped over. 1000 comfortably covers any
/// realistic combinatorial expression while keeping the exact-value guard (below) the effective
/// limit — most binomials overflow the f64 exact-integer range long before `n` reaches 1000.
const BINOM_N_CAP: i64 = 1000;

/// A short constructor for the adapter's catch-all "not supported" error.
fn unsupported_latex(source: &str, detail: &str) -> AdapterError {
    AdapterError::UnsupportedLatexMath {
        source: source.to_string(),
        detail: detail.to_string(),
    }
}

/// Extract a concrete non-negative-magnitude integer from a numeric `MathExpr` (a `Number`, or a
/// `Group`/`Fenced` wrapping one). Returns `None` for a symbol, a fraction, or a non-integral /
/// out-of-range value — the caller then rejects the summation rather than guessing a bound.
fn number_as_i64(expr: &MathExpr) -> Option<i64> {
    match expr {
        MathExpr::Number(n) => {
            let v = n.to_f64()?;
            // Reject non-finite, non-integral, or magnitudes beyond exact f64 integer range.
            if v.is_finite() && v.fract() == 0.0 && v.abs() < 9.0e15 {
                Some(v as i64)
            } else {
                None
            }
        }
        MathExpr::Group(inner) | MathExpr::Fenced { body: inner, .. } => number_as_i64(inner),
        _ => None,
    }
}

/// Evaluate a binomial coefficient `\binom{n}{k}` = "n choose k" to its concrete integer value.
///
/// A binomial is not a single arithmetic op — it is the COUNT
///
/// ```text
/// C(n, k) = n! / (k! * (n - k)!)      ("n choose k")
/// ```
///
/// We handle the decidable case — both arguments CONCRETE non-negative integers with `k <= n <= cap`
/// — by evaluating the **multiplicative product formula**
///
/// ```text
/// C(n, k) = product over i in 1..=k of (n - k + i) / i
/// ```
///
/// which needs only `k` multiply/divide steps and is exact: after step `i` the running value equals
/// `C(n−k+i, i)`, an integer (the product of any `i` consecutive integers is divisible by `i!`), so
/// no rounding accumulates while the result stays within the f64 exact-integer range. We iterate over
/// `min(k, n−k)` — using the symmetry `C(n, k) = C(n, n−k)` — so the loop is at most `n/2` steps.
///
/// A symbolic argument (`\binom{n}{k}` with variables), a negative argument, `k > n`, an `n` beyond
/// `BINOM_N_CAP`, or a result too large to represent exactly as an f64 integer is an explicit
/// `UnsupportedLatexMath` — never a guess, an approximation, or a silently-rounded literal.
///
/// SAFETY / no new deep walk: both arguments are read with the NON-recursive [`number_as_i64`], which
/// unwraps only `Group`/`Fenced` (nesting the parser bounds by `MAX_DEPTH`) and returns `None` on any
/// other shape WITHOUT descending into it. A pathological argument like `\binom{aaaa…}{2}` — a long
/// juxtaposition that parses as a deep left-associative `Bin(Mul)` spine in the `n` slot — makes
/// `number_as_i64` return `None` on the outermost `Bin`, so we reject immediately and NEVER recurse
/// into the spine (and never hand it to `latex_math_to_expr_ast`). The bounded loop is the only
/// iteration, so this arm adds no new unbounded tree-walk.
fn lower_binom(n_expr: &MathExpr, k_expr: &MathExpr, source: &str) -> Result<ExprAst, AdapterError> {
    let n = number_as_i64(n_expr).ok_or_else(|| {
        unsupported_latex(
            source,
            "binomial upper argument must be a concrete non-negative integer",
        )
    })?;
    let k = number_as_i64(k_expr).ok_or_else(|| {
        unsupported_latex(
            source,
            "binomial lower argument must be a concrete non-negative integer",
        )
    })?;
    if n < 0 || k < 0 {
        return Err(unsupported_latex(
            source,
            "binomial arguments must be non-negative",
        ));
    }
    if k > n {
        return Err(unsupported_latex(
            source,
            "binomial lower argument exceeds the upper argument",
        ));
    }
    if n > BINOM_N_CAP {
        return Err(unsupported_latex(
            source,
            "binomial upper argument is too large to expand",
        ));
    }
    // Symmetry C(n, k) = C(n, n−k): iterate over the smaller of `k` and `n−k` so the loop is ≤ n/2.
    let kk = k.min(n - k);
    let mut result: f64 = 1.0;
    for i in 1..=kk {
        result = result * (n - kk + i) as f64 / i as f64;
    }
    // The exact integer C(n, k) can exceed the f64 exact-integer range even for modest `n` (e.g.
    // C(60, 30) ≈ 1.18e17). Beyond that range a literal would silently lose precision, so we reject
    // rather than emit an inexact value — mirroring `number_as_i64`'s own 9.0e15 exact-integer bound.
    if !result.is_finite() || result.abs() >= 9.0e15 {
        return Err(unsupported_latex(
            source,
            "binomial coefficient is too large to represent exactly",
        ));
    }
    Ok(ExprAst::Lit(result))
}

/// Lower a big operator (`\sum`/`\prod`) with CONCRETE finite integer bounds by unrolling. The lower
/// bound must be `index = <integer>` and the upper bound a concrete integer; for each `k` in
/// `lo..=hi` the loop variable is substituted into the body and the terms are folded with `+`
/// (`Sum`) or `·` (`Prod`). Symbolic bounds (`\sum_{i=1}^{n}`), integrals, or ranges beyond
/// `BIGOP_UNROLL_CAP` are rejected as `UnsupportedLatexMath` — never approximated.
fn lower_bigop(
    op: &BigOp,
    lower: Option<&MathExpr>,
    upper: Option<&MathExpr>,
    body: &MathExpr,
    source: &str,
) -> Result<ExprAst, AdapterError> {
    let fold_op = match op {
        BigOp::Sum => ArithOp::Add,
        BigOp::Prod => ArithOp::Mul,
        _ => {
            return Err(unsupported_latex(
                source,
                "only finite \\sum and \\prod with concrete integer bounds are supported",
            ))
        }
    };
    // The lower bound carries the index variable: `\sum_{i=1}^{…}` parses its subscript as
    // `Rel(Eq, Symbol("i"), Number(1))`.
    let (index, lo) = match lower {
        Some(MathExpr::Rel(MathRelOp::Eq, lhs, rhs)) => {
            let index = match lhs.as_ref() {
                MathExpr::Symbol(s) => s.clone(),
                _ => {
                    return Err(unsupported_latex(
                        source,
                        "summation index must be a plain variable",
                    ))
                }
            };
            let lo = number_as_i64(rhs).ok_or_else(|| {
                unsupported_latex(source, "summation lower bound must be a concrete integer")
            })?;
            (index, lo)
        }
        _ => {
            return Err(unsupported_latex(
                source,
                "summation needs a lower bound of the form `index = <integer>`",
            ))
        }
    };
    let hi = match upper {
        Some(u) => number_as_i64(u).ok_or_else(|| {
            unsupported_latex(source, "summation upper bound must be a concrete integer")
        })?,
        None => {
            return Err(unsupported_latex(
                source,
                "summation needs an explicit integer upper bound",
            ))
        }
    };
    if hi < lo {
        return Err(unsupported_latex(
            source,
            "summation upper bound is below the lower bound",
        ));
    }
    if hi - lo + 1 > BIGOP_UNROLL_CAP {
        return Err(unsupported_latex(
            source,
            "summation range is too large to expand",
        ));
    }
    // Unroll: substitute `index := k` into the body for each k and fold the terms. `hi >= lo` so at
    // least one term is produced and `acc` ends up `Some`.
    let mut acc: Option<ExprAst> = None;
    let mut k = lo;
    while k <= hi {
        let substituted = substitute_index(body, &index, k, SUBST_DEPTH_BUDGET).ok_or_else(|| {
            unsupported_latex(
                source,
                "summation body is too deeply nested or not a plain arithmetic term",
            )
        })?;
        let term = latex_math_to_expr_ast(&substituted, source)?;
        acc = Some(match acc {
            None => term,
            Some(prev) => ExprAst::Bin(fold_op, Box::new(prev), Box::new(term)),
        });
        k += 1;
    }
    acc.ok_or_else(|| unsupported_latex(source, "summation produced no terms"))
}

/// Return a copy of `expr` with every free occurrence of the loop variable `idx` replaced by the
/// integer `k`, or `None` if the body contains a construct that cannot be a plain arithmetic term
/// (so the whole summation is rejected rather than mis-expanded). Substituting `i := 2` into
/// `Subscript(Symbol("x"), Symbol("i"))` yields `Subscript(Symbol("x"), Number(2))`, which the
/// subscript arm then mangles to `x_2` — that is how `\sum_{i=1}^{3} x_i` becomes `x_1 + x_2 + x_3`.
///
/// **Depth-budgeted, not unbounded.** `budget` is decremented per level and exhaustion returns
/// `None`: a body whose `Bin` spine is deeper than the budget is rejected, so an adversarial deep
/// juxtaposition body cannot overflow the stack (the same DoS class the latex crate's `MAX_DEPTH`
/// does not cover for left-associative spines).
fn substitute_index(expr: &MathExpr, idx: &str, k: i64, budget: u32) -> Option<MathExpr> {
    let budget = budget.checked_sub(1)?;
    let sub = |e: &MathExpr| substitute_index(e, idx, k, budget);
    Some(match expr {
        MathExpr::Symbol(s) if s == idx => MathExpr::Number(Number::from_i64(k)),
        MathExpr::Symbol(s) => MathExpr::Symbol(s.clone()),
        MathExpr::Number(n) => MathExpr::Number(n.clone()),
        MathExpr::Bin(op, l, r) => MathExpr::Bin(*op, Box::new(sub(l)?), Box::new(sub(r)?)),
        MathExpr::Unary(op, inner) => MathExpr::Unary(*op, Box::new(sub(inner)?)),
        MathExpr::Frac(a, b) => MathExpr::Frac(Box::new(sub(a)?), Box::new(sub(b)?)),
        MathExpr::Binom(a, b) => MathExpr::Binom(Box::new(sub(a)?), Box::new(sub(b)?)),
        MathExpr::Group(inner) => MathExpr::Group(Box::new(sub(inner)?)),
        MathExpr::Fenced { open, body, close } => MathExpr::Fenced {
            open: open.clone(),
            body: Box::new(sub(body)?),
            close: close.clone(),
        },
        MathExpr::Subscript(b, s) => MathExpr::Subscript(Box::new(sub(b)?), Box::new(sub(s)?)),
        MathExpr::Call { func, arg } => MathExpr::Call {
            func: func.clone(),
            arg: Box::new(sub(arg)?),
        },
        MathExpr::Root { degree, radicand } => MathExpr::Root {
            degree: match degree {
                Some(d) => Some(Box::new(sub(d)?)),
                None => None,
            },
            radicand: Box::new(sub(radicand)?),
        },
        MathExpr::Accent { accent, body } => MathExpr::Accent {
            accent: accent.clone(),
            body: Box::new(sub(body)?),
        },
        MathExpr::Overset { over, base } => MathExpr::Overset {
            over: Box::new(sub(over)?),
            base: Box::new(sub(base)?),
        },
        MathExpr::Underset { under, base } => MathExpr::Underset {
            under: Box::new(sub(under)?),
            base: Box::new(sub(base)?),
        },
        // Text, Rel, Matrix, Sequence, a nested BigOp — not a plain arithmetic term. Reject the
        // whole unroll rather than substitute into something we cannot faithfully expand.
        _ => return None,
    })
}

/// If `expr` is a trigonometric operator-name text (`\operatorname{sin}`, `\operatorname{arctan}`,
/// `\operatorname{sinh}`, …), return the matching `NamedFn`; otherwise `None`. Same recognition as
/// `operator_name_is` (a `MathExpr::Text` whose trimmed content is the name), but consolidated for
/// the whole trig family so one adapter arm can lower `\operatorname{sin}(x)` to the SAME
/// `ExprAst::Call(NamedFn::Sin)` the `\sin(x)` macro produces. The `arc…` spellings are accepted as
/// aliases for the inverse functions (a model may write either `\operatorname{asin}` or
/// `\operatorname{arcsin}`). `exp`/`log`/`ln` are intentionally NOT here — they have their own
/// dedicated arms above (and `abs` lowers to `ExprAst::Abs`, not a `Call`).
fn operator_name_trig_fn(expr: &MathExpr) -> Option<NamedFn> {
    let MathExpr::Text(s) = expr else { return None };
    match s.trim() {
        "sin" => Some(NamedFn::Sin),
        "cos" => Some(NamedFn::Cos),
        "tan" => Some(NamedFn::Tan),
        "cot" => Some(NamedFn::Cot),
        "sec" => Some(NamedFn::Sec),
        "csc" => Some(NamedFn::Csc),
        "asin" | "arcsin" => Some(NamedFn::Asin),
        "acos" | "arccos" => Some(NamedFn::Acos),
        "atan" | "arctan" => Some(NamedFn::Atan),
        "sinh" => Some(NamedFn::Sinh),
        "cosh" => Some(NamedFn::Cosh),
        "tanh" => Some(NamedFn::Tanh),
        _ => None,
    }
}

/// Is `expr` the LEFT operand of a `\bmod`/`\pmod` juxtaposition — i.e.
/// `Bin(Mul, real_lhs, Symbol("bmod"|"pmod"))`? The frontend has no operator table
/// entry for `\bmod`/`\pmod`, so it lowers them to a bare `Symbol` that ends up as the
/// right factor of the left operand of the surrounding implicit multiplication. If the
/// shape matches, return `real_lhs` (the dividend expression); otherwise `None`.
fn mod_juxtaposition_lhs(expr: &MathExpr) -> Option<&MathExpr> {
    if let MathExpr::Bin(BinOp::Mul, real_lhs, marker) = expr {
        if matches!(marker.as_ref(), MathExpr::Symbol(s) if s == "bmod" || s == "pmod") {
            return Some(real_lhs);
        }
    }
    None
}

fn latex_bin(
    op: ArithOp,
    lhs: &MathExpr,
    rhs: &MathExpr,
    source: &str,
) -> Result<ExprAst, AdapterError> {
    Ok(ExprAst::Bin(
        op,
        Box::new(latex_math_to_expr_ast(lhs, source)?),
        Box::new(latex_math_to_expr_ast(rhs, source)?),
    ))
}

fn number_to_lit(number: &Number, source: &str) -> Result<ExprAst, AdapterError> {
    let value = number
        .to_f64()
        .ok_or_else(|| AdapterError::UnsupportedLatexMath {
            source: source.to_string(),
            detail: format!(
                "numeric literal is outside f64 range: {}",
                number.as_written()
            ),
        })?;
    if !value.is_finite() {
        return Err(AdapterError::UnsupportedLatexMath {
            source: source.to_string(),
            detail: format!("numeric literal is non-finite: {}", number.as_written()),
        });
    }
    Ok(ExprAst::Lit(value))
}

/// Peel a variadic named-function argument (`\min(a, b)`, `\max(a, b, c)`, …) into
/// its operand list. The latex frontend parses the parenthesised comma-list as a
/// `Sequence([a, b, …])`, usually wrapped in a `Group`/`Fenced` (the `(…)`), so we
/// strip those transparent wrappers and require **two or more** items — the caller
/// left-folds them into a chain of the associative binary op. A one-arg (`\min(a)`)
/// call, or a non-comma argument, has no such lowering and is a clean, explicit
/// error rather than a silent mis-lowering.
fn latex_nary_fold(
    arg: &MathExpr,
    source: &str,
    bin: BinFn,
    label: &str,
) -> Result<ExprAst, AdapterError> {
    // Strip transparent parenthesisation to reach the underlying sequence. The
    // function-call spelling wraps its args in a `Fenced` (the call's parentheses); the
    // operator-name spelling arrives here already unwrapped to the `Fenced` right factor —
    // both reduce to the inner `Sequence`.
    let mut inner = arg;
    loop {
        match inner {
            MathExpr::Group(b) => inner = b,
            MathExpr::Fenced { body, .. } => inner = body,
            _ => break,
        }
    }
    let items = match inner {
        MathExpr::Sequence(items) if items.len() >= 2 => items,
        _ => {
            return Err(AdapterError::UnsupportedLatexMath {
                source: source.to_string(),
                detail: format!(
                    "{label} takes two or more comma-separated arguments in ADJ arithmetic \
                     (e.g. \\min(a, b) or \\min(a, b, c)); got {inner:?}"
                ),
            })
        }
    };
    // `min`/`max`/`gcd`/`lcm` are associative, so the ≥2 operands left-fold into a chain of
    // the binary `Call2` op — `gcd(a, b, c)` → `gcd(gcd(a, b), c)` — which is exact and
    // needs no n-ary engine op.
    let mut operands = items.iter();
    // The `len() >= 2` guard above guarantees the first `next()` is `Some`.
    let first = operands.next().expect("checked items.len() >= 2");
    let mut acc = latex_math_to_expr_ast(first, source)?;
    for operand in operands {
        acc = ExprAst::Call2(
            bin,
            Box::new(acc),
            Box::new(latex_math_to_expr_ast(operand, source)?),
        );
    }
    Ok(acc)
}

/// Validate an nth-root degree (`n` in `\sqrt[n]{x}`) and return it as a
/// whole-number `f64`, so the caller can build the reciprocal exponent `1/n`. The
/// degree must be a **positive integer literal** (`\sqrt[3]{…}`, `\sqrt[4]{…}`): a
/// symbolic degree (`\sqrt[k]{…}`) has no numeric value, and a zero or negative
/// degree has no root meaning (a `1/0` exponent is undefined). The degree must be
/// a finite positive integer literal (unlike the general `x^y` power exponent,
/// which may be symbolic/computed, a root DEGREE must be a concrete integer to form
/// the reciprocal `1/n`), excluding `0` (the exponent's denominator) — `n ≥ 1`, so
/// `\sqrt[1]{x}` degenerates cleanly to
/// `x^1 = x`, and `\sqrt[3]{27}` becomes `27^(1/3) = 3`.
fn latex_root_degree(expr: &MathExpr, source: &str) -> Result<f64, AdapterError> {
    let MathExpr::Number(n) = expr else {
        return Err(AdapterError::UnsupportedLatexMath {
            source: source.to_string(),
            detail: "only a positive integer root degree is supported in ADJ arithmetic".into(),
        });
    };
    let Some(v) = n.to_f64() else {
        return Err(AdapterError::UnsupportedLatexMath {
            source: source.to_string(),
            detail: format!("root degree is outside f64 range: {}", n.as_written()),
        });
    };
    if !(v.is_finite() && v.fract() == 0.0 && v >= 1.0) {
        return Err(AdapterError::UnsupportedLatexMath {
            source: source.to_string(),
            detail: "only a positive integer root degree is supported".into(),
        });
    }
    Ok(v)
}

fn lower_latex_relop(op: MathRelOp, source: &str) -> Result<RelOp, AdapterError> {
    match op {
        MathRelOp::Eq => Ok(RelOp::Eq),
        MathRelOp::Ne => Ok(RelOp::Ne),
        MathRelOp::Lt => Ok(RelOp::Lt),
        MathRelOp::Le => Ok(RelOp::Le),
        MathRelOp::Gt => Ok(RelOp::Gt),
        MathRelOp::Ge => Ok(RelOp::Ge),
        MathRelOp::Approx | MathRelOp::Equiv => Err(AdapterError::UnsupportedLatexMath {
            source: source.to_string(),
            detail: "approx/equiv relations are not solver constraints".into(),
        }),
    }
}

/// `agg = ( "sum" | "count" | "min" | "max" | "avg" ) LPAREN IDENT RPAREN`.
/// Two Name tokens: the aggregation keyword and the slot it reduces.
fn adapt_agg(node: &GrammarASTNode) -> Result<ExprAst, AdapterError> {
    let names: Vec<&str> = node
        .children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name => Some(t.value.as_str()),
            _ => None,
        })
        .collect();
    let op =
        names
            .first()
            .and_then(|kw| agg_op_from_keyword(kw))
            .ok_or(AdapterError::MissingChild {
                rule: "agg".into(),
                position: "aggregation keyword",
            })?;
    let slot = names
        .get(1)
        .map(|s| s.to_string())
        .ok_or(AdapterError::MissingChild {
            rule: "agg".into(),
            position: "slot identifier",
        })?;
    Ok(ExprAst::Agg(op, slot))
}

/// `apply = IDENT LPAREN [ expr { COMMA expr } ] RPAREN` — a FORMULA APPLICATION
/// as a sub-expression (ADJ-RULE-SUBSTRATE RS-1). The callee name is the single
/// direct `Name` token (the parentheses/commas are punctuation tokens; the
/// argument `expr` nodes are the direct child rule nodes). A zero-argument
/// application (`f()`) yields an empty argument vector.
fn adapt_apply(node: &GrammarASTNode) -> Result<ExprAst, AdapterError> {
    let name = node
        .children
        .iter()
        .find_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name => Some(t.value.clone()),
            _ => None,
        })
        .ok_or(AdapterError::MissingChild {
            rule: "apply".into(),
            position: "formula name",
        })?;
    let args = node
        .children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Node(n) if n.rule_name == "expr" => Some(adapt_expr(n)),
            _ => None,
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ExprAst::Apply(name, args))
}

fn arith_op_from_value(v: &str) -> Option<ArithOp> {
    match v {
        "+" => Some(ArithOp::Add),
        "-" => Some(ArithOp::Sub),
        "*" => Some(ArithOp::Mul),
        "/" => Some(ArithOp::Div),
        _ => None,
    }
}

/// The aggregation keywords, and the single place they are named. `lower`'s
/// reserved-name gate reads this too, so the set the grammar aggregates over and
/// the set a formula may not shadow cannot drift apart.
pub(crate) fn agg_op_from_keyword(kw: &str) -> Option<AggOp> {
    match kw {
        "sum" => Some(AggOp::Sum),
        "count" => Some(AggOp::Count),
        "min" => Some(AggOp::Min),
        "max" => Some(AggOp::Max),
        "avg" => Some(AggOp::Avg),
        _ => None,
    }
}

/// Find the first direct child node with the given rule name.
fn first_named_child<'a>(node: &'a GrammarASTNode, rule: &str) -> Option<&'a GrammarASTNode> {
    node.children.iter().find_map(|c| match c {
        ASTNodeOrToken::Node(n) if n.rule_name == rule => Some(n),
        _ => None,
    })
}

fn adapt_term(node: &GrammarASTNode) -> Result<Term, AdapterError> {
    if node.rule_name != "term" {
        return Err(AdapterError::UnexpectedRule {
            expected: "term",
            actual: node.rule_name.clone(),
        });
    }
    // term = IDENT [ LPAREN ( term | NUMBER ) { COMMA ( term | NUMBER ) } RPAREN ]
    //
    // The functor is the first (and only) Name token that is a *direct*
    // child — each term argument's own IDENT is nested inside that
    // argument's `term` node. Arguments may be terms or numeric literals
    // (valued facts like `gross_income(18000)`); we walk the children in
    // source order so mixed argument lists keep their positions.
    let functor = node
        .children
        .iter()
        .find_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name => Some(t.value.clone()),
            _ => None,
        })
        .ok_or(AdapterError::MissingChild {
            rule: "term".into(),
            position: "identifier",
        })?;
    let mut args = Vec::new();
    for c in &node.children {
        match c {
            ASTNodeOrToken::Node(n) if n.rule_name == "term" => args.push(adapt_term(n)?),
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Number => {
                args.push(Term::Num(parse_numlit(&t.value, t.type_, "term")?));
            }
            // A `$Enzyme` VAR surfaces as a Name token whose value begins with
            // `$` (unknown token names fall back to TokenType::Name). The functor
            // IDENT never starts with `$`, so it is skipped by this guard and
            // picked up by the functor `find_map` above. Strip the sigil — the
            // AST carries the bare variable name.
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name && t.value.starts_with('$') => {
                args.push(Term::Var(t.value[1..].to_string()));
            }
            _ => {}
        }
    }
    if args.is_empty() {
        Ok(Term::Atom(functor))
    } else {
        Ok(Term::Compound { functor, args })
    }
}

fn adapt_annotation(node: &GrammarASTNode) -> Result<Annotation, AdapterError> {
    if node.rule_name != "annotation" {
        return Err(AdapterError::UnexpectedRule {
            expected: "annotation",
            actual: node.rule_name.clone(),
        });
    }
    let child = first_child_node(node, "annotation", "kind")?;
    match child.rule_name.as_str() {
        "source_annotation" => {
            let value = expect_string_at(child, 1)?;
            Ok(Annotation::Source(value))
        }
        "locator_annotation" => {
            let value = expect_string_at(child, 1)?;
            Ok(Annotation::Locator(value))
        }
        "trust_annotation" => {
            // trust_annotation = "trust" IDENT  — sugar for `@trust(IDENT)`.
            // The last Name token is the value (the first is the word `trust`).
            let value = child
                .children
                .iter()
                .rev()
                .find_map(|c| match c {
                    ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name => Some(t.value.clone()),
                    _ => None,
                })
                .ok_or(AdapterError::MissingChild {
                    rule: "trust_annotation".into(),
                    position: "value IDENT",
                })?;
            Ok(Annotation::Meta {
                key: "trust".to_string(),
                value,
            })
        }
        "meta_annotation" => adapt_meta_annotation(child),
        "cites_annotation" => {
            // cites_annotation = "cites" STRING "locator" STRING  (ADJ-A9)
            // Two STRING tokens in source order: [source, locator]. The
            // `locator` keyword between them is reused purely as a separator.
            let mut strings = child.children.iter().filter_map(|c| match c {
                ASTNodeOrToken::Token(t) if t.type_ == TokenType::String => {
                    Some(unquote_string(&t.value))
                }
                _ => None,
            });
            let source = strings.next().ok_or(AdapterError::MissingChild {
                rule: "cites_annotation".into(),
                position: "source STRING",
            })?;
            let locator = strings.next().ok_or(AdapterError::MissingChild {
                rule: "cites_annotation".into(),
                position: "locator STRING",
            })?;
            Ok(Annotation::Cites { source, locator })
        }
        "quote_annotation" => {
            // quote_annotation = "quote" STRING "at" NUMBER "snapshot" STRING
            // Two STRING tokens in source order: [text, snapshot-hex]; one NUMBER
            // token: the byte offset. (RS-4 PR-D4, §E.3.1.)
            let mut strings = child.children.iter().filter_map(|c| match c {
                ASTNodeOrToken::Token(t) if t.type_ == TokenType::String => {
                    Some(unquote_string(&t.value))
                }
                _ => None,
            });
            let text = strings.next().ok_or(AdapterError::MissingChild {
                rule: "quote_annotation".into(),
                position: "quote text STRING",
            })?;
            let snapshot_hex = strings.next().ok_or(AdapterError::MissingChild {
                rule: "quote_annotation".into(),
                position: "snapshot hex STRING",
            })?;
            // The offset is a NUMBER token; the grammar guarantees a non-negative
            // integer literal here, but a fractional or negative value is a clean
            // adapter error rather than a silent truncation.
            let raw = child
                .children
                .iter()
                .find_map(|c| match c {
                    ASTNodeOrToken::Token(t) if t.type_ == TokenType::Number => {
                        Some(t.value.clone())
                    }
                    _ => None,
                })
                .ok_or(AdapterError::MissingChild {
                    rule: "quote_annotation".into(),
                    position: "byte-offset NUMBER",
                })?;
            let byte_offset = raw.parse::<usize>().map_err(|_| AdapterError::BadToken {
                rule: "quote_annotation".into(),
                kind: TokenType::Number,
                value: raw,
                reason: "byte offset must be a non-negative integer",
            })?;
            Ok(Annotation::Quote {
                text,
                byte_offset,
                snapshot_hex,
            })
        }
        other => Err(AdapterError::UnexpectedRule {
            expected: "one of source_annotation / locator_annotation / trust_annotation / cites_annotation / quote_annotation / meta_annotation",
            actual: other.to_string(),
        }),
    }
}

/// `meta_annotation = AT annotation_key [ LPAREN annotation_value RPAREN ]`.
///
/// ```text
///   @draft                  key "draft",       value "true"
///   @reviewed_by("A. B.")   key "reviewed_by", value "A. B."
///   @er::grade(2)           key "er::grade",   value "2"
/// ```
///
/// The value is kept as TEXT: a number keeps the digits the author wrote, and
/// a string is unescaped like a `source` string. Nothing here checks a key or
/// a value against a list, and the size bounds are the lowerer's job.
fn adapt_meta_annotation(node: &GrammarASTNode) -> Result<Annotation, AdapterError> {
    let mut key = None;
    let mut value = None;
    for c in &node.children {
        if let ASTNodeOrToken::Node(n) = c {
            match n.rule_name.as_str() {
                "annotation_key" => key = Some(token_texts(n).concat()),
                "annotation_value" => {
                    // Only a STRING token is unescaped; a bare word or a
                    // number is taken exactly as written.
                    let string = n.children.iter().find_map(|c| match c {
                        ASTNodeOrToken::Token(t) if t.type_ == TokenType::String => {
                            Some(unquote_string(&t.value))
                        }
                        _ => None,
                    });
                    value = Some(string.unwrap_or_else(|| token_texts(n).concat()));
                }
                _ => {}
            }
        }
    }
    Ok(Annotation::Meta {
        key: key.ok_or(AdapterError::MissingChild {
            rule: "meta_annotation".into(),
            position: "annotation_key",
        })?,
        value: value.unwrap_or_else(|| "true".to_string()),
    })
}

/// The lexemes of every token under `node`, left to right.
fn token_texts(node: &GrammarASTNode) -> Vec<String> {
    let mut out = Vec::new();
    for c in &node.children {
        match c {
            ASTNodeOrToken::Token(t) => out.push(t.value.clone()),
            ASTNodeOrToken::Node(n) => out.extend(token_texts(n)),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Parse a native arithmetic literal without discarding its decimal identity,
/// while retaining the compute surface's historical finite-`f64` range gate.
/// Underflow is allowed so a guarded application can diagnose the narrowing.
fn parse_expr_numlit(raw: &str, kind: TokenType, rule: &str) -> Result<NumLit, AdapterError> {
    let value = parse_numlit(raw, kind, rule)?;
    if value.to_f64_lossy().is_finite() {
        Ok(value)
    } else {
        Err(AdapterError::BadToken {
            rule: rule.to_string(),
            kind,
            value: raw.to_string(),
            reason: "not a finite f64",
        })
    }
}

/// The maximum **length in bytes** of an exact decimal NUMBER token accepted from `.adj` source.
///
/// This is a **DoS budget** at the untrusted-input boundary, not a precision limit. Base-10
/// `BigDecimal` conversion is schoolbook-quadratic in the mantissa's digit count — `from_str`
/// (parse), [`BigDecimal::significant_digits`], `Display`, and `to_f64` are each `O(L²)` for an
/// `L`-digit literal. The old `parse_finite` path scanned a token in `O(L)` and saturated an
/// out-of-range magnitude to `±∞`; routing tokens through `BigDecimal` instead removes that
/// implicit bound, so a hostile `.adj` file could pack multi-megabyte number literals to force
/// quadratic work. Capping the token length bounds every such materialization to a few million
/// ops — trivial and one-time. `4096` bytes is ~100× the longest literal any real rulebook needs
/// (π to 39 places is 41 bytes; Planck's constant is 15), so no legitimate high-precision constant
/// is rejected.
const MAX_NUMBER_TOKEN_LEN: usize = 4096;

/// The maximum **scale magnitude** (`|scale|`, i.e. decimal places on either side of the point) of
/// an accepted exact literal. `BigDecimal`'s own `MAX_SCALE` budget already caps this at
/// `1_000_000`, but that still permits a *tiny* token — `1e-1000000` is 11 bytes — to force a
/// ~1 MB decimal string every time the value is rendered or narrowed to `f64` (which happens
/// several times per term during lowering/evaluation, uncached). A `.adj` literal never needs a
/// scale past a few thousand, so this tighter cap keeps every render/`to_f64` string small while
/// still accepting every real scientific-notation constant (Avogadro's scale is 15, Planck's 42).
const MAX_NUMBER_TOKEN_SCALE: i64 = 4096;

/// Parse a NUMBER token into a [`NumLit`] that loses no digit (ADJ-EXACT-NUMBERS NX-2).
///
/// The precedence is chosen so small whole numbers keep the engine's `Int` fast paths while
/// everything else is preserved exactly:
///
/// 1. If the literal is a whole number that fits `i64` (`18000`), it becomes [`NumLit::Int`].
/// 2. Otherwise — a fractional or out-of-`i64` decimal, scientific or not (`2.54`, `6.022e23`,
///    π to 39 places) — it is parsed with [`BigDecimal::from_str`] into [`NumLit::Exact`], keeping
///    every written digit.
/// 3. If neither parse succeeds, it is a malformed token — an [`AdapterError::BadToken`].
///
/// **DoS boundary.** Because `.adj` source is untrusted and `BigDecimal` base-10 conversion is
/// `O(digits²)`, this is where the exact-number path is throttled: a token longer than
/// [`MAX_NUMBER_TOKEN_LEN`] is rejected *before* the quadratic parse runs, and a parsed value whose
/// scale magnitude exceeds [`MAX_NUMBER_TOKEN_SCALE`] is rejected *after* (bounding the
/// render/`to_f64` string). Both budgets sit ~100× above any legitimate literal, so they only ever
/// reject a hostile payload, never a real constant. (`BigDecimal::from_str` also enforces its own
/// `MAX_SCALE`; these caps are the tighter, adj-lang-specific layer.)
///
/// This replaces the old `f64` parse at ground-term sites and native arithmetic
/// leaves. An [`ExprAst::ExactLit`] retains the source value until lowering; the
/// compute layer still carries `f64`, so guarded calls reject value-changing
/// narrowing before evaluation.
fn parse_numlit(raw: &str, kind: TokenType, rule: &str) -> Result<NumLit, AdapterError> {
    // Reject an over-long token FIRST — before either the `i64` scan or the O(digits²) BigDecimal
    // parse — so no oversized mantissa can force superlinear work on any path. (A legitimate small
    // integer is far under the cap, so its `Int` fast path below is unaffected.)
    if raw.len() > MAX_NUMBER_TOKEN_LEN {
        return Err(AdapterError::BadToken {
            rule: rule.to_string(),
            kind,
            value: format!("<{}-byte numeric literal>", raw.len()),
            reason: "numeric literal exceeds the exact-decimal length budget",
        });
    }
    if let Ok(i) = raw.parse::<i64>() {
        return Ok(NumLit::Int(i));
    }
    match BigDecimal::from_str(raw) {
        // A tiny token can still name a huge scale (`1e-1000000`); reject it so a later render /
        // `to_f64` cannot be forced to materialize a megabyte-long decimal string.
        Ok(d) if d.scale().unsigned_abs() > MAX_NUMBER_TOKEN_SCALE as u64 => {
            Err(AdapterError::BadToken {
                rule: rule.to_string(),
                kind,
                value: raw.to_string(),
                reason: "numeric literal exceeds the exact-decimal scale budget",
            })
        }
        Ok(d) => Ok(NumLit::Exact(d)),
        Err(_) => Err(AdapterError::BadToken {
            rule: rule.to_string(),
            kind,
            value: raw.to_string(),
            reason: "not an integer or exact decimal literal",
        }),
    }
}

fn collect_term_children(node: &GrammarASTNode) -> Vec<Term> {
    node.children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Node(n) if n.rule_name == "term" => adapt_term(n).ok(),
            _ => None,
        })
        .collect()
}

fn collect_annotations(node: &GrammarASTNode) -> Result<Vec<Annotation>, AdapterError> {
    let mut out = Vec::new();
    for c in &node.children {
        if let ASTNodeOrToken::Node(n) = c {
            if n.rule_name == "annotation" {
                out.push(adapt_annotation(n)?);
            }
        }
    }
    Ok(out)
}

fn first_child_node<'a>(
    node: &'a GrammarASTNode,
    parent_rule: &'static str,
    position: &'static str,
) -> Result<&'a GrammarASTNode, AdapterError> {
    node.children
        .iter()
        .find_map(|c| match c {
            ASTNodeOrToken::Node(n) => Some(n),
            _ => None,
        })
        .ok_or(AdapterError::MissingChild {
            rule: parent_rule.into(),
            position,
        })
}

fn expect_number_at(node: &GrammarASTNode, skip: usize) -> Result<f64, AdapterError> {
    // The grammar guarantees the NUMBER token is the (skip)-th
    // child relative to the keyword. We linearly scan for the first
    // NUMBER token whose position respects `skip`.
    let mut seen = 0usize;
    for c in &node.children {
        if let ASTNodeOrToken::Token(t) = c {
            if t.type_ == TokenType::Number {
                if seen == skip.saturating_sub(1) {
                    return t.value.parse::<f64>().map_err(|_| AdapterError::BadToken {
                        rule: node.rule_name.clone(),
                        kind: t.type_,
                        value: t.value.clone(),
                        reason: "not a finite f64",
                    });
                }
                seen += 1;
            }
        }
    }
    Err(AdapterError::MissingChild {
        rule: node.rule_name.clone(),
        position: "NUMBER token",
    })
}

fn expect_string_at(node: &GrammarASTNode, _skip: usize) -> Result<String, AdapterError> {
    // The grammar's source/locator annotations have at most one
    // STRING child. Return its unescaped value verbatim.
    for c in &node.children {
        if let ASTNodeOrToken::Token(t) = c {
            if t.type_ == TokenType::String {
                return Ok(unquote_string(&t.value));
            }
        }
    }
    Err(AdapterError::MissingChild {
        rule: node.rule_name.clone(),
        position: "STRING token",
    })
}

fn expect_term_child(
    node: &GrammarASTNode,
    parent_rule: &'static str,
) -> Result<Term, AdapterError> {
    let term_node = node
        .children
        .iter()
        .find_map(|c| match c {
            ASTNodeOrToken::Node(n) if n.rule_name == "term" => Some(n),
            _ => None,
        })
        .ok_or(AdapterError::MissingChild {
            rule: parent_rule.into(),
            position: "term",
        })?;
    adapt_term(term_node)
}

/// Strip surrounding double quotes and process backslash escapes.
///
/// The grammar-driven lexer matches a string with `/"([^"\\]|\\.)*"/` and
/// hands us the raw lexeme *including* the outer `"`. We strip the quotes and
/// translate the recognized escape sequences:
///
/// | in source | becomes  | why it matters                                   |
/// |-----------|----------|--------------------------------------------------|
/// | `\"`      | `"`      | a verbatim span may itself contain a quote (e.g. |
/// |           |          | a histology page's `"Orphan Annie eye"` nuclei)  |
/// | `\\`      | `\`      | a literal backslash                              |
/// | `\n`      | newline  | multi-line provenance text                       |
/// | `\t`      | tab      | tabular provenance text                          |
///
/// This is load-bearing for byte-provenance: a `source "..."` annotation must
/// reproduce the cited page's text *character-for-character* after unescaping,
/// so a span that contains a `"` is carried as `\"` and restored here. An
/// unrecognized escape (`\x`) is kept verbatim (`\x`) rather than silently
/// dropping the backslash — we never want to mutate a citation we don't
/// understand. See the `unquote_string_*` unit tests, which pin every row.
fn unquote_string(raw: &str) -> String {
    let inner = raw
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(raw);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(esc) = chars.next() {
                match esc {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    other => {
                        // Unknown escape — keep verbatim.
                        out.push('\\');
                        out.push(other);
                    }
                }
            } else {
                // Dangling backslash at end of string — keep it verbatim.
                out.push('\\');
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Strip surrounding double quotes for `latex "..."` strings.
///
/// Unlike provenance strings, LaTeX strings must preserve command backslashes:
/// `\times` and `\frac` are math syntax, not `\t`/`\f` escapes. Only quote and
/// backslash escaping are interpreted here; every other backslash sequence is
/// passed through to the LaTeX parser verbatim.
fn unquote_latex_string(raw: &str) -> String {
    let inner = raw
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(raw);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    fn parse_one(src: &str) -> Statement {
        let program = parse(src).expect("parse");
        program
            .statements
            .into_iter()
            .next()
            .expect("at least one statement")
    }

    /// Parse `src` expecting it to fail in the ADAPTER stage, returning that [`AdapterError`].
    fn adapt_one(src: &str) -> AdapterError {
        match parse(src) {
            Err(crate::CompileError::Adapt(e)) => e,
            other => panic!("expected an adapter error, got {other:?}"),
        }
    }

    #[test]
    fn round_trips_prior() {
        match parse_one("prior 0.10 for acs") {
            Statement::Prior {
                probability,
                conclusion,
                annotations,
            } => {
                assert_eq!(probability, 0.10);
                assert!(matches!(conclusion, Term::Atom(n) if n == "acs"));
                assert!(annotations.is_empty());
            }
            other => panic!("expected Prior, got {other:?}"),
        }
    }

    #[test]
    fn round_trips_contributes_with_source_and_trust() {
        let src = r#"contributes 1.5 from pmh(hypertension) to acs
            source "HEART Score"
            trust empirical"#;
        match parse_one(src) {
            Statement::Contributes {
                lr,
                evidence,
                conclusion,
                annotations,
            } => {
                assert_eq!(lr, 1.5);
                assert!(matches!(
                    evidence,
                    Evidence::Term(Term::Compound { ref functor, .. }) if functor == "pmh"
                ));
                assert!(matches!(conclusion, Term::Atom(n) if n == "acs"));
                assert_eq!(annotations.len(), 2);
                assert!(matches!(annotations[0], Annotation::Source(_)));
                assert_eq!(
                    annotations[1],
                    Annotation::Meta {
                        key: "trust".into(),
                        value: "empirical".into()
                    }
                );
            }
            other => panic!("expected Contributes, got {other:?}"),
        }
    }

    #[test]
    fn round_trips_predicate_evidence() {
        // contributes <lr> from <slot> >= <value> to <verdict>
        let src = "contributes 1000000 from gross_income >= 14600 to required_to_file";
        match parse_one(src) {
            Statement::Contributes {
                lr,
                evidence,
                conclusion,
                ..
            } => {
                assert_eq!(lr, 1_000_000.0);
                match evidence {
                    Evidence::Predicate { lhs, op, rhs } => {
                        assert!(matches!(lhs, ExprAst::Ref(ref s) if s == "gross_income"));
                        assert_eq!(op, CmpOp::Ge);
                        assert!(matches!(rhs, ExprAst::ExactLit(NumLit::Int(14600))));
                    }
                    other => panic!("expected predicate evidence, got {other:?}"),
                }
                assert!(matches!(conclusion, Term::Atom(n) if n == "required_to_file"));
            }
            other => panic!("expected Contributes, got {other:?}"),
        }
    }

    #[test]
    fn all_five_comparison_operators_round_trip() {
        for (sym, expected) in &[
            (">=", CmpOp::Ge),
            ("<=", CmpOp::Le),
            (">", CmpOp::Gt),
            ("<", CmpOp::Lt),
            ("==", CmpOp::Eq),
        ] {
            let src = format!("contributes 2.0 from age {sym} 18 to adult");
            match parse_one(&src) {
                Statement::Contributes {
                    evidence: Evidence::Predicate { op, rhs, lhs },
                    ..
                } => {
                    assert_eq!(op, *expected, "operator {sym}");
                    assert!(matches!(rhs, ExprAst::ExactLit(NumLit::Int(18))));
                    assert!(matches!(lhs, ExprAst::Ref(ref s) if s == "age"));
                }
                other => panic!("expected predicate Contributes for {sym}, got {other:?}"),
            }
        }
    }

    #[test]
    fn predicate_rhs_can_be_an_arithmetic_expression() {
        let src = "contributes 1000000 from answer == 3 / 10 to opt_a";
        match parse_one(src) {
            Statement::Contributes {
                evidence: Evidence::Predicate { lhs, op, rhs },
                ..
            } => {
                assert!(matches!(lhs, ExprAst::Ref(ref s) if s == "answer"));
                assert_eq!(op, CmpOp::Eq);
                assert!(matches!(rhs, ExprAst::Bin(ArithOp::Div, _, _)));
            }
            other => panic!("expected predicate Contributes, got {other:?}"),
        }
    }

    #[test]
    fn round_trips_valued_observation() {
        // observe <slot>(<number>) — a valued fact the predicate reads.
        match parse_one("observe gross_income(18000)") {
            Statement::Observe { term, .. } => match term {
                Term::Compound { functor, args } => {
                    assert_eq!(functor, "gross_income");
                    assert_eq!(args.len(), 1);
                    // A whole number that fits `i64` parses to `NumLit::Int` (NX-2), keeping the
                    // engine's small-integer fast path — not a lossy `f64`.
                    assert!(matches!(args[0], Term::Num(NumLit::Int(18000))));
                }
                other => panic!("expected compound, got {other:?}"),
            },
            other => panic!("expected Observe, got {other:?}"),
        }
    }

    #[test]
    fn observation_accepts_a_byte_provenance_envelope() {
        let digest = "a".repeat(64);
        let source = format!(
            "observe gross_income(18000)\n  quote \"income is 18000\" at 4 snapshot \"{digest}\"\n  source \"case bytes\"\n  locator \"cas://input\"\n  trust authoritative"
        );
        match parse_one(&source) {
            Statement::Observe { annotations, .. } => {
                assert_eq!(annotations.len(), 4);
                assert!(matches!(
                    &annotations[0],
                    Annotation::Quote { text, byte_offset: 4, snapshot_hex }
                        if text == "income is 18000" && snapshot_hex == &digest
                ));
            }
            other => panic!("expected annotated Observe, got {other:?}"),
        }
    }

    #[test]
    fn exact_high_precision_literal_parses_to_numlit_exact() {
        // A >17-digit fractional literal (π to 39 places) is preserved exactly as a NumLit::Exact
        // — the NX-2 win — while staying comfortably within the size budgets.
        let pi = "3.141592653589793238462643383279502884197";
        match parse_one(&format!("observe c({pi})")) {
            Statement::Observe { term, .. } => match term {
                Term::Compound { args, .. } => match &args[0] {
                    Term::Num(NumLit::Exact(d)) => assert_eq!(d.to_string(), pi),
                    other => panic!("expected NumLit::Exact, got {other:?}"),
                },
                other => panic!("expected compound, got {other:?}"),
            },
            other => panic!("expected Observe, got {other:?}"),
        }
    }

    #[test]
    fn oversized_numeric_literal_is_rejected_before_quadratic_parse() {
        // DoS guard (security review, NX-2): a multi-kilobyte number literal — which would force
        // O(digits²) BigDecimal work — is rejected at the untrusted `.adj` boundary, cleanly, not
        // parsed. This is the length budget the old f64 parse gave implicitly (it saturated).
        let giant = "9".repeat(super::MAX_NUMBER_TOKEN_LEN + 1);
        let err = adapt_one(&format!("observe c({giant})"));
        assert!(
            matches!(err, AdapterError::BadToken { reason, .. } if reason.contains("length budget")),
            "an over-long literal is a clean BadToken, got {err:?}"
        );
    }

    #[test]
    fn huge_scale_literal_is_rejected_to_bound_render_materialization() {
        // DoS guard (security review, NX-2): a *tiny* token can still name an enormous scale
        // (`1e-1000000`, 11 bytes) that a later render / `to_f64` would blow up into a ~1 MB decimal
        // string. It is rejected by the scale budget even though it is short and within
        // BigDecimal's own MAX_SCALE.
        let err = adapt_one("observe c(1e-1000000)");
        assert!(
            matches!(err, AdapterError::BadToken { reason, .. } if reason.contains("scale budget")),
            "a huge-scale literal is a clean BadToken, got {err:?}"
        );
    }

    #[test]
    fn round_trips_interacts_with_two_evidence() {
        let src = "interacts 1.3 when symptom(a) and symptom(b) for acs";
        match parse_one(src) {
            Statement::Interacts {
                lr,
                evidence_set,
                conclusion,
                ..
            } => {
                assert_eq!(lr, 1.3);
                assert_eq!(evidence_set.len(), 2);
                assert!(matches!(conclusion, Term::Atom(n) if n == "acs"));
            }
            other => panic!("expected Interacts, got {other:?}"),
        }
    }

    #[test]
    fn line_comments_are_skipped() {
        let src = "% leading comment\n? acs";
        let stmt = parse_one(src);
        assert!(matches!(stmt, Statement::Query { .. }));
    }

    #[test]
    fn round_trips_uncertain_with_domain_and_annotations() {
        // Regression guard for the grammar-driven re-introduction of
        // `uncertain { e1, e2, ... } for <conclusion>`. The
        // hand-written 0.2.0 supported this; #4945's 0.3.0 had to
        // re-add it to the .grammar / .tokens / adapter triple.
        let src = r#"
            uncertain { precipitator(exertional),
                        precipitator(rest),
                        precipitator(positional) } for acs
              source "patient did not specify"
        "#;
        match parse_one(src) {
            Statement::Uncertain {
                domain,
                conclusion,
                annotations,
            } => {
                assert_eq!(domain.len(), 3);
                assert!(matches!(conclusion, Term::Atom(n) if n == "acs"));
                assert_eq!(annotations.len(), 1);
                assert!(matches!(annotations[0], Annotation::Source(_)));
            }
            other => panic!("expected Uncertain, got {other:?}"),
        }
    }

    #[test]
    fn trust_sugar_round_trips_any_identifier() {
        for word in [
            "consensus",
            "authoritative",
            "empirical",
            "inferred",
            "unattributed",
            "anything_else",
        ] {
            let src = format!("contributes 1.0 from x to y trust {word}");
            match parse_one(&src) {
                Statement::Contributes { annotations, .. } => assert_eq!(
                    annotations[0],
                    Annotation::Meta {
                        key: "trust".into(),
                        value: word.into()
                    }
                ),
                other => panic!("expected Contributes, got {other:?}"),
            }
        }
    }

    #[test]
    fn unquote_string_strips_quotes_on_a_plain_literal() {
        assert_eq!(unquote_string(r#""plain text""#), "plain text");
    }

    #[test]
    fn unquote_string_restores_an_escaped_double_quote() {
        // ADJ source:  "shows \"Orphan Annie eye\" nuclei"
        // -> verbatim:  shows "Orphan Annie eye" nuclei
        assert_eq!(
            unquote_string(r#""shows \"Orphan Annie eye\" nuclei""#),
            "shows \"Orphan Annie eye\" nuclei"
        );
    }

    #[test]
    fn unquote_string_restores_backslash_newline_and_tab() {
        assert_eq!(unquote_string(r#""a\\b""#), "a\\b"); // \\  -> \
        assert_eq!(unquote_string(r#""l1\nl2""#), "l1\nl2"); // \n  -> newline
        assert_eq!(unquote_string(r#""c1\tc2""#), "c1\tc2"); // \t  -> tab
    }

    #[test]
    fn unquote_string_keeps_an_unrecognized_escape_verbatim() {
        // We never drop the backslash on an escape we don't understand —
        // mutating a citation we can't interpret would corrupt provenance.
        assert_eq!(unquote_string(r#""a\xb""#), r"a\xb");
    }

    #[test]
    fn unquote_string_keeps_a_dangling_backslash() {
        // Defensive: the real lexer can't emit this (its regex requires a char
        // after `\` plus a closing quote), but the unescaper must not panic or
        // eat a trailing backslash sitting just inside the closing quote.
        // Raw lexeme is the 5 chars  " a b \ "  -> inner "ab\" -> value "ab\".
        assert_eq!(unquote_string("\"ab\\\""), "ab\\");
    }

    #[test]
    fn unquote_latex_string_preserves_latex_commands() {
        assert_eq!(unquote_latex_string(r#""$5 \times 12$""#), r"$5 \times 12$");
        assert_eq!(unquote_latex_string(r#""\frac{12}{3}""#), r"\frac{12}{3}");
        assert_eq!(unquote_latex_string(r#""quote \" ok""#), "quote \" ok");
        assert_eq!(unquote_latex_string(r#""\\times""#), r"\times");
    }

    #[test]
    fn source_annotation_carries_an_escaped_quote_verbatim() {
        // End-to-end through the lexer + parser + adapter: a provenance span
        // containing a literal double quote survives as real bytes.
        let src = r#"contributes 1.0 from x to y
            source "shows \"Orphan Annie eye\" nuclei and psammoma bodies"
            trust authoritative"#;
        match parse_one(src) {
            Statement::Contributes { annotations, .. } => {
                let source = annotations
                    .iter()
                    .find_map(|a| match a {
                        Annotation::Source(s) => Some(s.clone()),
                        _ => None,
                    })
                    .expect("a Source annotation");
                assert_eq!(
                    source,
                    "shows \"Orphan Annie eye\" nuclei and psammoma bodies"
                );
                assert!(source.contains('"'), "the span must carry a real quote");
            }
            other => panic!("expected Contributes, got {other:?}"),
        }
    }

    #[test]
    fn quote_annotation_parses_text_offset_and_snapshot() {
        // RS-4 PR-D4a: `quote "…" at <offset> snapshot "<hex>"` → Annotation::Quote.
        let src = r#"relate inhibits(aspirin, cyclooxygenase)
            quote "Aspirin inhibits cyclooxygenase" at 7 snapshot "abc123"
            source "Pharmacology reference"
            trust authoritative"#;
        match parse_one(src) {
            Statement::Relate { annotations, .. } => {
                let q = annotations
                    .iter()
                    .find_map(|a| match a {
                        Annotation::Quote {
                            text,
                            byte_offset,
                            snapshot_hex,
                        } => Some((text.clone(), *byte_offset, snapshot_hex.clone())),
                        _ => None,
                    })
                    .expect("a Quote annotation");
                assert_eq!(q.0, "Aspirin inhibits cyclooxygenase");
                assert_eq!(q.1, 7);
                assert_eq!(q.2, "abc123");
            }
            other => panic!("expected Relate, got {other:?}"),
        }
    }
}
