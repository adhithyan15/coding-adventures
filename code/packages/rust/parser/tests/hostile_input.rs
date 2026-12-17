//! Hostile-input sweep for the grammar-driven parser engine (issue #21871,
//! slice LP-2 of the lexer/parser hostile-input epic #21869).
//!
//! Pass criterion for every test: the call returns an `Err` or a correct
//! `Ok`; it never panics, hangs or overflows the stack. Tests that build or
//! touch deep structures run on a thread with an explicit 2 MiB stack (the
//! default for spawned Rust threads), so they prove the *default* stack
//! suffices, not a raised one. No test asserts on wall-clock time (see the
//! lessons on timing asserts); work bounds are shape assertions or n-vs-8n
//! work counts.
//!
//! Tokens are built by hand (not lexed) so a million-token stream costs a
//! `Vec` fill rather than a regex scan.

// The helper returns the library's own `GrammarParseError` unboxed.
#![allow(clippy::result_large_err)]

use grammar_tools::parser_grammar::parse_parser_grammar;
use lexer::token::{Token, TokenType};
use parser::grammar_parser::{
    collect_tokens, find_nodes, walk_ast, ASTNodeOrToken, ASTVisitor, GrammarASTNode,
    GrammarParseError, GrammarParser,
};

/// The default stack of a spawned thread, spelled out.
const DEFAULT_STACK: usize = 2 * 1024 * 1024;

/// Run `f` on a fresh thread with exactly the default 2 MiB stack.
fn on_default_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(DEFAULT_STACK)
        .spawn(f)
        .unwrap()
        .join()
        .expect("thread panicked")
}

fn tok(name: &str, value: &str, i: usize) -> Token {
    Token {
        type_: TokenType::Name,
        value: value.to_string(),
        line: 1,
        column: i + 1,
        type_name: Some(name.to_string()),
        flags: None,
        cv: None,
    }
}

fn eof(i: usize) -> Token {
    Token {
        type_: TokenType::Eof,
        value: String::new(),
        line: 1,
        column: i + 1,
        type_name: Some("EOF".to_string()),
        flags: None,
        cv: None,
    }
}

/// `names` is a list of token type names; an EOF is appended.
fn stream(names: &[&str]) -> Vec<Token> {
    let mut v: Vec<Token> = names.iter().enumerate().map(|(i, n)| tok(n, n, i)).collect();
    v.push(eof(v.len()));
    v
}

/// `a, a, a, ...` as `n` A tokens separated by COMMA, plus EOF.
fn comma_chain(n: usize) -> Vec<Token> {
    let mut v = Vec::with_capacity(2 * n);
    for i in 0..n {
        if i > 0 {
            v.push(tok("COMMA", ",", v.len()));
        }
        v.push(tok("A", "a", v.len()));
    }
    v.push(eof(v.len()));
    v
}

fn run(grammar: &str, tokens: Vec<Token>, cap: Option<usize>) -> Result<GrammarASTNode, GrammarParseError> {
    let g = parse_parser_grammar(grammar).unwrap();
    let mut p = GrammarParser::new(tokens, g);
    if let Some(c) = cap {
        p = p.with_max_depth(c);
    }
    p.parse()
}

/// A tree `depth` levels deep: `n -> n -> ... -> leaf`, built bottom-up in a
/// loop so building it needs no recursion.
fn deep_tree(depth: usize) -> GrammarASTNode {
    let mut node = GrammarASTNode {
        rule_name: "leaf".into(),
        children: vec![ASTNodeOrToken::Token(tok("A", "a", 0))],
        start_line: Some(1),
        start_column: Some(1),
        end_line: Some(1),
        end_column: Some(1),
    };
    for _ in 0..depth {
        node = GrammarASTNode {
            rule_name: "n".into(),
            children: vec![ASTNodeOrToken::Node(node)],
            start_line: Some(1),
            start_column: Some(1),
            end_line: Some(1),
            end_column: Some(1),
        };
    }
    node
}

const CHAIN: &str = "list = A { COMMA A } ;";
const RIGHT: &str = "list = A [ COMMA list ] ;";

// ---------------------------------------------------------------------------
// Flat repetition chains
// ---------------------------------------------------------------------------

#[test]
fn flat_chain_of_1e5_builds_flat_and_drops_debugs_walks() {
    on_default_stack(|| {
        let n = 100_000;
        let ast = run(CHAIN, comma_chain(n), Some(128)).expect("flat chain parses");
        // A `{ }` repetition is flat: one node with 2n-1 children.
        assert_eq!(ast.children.len(), 2 * n - 1);
        assert_eq!(collect_tokens(&ast, Some("A")).len(), n);
        assert_eq!(find_nodes(&ast, "list").len(), 1);
        let dbg = format!("{ast:?}");
        assert!(dbg.len() > n);
        let copy = ast.clone();
        assert_eq!(copy, ast);
        drop(copy);
        drop(ast);
    });
}

#[test]
fn flat_chain_of_1e5_with_the_unbounded_default_cap() {
    // The default stays unbounded; a flat chain does not recurse, so it
    // must still parse on the default stack.
    on_default_stack(|| {
        let ast = run(CHAIN, comma_chain(100_000), None).expect("flat chain parses");
        assert_eq!(ast.children.len(), 199_999);
    });
}

#[test]
fn and_chain_of_1e5_builds() {
    on_default_stack(|| {
        let mut v = Vec::new();
        for i in 0..100_000 {
            if i > 0 {
                v.push(tok("AND", "and", v.len()));
            }
            v.push(tok("B", "b", v.len()));
        }
        v.push(eof(v.len()));
        let ast = run("cond = B { AND B } ;", v, Some(128)).unwrap();
        assert_eq!(collect_tokens(&ast, Some("AND")).len(), 99_999);
    });
}

#[test]
fn right_leaning_grammar_of_1e5_is_refused_with_the_cap_not_overflowed() {
    on_default_stack(|| {
        let err = run(RIGHT, comma_chain(100_000), Some(128)).unwrap_err();
        assert!(err.is_depth_exceeded());
    });
}

#[test]
fn deep_hand_built_tree_drop_clone_eq_debug_walk() {
    on_default_stack(|| {
        let tree = deep_tree(100_000);
        // Iterative helpers.
        assert_eq!(find_nodes(&tree, "leaf").len(), 1);
        assert_eq!(collect_tokens(&tree, None).len(), 1);
        let copy = tree.clone();
        // PartialEq on two 1e5-deep trees.
        assert_eq!(copy, tree);
        // Debug on a 1e5-deep tree must terminate (it truncates past a
        // fixed depth).
        let dbg = format!("{tree:?}");
        assert!(dbg.starts_with("GrammarASTNode"));
        // walk_ast over the whole tree.
        struct Count(usize);
        impl ASTVisitor for Count {
            fn enter(&mut self, _n: &GrammarASTNode, _p: Option<&GrammarASTNode>) -> Option<GrammarASTNode> {
                self.0 += 1;
                None
            }
        }
        let mut c = Count(0);
        let out = walk_ast(&tree, &mut c);
        assert_eq!(c.0, 100_001);
        assert_eq!(out, tree);
        drop(out);
        drop(copy);
        drop(tree);
    });
}

#[test]
fn debug_matches_the_derived_format_and_truncates_only_when_very_deep() {
    let t = tok("A", "a", 0);
    let leaf = GrammarASTNode {
        rule_name: "leaf".into(),
        children: vec![ASTNodeOrToken::Token(t.clone())],
        start_line: Some(1),
        start_column: Some(1),
        end_line: None,
        end_column: None,
    };
    let want = format!(
        "GrammarASTNode {{ rule_name: \"leaf\", children: [Token({t:?})], start_line: Some(1), \
         start_column: Some(1), end_line: None, end_column: None }}"
    );
    assert_eq!(format!("{leaf:?}"), want);
    let child = ASTNodeOrToken::Node(leaf.clone());
    assert_eq!(format!("{child:?}"), format!("Node({want})"));
    assert!(format!("{leaf:#?}").contains("children: [\n"));

    // A tree within the cap prints in full; one far past it is cut off with
    // a marker instead of overflowing, in both the plain and pretty forms.
    on_default_stack(|| {
        let shallow = deep_tree(100);
        assert!(!format!("{shallow:?}").contains("{ .. }"));
        let deep = deep_tree(100_000);
        assert!(format!("{deep:?}").contains("GrammarASTNode { .. }"));
        assert!(format!("{deep:#?}").contains("GrammarASTNode { .. }"));
    });
}

#[test]
fn deep_tree_equality_detects_a_difference_at_the_bottom() {
    on_default_stack(|| {
        let a = deep_tree(100_000);
        let mut b = a.clone();
        assert_eq!(a, b);
        // Walk to the bottom and change the leaf's rule name.
        let mut cur = &mut b;
        while let Some(ASTNodeOrToken::Node(next)) = cur.children.first_mut() {
            cur = next;
        }
        cur.rule_name = "other".into();
        assert_ne!(a, b);
    });
}

#[test]
fn walk_ast_replacement_and_leave_see_the_right_parent() {
    // Rename every "n" node on the way out and check each `leave` sees its
    // parent: on a tree deep enough that recursion would overflow.
    struct Rename {
        leaves: usize,
        parentless: usize,
    }
    impl ASTVisitor for Rename {
        fn leave(&mut self, node: &GrammarASTNode, parent: Option<&GrammarASTNode>) -> Option<GrammarASTNode> {
            match parent {
                None => self.parentless += 1,
                Some(p) => assert_eq!(p.children.len(), 1),
            }
            if node.rule_name == "leaf" {
                self.leaves += 1;
            }
            let mut copy = node.clone();
            if copy.rule_name == "n" {
                copy.rule_name = "m".into();
            }
            Some(copy)
        }
    }
    // The leave callback clones the (walked) node it is given, which is
    // O(subtree): keep this tree modest so the test stays linear-ish.
    let tree = deep_tree(2_000);
    let mut v = Rename { leaves: 0, parentless: 0 };
    let out = walk_ast(&tree, &mut v);
    assert_eq!((v.leaves, v.parentless), (1, 1));
    assert_eq!(out.rule_name, "m");
    assert_eq!(tree.rule_name, "n", "the input is untouched");
}

// ---------------------------------------------------------------------------
// Packrat memo
// ---------------------------------------------------------------------------

#[test]
fn memo_ceiling_refuses_a_million_tokens_instead_of_growing() {
    // Explicit small ceiling on a 1e6-token input: refused, memo stays at
    // the ceiling, no allocation of the full table.
    let n = 1_000_000;
    let g = parse_parser_grammar("s = { item } ; item = A ;").unwrap();
    let mut toks: Vec<Token> = (0..n).map(|i| tok("A", "a", i)).collect();
    toks.push(eof(n));
    let mut p = GrammarParser::new(toks, g).with_max_memo_entries(10_000);
    let err = p.parse().unwrap_err();
    assert!(p.memo_limit_exceeded());
    assert!(err.message.starts_with(parser::grammar_parser::MEMO_LIMIT_MESSAGE));
    assert!(!err.is_depth_exceeded());
    // The check runs when a rule starts; rules already in progress still
    // record their result on the way out, so the table can pass the
    // ceiling by at most the (here tiny) number of in-progress rules.
    assert!(p.memo_entries() <= 10_000 + 8, "memo grew to {}", p.memo_entries());
}

#[test]
fn a_million_tokens_fit_the_default_memo_ceiling_with_linear_memo() {
    let n = 1_000_000;
    let g = parse_parser_grammar("s = { item } ; item = A ;").unwrap();
    let mut toks: Vec<Token> = (0..n).map(|i| tok("A", "a", i)).collect();
    toks.push(eof(n));
    let mut p = GrammarParser::new(toks, g).with_max_depth(128);
    let ast = p.parse().expect("1e6 tokens parse");
    assert_eq!(ast.children.len(), n);
    assert!(!p.memo_limit_exceeded());
    // Shape, not time: one `item` entry per token plus a constant.
    assert!(p.memo_entries() <= n + 8, "memo {} for {n} tokens", p.memo_entries());
    drop(ast);
}

/// `x0 = x1 X | x1 Y ; x1 = x2 X | x2 Y ; ... ; x24 = A ;`. Without the
/// memo, the first alternative of each level fails and the second re-parses
/// the whole level below it: 2^24 attempts. With it, each `(xk, 0)` is
/// computed once.
fn backtracking_grammar(levels: usize) -> String {
    let mut g = String::new();
    for k in 0..levels {
        g.push_str(&format!("x{k} = x{} X | x{} Y ;\n", k + 1, k + 1));
    }
    g.push_str(&format!("x{levels} = A ;\n"));
    g
}

#[test]
fn heavy_backtracking_is_linear_thanks_to_the_memo() {
    let levels = 24;
    let g = backtracking_grammar(levels);
    // Accepted by the second alternative at every level: A Y Y ... Y.
    let mut names = vec!["A"];
    names.extend(std::iter::repeat_n("Y", levels));
    let g1 = parse_parser_grammar(&g).unwrap();
    let mut p = GrammarParser::new(stream(&names), g1).with_max_depth(128);
    p.parse().expect("backtracking input parses");
    // Work count, not time: one memo entry per rule (the failed first
    // alternative and the successful second share it) at position 0, plus
    // the tail; 2^24 attempts would have been needed without memoization.
    assert!(p.memo_entries() <= 2 * (levels + 2), "memo {}", p.memo_entries());

    // Rejected: every alternative at every level fails.
    let g2 = parse_parser_grammar(&g).unwrap();
    let mut q = GrammarParser::new(stream(&["A", "Z"]), g2).with_max_depth(128);
    assert!(q.parse().is_err());
    assert!(q.memo_entries() <= 2 * (levels + 2), "memo {}", q.memo_entries());
}

#[test]
fn heavy_backtracking_memo_grows_linearly_with_input() {
    // Alternatives that each re-scan a shared prefix rule: with the memo
    // the prefix is parsed once per position. Compare n against 8n by
    // memo entries (a work count), never by time.
    let g = "s = pre B | pre C | pre D ; pre = { A } ;";
    let mut counts = Vec::new();
    for n in [20_000usize, 160_000] {
        let mut names = vec!["A"; n];
        names.push("D");
        let mut p = GrammarParser::new(stream(&names), parse_parser_grammar(g).unwrap()).with_max_depth(128);
        p.parse().expect("parses via the third alternative");
        counts.push(p.memo_entries());
    }
    assert!(counts[1] <= 8 * counts[0].max(8), "{counts:?}");
}

// ---------------------------------------------------------------------------
// Edge cases
// ---------------------------------------------------------------------------

#[test]
fn empty_token_stream_is_an_error_or_ok_never_a_panic() {
    // Needs an element: Err.
    assert!(run("s = A ;", Vec::new(), Some(64)).is_err());
    // Matches nothing: Ok.
    let ok = run("s = { A } ;", Vec::new(), Some(64)).expect("empty program");
    assert!(ok.children.is_empty());
    // Same through the unbounded default.
    assert!(run("s = A ;", Vec::new(), None).is_err());
    // A grammar with no rules and no tokens.
    assert!(GrammarParser::new(Vec::new(), parse_parser_grammar("").unwrap()).parse().is_err());
    // Tracing an empty stream must not index it either.
    let g = parse_parser_grammar("s = { A } ;").unwrap();
    assert!(GrammarParser::new_with_trace(Vec::new(), g, true).parse().is_ok());
}

#[test]
fn a_pre_parse_hook_that_empties_the_stream_is_handled() {
    let g = parse_parser_grammar("s = A ;").unwrap();
    let mut p = GrammarParser::new(stream(&["A"]), g);
    p.add_pre_parse(Box::new(|_| Vec::new()));
    assert!(p.parse().is_err());
}

#[test]
fn eof_only_stream() {
    assert!(run("s = A ;", stream(&[]), Some(64)).is_err());
    assert!(run("s = { A } ;", stream(&[]), Some(64)).is_ok());
    assert!(run("s = [ A ] ;", stream(&[]), None).is_ok());
}

#[test]
fn stream_without_eof_runs_off_the_end_cleanly() {
    // Position runs past the last token: every read clamps to the last
    // token, nothing indexes out of range.
    let no_eof = |names: &[&str]| -> Vec<Token> {
        names.iter().enumerate().map(|(i, n)| tok(n, n, i)).collect()
    };
    assert!(run("s = A COMMA A ;", no_eof(&["A", "COMMA"]), Some(64)).is_err());
    assert!(run("s = A COMMA A ;", no_eof(&["A", "COMMA", "A"]), Some(64)).is_ok());
    assert!(run("s = { A COMMA } ;", no_eof(&["A", "COMMA", "A", "COMMA"]), None).is_ok());
    assert!(run("s = A { COMMA A } ;", no_eof(&["A", "COMMA"]), None).is_err());
}

#[test]
fn left_recursive_grammars_terminate() {
    // Direct, indirect and mutual left recursion: an Err or an Ok, but the
    // engine's in-progress guard must cut the cycle rather than recurse.
    let direct = "e = e PLUS A | A ;";
    let indirect = "e = f PLUS A | A ; f = e ;";
    let mutual = "e = f A | A ; f = e B | B ;";
    for g in [direct, indirect, mutual] {
        for cap in [None, Some(64)] {
            let t = stream(&["A", "PLUS", "A", "PLUS", "A"]);
            let _ = run(g, t, cap);
            let _ = run(g, stream(&["A"]), cap);
            let _ = run(g, stream(&[]), cap);
        }
    }
    // Documented behaviour for the direct case: the left-recursive
    // alternative is refused, so only the base case `A` is reachable and
    // the trailing `PLUS A ...` is reported as unexpected.
    let err = run(direct, stream(&["A", "PLUS", "A"]), None).unwrap_err();
    assert!(!err.is_depth_exceeded());
    assert!(run(direct, stream(&["A"]), None).is_ok());
}

#[test]
fn repetition_of_a_body_that_can_match_empty_terminates() {
    let n = 100_000;
    let a_tokens = |n: usize| -> Vec<Token> {
        let mut v: Vec<Token> = (0..n).map(|i| tok("A", "a", i)).collect();
        v.push(eof(n));
        v
    };
    for g in [
        "s = { [ A ] } ;",
        "s = { e } ; e = [ A ] ;",
        "s = { e }+ ; e = { A } ;",
        "s = { e // COMMA } ; e = [ A ] ;",
        "s = { { [ A ] } } ;",
    ] {
        let r = run(g, a_tokens(n), Some(128));
        // Each is Ok or Err; reaching this line proves termination.
        let _ = r;
        let _ = run(g, stream(&[]), Some(128));
    }
    let ok = run("s = { [ A ] } ;", a_tokens(10), Some(64)).unwrap();
    assert_eq!(collect_tokens(&ok, Some("A")).len(), 10);
}
