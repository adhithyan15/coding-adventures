//! CSS Syntax Level 3 error recovery: one construct the grammar refuses is
//! dropped alone, never the stylesheet (issue #23270).
//!
//! The grammar stays the judge of what is valid. This module only answers
//! *where each construct begins and ends*, which in CSS is decided by
//! punctuation alone, however broken the text between is:
//!
//! ```text
//!   a { x: 1 ; y: ??? ; z: 3 }   % b { … }      @media ( < ) { … }   c { d: e }
//!   │   └──┬─┘ └──┬──┘ └─┬─┘ │   └───┬───┘      └────────┬───────┘   └───┬───┘
//!   │    kept  dropped  kept │    dropped             dropped            kept
//!   └───────── kept ─────────┘
//! ```
//!
//! So the walk is in two steps:
//!
//! 1. [`pair_brackets`] matches every `{` `[` `(` `name(` with its closer in
//!    one pass. A closer that matches nothing is an ordinary token, and an
//!    opener nothing closes runs to the end of input.
//! 2. [`Recovery::walk`] cuts the tokens into rules and declarations, hands
//!    each selector list, at-rule prelude and declaration to the grammar, and
//!    rebuilds the tree the strict parser would build from what it accepts.
//!
//! Every token is looked at a constant number of times, and the walk keeps the
//! open blocks on its own stack, so neither time nor native stack grows badly
//! with what a page writes.

use grammar_tools::parser_grammar::{GrammarElement, ParserGrammar};
use lexer::token::{Token, TokenType};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode, GrammarParser};

use crate::{split_descendant_compounds, MAX_RULE_DEPTH};

/// What kind of construct was dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DroppedKind {
    /// An at-rule, with its block.
    AtRule,
    /// A selector list and its block.
    QualifiedRule,
    /// One declaration, or whatever stood where one was expected.
    Declaration,
}

/// One dropped construct: where it began, never what it said (CWE-209).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dropped {
    pub kind: DroppedKind,
    pub line: usize,
    pub column: usize,
    /// It nests deeper than the parser supports.
    pub too_deep: bool,
}

/// What [`parse_css_recovering`](crate::parse_css_recovering) kept and dropped.
#[derive(Debug, Clone, PartialEq)]
pub struct RecoveredStylesheet {
    /// The `stylesheet` node, holding only what the grammar accepts.
    pub stylesheet: GrammarASTNode,
    /// In the order the walk refused them. Each costs at least one token, so
    /// the token limit bounds the list.
    pub dropped: Vec<Dropped>,
}

// ---------------------------------------------------------------------------
// Step 1: pair the brackets
// ---------------------------------------------------------------------------

/// The token type that closes `token`, if it opens a component value.
fn closer_of(token: &Token) -> Option<TokenType> {
    match token.type_ {
        TokenType::LBrace => Some(TokenType::RBrace),
        TokenType::LBracket => Some(TokenType::RBracket),
        TokenType::LParen => Some(TokenType::RParen),
        _ => (token.type_name.as_deref() == Some("FUNCTION")).then_some(TokenType::RParen),
    }
}

/// For each opener, the index of its closer, or `tokens.len()` if it has none.
/// Other positions hold `tokens.len()` too and are never asked about.
fn pair_brackets(tokens: &[Token]) -> Vec<usize> {
    let mut partner = vec![tokens.len(); tokens.len()];
    let mut open: Vec<(usize, TokenType)> = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if let Some(closer) = closer_of(token) {
            open.push((index, closer));
        } else if open
            .last()
            .is_some_and(|&(_, closer)| closer == token.type_)
        {
            open.pop()
                .and_then(|(at, _)| partner.get_mut(at))
                .into_iter()
                .for_each(|slot| *slot = index);
        }
    }
    partner
}

// ---------------------------------------------------------------------------
// Step 2: walk the constructs
// ---------------------------------------------------------------------------

/// A node over `children`, spanning them as the grammar parser's nodes do.
fn node(rule_name: &str, children: Vec<ASTNodeOrToken>) -> GrammarASTNode {
    let start = children.iter().find_map(|child| match child {
        ASTNodeOrToken::Token(token) => Some((token.line, token.column)),
        ASTNodeOrToken::Node(node) => node.start_line.zip(node.start_column),
    });
    let end = children.iter().rev().find_map(|child| match child {
        ASTNodeOrToken::Token(token) => Some((token.line, token.column)),
        ASTNodeOrToken::Node(node) => node.end_line.zip(node.end_column),
    });
    GrammarASTNode {
        rule_name: rule_name.to_string(),
        children,
        start_line: start.map(|(line, _)| line),
        start_column: start.map(|(_, column)| column),
        end_line: end.map(|(line, _)| line),
        end_column: end.map(|(_, column)| column),
    }
}

fn wrap(rule_name: &str, child: GrammarASTNode) -> ASTNodeOrToken {
    ASTNodeOrToken::Node(node(rule_name, vec![ASTNodeOrToken::Node(child)]))
}

/// The names of the rules `element` refers to.
fn references<'a>(element: &'a GrammarElement, out: &mut Vec<&'a str>) {
    use GrammarElement as E;
    match element {
        E::RuleReference { name } => out.push(name),
        E::Sequence { elements: many } | E::Alternation { choices: many } => {
            many.iter().for_each(|one| references(one, out));
        }
        E::Repetition { element }
        | E::Optional { element }
        | E::Group { element }
        | E::PositiveLookahead { element }
        | E::NegativeLookahead { element }
        | E::OneOrMore { element } => references(element, out),
        E::SeparatedRepetition {
            element, separator, ..
        } => {
            references(element, out);
            references(separator, out);
        }
        E::TokenReference { .. }
        | E::Literal { .. }
        | E::AdjacencyPredicate { .. }
        | E::AutoInsert { .. } => {}
    }
}

/// The part of `grammar` that `entry` can reach, `entry` first: the grammar
/// of one construct. A parser is built per construct, so it is kept small.
fn rooted(grammar: &ParserGrammar, entry: &str) -> ParserGrammar {
    let mut names = vec![entry];
    let mut next = 0;
    let mut rules = Vec::new();
    while let Some(&name) = names.get(next) {
        next = next.saturating_add(1);
        if let Some(rule) = grammar.rules.iter().find(|rule| rule.name == name) {
            rules.push(rule.clone());
            let mut found = Vec::new();
            references(&rule.body, &mut found);
            for reference in found {
                if !names.contains(&reference) {
                    names.push(reference);
                }
            }
        }
    }
    ParserGrammar {
        rules,
        version: grammar.version,
    }
}

/// A rule whose block is being walked.
struct Open {
    /// The `{`.
    brace: usize,
    /// The selector list or the at-rule prelude.
    head: GrammarASTNode,
    /// The at-keyword, for an at-rule.
    keyword: Option<usize>,
}

/// One block, or the stylesheet itself.
struct Frame {
    /// The index of the closing `}`, or the number of tokens.
    end: usize,
    /// How many grammar rules deep this block's `block_contents` is. The
    /// strict parser's depth at the same place, so the limit means the same.
    depth: usize,
    items: Vec<ASTNodeOrToken>,
    /// `None` for the stylesheet.
    open: Option<Open>,
}

struct Recovery<'a> {
    /// Every token but EOF.
    tokens: &'a [Token],
    eof: &'a Token,
    partner: Vec<usize>,
    selectors: ParserGrammar,
    prelude: ParserGrammar,
    declaration: ParserGrammar,
    frames: Vec<Frame>,
    /// The next token to look at.
    at: usize,
    dropped: Vec<Dropped>,
}

impl<'a> Recovery<'a> {
    fn type_at(&self, index: usize) -> Option<TokenType> {
        self.tokens.get(index).map(|token| token.type_)
    }

    fn name_at(&self, index: usize) -> Option<&str> {
        self.tokens.get(index)?.type_name.as_deref()
    }

    /// The position after the component value that starts at `index`.
    fn after(&self, index: usize) -> usize {
        let last = match self.tokens.get(index).and_then(closer_of) {
            Some(_) => self.partner.get(index).copied().unwrap_or(index),
            None => index,
        };
        last.saturating_add(1).min(self.tokens.len())
    }

    /// The first position from `index` to `end`, at this nesting level, whose
    /// token `stop` picks; `end` if there is none.
    fn find(&self, mut index: usize, end: usize, stop: impl Fn(TokenType) -> bool) -> usize {
        while index < end && !self.type_at(index).is_some_and(&stop) {
            index = self.after(index);
        }
        index.min(end)
    }

    fn drop_from(&mut self, start: usize, kind: DroppedKind, too_deep: bool) {
        let dropped = self.tokens.get(start).map(|token| Dropped {
            kind,
            line: token.line,
            column: token.column,
            too_deep,
        });
        self.dropped.extend(dropped);
    }

    /// A token the source did not write, placed at the last one it did.
    fn synthetic(&self, type_: TokenType, value: &str, end: usize) -> Token {
        let near = end
            .checked_sub(1)
            .and_then(|last| self.tokens.get(last))
            .unwrap_or(self.eof);
        Token {
            cv: None,
            type_,
            value: value.to_string(),
            line: near.line,
            column: near.column,
            type_name: None,
            flags: None,
        }
    }

    /// The tokens `start..end`, with a closer for each opener the end of input
    /// left open (CSS Syntax: end of input closes everything).
    fn piece(&self, start: usize, end: usize) -> Vec<Token> {
        let written = self.tokens.get(start..end).unwrap_or_default();
        let mut piece = written.to_vec();
        if end < self.tokens.len() {
            return piece;
        }
        // Innermost last in the source, so closed first.
        for (index, token) in written.iter().enumerate().rev() {
            let unclosed =
                self.partner.get(start.saturating_add(index)) == Some(&self.tokens.len());
            match closer_of(token) {
                Some(TokenType::RBracket) if unclosed => {
                    piece.push(self.synthetic(TokenType::RBracket, "]", end));
                }
                Some(TokenType::RBrace) if unclosed => {
                    piece.push(self.synthetic(TokenType::RBrace, "}", end));
                }
                Some(_) if unclosed => piece.push(self.synthetic(TokenType::RParen, ")", end)),
                _ => {}
            }
        }
        piece
    }

    /// Ask the grammar whether `piece`, found `parents` rules deep, is what
    /// `grammar` starts with. `Err` says whether depth was the reason.
    fn judge(
        &self,
        grammar: &ParserGrammar,
        mut piece: Vec<Token>,
        parents: usize,
    ) -> Result<GrammarASTNode, bool> {
        piece.push(self.eof.clone());
        let mut parser = GrammarParser::new(piece, grammar.clone())
            .with_max_depth(MAX_RULE_DEPTH.saturating_sub(parents));
        parser.add_post_parse(Box::new(split_descendant_compounds));
        parser.parse().map_err(|error| error.depth_exceeded)
    }

    /// Start walking the block at `brace`, whose contents are `depth` deep.
    fn enter(&mut self, open: Open, depth: usize) {
        if depth > MAX_RULE_DEPTH {
            let (start, kind) = match open.keyword {
                Some(keyword) => (keyword, DroppedKind::AtRule),
                None => (open.brace, DroppedKind::QualifiedRule),
            };
            self.drop_from(start, kind, true);
            self.at = self.after(open.brace);
            return;
        }
        let end = self
            .partner
            .get(open.brace)
            .copied()
            .unwrap_or(self.tokens.len());
        self.at = open.brace.saturating_add(1);
        self.frames.push(Frame {
            end,
            depth,
            items: Vec::new(),
            open: Some(open),
        });
    }

    /// Put a finished rule into the block, or stylesheet, that holds it.
    fn keep(&mut self, rule: GrammarASTNode) {
        let Some(frame) = self.frames.last_mut() else {
            return;
        };
        let item = if frame.open.is_none() {
            wrap("rule", rule)
        } else if rule.rule_name == "at_rule" {
            wrap("block_item", rule)
        } else {
            wrap(
                "block_item",
                node("declaration_or_nested", vec![ASTNodeOrToken::Node(rule)]),
            )
        };
        frame.items.push(item);
    }

    /// The at-rule whose keyword is at `self.at`, in a block ending at `end`
    /// whose contents are `depth` deep (1 for the stylesheet itself).
    fn at_rule(&mut self, end: usize, depth: usize) {
        let keyword = self.at;
        let stop = self.find(keyword.saturating_add(1), end, |type_| {
            matches!(type_, TokenType::Semicolon | TokenType::LBrace)
        });
        // Two rules lie between the block and `at_rule`: `rule` at the top,
        // `block_item` then `at_rule` itself further down.
        let at_rule_depth = depth.saturating_add(2);
        let has_block = stop < end && self.type_at(stop) == Some(TokenType::LBrace);
        let piece = self.piece(keyword.saturating_add(1), stop);
        let prelude = match self.judge(&self.prelude, piece, at_rule_depth) {
            Ok(prelude) => prelude,
            Err(too_deep) => {
                self.drop_from(keyword, DroppedKind::AtRule, too_deep);
                self.at = if stop < end { self.after(stop) } else { end };
                return;
            }
        };
        if has_block {
            let open = Open {
                brace: stop,
                head: prelude,
                keyword: Some(keyword),
            };
            // at_rule, block, block_contents.
            self.enter(open, at_rule_depth.saturating_add(2));
            return;
        }
        let semicolon = match self.tokens.get(stop) {
            Some(token) if stop < end => token.clone(),
            _ => self.synthetic(TokenType::Semicolon, ";", stop),
        };
        self.at = if stop < end {
            stop.saturating_add(1)
        } else {
            end
        };
        let rule = self.tokens.get(keyword).map(|token| {
            let children = vec![
                ASTNodeOrToken::Token(token.clone()),
                ASTNodeOrToken::Node(prelude),
                ASTNodeOrToken::Token(semicolon),
            ];
            node("at_rule", children)
        });
        rule.into_iter().for_each(|rule| self.keep(rule));
    }

    /// The qualified rule whose selector list runs from `self.at` to the `{`
    /// at `brace`; `qualified_rule` is `rule_depth` rules deep.
    fn qualified_rule(&mut self, brace: usize, rule_depth: usize) {
        let start = self.at;
        let piece = self.piece(start, brace);
        match self.judge(&self.selectors, piece, rule_depth) {
            // block, then block_contents.
            Ok(head) => self.enter(
                Open {
                    brace,
                    head,
                    keyword: None,
                },
                rule_depth.saturating_add(2),
            ),
            Err(too_deep) => {
                self.drop_from(start, DroppedKind::QualifiedRule, too_deep);
                self.at = self.after(brace);
            }
        }
    }

    /// The next rule of the stylesheet.
    fn top_level(&mut self) {
        let end = self.tokens.len();
        match self.name_at(self.at) {
            Some("CDO" | "CDC") => self.at = self.at.saturating_add(1),
            Some("AT_KEYWORD") => self.at_rule(end, 1),
            _ => {
                let brace = self.find(self.at, end, |type_| type_ == TokenType::LBrace);
                if brace < end {
                    // stylesheet, rule, qualified_rule.
                    self.qualified_rule(brace, 3);
                } else {
                    self.drop_from(self.at, DroppedKind::QualifiedRule, false);
                    self.at = end;
                }
            }
        }
    }

    /// The next item of the block ending at `end`.
    fn block_item(&mut self, end: usize, depth: usize) {
        let start = self.at;
        if self.type_at(start) == Some(TokenType::Semicolon) {
            let empty = self.tokens.get(start).map(|token| {
                let held = vec![ASTNodeOrToken::Token(token.clone())];
                ASTNodeOrToken::Node(node("block_item", held))
            });
            empty.into_iter().for_each(|item| self.push_item(item));
            self.at = start.saturating_add(1);
            return;
        }
        if self.name_at(start) == Some("AT_KEYWORD") {
            self.at_rule(end, depth);
            return;
        }
        // `name:` starts a declaration unless a block follows, except that a
        // custom property's value may hold blocks.
        let custom = self.name_at(start) == Some("CUSTOM_PROPERTY")
            && self.type_at(start.saturating_add(1)) == Some(TokenType::Colon);
        let stop = self.find(start, end, |type_| {
            type_ == TokenType::Semicolon || (type_ == TokenType::LBrace && !custom)
        });
        if stop < end && self.type_at(stop) == Some(TokenType::LBrace) {
            // block_item, declaration_or_nested, qualified_rule.
            self.qualified_rule(stop, depth.saturating_add(3));
            return;
        }
        let semicolon = stop < end;
        let mut piece = self.piece(
            start,
            if semicolon {
                stop.saturating_add(1)
            } else {
                stop
            },
        );
        if !semicolon {
            piece.push(self.synthetic(TokenType::Semicolon, ";", stop));
        }
        self.at = if semicolon {
            stop.saturating_add(1)
        } else {
            stop
        };
        // block_item, declaration_or_nested.
        match self.judge(&self.declaration, piece, depth.saturating_add(2)) {
            Ok(mut declaration) => {
                if !semicolon {
                    declaration.children.pop();
                }
                let held = node(
                    "declaration_or_nested",
                    vec![ASTNodeOrToken::Node(declaration)],
                );
                self.push_item(wrap("block_item", held));
            }
            Err(too_deep) => self.drop_from(start, DroppedKind::Declaration, too_deep),
        }
    }

    fn push_item(&mut self, item: ASTNodeOrToken) {
        self.frames
            .last_mut()
            .into_iter()
            .zip(std::iter::once(item))
            .for_each(|(frame, item)| frame.items.push(item));
    }

    /// Close the innermost block and keep the rule it belongs to.
    fn leave(&mut self, frame: Frame) -> Option<GrammarASTNode> {
        let Some(open) = frame.open else {
            return Some(node("stylesheet", frame.items));
        };
        let brace = self.tokens.get(open.brace)?.clone();
        let close = match self.tokens.get(frame.end) {
            Some(token) => token.clone(),
            None => self.synthetic(TokenType::RBrace, "}", self.tokens.len()),
        };
        self.at = frame.end.saturating_add(1).min(self.tokens.len());
        let block = node(
            "block",
            vec![
                ASTNodeOrToken::Token(brace),
                ASTNodeOrToken::Node(node("block_contents", frame.items)),
                ASTNodeOrToken::Token(close),
            ],
        );
        let rule = match open.keyword {
            Some(keyword) => node(
                "at_rule",
                vec![
                    ASTNodeOrToken::Token(self.tokens.get(keyword)?.clone()),
                    ASTNodeOrToken::Node(open.head),
                    ASTNodeOrToken::Node(block),
                ],
            ),
            None => node(
                "qualified_rule",
                vec![ASTNodeOrToken::Node(open.head), ASTNodeOrToken::Node(block)],
            ),
        };
        self.keep(rule);
        None
    }

    fn walk(mut self) -> RecoveredStylesheet {
        let mut stylesheet = node("stylesheet", Vec::new());
        while let Some(frame) = self.frames.last() {
            let (end, depth, top) = (frame.end, frame.depth, frame.open.is_none());
            if self.at >= end {
                if let Some(frame) = self.frames.pop() {
                    if let Some(root) = self.leave(frame) {
                        stylesheet = root;
                    }
                }
            } else if top {
                self.top_level();
            } else {
                self.block_item(end, depth);
            }
        }
        RecoveredStylesheet {
            stylesheet,
            dropped: self.dropped,
        }
    }
}

/// Recover a stylesheet from `tokens`, which end with EOF.
pub(crate) fn recover(tokens: &[Token], grammar: &ParserGrammar) -> RecoveredStylesheet {
    let Some((eof, tokens)) = tokens.split_last() else {
        return RecoveredStylesheet {
            stylesheet: node("stylesheet", Vec::new()),
            dropped: Vec::new(),
        };
    };
    Recovery {
        tokens,
        eof,
        partner: pair_brackets(tokens),
        selectors: rooted(grammar, "selector_list"),
        prelude: rooted(grammar, "at_prelude"),
        declaration: rooted(grammar, "declaration"),
        frames: vec![Frame {
            end: tokens.len(),
            depth: 1,
            items: Vec::new(),
            open: None,
        }],
        at: 0,
        dropped: Vec::new(),
    }
    .walk()
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division_remainder_used
)]
mod tests {
    use super::*;
    use crate::{try_create_css_parser, walk_recovering, CssParserOptions};

    /// The walk, without the strict parser's shortcut.
    fn walk(source: &str) -> RecoveredStylesheet {
        walk_recovering(source, &CssParserOptions::default()).unwrap()
    }

    fn strict(source: &str) -> Option<GrammarASTNode> {
        try_create_css_parser(source).ok()?.parse().ok()
    }

    /// SplitMix64-like steps: seeded and portable.
    struct Seeded(u64);

    impl Seeded {
        fn below(&mut self, bound: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            ((self.0 >> 33) as usize) % bound
        }

        fn pick(&mut self, parts: &[&'static str]) -> &'static str {
            parts[self.below(parts.len())]
        }
    }

    const SELECTORS: &[&str] = &[
        "a",
        ".b .c",
        "#d>e",
        "[f]",
        "[g=\"h\"] ~ i",
        ":hover",
        "::before",
        "& j",
        "k, l + m",
        ":not(.n)",
        "é",
        "o/* */.p",
        "*",
    ];
    const DECLARATIONS: &[&str] = &[
        "q:r",
        "s : 1px 2%",
        "--t:u v",
        "w:calc(1px + 2px)",
        "x:url(y)",
        "z:\"s\" !important",
        "a:b,c/d",
        "m:n(o(p))",
        "h:#fff",
    ];
    const AT: &[&str] = &[
        "@media screen",
        "@media (min-width:1px)",
        "@font-face",
        "@supports (a:b)",
        "@u v w",
    ];

    fn block(random: &mut Seeded, depth: usize, out: &mut String) {
        out.push('{');
        for _ in 0..random.below(4) {
            match random.below(if depth < 3 { 7 } else { 5 }) {
                0 => out.push(';'),
                1 => {
                    out.push_str("@x y");
                    out.push(';');
                }
                5 => {
                    out.push_str(random.pick(SELECTORS));
                    block(random, depth + 1, out);
                }
                6 => {
                    out.push_str(random.pick(AT));
                    block(random, depth + 1, out);
                }
                _ => {
                    out.push_str(random.pick(DECLARATIONS));
                    out.push(';');
                }
            }
            out.push_str(random.pick(&["", " ", "\n", "/* c */"]));
        }
        // The last declaration may omit its `;`.
        if random.below(3) == 0 {
            out.push_str(random.pick(DECLARATIONS));
        }
        out.push('}');
    }

    fn stylesheet(random: &mut Seeded) -> String {
        let mut out = String::from(random.pick(&["", "\u{feff}"]));
        for _ in 0..random.below(5) {
            match random.below(4) {
                0 => out.push_str("@import \"z\";"),
                1 => {
                    out.push_str(random.pick(AT));
                    block(random, 0, &mut out);
                }
                _ => {
                    out.push_str(random.pick(SELECTORS));
                    block(random, 0, &mut out);
                }
            }
            out.push_str(random.pick(&["", " ", "\n"]));
        }
        out
    }

    /// Positions included: the two trees are equal, node for node. Generated
    /// sheets, and the same sheets with a character cut or doubled wherever
    /// the strict parser still accepts them.
    #[test]
    fn the_walk_builds_the_tree_the_strict_parser_builds() {
        let mut random = Seeded(23_270);
        let mut accepted = 0;
        for _ in 0..400 {
            let source = stylesheet(&mut random);
            let mut characters: Vec<char> = source.chars().collect();
            if !characters.is_empty() {
                let at = random.below(characters.len());
                if random.below(2) == 0 {
                    characters.remove(at);
                } else {
                    characters.insert(at, characters[at]);
                }
            }
            for source in [source, characters.into_iter().collect()] {
                if let Some(tree) = strict(&source) {
                    let recovered = walk(&source);
                    assert_eq!(recovered.dropped, [], "{source:?}");
                    assert_eq!(recovered.stylesheet, tree, "{source:?}");
                    accepted += 1;
                }
            }
        }
        assert!(accepted > 500, "{accepted}");
    }

    #[test]
    fn the_walk_agrees_on_one_of_everything() {
        for source in [
            "",
            "a{}",
            "\u{feff}@media screen { a.é > #b[c~=\"d\"]::e, f:nth-child(2) h/**/.i /* j */ \
             { k: 1e3px 50% url(l) m(n, 1) !important; ;--o: 'p'; q:r{s:t} } } @u v;",
            "@media screen{@media print{a .b{c:d}}}@font-face{}",
            "a{& b{c:d} @media x{d:e}; f:g}",
        ] {
            let recovered = walk(source);
            assert_eq!(recovered.dropped, [], "{source:?}");
            assert_eq!(Some(recovered.stylesheet), strict(source), "{source:?}");
        }
    }

    /// The limit drops the construct at the depth where the strict parser
    /// first refuses, not the sheet.
    #[test]
    fn the_walk_and_the_strict_parser_stop_at_the_same_depth() {
        let shapes: [(&str, &str, &str); 4] = [
            // An empty prelude fits where its block's contents no longer do.
            ("@media{", "", "}"),
            ("@media screen{", "a{c:d}", "}"),
            (".a{", "c:d", "}"),
            ("@media screen{", "@x y;", "}"),
        ];
        for (open, middle, close) in shapes {
            let source = |levels: usize| {
                format!(
                    "{}{middle}{} z{{}}",
                    open.repeat(levels),
                    close.repeat(levels)
                )
            };
            let last = (1..200)
                .take_while(|&levels| strict(&source(levels)).is_some())
                .last()
                .unwrap();
            let kept = walk(&source(last));
            assert_eq!(kept.dropped, [], "{open:?} {last}");
            assert_eq!(Some(kept.stylesheet), strict(&source(last)));
            let over = walk(&source(last + 1));
            assert_eq!(over.dropped.len(), 1, "{open:?} {last}");
            assert!(over.dropped[0].too_deep, "{open:?}");
            // The rule after the deep one survives.
            assert_eq!(over.stylesheet.children.len(), 2, "{open:?}");
        }
    }

    #[test]
    fn an_empty_token_list_is_an_empty_stylesheet() {
        let grammar = crate::_grammar::parser_grammar();
        let empty = recover(&[], &grammar);
        assert!(empty.stylesheet.children.is_empty() && empty.dropped.is_empty());
    }
}
