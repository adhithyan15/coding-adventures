//! Explicit finite choices: share budgets at joins, never expand their language.
//!
//! Three distinct ownership stages have distinct bounds: source/lexer/CST,
//! decoded semantic buffers, then candidate IR nodes/edges/data. A successful
//! translation is still only data; the checked VM independently admits it.
use crate::{_choice_grammar, _choice_tokens, Category, Diagnostic, Options, Phase, Scope};
use lexer::grammar_lexer::GrammarLexer;
use lexer::lexical::{LexicalLimits, LexicalPieceKind};
use lexer::token::{Token, TokenType};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode, GrammarParser};
use safex_vm::ir::{
    AmbiguityPolicy, CaseMode, MatchPolicy, Node, Policies, ScopePolicy, Span, IR_VERSION,
};
use safex_vm::{CheckedPattern, Extent, MatchError, NodeId, NodeKind, Pattern};
use std::mem::size_of;
use std::ops::Range;

pub const CHOICE_MATCH_PROFILE: &str = "pomsky-v0.12.0-p0d-fixed-width-choice-cpu";
const MAX_STORAGE: usize = 16 << 20;

#[derive(Clone, Copy, Debug)]
pub struct ChoiceLimits {
    pub max_group_depth: usize,
    pub max_arms_per_choice: usize,
    pub max_branch_arms: usize,
    pub max_semantic_nodes: usize,
    /// Logical node/child/string/range slots, not allocator overhead or RSS.
    pub max_semantic_storage_bytes: usize,
    /// Logical candidate node/edge/string/range slots, separately admitted.
    pub max_ir_storage_bytes: usize,
}
impl Default for ChoiceLimits {
    fn default() -> Self {
        Self {
            max_group_depth: 8,
            max_arms_per_choice: 16,
            max_branch_arms: 256,
            max_semantic_nodes: 4096,
            max_semantic_storage_bytes: 1 << 20,
            max_ir_storage_bytes: 1 << 20,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct ChoiceOptions {
    pub cpu: Options,
    pub limits: ChoiceLimits,
}
impl Default for ChoiceOptions {
    fn default() -> Self {
        let mut cpu = Options::default();
        cpu.source.max_parser_depth = 128;
        Self {
            cpu,
            limits: ChoiceLimits::default(),
        }
    }
}

/// These public structures are inert descriptions; compile accepts source,
/// never a caller assertion that an existing description has passed checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceExpression {
    pub kind: ChoiceExpressionKind,
    pub span: Range<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChoiceExpressionKind {
    Literal(String),
    AsciiSet(Vec<(u32, u32)>),
    Sequence(Vec<ChoiceExpression>),
    Choice(Vec<ChoiceExpression>),
    Group(Box<ChoiceExpression>),
}
#[derive(Clone, Debug)]
pub struct ChoiceSyntax {
    pub root: ChoiceExpression,
    pub byte_width: usize,
    pub profile: &'static str,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChoiceCompileError {
    Frontend(Diagnostic),
    Core(safex_vm::CompileError),
}
impl ChoiceCompileError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Frontend(d) => d.code,
            Self::Core(d) => d.id.as_str(),
        }
    }
    pub fn profile(&self) -> &'static str {
        CHOICE_MATCH_PROFILE
    }
    pub fn span(&self) -> Range<usize> {
        match self {
            Self::Frontend(d) => d.span.clone(),
            Self::Core(d) => d.span.map_or(0..0, |s| s.start..s.end),
        }
    }
}
impl std::fmt::Display for ChoiceCompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Frontend(d) => d.fmt(f),
            Self::Core(d) => d.fmt(f),
        }
    }
}
impl std::error::Error for ChoiceCompileError {}
#[derive(Debug)]
pub struct ChoicePattern {
    checked: CheckedPattern,
    translation: crate::Translation,
}
impl ChoicePattern {
    pub fn find(&self, text: &str) -> Result<Option<Range<usize>>, MatchError> {
        self.checked.find(text).map(|m| m.map(|m| m.span))
    }
    pub fn is_match(&self, text: &str) -> Result<bool, MatchError> {
        self.checked.is_match(text)
    }
    pub fn checked(&self) -> &CheckedPattern {
        &self.checked
    }
    pub fn translation(&self) -> &crate::Translation {
        &self.translation
    }
}

fn diag(
    code: &'static str,
    category: Category,
    phase: Phase,
    span: Range<usize>,
    message: &'static str,
) -> Diagnostic {
    let mut d = crate::diagnostic(code, category, phase, span, message);
    d.profile = CHOICE_MATCH_PROFILE;
    d
}
fn limit_at(phase: Phase, span: Range<usize>) -> Diagnostic {
    diag(
        "SFX-POM-015",
        Category::AnalysisLimit,
        phase,
        span,
        "aggregate choice budget exceeded",
    )
}
fn core() -> Diagnostic {
    core_at(Phase::Decoding)
}
fn core_at(phase: Phase) -> Diagnostic {
    diag(
        "SFX-POM-016",
        Category::CoreRefusal,
        phase,
        0..0,
        "choice stage returned inconsistent structure or refused storage",
    )
}
fn refused(span: Range<usize>) -> Diagnostic {
    diag(
        "SFX-POM-013",
        Category::UnsupportedSemantics,
        Phase::Decoding,
        span,
        "data is outside the nonempty CR-free choice profile",
    )
}
fn frontend(mut d: Diagnostic) -> ChoiceCompileError {
    d.profile = CHOICE_MATCH_PROFILE;
    ChoiceCompileError::Frontend(d)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Storage {
    Semantic,
    Range,
    Ir,
    Edge,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    Sound,
    #[cfg(test)]
    BadCst,
    #[cfg(test)]
    BadRange,
    #[cfg(test)]
    BadKind,
    #[cfg(test)]
    RefuseStorage(Storage),
    #[cfg(test)]
    IgnoreArms,
    #[cfg(test)]
    IgnoreWork,
    #[cfg(test)]
    IgnoreSemanticStorage,
    #[cfg(test)]
    IgnoreIrNodes,
    #[cfg(test)]
    WrongUnion,
    #[cfg(test)]
    DropArm,
    #[cfg(test)]
    WrongScope,
    #[cfg(test)]
    BadIrChild,
}
fn reserve<T>(
    values: &mut Vec<T>,
    count: usize,
    stage: Storage,
    _fault: Fault,
) -> Result<(), Diagnostic> {
    #[cfg(test)]
    let count = if _fault == Fault::RefuseStorage(stage) {
        usize::MAX
    } else {
        count
    };
    values.try_reserve_exact(count).map_err(|_| {
        core_at(match stage {
            Storage::Semantic | Storage::Range => Phase::Decoding,
            Storage::Ir | Storage::Edge => Phase::Lowering,
        })
    })
}
struct Ledger<'a> {
    phase: Phase,
    options: &'a ChoiceOptions,
    fault: Fault,
    work: usize,
    nodes: usize,
    storage: usize,
    decoded: usize,
    items: usize,
    ranges: usize,
    arms: usize,
}
impl<'a> Ledger<'a> {
    fn new(options: &'a ChoiceOptions, fault: Fault) -> Self {
        Self {
            options,
            fault,
            phase: Phase::Admission,
            work: 0,
            nodes: 0,
            storage: 0,
            decoded: 0,
            items: 0,
            ranges: 0,
            arms: 0,
        }
    }
    fn failure(&self, span: Range<usize>) -> Diagnostic {
        limit_at(self.phase, span)
    }
    fn charge(&mut self, n: usize, span: Range<usize>) -> Result<(), Diagnostic> {
        let cap = self.options.cpu.max_translation_work.min(4 << 20);
        #[cfg(test)]
        let cap = if self.fault == Fault::IgnoreWork {
            usize::MAX
        } else {
            cap
        };
        self.work = self
            .work
            .checked_add(n)
            .filter(|n| *n <= cap)
            .ok_or_else(|| self.failure(span))?;
        Ok(())
    }
    fn bytes(&mut self, n: usize, span: Range<usize>) -> Result<(), Diagnostic> {
        let cap = self
            .options
            .limits
            .max_semantic_storage_bytes
            .min(MAX_STORAGE);
        #[cfg(test)]
        let cap = if self.fault == Fault::IgnoreSemanticStorage {
            usize::MAX
        } else {
            cap
        };
        self.storage = self
            .storage
            .checked_add(n)
            .filter(|n| *n <= cap)
            .ok_or_else(|| self.failure(span))?;
        Ok(())
    }
    fn node(&mut self, span: Range<usize>) -> Result<(), Diagnostic> {
        self.charge(1, span.clone())?;
        self.nodes = self
            .nodes
            .checked_add(1)
            .filter(|n| {
                *n <= self
                    .options
                    .limits
                    .max_semantic_nodes
                    .min(crate::MAX_PIECES)
            })
            .ok_or_else(|| self.failure(span.clone()))?;
        self.bytes(size_of::<ChoiceExpression>(), span)
    }
    fn children(
        &mut self,
        count: usize,
        span: Range<usize>,
    ) -> Result<Vec<ChoiceExpression>, Diagnostic> {
        if count
            > self
                .options
                .limits
                .max_semantic_nodes
                .min(crate::MAX_PIECES)
                .saturating_sub(self.nodes)
        {
            return Err(self.failure(span));
        }
        self.bytes(
            count
                .checked_mul(size_of::<ChoiceExpression>())
                .ok_or_else(|| self.failure(span.clone()))?,
            span,
        )?;
        let mut values = Vec::new();
        reserve(&mut values, count, Storage::Semantic, self.fault)?;
        Ok(values)
    }
    fn push(
        &mut self,
        v: &mut Vec<ChoiceExpression>,
        expr: ChoiceExpression,
    ) -> Result<(), Diagnostic> {
        // The complete child vector was admitted/reserved once, before its
        // elements. Never turn a wide sequence into repeated exact reallocations.
        if v.len() == v.capacity() {
            return Err(core());
        }
        v.push(expr);
        Ok(())
    }
    fn arms(&mut self, n: usize, span: Range<usize>) -> Result<(), Diagnostic> {
        self.arms = self
            .arms
            .checked_add(n)
            .ok_or_else(|| self.failure(span.clone()))?;
        let fits = n <= self.options.limits.max_arms_per_choice.min(16)
            && self.arms <= self.options.limits.max_branch_arms.min(4096);
        #[cfg(test)]
        let fits = fits || self.fault == Fault::IgnoreArms;
        if fits {
            Ok(())
        } else {
            Err(self.failure(span))
        }
    }
}
fn kind(t: &Token, name: &str) -> bool {
    t.type_name.as_deref() == Some(name)
        || matches!(
            (&t.type_, name),
            (TokenType::LParen, "LPAREN")
                | (TokenType::RParen, "RPAREN")
                | (TokenType::LBracket, "LBRACKET")
                | (TokenType::RBracket, "RBRACKET")
                | (TokenType::Minus, "MINUS")
        )
}

/// Token guards bound malformed nesting/width before the shared recursive CST.
/// Quoted punctuation is one literal token and never mistaken for a separator.
fn guard(
    tokens: &[Token],
    spans: &[Range<usize>],
    ledger: &mut Ledger<'_>,
) -> Result<(), Diagnostic> {
    let mut stack = [1_usize; 16];
    let mut depth = 0;
    let mut total = 0_usize;
    for (i, t) in tokens.iter().enumerate() {
        let span = spans
            .get(i)
            .cloned()
            .ok_or_else(|| core_at(Phase::Admission))?;
        ledger.charge(1, span.clone())?;
        if kind(t, "LPAREN") {
            if depth >= ledger.options.limits.max_group_depth.min(16) {
                return Err(ledger.failure(span));
            }
            stack[depth] = 1;
            depth += 1;
        } else if kind(t, "RPAREN") {
            depth = depth.saturating_sub(1);
        } else if kind(t, "PIPE") && depth > 0 {
            let count = &mut stack[depth - 1];
            *count = count
                .checked_add(1)
                .ok_or_else(|| ledger.failure(span.clone()))?;
            total = total
                .checked_add(if *count == 2 { 2 } else { 1 })
                .ok_or_else(|| ledger.failure(span.clone()))?;
            let fits = *count <= ledger.options.limits.max_arms_per_choice.min(16)
                && total <= ledger.options.limits.max_branch_arms.min(4096);
            #[cfg(test)]
            let fits = fits || ledger.fault == Fault::IgnoreArms;
            if !fits {
                return Err(ledger.failure(span));
            }
        }
    }
    Ok(())
}

pub fn parse_choices(source: &str, options: &ChoiceOptions) -> Result<ChoiceSyntax, Diagnostic> {
    parse_rule(source, options, Fault::Sound).map(|(syntax, _)| syntax)
}
fn parse_rule<'a>(
    source: &str,
    options: &'a ChoiceOptions,
    fault: Fault,
) -> Result<(ChoiceSyntax, Ledger<'a>), Diagnostic> {
    let limits = &options.cpu.source;
    let bound = limits.max_source_bytes.min(crate::MAX_SOURCE_BYTES);
    if source.len() > bound {
        let mut at = bound;
        while !source.is_char_boundary(at) {
            at -= 1;
        }
        return Err(diag(
            "SFX-POM-001",
            Category::AnalysisLimit,
            Phase::Admission,
            at..at,
            "source byte limit exceeded",
        ));
    }
    let snapshot = GrammarLexer::tokenize_source_with_ranges(
        source,
        &_choice_tokens::token_grammar(),
        LexicalLimits {
            max_source_bytes: bound,
            max_pieces: limits.max_pieces.min(crate::MAX_PIECES),
            max_retained_bytes: limits.max_descriptor_bytes.min(16 << 20),
            max_work: limits.max_coordinate_work.min(8 << 20),
        },
    )
    .map_err(|e| {
        let mut d = crate::lexical_diagnostic(e, source.len());
        d.profile = CHOICE_MATCH_PROFILE;
        d
    })?;
    let mut spans = vec![0..0; snapshot.tokens().len()];
    for piece in snapshot.pieces() {
        if let LexicalPieceKind::Token(i) | LexicalPieceKind::Eof(i) = piece.kind {
            *spans.get_mut(i).ok_or_else(|| core_at(Phase::Lexing))? =
                piece.range.start.byte_offset..piece.range.end.byte_offset;
        }
    }
    let tokens = snapshot.into_tokens();
    let mut ledger = Ledger::new(options, fault);
    guard(&tokens, &spans, &mut ledger)?;
    #[allow(unused_mut)]
    let mut tree = GrammarParser::new(tokens.clone(), _choice_grammar::parser_grammar())
        .with_max_depth(limits.max_parser_depth.min(128))
        .parse()
        .map_err(|e| {
            let span = tokens
                .iter()
                .position(|t| *t == e.token)
                .and_then(|i| spans.get(i))
                .cloned()
                .unwrap_or(source.len()..source.len());
            if e.is_depth_exceeded() {
                diag(
                    "SFX-POM-007",
                    Category::AnalysisLimit,
                    Phase::Parsing,
                    span,
                    "parser depth limit exceeded",
                )
            } else if crate::unterminated(&e.token) {
                diag(
                    "SFX-POM-005",
                    Category::Syntax,
                    Phase::Parsing,
                    crate::quote_span(span),
                    "unterminated quoted text",
                )
            } else {
                diag(
                    "SFX-POM-003",
                    Category::NotImplemented,
                    Phase::Parsing,
                    span,
                    "outside explicit choice syntax; upstream validity is not determined",
                )
            }
        })?;
    ledger.phase = Phase::Decoding;
    #[cfg(test)]
    if fault == Fault::BadCst {
        tree.children.clear();
    }
    if tree.rule_name != "source" || tree.children.len() != 1 {
        return Err(core());
    }
    let ASTNodeOrToken::Node(root) = &tree.children[0] else {
        return Err(core());
    };
    let mut c = Converter {
        source,
        tokens: &tokens,
        spans: &spans,
        at: 0,
        ledger,
    };
    let (mut root, width) = c.sequence(root)?;
    root.span = 0..source.len();
    if c.at + 1 != tokens.len() || tokens[c.at].type_ != TokenType::Eof {
        return Err(core());
    }
    Ok((
        ChoiceSyntax {
            root,
            byte_width: width,
            profile: CHOICE_MATCH_PROFILE,
        },
        c.ledger,
    ))
}

struct Converter<'a, 'b> {
    source: &'a str,
    tokens: &'a [Token],
    spans: &'a [Range<usize>],
    at: usize,
    ledger: Ledger<'b>,
}
impl Converter<'_, '_> {
    fn take(&mut self, child: &ASTNodeOrToken, name: &str) -> Result<Range<usize>, Diagnostic> {
        let ASTNodeOrToken::Token(t) = child else {
            return Err(core());
        };
        let span = self.spans.get(self.at).cloned().ok_or_else(core)?;
        #[cfg(test)]
        let span = if self.ledger.fault == Fault::BadRange {
            usize::MAX..usize::MAX
        } else {
            span
        };
        let valid = kind(t, name);
        #[cfg(test)]
        let valid = valid && self.ledger.fault != Fault::BadKind;
        if !valid
            || self.tokens.get(self.at) != Some(t)
            || self.source.get(span.clone()) != Some(t.value.as_str())
        {
            return Err(core());
        }
        self.ledger.charge(1, span.clone())?;
        self.at += 1;
        Ok(span)
    }
    fn literal_value(
        &mut self,
        node: &GrammarASTNode,
    ) -> Result<(String, Range<usize>), Diagnostic> {
        self.ledger.charge(1, 0..0)?;
        if node.rule_name != "literal" || node.children.len() != 1 {
            return Err(core());
        }
        let ASTNodeOrToken::Token(t) = &node.children[0] else {
            return Err(core());
        };
        let cooked = match t.type_name.as_deref() {
            Some("RAW_TEXT") => false,
            Some("COOKED_TEXT") => true,
            _ => return Err(core()),
        };
        let span = self.take(
            &node.children[0],
            if cooked { "COOKED_TEXT" } else { "RAW_TEXT" },
        )?;
        let raw = self.source.get(span.clone()).ok_or_else(core)?;
        self.ledger.charge(raw.len(), span.clone())?;
        self.ledger.bytes(raw.len(), span.clone())?;
        let value = crate::decode(
            raw,
            cooked,
            &mut self.ledger.decoded,
            self.ledger
                .options
                .cpu
                .source
                .max_literal_bytes
                .min(crate::MAX_SOURCE_BYTES),
            &span,
            crate::Rule::Sound,
        )
        .map_err(|mut d| {
            d.profile = CHOICE_MATCH_PROFILE;
            d
        })?;
        if value.is_empty() || value.contains('\r') {
            return Err(refused(span));
        }
        Ok((value, span))
    }
    fn sequence(&mut self, node: &GrammarASTNode) -> Result<(ChoiceExpression, usize), Diagnostic> {
        self.ledger.charge(1, 0..0)?;
        if node.rule_name != "sequence" || node.children.is_empty() {
            return Err(core());
        }
        let mut terms = self.ledger.children(node.children.len(), 0..0)?;
        let mut width = 0_usize;
        for child in &node.children {
            let ASTNodeOrToken::Node(term) = child else {
                return Err(core());
            };
            if term.rule_name != "term" || term.children.len() != 1 {
                return Err(core());
            }
            self.ledger.charge(1, 0..0)?;
            let ASTNodeOrToken::Node(inner) = &term.children[0] else {
                return Err(core());
            };
            let (expr, n) = match inner.rule_name.as_str() {
                "literal" => {
                    let (value, span) = self.literal_value(inner)?;
                    let n = value.len();
                    self.ledger.node(span.clone())?;
                    (
                        ChoiceExpression {
                            kind: ChoiceExpressionKind::Literal(value),
                            span,
                        },
                        n,
                    )
                }
                "ascii_set" => self.set(inner)?,
                "group" => self.group(inner)?,
                _ => return Err(core()),
            };
            width = width
                .checked_add(n)
                .ok_or_else(|| self.ledger.failure(expr.span.clone()))?;
            self.ledger.push(&mut terms, expr)?;
        }
        let span =
            terms.first().ok_or_else(core)?.span.start..terms.last().ok_or_else(core)?.span.end;
        self.ledger.node(span.clone())?;
        Ok((
            ChoiceExpression {
                kind: ChoiceExpressionKind::Sequence(terms),
                span,
            },
            width,
        ))
    }
    fn group(&mut self, node: &GrammarASTNode) -> Result<(ChoiceExpression, usize), Diagnostic> {
        self.ledger.charge(1, 0..0)?;
        if node.rule_name != "group" || node.children.len() < 3 || node.children.len() % 2 != 1 {
            return Err(core());
        }
        let start = self.take(&node.children[0], "LPAREN")?.start;
        let count = (node.children.len() - 1) / 2;
        let mut arms = self.ledger.children(count, start..start)?;
        let mut widths = Vec::new();
        self.ledger.bytes(
            count
                .checked_mul(size_of::<usize>())
                .ok_or_else(|| self.ledger.failure(start..start))?,
            start..start,
        )?;
        reserve(&mut widths, count, Storage::Semantic, self.ledger.fault)?;
        let mut index = 1;
        while index < node.children.len() - 1 {
            if index > 1 {
                self.take(&node.children[index], "PIPE")?;
                index += 1;
            }
            let ASTNodeOrToken::Node(arm) = &node.children[index] else {
                return Err(core());
            };
            let (expr, width) = self.sequence(arm)?;
            widths.push(width);
            self.ledger.push(&mut arms, expr)?;
            index += 1;
        }
        let end = self
            .take(node.children.last().ok_or_else(core)?, "RPAREN")?
            .end;
        let span = start..end;
        let width = *widths.first().ok_or_else(core)?;
        if width == 0 || widths.iter().any(|n| *n != width) {
            return Err(diag(
                "SFX-POM-014",
                Category::UnsupportedSemantics,
                Phase::Decoding,
                span,
                "choice arms must have equal positive UTF-8 byte widths",
            ));
        }
        let inner = if arms.len() > 1 {
            self.ledger.arms(arms.len(), span.clone())?;
            let inner_span =
                arms.first().ok_or_else(core)?.span.start..arms.last().ok_or_else(core)?.span.end;
            self.ledger.node(inner_span.clone())?;
            ChoiceExpression {
                kind: ChoiceExpressionKind::Choice(arms),
                span: inner_span,
            }
        } else {
            arms.pop().ok_or_else(core)?
        };
        self.ledger.node(span.clone())?;
        self.ledger
            .bytes(size_of::<ChoiceExpression>(), span.clone())?;
        Ok((
            ChoiceExpression {
                kind: ChoiceExpressionKind::Group(Box::new(inner)),
                span,
            },
            width,
        ))
    }
    fn set(&mut self, node: &GrammarASTNode) -> Result<(ChoiceExpression, usize), Diagnostic> {
        self.ledger.charge(1, 0..0)?;
        if node.rule_name != "ascii_set" || node.children.len() < 3 {
            return Err(core());
        }
        let start = self.take(&node.children[0], "LBRACKET")?.start;
        self.ledger.charge(128, start..start)?;
        let mut members = [false; 128];
        for child in &node.children[1..node.children.len() - 1] {
            self.ledger.charge(1, start..start)?;
            self.ledger.items = self
                .ledger
                .items
                .checked_add(1)
                .filter(|n| {
                    *n <= self
                        .ledger
                        .options
                        .cpu
                        .max_class_items
                        .min(crate::MAX_PIECES)
                })
                .ok_or_else(|| self.ledger.failure(start..start))?;
            let ASTNodeOrToken::Node(item) = child else {
                return Err(core());
            };
            if item.rule_name != "set_item" || !matches!(item.children.len(), 1 | 3) {
                return Err(core());
            }
            let ASTNodeOrToken::Node(first) = &item.children[0] else {
                return Err(core());
            };
            let (value, span) = self.literal_value(first)?;
            if !value.is_ascii() {
                return Err(refused(span));
            }
            if item.children.len() == 3 {
                self.take(&item.children[1], "MINUS")?;
                let ASTNodeOrToken::Node(last) = &item.children[2] else {
                    return Err(core());
                };
                let (last, last_span) = self.literal_value(last)?;
                let range_span = span.start..last_span.end;
                if value.len() != 1
                    || last.len() != 1
                    || !last.is_ascii()
                    || value.as_bytes()[0] >= last.as_bytes()[0]
                {
                    return Err(refused(range_span));
                }
                let low = value.as_bytes()[0];
                let high = last.as_bytes()[0];
                if low <= 13 && 13 <= high {
                    return Err(refused(range_span));
                }
                self.ledger
                    .charge(usize::from(high - low) + 1, range_span)?;
                for byte in low..=high {
                    members[usize::from(byte)] = true;
                }
            } else {
                self.ledger.charge(value.len(), span.clone())?;
                for byte in value.bytes() {
                    members[usize::from(byte)] = true;
                }
            }
        }
        let end = self
            .take(node.children.last().ok_or_else(core)?, "RBRACKET")?
            .end;
        let span = start..end;
        self.ledger.charge(128, span.clone())?;
        #[cfg(test)]
        if self.ledger.fault == Fault::WrongUnion {
            members[33] = true;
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
            self.ledger.ranges = self
                .ledger
                .ranges
                .checked_add(1)
                .filter(|n| {
                    *n <= self
                        .ledger
                        .options
                        .cpu
                        .max_class_ranges
                        .min(crate::MAX_PIECES)
                })
                .ok_or_else(|| self.ledger.failure(span.clone()))?;
            self.ledger.bytes(size_of::<(u32, u32)>(), span.clone())?;
            reserve(&mut ranges, 1, Storage::Range, self.ledger.fault)?;
            ranges.push((low as u32, at as u32));
            at += 1;
        }
        if ranges.is_empty() {
            return Err(refused(span));
        }
        self.ledger.node(span.clone())?;
        Ok((
            ChoiceExpression {
                kind: ChoiceExpressionKind::AsciiSet(ranges),
                span,
            },
            1,
        ))
    }
}

/// IR admission is a separate whole-tree pass. Earlier semantic buffers were
/// already bounded before this pass; this pass prices exactly the requested
/// node slots, child-link slots and moved literal/range payloads.
#[derive(Default)]
struct IrSize {
    nodes: usize,
    bytes: usize,
}
fn ir_size(
    expr: &ChoiceExpression,
    size: &mut IrSize,
    ledger: &mut Ledger<'_>,
) -> Result<(), Diagnostic> {
    ledger.charge(1, expr.span.clone())?;
    size.nodes = size
        .nodes
        .checked_add(1)
        .ok_or_else(|| ledger.failure(expr.span.clone()))?;
    let extra = match &expr.kind {
        ChoiceExpressionKind::Literal(text) => text.len(),
        ChoiceExpressionKind::AsciiSet(ranges) => ranges
            .len()
            .checked_mul(size_of::<(u32, u32)>())
            .ok_or_else(|| ledger.failure(expr.span.clone()))?,
        ChoiceExpressionKind::Group(child) => {
            ir_size(child, size, ledger)?;
            size_of::<NodeId>()
        }
        ChoiceExpressionKind::Sequence(children) | ChoiceExpressionKind::Choice(children) => {
            ledger.charge(children.len(), expr.span.clone())?;
            for child in children {
                ir_size(child, size, ledger)?;
            }
            children
                .len()
                .checked_mul(size_of::<NodeId>())
                .ok_or_else(|| ledger.failure(expr.span.clone()))?
        }
    };
    size.bytes = size
        .bytes
        .checked_add(size_of::<Node>())
        .and_then(|n| n.checked_add(extra))
        .ok_or_else(|| ledger.failure(expr.span.clone()))?;
    if size.bytes > ledger.options.limits.max_ir_storage_bytes.min(MAX_STORAGE) {
        return Err(ledger.failure(expr.span.clone()));
    }
    let fits = size.nodes <= ledger.options.cpu.max_ir_nodes.min(crate::MAX_PIECES);
    #[cfg(test)]
    let fits = fits || ledger.fault == Fault::IgnoreIrNodes;
    if !fits {
        return Err(ledger.failure(expr.span.clone()));
    }
    Ok(())
}
fn lower(
    expr: ChoiceExpression,
    nodes: &mut Vec<Node>,
    ledger: &mut Ledger<'_>,
) -> Result<NodeId, Diagnostic> {
    let is_choice = matches!(&expr.kind, ChoiceExpressionKind::Choice(_));
    let kind = match expr.kind {
        ChoiceExpressionKind::Literal(text) => NodeKind::Literal {
            text,
            case: CaseMode::Exact,
        },
        ChoiceExpressionKind::AsciiSet(ranges) => NodeKind::Set { ranges },
        ChoiceExpressionKind::Group(child) => {
            let mut links = Vec::new();
            reserve(&mut links, 1, Storage::Edge, ledger.fault)?;
            links.push(lower(*child, nodes, ledger)?);
            NodeKind::Seq(links)
        }
        ChoiceExpressionKind::Sequence(children) | ChoiceExpressionKind::Choice(children) => {
            let choice = is_choice;
            #[allow(unused_mut)]
            let mut children = children;
            #[cfg(test)]
            if choice && ledger.fault == Fault::DropArm {
                children.pop();
            }
            let mut links = Vec::new();
            reserve(&mut links, children.len(), Storage::Edge, ledger.fault)?;
            for child in children {
                links.push(lower(child, nodes, ledger)?);
            }
            #[cfg(test)]
            if ledger.fault == Fault::BadIrChild {
                if let Some(first) = links.first_mut() {
                    *first = NodeId(usize::MAX);
                }
            }
            if choice {
                NodeKind::Choice(links)
            } else {
                NodeKind::Seq(links)
            }
        }
    };
    let id = NodeId(nodes.len());
    nodes.push(Node {
        span: Span {
            start: expr.span.start,
            end: expr.span.end,
        },
        kind,
    });
    Ok(id)
}
pub fn translate_choices(
    source: &str,
    options: &ChoiceOptions,
) -> Result<crate::Translation, ChoiceCompileError> {
    translate_rule(source, options, Fault::Sound)
}
fn translate_rule(
    source: &str,
    options: &ChoiceOptions,
    fault: Fault,
) -> Result<crate::Translation, ChoiceCompileError> {
    let (syntax, mut ledger) = parse_rule(source, options, fault).map_err(frontend)?;
    ledger.phase = Phase::Lowering;
    let mut size = IrSize::default();
    ir_size(&syntax.root, &mut size, &mut ledger).map_err(frontend)?;
    // Sizing already priced its visits and every sequence/choice edge. Admit
    // all remaining emission-node work before reserving the arena or any
    // child-link vector. lower() consumes this prepaid, conservative allowance;
    // it must not charge again or make an allocation precede known exhaustion.
    ledger
        .charge(size.nodes, 0..source.len())
        .map_err(frontend)?;
    let mut nodes = Vec::new();
    reserve(&mut nodes, size.nodes, Storage::Ir, fault).map_err(frontend)?;
    let root = lower(syntax.root, &mut nodes, &mut ledger).map_err(frontend)?;
    let extent = match options.cpu.scope {
        Scope::WholeText => Extent::WholeText,
        Scope::AtStart => Extent::AtStart,
        Scope::Search => Extent::Search,
    };
    #[cfg(test)]
    let extent = if fault == Fault::WrongScope {
        Extent::Search
    } else {
        extent
    };
    Ok(crate::Translation {
        pattern: Pattern {
            ir_version: IR_VERSION,
            extent,
            root,
            nodes,
            policies: Policies {
                match_policy: MatchPolicy::LeftmostFirst,
                ambiguity: AmbiguityPolicy::Report,
                scope: ScopePolicy::Api,
                ..Policies::default()
            },
        },
        profile: CHOICE_MATCH_PROFILE,
        scope: options.cpu.scope,
    })
}
pub fn compile_choices(
    source: &str,
    options: &ChoiceOptions,
) -> Result<ChoicePattern, ChoiceCompileError> {
    compile_rule(source, options, Fault::Sound)
}
fn compile_rule(
    source: &str,
    options: &ChoiceOptions,
    fault: Fault,
) -> Result<ChoicePattern, ChoiceCompileError> {
    let translation = translate_rule(source, options, fault)?;
    let checked =
        CheckedPattern::compile(&translation.pattern, options.cpu.vm).map_err(|mut error| {
            error.span.get_or_insert(Span {
                start: 0,
                end: source.len(),
            });
            ChoiceCompileError::Core(error)
        })?;
    Ok(ChoicePattern {
        checked,
        translation,
    })
}

#[cfg(test)]
mod tests;
