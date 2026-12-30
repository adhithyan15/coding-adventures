//! The CPU grammar is separate from P0a's public syntax grammar. A class is a
//! finite choice of ONE scalar, even when its source contains several strings.
//! The shared parser recognizes that structure; this converter only validates
//! its owned CST and decodes values. All joins share the same budget ledger.
use crate::cpu::Options;
use crate::{_cpu_grammar as grammar, _cpu_tokens as tokens};
use crate::{
    decode, diagnostic, lexical_diagnostic, Category, Diagnostic, Literal, Phase, MAX_PIECES,
    MAX_SOURCE_BYTES,
};
use lexer::grammar_lexer::GrammarLexer;
use lexer::lexical::{LexicalLimits, LexicalPieceKind};
use lexer::token::{Token, TokenType};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode, GrammarParser};
use std::ops::Range;

pub(super) enum Atom {
    Literal(Literal),
    Set {
        ranges: Vec<(u32, u32)>,
        span: Range<usize>,
    },
}
impl Atom {
    pub(super) fn span(&self) -> Range<usize> {
        match self {
            Self::Literal(l) => l.span.clone(),
            Self::Set { span, .. } => span.clone(),
        }
    }
}

/// One monotonically increasing counter survives syntax conversion and IR
/// lowering. A unit prices each CST node/token, raw quoted byte, membership
/// insertion/normalization slot, emitted IR node and sequence edge.
pub(super) struct Work {
    used: usize,
    bound: usize,
}
impl Work {
    pub(super) fn charge(&mut self, count: usize, span: Range<usize>) -> Result<(), Diagnostic> {
        self.used = self
            .used
            .checked_add(count)
            .filter(|n| *n <= self.bound)
            .ok_or_else(|| limit(span))?;
        Ok(())
    }
}
fn limit(span: Range<usize>) -> Diagnostic {
    diagnostic(
        "SFX-POM-012",
        Category::AnalysisLimit,
        Phase::Lowering,
        span,
        "aggregate class or translation budget exceeded",
    )
}
fn core() -> Diagnostic {
    diagnostic(
        "SFX-POM-008",
        Category::CoreRefusal,
        Phase::Decoding,
        0..0,
        "shared CPU grammar returned inconsistent structure",
    )
}
fn refused(span: Range<usize>) -> Diagnostic {
    diagnostic(
        "SFX-POM-011",
        Category::UnsupportedSemantics,
        Phase::Decoding,
        span,
        "outside the positive ASCII set profile",
    )
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rule {
    Sound,
    #[cfg(test)]
    BadChild,
    #[cfg(test)]
    BadRange,
    #[cfg(test)]
    BadKind,
    #[cfg(test)]
    RefuseStorage,
    #[cfg(test)]
    RefuseRangeStorage,
    #[cfg(test)]
    OmitItemBudget,
    #[cfg(test)]
    OmitRangeBudget,
    #[cfg(test)]
    OmitWork,
    #[cfg(test)]
    WrongUnion,
    #[cfg(test)]
    ExcludeHigh,
    #[cfg(test)]
    NormalizeCr,
}

pub(super) fn parse(source: &str, options: &Options) -> Result<(Vec<Atom>, Work), Diagnostic> {
    parse_rule(source, options, Rule::Sound)
}
fn kind(token: &Token, name: &str) -> bool {
    token.type_name.as_deref() == Some(name)
        || matches!(
            (&token.type_, name),
            (TokenType::LBracket, "LBRACKET")
                | (TokenType::RBracket, "RBRACKET")
                | (TokenType::Minus, "MINUS")
        )
}
fn parse_rule(
    source: &str,
    options: &Options,
    _rule: Rule,
) -> Result<(Vec<Atom>, Work), Diagnostic> {
    let limits = &options.source;
    let bound = limits.max_source_bytes.min(MAX_SOURCE_BYTES);
    if source.len() > bound {
        let mut at = bound;
        while !source.is_char_boundary(at) {
            at -= 1;
        }
        return Err(diagnostic(
            "SFX-POM-001",
            Category::AnalysisLimit,
            Phase::Admission,
            at..at,
            "source byte limit exceeded",
        ));
    }
    let snapshot = GrammarLexer::tokenize_source_with_ranges(
        source,
        &tokens::token_grammar(),
        LexicalLimits {
            max_source_bytes: bound,
            max_pieces: limits.max_pieces.min(MAX_PIECES),
            max_retained_bytes: limits.max_descriptor_bytes.min(16 << 20),
            max_work: limits.max_coordinate_work.min(8 << 20),
        },
    )
    .map_err(|e| lexical_diagnostic(e, source.len()))?;
    let mut spans = vec![0..0; snapshot.tokens().len()];
    for piece in snapshot.pieces() {
        if let LexicalPieceKind::Token(i) | LexicalPieceKind::Eof(i) = piece.kind {
            *spans.get_mut(i).ok_or_else(core)? =
                piece.range.start.byte_offset..piece.range.end.byte_offset;
        }
    }
    let tokens = snapshot.into_tokens();
    #[allow(unused_mut)]
    let mut tree = GrammarParser::new(tokens.clone(), grammar::parser_grammar())
        .with_max_depth(limits.max_parser_depth.min(16))
        .parse()
        .map_err(|e| {
            let span = tokens
                .iter()
                .position(|t| *t == e.token)
                .and_then(|i| spans.get(i))
                .cloned()
                .unwrap_or(source.len()..source.len());
            if e.is_depth_exceeded() {
                diagnostic(
                    "SFX-POM-007",
                    Category::AnalysisLimit,
                    Phase::Parsing,
                    span,
                    "parser depth limit exceeded",
                )
            } else if e.token.type_ == TokenType::Eof || crate::unterminated(&e.token) {
                let span = if crate::unterminated(&e.token) {
                    crate::quote_span(span)
                } else {
                    span
                };
                diagnostic(
                    "SFX-POM-005",
                    Category::Syntax,
                    Phase::Parsing,
                    span,
                    "CPU atom sequence expected",
                )
            } else {
                diagnostic(
                    "SFX-POM-003",
                    Category::NotImplemented,
                    Phase::Parsing,
                    span,
                    "outside CPU syntax; upstream validity is not determined",
                )
            }
        })?;
    #[cfg(test)]
    if _rule == Rule::BadChild {
        if let Some(ASTNodeOrToken::Node(child)) = tree.children.first_mut() {
            child.children.clear();
        }
    }
    let work_bound = options.max_translation_work.min(4 << 20);
    #[cfg(test)]
    let work_bound = if _rule == Rule::OmitWork {
        usize::MAX
    } else {
        work_bound
    };
    let mut converter = Converter {
        source,
        tokens: &tokens,
        spans: &spans,
        at: 0,
        total: 0,
        items: 0,
        ranges: 0,
        options,
        work: Work {
            used: 0,
            bound: work_bound,
        },
        _rule,
    };
    converter.work.charge(1, 0..source.len())?;
    if tree.rule_name != "source" || tree.children.is_empty() {
        return Err(core());
    }
    let mut atoms = Vec::new();
    for child in &tree.children {
        let ASTNodeOrToken::Node(node) = child else {
            return Err(core());
        };
        converter.work.charge(1, 0..source.len())?;
        if node.rule_name != "atom" || node.children.len() != 1 {
            return Err(core());
        }
        let ASTNodeOrToken::Node(inner) = &node.children[0] else {
            return Err(core());
        };
        let atom = match inner.rule_name.as_str() {
            "literal" => Atom::Literal(converter.literal(inner)?),
            "ascii_set" => converter.set(inner)?,
            _ => return Err(core()),
        };
        let reserve = 1;
        #[cfg(test)]
        let reserve = if _rule == Rule::RefuseStorage {
            usize::MAX
        } else {
            reserve
        };
        atoms.try_reserve(reserve).map_err(|_| core())?;
        atoms.push(atom);
    }
    if converter.at + 1 != tokens.len() || tokens[converter.at].type_ != TokenType::Eof {
        return Err(core());
    }
    Ok((atoms, converter.work))
}

struct Converter<'a> {
    source: &'a str,
    tokens: &'a [Token],
    spans: &'a [Range<usize>],
    at: usize,
    total: usize,
    items: usize,
    ranges: usize,
    options: &'a Options,
    work: Work,
    _rule: Rule,
}
impl Converter<'_> {
    fn take(&mut self, child: &ASTNodeOrToken, name: &str) -> Result<Range<usize>, Diagnostic> {
        let ASTNodeOrToken::Token(token) = child else {
            return Err(core());
        };
        let span = self.spans.get(self.at).cloned().ok_or_else(core)?;
        #[cfg(test)]
        let span = if self._rule == Rule::BadRange {
            usize::MAX..usize::MAX
        } else {
            span
        };
        let valid = kind(token, name);
        #[cfg(test)]
        let valid = valid && self._rule != Rule::BadKind;
        if !valid
            || self.tokens.get(self.at) != Some(token)
            || self.source.get(span.clone()) != Some(token.value.as_str())
        {
            return Err(core());
        }
        self.work.charge(1, span.clone())?;
        self.at += 1;
        Ok(span)
    }
    fn literal(&mut self, node: &GrammarASTNode) -> Result<Literal, Diagnostic> {
        self.work.charge(1, 0..0)?;
        if node.rule_name != "literal" || node.children.len() != 1 {
            return Err(core());
        }
        let ASTNodeOrToken::Token(token) = &node.children[0] else {
            return Err(core());
        };
        let cooked = match token.type_name.as_deref() {
            Some("RAW_TEXT") => false,
            Some("COOKED_TEXT") => true,
            _ => return Err(core()),
        };
        let span = self.take(
            &node.children[0],
            if cooked { "COOKED_TEXT" } else { "RAW_TEXT" },
        )?;
        let raw = self.source.get(span.clone()).ok_or_else(core)?;
        self.work.charge(raw.len(), span.clone())?;
        let value = decode(
            raw,
            cooked,
            &mut self.total,
            self.options.source.max_literal_bytes.min(MAX_SOURCE_BYTES),
            &span,
            crate::Rule::Sound,
        )?;
        Ok(Literal { value, span })
    }
    fn set(&mut self, node: &GrammarASTNode) -> Result<Atom, Diagnostic> {
        self.work.charge(1, 0..0)?;
        if node.children.len() < 3 {
            return Err(core());
        }
        let start = self.take(&node.children[0], "LBRACKET")?.start;
        // Price fixed stack initialization before doing it; even many tiny
        // sibling classes consume the same call's finite work allowance.
        self.work.charge(128, start..start)?;
        let mut members = [false; 128];
        for child in &node.children[1..node.children.len() - 1] {
            self.work.charge(1, start..start)?;
            self.items = self
                .items
                .checked_add(1)
                .ok_or_else(|| limit(start..start))?;
            let fits = self.items <= self.options.max_class_items.min(MAX_PIECES);
            #[cfg(test)]
            let fits = fits || self._rule == Rule::OmitItemBudget;
            if !fits {
                return Err(limit(start..start));
            }
            let ASTNodeOrToken::Node(item) = child else {
                return Err(core());
            };
            if item.rule_name != "set_item" || !matches!(item.children.len(), 1 | 3) {
                return Err(core());
            }
            let ASTNodeOrToken::Node(first) = &item.children[0] else {
                return Err(core());
            };
            let first = self.literal(first)?;
            if first.value.is_empty() || !first.value.is_ascii() {
                return Err(refused(first.span));
            }
            if item.children.len() == 3 {
                self.take(&item.children[1], "MINUS")?;
                let ASTNodeOrToken::Node(last) = &item.children[2] else {
                    return Err(core());
                };
                let last = self.literal(last)?;
                if first.value.len() != 1
                    || last.value.len() != 1
                    || !last.value.is_ascii()
                    || first.value.as_bytes()[0] >= last.value.as_bytes()[0]
                {
                    return Err(refused(first.span.start..last.span.end));
                }
                let low = first.value.as_bytes()[0];
                let high = last.value.as_bytes()[0];
                self.work
                    .charge(usize::from(high - low) + 1, first.span.start..last.span.end)?;
                #[cfg(test)]
                let high = if self._rule == Rule::ExcludeHigh {
                    high - 1
                } else {
                    high
                };
                for byte in low..=high {
                    members[usize::from(byte)] = true;
                }
            } else {
                self.work.charge(first.value.len(), first.span.clone())?;
                for byte in first.value.bytes() {
                    members[usize::from(byte)] = true;
                }
            }
        }
        let end = self
            .take(node.children.last().ok_or_else(core)?, "RBRACKET")?
            .end;
        let span = start..end;
        // CR is specifically excluded by upstream's singleton-to-literal
        // helper. Class escaping therefore preserves it, unlike P0b literals.
        // Count the fixed normalization scan before materializing any ranges.
        self.work.charge(128, span.clone())?;
        #[cfg(test)]
        if self._rule == Rule::NormalizeCr && members[13] {
            members[13] = false;
            members[10] = true;
        }
        #[cfg(test)]
        if self._rule == Rule::WrongUnion {
            members[usize::from(b'!')] = true;
        }
        let mut ranges = Vec::new();
        let mut at = 0;
        while at < 128 {
            if !members[at] {
                at += 1;
                continue;
            }
            let low = at;
            while at + 1 < 128 && members[at + 1] {
                at += 1;
            }
            self.ranges = self
                .ranges
                .checked_add(1)
                .ok_or_else(|| limit(span.clone()))?;
            let fits = self.ranges <= self.options.max_class_ranges.min(MAX_PIECES);
            #[cfg(test)]
            let fits = fits || self._rule == Rule::OmitRangeBudget;
            if !fits {
                return Err(limit(span.clone()));
            }
            let reserve = 1;
            #[cfg(test)]
            let reserve = if self._rule == Rule::RefuseRangeStorage {
                usize::MAX
            } else {
                reserve
            };
            ranges.try_reserve(reserve).map_err(|_| core())?;
            ranges.push((low as u32, at as u32));
            at += 1;
        }
        if ranges.is_empty() {
            return Err(refused(span));
        }
        Ok(Atom::Set { ranges, span })
    }
}

#[cfg(test)]
mod tests;
