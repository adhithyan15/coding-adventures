//! SPEC36: one literal, one positive count, independent ownership ledgers.
//!
//! Source recognition uses the canonical grammar tools and shared lexer/parser.
//! The AST has one owned string; its source interior is decoded exactly once.
//! Lowering has a separate sizing walk and prepays the complete IR emission.
use crate::{Category, Diagnostic, Phase, Scope, SourceLimits, Translation};
use lexer::grammar_lexer::GrammarLexer;
use lexer::lexical::{LexicalLimits, LexicalPieceKind};
use lexer::token::{Token, TokenType};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode, GrammarParser};
use safex_vm::ir::{
    AmbiguityPolicy, CaseMode, MatchPolicy, Node, Policies, ScopePolicy, Span, IR_VERSION,
};
use safex_vm::{CheckedPattern, Extent, Limits, MatchError, NodeId, NodeKind, Pattern};
use std::ops::Range;

pub const EXACT_LITERAL_PROFILE: &str = "pomsky-v0.12.0-exact-ascii";
const STORAGE: usize = 128 << 10;

#[derive(Clone, Copy, Debug)]
pub struct ExactLiteralLimits {
    pub max_count: usize,
    pub max_count_digits: usize,
    pub max_preparse_work: usize,
    pub max_cst_visits: usize,
    pub max_decoding_work: usize,
    pub max_ast_nodes: usize,
    pub max_ast_storage_bytes: usize,
    pub max_expanded_match_bytes: usize,
    pub max_lowering_work: usize,
    pub max_ir_nodes: usize,
    pub max_ir_storage_bytes: usize,
}
impl Default for ExactLiteralLimits {
    fn default() -> Self {
        Self {
            max_count: 256,
            max_count_digits: 3,
            max_preparse_work: 65536,
            max_cst_visits: 256,
            max_decoding_work: STORAGE,
            max_ast_nodes: 2,
            max_ast_storage_bytes: STORAGE,
            max_expanded_match_bytes: 65536,
            max_lowering_work: 256 << 10,
            max_ir_nodes: 2,
            max_ir_storage_bytes: STORAGE,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct ExactLiteralOptions {
    pub source: SourceLimits,
    pub vm: Limits,
    pub scope: Scope,
    pub limits: ExactLiteralLimits,
}
impl Default for ExactLiteralOptions {
    fn default() -> Self {
        Self {
            source: SourceLimits::default(),
            vm: Limits::default(),
            scope: Scope::WholeText,
            limits: ExactLiteralLimits::default(),
        }
    }
}
/// Read-only syntax, never a prechecked fragment or execution certificate.
#[derive(Clone, Debug)]
pub struct ExactLiteralSyntax {
    body: String,
    count: u32,
    literal: Range<usize>,
    digits: Range<usize>,
    whole: Range<usize>,
}
impl ExactLiteralSyntax {
    pub fn profile(&self) -> &'static str {
        EXACT_LITERAL_PROFILE
    }
    pub fn body(&self) -> &str {
        &self.body
    }
    pub fn count(&self) -> u32 {
        self.count
    }
    pub fn literal_span(&self) -> Range<usize> {
        self.literal.clone()
    }
    pub fn count_span(&self) -> Range<usize> {
        self.digits.clone()
    }
    pub fn span(&self) -> Range<usize> {
        self.whole.clone()
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExactLiteralCompileError {
    Frontend(Diagnostic),
    Core(safex_vm::CompileError),
}
impl std::fmt::Display for ExactLiteralCompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Frontend(e) => e.fmt(f),
            Self::Core(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for ExactLiteralCompileError {}
#[derive(Debug)]
pub struct ExactLiteralPattern {
    checked: CheckedPattern,
    translation: Translation,
}
impl ExactLiteralPattern {
    pub fn checked(&self) -> &CheckedPattern {
        &self.checked
    }
    pub fn translation(&self) -> &Translation {
        &self.translation
    }
    pub fn find(&self, text: &str) -> Result<Option<Range<usize>>, MatchError> {
        self.checked.find(text).map(|m| m.map(|m| m.span))
    }
    pub fn is_match(&self, text: &str) -> Result<bool, MatchError> {
        self.checked.is_match(text)
    }
}
fn diag(category: Category, phase: Phase, span: Range<usize>) -> Diagnostic {
    Diagnostic {
        code: "SFX-POM-EXACT-001",
        category,
        phase,
        span,
        profile: EXACT_LITERAL_PROFILE,
        message: "outside exact-literal profile, budget, or consistent stage contract",
    }
}
fn limit(span: Range<usize>) -> Diagnostic {
    diag(Category::AnalysisLimit, Phase::Admission, span)
}
fn broken() -> Diagnostic {
    diag(Category::CoreRefusal, Phase::Decoding, 0..0)
}
fn charge(left: &mut usize, n: usize, span: Range<usize>) -> Result<(), Diagnostic> {
    *left = left.checked_sub(n).ok_or_else(|| limit(span))?;
    Ok(())
}
fn kind(t: &Token, name: &str) -> bool {
    t.type_name.as_deref() == Some(name)
        || matches!(
            (t.type_, name),
            (TokenType::LBrace, "LBRACE") | (TokenType::RBrace, "RBRACE") | (TokenType::Eof, "EOF")
        )
}
fn node<'a>(
    value: &'a ASTNodeOrToken,
    name: &str,
    work: &mut usize,
) -> Result<&'a GrammarASTNode, Diagnostic> {
    charge(work, 1, 0..0)?;
    match value {
        ASTNodeOrToken::Node(n) if n.rule_name == name => Ok(n),
        _ => Err(broken()),
    }
}
fn token<'a>(
    value: &'a ASTNodeOrToken,
    name: &str,
    work: &mut usize,
) -> Result<&'a Token, Diagnostic> {
    charge(work, 1, 0..0)?;
    match value {
        ASTNodeOrToken::Token(t) if kind(t, name) => Ok(t),
        _ => Err(broken()),
    }
}

pub fn parse_exact_literal(
    source: &str,
    options: &ExactLiteralOptions,
) -> Result<ExactLiteralSyntax, Diagnostic> {
    parse_with_storage(source, options, &mut FallibleStorage)
}
fn parse_with_storage(
    source: &str,
    options: &ExactLiteralOptions,
    storage: &mut impl CandidateStorage,
) -> Result<ExactLiteralSyntax, Diagnostic> {
    let l = &options.limits;
    let span = 0..source.len();
    if source.len() > options.source.max_source_bytes.min(crate::MAX_SOURCE_BYTES) {
        return Err(limit(span));
    }
    // Checked-in projections of the canonical `pomsky-exact` grammar pair; a
    // test regenerates both and compares them byte for byte.
    let grammar = crate::_exact_tokens::token_grammar();
    let snapshot = GrammarLexer::tokenize_source_with_ranges(
        source,
        &grammar,
        LexicalLimits {
            max_source_bytes: options.source.max_source_bytes.min(crate::MAX_SOURCE_BYTES),
            max_pieces: options.source.max_pieces.min(crate::MAX_PIECES),
            max_retained_bytes: options.source.max_descriptor_bytes.min(16 << 20),
            max_work: options.source.max_coordinate_work.min(8 << 20),
        },
    )
    .map_err(|e| {
        let mut d = crate::lexical_diagnostic(e, source.len());
        d.profile = EXACT_LITERAL_PROFILE;
        d
    })?;
    // UNTERMINATED consumes all remaining source, so it can only be the last
    // token before EOF: one look, whatever the token count.
    let n = snapshot.tokens().len();
    if n >= 2 && snapshot.tokens()[n - 2].type_name.as_deref() == Some("UNTERMINATED") {
        let pieces = snapshot.pieces();
        let at = pieces
            .get(pieces.len().wrapping_sub(2))
            .ok_or_else(broken)?;
        let r = at.range.start.byte_offset..at.range.end.byte_offset;
        return Err(diag(Category::Syntax, Phase::Lexing, r));
    }
    // Four significant grammar terminals plus EOF. This fixed admission ceiling
    // bounds stack metadata; the shared parser still recognizes every accepted source.
    if snapshot.tokens().len() > 5 {
        return Err(diag(Category::NotImplemented, Phase::Parsing, span));
    }
    let mut ranges: [Range<usize>; 5] = std::array::from_fn(|_| 0..0);
    let mut positions = [(0, 0); 5];
    let mut seen = 0;
    let mut boundary = 0;
    let mut pre = l.max_preparse_work.min(131072);
    let mut count = None;
    let mut counts = 0usize;
    // A count this profile refuses. It is reported only if the shared parser
    // shows the count sits in an otherwise well-formed source.
    let mut defect: Option<(usize, Diagnostic)> = None;
    let mut depth = 0usize;
    for piece in snapshot.pieces() {
        charge(&mut pre, 1, span.clone())?;
        let r = piece.range.start.byte_offset..piece.range.end.byte_offset;
        if r.start != boundary || source.get(r.clone()).is_none() {
            return Err(broken());
        }
        boundary = r.end;
        // Trivia eligibility is guaranteed by the sole fixed SPACE skip rule.
        // The shared coordinator validates exact partition ranges; do not rescan
        // trivia bytes here and charge only one visit for an unpriced byte walk.
        #[cfg(test)]
        let r = if storage.fault() == Fault::BadRange {
            r.start + 1..r.end + 1
        } else {
            r
        };
        if let LexicalPieceKind::Token(i) | LexicalPieceKind::Eof(i) = piece.kind {
            #[cfg(test)]
            let i = if storage.fault() == Fault::BadOrdinal {
                i + 1
            } else {
                i
            };
            if i != seen || i >= 5 {
                return Err(broken());
            }
            seen += 1;
            ranges[i] = r.clone();
            let t = snapshot.tokens().get(i).ok_or_else(broken)?;
            positions[i] = (t.line, t.column);
            if kind(t, "LBRACE") {
                depth = depth.checked_add(1).ok_or_else(|| limit(r.clone()))?;
                // Not a budget: no caller limit admits nested braces.
                if depth > 1 {
                    return Err(diag(Category::Syntax, Phase::Parsing, r));
                }
            }
            if kind(t, "RBRACE") {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| diag(Category::Syntax, Phase::Parsing, r.clone()))?;
            }
            if t.type_name.as_deref() == Some("COUNT") {
                counts += 1;
                if counts > 1 {
                    return Err(diag(Category::NotImplemented, Phase::Parsing, r));
                }
                let raw = source.get(r.clone()).ok_or_else(broken)?;
                if raw.is_empty() {
                    return Err(broken());
                }
                if raw.len() > l.max_count_digits.min(3) {
                    defect = Some((i, limit(r)));
                } else {
                    let mut n = 0usize;
                    for index in 0..raw.len() {
                        charge(&mut pre, 1, r.clone())?;
                        let b = raw.as_bytes()[index];
                        if index == 0 && b == b'0' {
                            // Not a budget refusal. `{0}` is well formed
                            // upstream but outside this profile; `{02}` is
                            // malformed.
                            let category = if raw.len() == 1 {
                                Category::UnsupportedSemantics
                            } else {
                                Category::Syntax
                            };
                            defect = Some((i, diag(category, Phase::Parsing, r.clone())));
                            break;
                        }
                        if !b.is_ascii_digit() {
                            return Err(broken());
                        }
                        n = n
                            .checked_mul(10)
                            .and_then(|n| n.checked_add((b - b'0') as usize))
                            .ok_or_else(|| limit(r.clone()))?;
                    }
                    if defect.is_none() && n > l.max_count.min(256) {
                        defect = Some((i, limit(r.clone())));
                    }
                    if defect.is_none() {
                        // Prepay later bounded source/CST digit correlation
                        // before parser work.
                        charge(&mut pre, raw.len(), r.clone())?;
                        count = Some((i, n as u32));
                    }
                }
            }
        }
    }
    if depth != 0 {
        return Err(diag(Category::Syntax, Phase::Parsing, span));
    }
    if boundary != source.len()
        || snapshot
            .tokens()
            .last()
            .is_none_or(|t| t.type_ != TokenType::Eof)
        || ranges[seen.saturating_sub(1)] != (source.len()..source.len())
    {
        return Err(broken());
    }
    let mut tokens = snapshot.into_tokens();
    // A number is only known to be a botched repeat count when it follows a `{`
    // that either opens the source or follows a quoted literal, the one thing
    // this profile lets a count repeat. Elsewhere it may belong to syntax the
    // profile does not read: the digits of `U+0041` or `::0` follow `+` or `:`,
    // and `.{300}` or `x{1000}` repeat a built-in or a variable. Calling those
    // malformed would make the category depend on the number's spelling, since
    // `U+41` and `x{2}` have no refused count and are simply unimplemented.
    let count_of_ours = defect.as_ref().is_some_and(|(i, _)| {
        let before = |back| i.checked_sub(back).and_then(|at| tokens.get(at));
        before(1).is_some_and(|t| kind(t, "LBRACE"))
            && (*i == 1 || before(2).is_some_and(|t| kind(t, "RAW_TEXT") || kind(t, "COOKED_TEXT")))
    });
    // A refused count may be arbitrarily long, so the parser must not copy it.
    // Its kind alone decides whether the source around it is well formed.
    if let Some((i, _)) = &defect {
        tokens.get_mut(*i).ok_or_else(broken)?.value.clear();
    }
    #[cfg(test)]
    storage.parser_input(&tokens);
    let parsed = GrammarParser::new(tokens, crate::_exact_grammar::parser_grammar())
        .with_max_depth(options.source.max_parser_depth.min(8))
        .parse();
    let tree = match parsed {
        Ok(tree) => tree,
        Err(e) => {
            let category = if e.is_depth_exceeded() {
                Category::AnalysisLimit
            } else if count_of_ours {
                Category::Syntax
            } else {
                Category::NotImplemented
            };
            return Err(diag(category, Phase::Parsing, span));
        }
    };
    if let Some((_, refusal)) = defect {
        return Err(refusal);
    }
    #[cfg(test)]
    let tree = {
        let mut tree = tree;
        match (storage.fault(), tree.children.get_mut(1)) {
            (Fault::DroppedSuffix, _) => {
                tree.children.pop();
            }
            (Fault::ReorderedSuffix, Some(ASTNodeOrToken::Node(suffix))) => {
                suffix.children.swap(0, 2);
            }
            _ => {}
        }
        tree
    };
    let mut visits = l.max_cst_visits.min(1024);
    charge(&mut visits, 1, span.clone())?;
    if tree.rule_name != "source" || tree.children.len() != 2 {
        return Err(broken());
    }
    charge(&mut visits, 2, span.clone())?;
    let literal = node(&tree.children[0], "literal", &mut visits)?;
    let suffix = node(&tree.children[1], "count_suffix", &mut visits)?;
    if literal.children.len() != 1 || suffix.children.len() != 3 || seen != 5 {
        return Err(broken());
    }
    charge(&mut visits, 4, span.clone())?;
    charge(&mut visits, 1, ranges[0].clone())?;
    let ASTNodeOrToken::Token(t) = &literal.children[0] else {
        return Err(broken());
    };
    let cooked = if kind(t, "RAW_TEXT") {
        false
    } else if kind(t, "COOKED_TEXT") {
        true
    } else {
        return Err(broken());
    };
    let a = token(&suffix.children[0], "LBRACE", &mut visits)?;
    let n = token(&suffix.children[1], "COUNT", &mut visits)?;
    let b = token(&suffix.children[2], "RBRACE", &mut visits)?;
    for (i, tok) in [t, a, n, b].iter().enumerate() {
        if (tok.line, tok.column) != positions[i] {
            return Err(broken());
        }
    }
    let (ordinal, count) = count.ok_or_else(broken)?;
    if ordinal != 2
        || n.value.as_bytes() != source[ranges[2].clone()].as_bytes()
        || source.get(ranges[1].clone()) != Some("{")
        || source.get(ranges[3].clone()) != Some("}")
        || a.value != "{"
        || b.value != "}"
    {
        return Err(broken());
    }
    let r = ranges[0].clone();
    let raw = source.get(r.clone()).ok_or_else(broken)?.as_bytes();
    let supplied = t.value.as_bytes();
    let quote = if cooked { b'"' } else { b'\'' };
    if raw.len() < 2
        || supplied.len() != raw.len()
        || raw[0] != quote
        || raw[raw.len() - 1] != quote
        || supplied[0] != quote
        || supplied[raw.len() - 1] != quote
    {
        return Err(broken());
    }
    if raw.len() == 2 {
        return Err(diag(Category::UnsupportedSemantics, Phase::Decoding, r));
    }
    if l.max_ast_nodes.min(2) < 2 || l.max_ast_storage_bytes.min(STORAGE) < 136 {
        return Err(limit(r));
    }
    let mut work = l.max_decoding_work.min(STORAGE);
    let mut value = String::new();
    let mut i = 1;
    while i < raw.len() - 1 {
        charge(&mut work, 1, r.clone())?;
        let mut byte = raw[i];
        if supplied[i] != byte {
            return Err(broken());
        }
        i += 1;
        if cooked && byte == b'\\' {
            if i >= raw.len() - 1 {
                return Err(broken());
            }
            charge(&mut work, 1, r.clone())?;
            byte = raw[i];
            if supplied[i] != byte {
                return Err(broken());
            }
            if !matches!(byte, b'\\' | b'"') {
                return Err(diag(Category::Syntax, Phase::Decoding, r));
            }
            i += 1;
        }
        if !(32..=126).contains(&byte) {
            return Err(diag(Category::UnsupportedSemantics, Phase::Decoding, r));
        }
        let next = value.len().checked_add(1).ok_or_else(|| limit(r.clone()))?;
        if next > options.source.max_literal_bytes.min(65536)
            || next
                .checked_add(136)
                .is_none_or(|n| n > l.max_ast_storage_bytes.min(STORAGE))
            || next
                .checked_mul(count as usize)
                .is_none_or(|n| n > l.max_expanded_match_bytes.min(65536))
        {
            return Err(limit(r));
        }
        charge(&mut work, 1, r.clone())?;
        storage
            .decoded(&mut value)
            .map_err(|_| diag(Category::CoreRefusal, Phase::Decoding, r.clone()))?;
        value.push(byte as char);
    }
    Ok(ExactLiteralSyntax {
        body: value,
        count,
        literal: r,
        digits: ranges[2].clone(),
        whole: span,
    })
}

// A private pure ownership boundary, not a public allocator provider or host
// capability. Tests own refusing collaborators; no global allocator is patched.
trait CandidateStorage {
    #[cfg(test)]
    fn fault(&self) -> Fault {
        Fault::Sound
    }
    /// Sees exactly the tokens about to be moved into the parser.
    #[cfg(test)]
    fn parser_input(&mut self, _tokens: &[Token]) {}
    /// Room for one more decoded byte, asked for only after it is admitted.
    fn decoded(&mut self, value: &mut String) -> Result<(), ()>;
    fn nodes(&mut self, value: &mut Vec<Node>, count: usize) -> Result<(), ()>;
    fn text(&mut self, value: &mut String, count: usize) -> Result<(), ()>;
}
struct FallibleStorage;
/// Owned negative controls, absent from shipping builds. Each one models a
/// stage that returns inconsistent data or a lowering that changes meaning.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    Sound,
    BadOrdinal,
    BadRange,
    DroppedSuffix,
    ReorderedSuffix,
    RepeatLastScalar,
    WrongUpperBound,
    ErasedRepeat,
    BadChild,
}
impl CandidateStorage for FallibleStorage {
    fn decoded(&mut self, value: &mut String) -> Result<(), ()> {
        value.try_reserve(1).map_err(|_| ())
    }
    fn nodes(&mut self, value: &mut Vec<Node>, count: usize) -> Result<(), ()> {
        value.try_reserve_exact(count).map_err(|_| ())
    }
    fn text(&mut self, value: &mut String, count: usize) -> Result<(), ()> {
        value.try_reserve_exact(count).map_err(|_| ())
    }
}
fn lowering_storage(span: Range<usize>) -> Diagnostic {
    diag(Category::CoreRefusal, Phase::Lowering, span)
}
pub fn translate_exact_literal(
    source: &str,
    options: &ExactLiteralOptions,
) -> Result<Translation, ExactLiteralCompileError> {
    translate_with_storage(source, options, &mut FallibleStorage)
}
fn translate_with_storage(
    source: &str,
    options: &ExactLiteralOptions,
    storage: &mut impl CandidateStorage,
) -> Result<Translation, ExactLiteralCompileError> {
    let syntax =
        parse_with_storage(source, options, storage).map_err(ExactLiteralCompileError::Frontend)?;
    let l = &options.limits;
    let mut work = l.max_lowering_work.min(256 << 10);
    let result = (|| {
        charge(&mut work, 3, syntax.span())?;
        for index in 0..syntax.body.len() {
            charge(&mut work, 1, syntax.span())?;
            let b = syntax.body.as_bytes()[index];
            if !(32..=126).contains(&b) {
                return Err(broken());
            }
        }
        let fee = syntax.body.len().checked_add(3).ok_or_else(broken)?;
        charge(&mut work, fee, syntax.span())?;
        if l.max_ir_nodes.min(2) < 2
            || syntax
                .body
                .len()
                .checked_add(136)
                .is_none_or(|n| n > l.max_ir_storage_bytes.min(STORAGE))
        {
            return Err(limit(syntax.span()));
        }
        // All remaining candidate work/storage is now admitted, before any arena
        // or candidate String reservation; the emission consumes prepaid credit.
        let mut nodes = Vec::new();
        storage
            .nodes(&mut nodes, 2)
            .map_err(|_| lowering_storage(syntax.span()))?;
        let mut text = String::new();
        storage
            .text(&mut text, syntax.body.len())
            .map_err(|_| lowering_storage(syntax.span()))?;
        text.push_str(&syntax.body);
        nodes.push(Node {
            span: Span {
                start: syntax.literal.start,
                end: syntax.literal.end,
            },
            kind: NodeKind::Literal {
                text,
                case: CaseMode::Exact,
            },
        });
        nodes.push(Node {
            span: Span {
                start: syntax.whole.start,
                end: syntax.whole.end,
            },
            kind: NodeKind::Repeat {
                child: NodeId(0),
                min: syntax.count,
                max: Some(syntax.count),
                lazy: false,
            },
        });
        #[cfg(test)]
        let root = faulted(&mut nodes, storage.fault());
        #[cfg(not(test))]
        let root = NodeId(1);
        let extent = match options.scope {
            Scope::WholeText => Extent::WholeText,
            Scope::AtStart => Extent::AtStart,
            Scope::Search => Extent::Search,
        };
        Ok(Translation {
            pattern: Pattern {
                ir_version: IR_VERSION,
                extent,
                policies: Policies {
                    match_policy: MatchPolicy::LeftmostFirst,
                    ambiguity: AmbiguityPolicy::Report,
                    scope: ScopePolicy::Api,
                    ..Policies::default()
                },
                nodes,
                root,
            },
            profile: EXACT_LITERAL_PROFILE,
            scope: options.scope,
        })
    })();
    result.map_err(|mut error| {
        // Parsing has already returned successfully. Every later refusal belongs
        // to this whole candidate's lowering phase, including owned storage.
        error.phase = Phase::Lowering;
        error.span = syntax.span();
        ExactLiteralCompileError::Frontend(error)
    })
}
pub fn compile_exact_literal(
    source: &str,
    options: &ExactLiteralOptions,
) -> Result<ExactLiteralPattern, ExactLiteralCompileError> {
    compile_with_storage(source, options, &mut FallibleStorage)
}
fn compile_with_storage(
    source: &str,
    options: &ExactLiteralOptions,
    storage: &mut impl CandidateStorage,
) -> Result<ExactLiteralPattern, ExactLiteralCompileError> {
    let translation = translate_with_storage(source, options, storage)?;
    let checked = CheckedPattern::compile(&translation.pattern, options.vm)
        .map_err(ExactLiteralCompileError::Core)?;
    Ok(ExactLiteralPattern {
        checked,
        translation,
    })
}

/// Rewrite the finished two-node candidate the way a wrong lowering would.
#[cfg(test)]
fn faulted(nodes: &mut Vec<Node>, fault: Fault) -> NodeId {
    match fault {
        Fault::RepeatLastScalar => {
            let NodeKind::Literal { text, .. } = &mut nodes[0].kind else {
                unreachable!("the first node is the literal")
            };
            let last = text.pop().expect("nonempty body").to_string();
            let head = nodes[0].clone();
            let mut tail = head.clone();
            tail.kind = NodeKind::Literal {
                text: last,
                case: CaseMode::Exact,
            };
            let mut repeat = nodes.pop().expect("repeat node");
            if let NodeKind::Repeat { child, .. } = &mut repeat.kind {
                *child = NodeId(1);
            }
            let mut sequence = repeat.clone();
            sequence.kind = NodeKind::Seq(vec![NodeId(0), NodeId(2)]);
            nodes.extend([tail, repeat, sequence]);
            NodeId(3)
        }
        Fault::WrongUpperBound => {
            if let NodeKind::Repeat { max: Some(max), .. } = &mut nodes[1].kind {
                *max += 1;
            }
            NodeId(1)
        }
        Fault::ErasedRepeat => {
            nodes.pop();
            NodeId(0)
        }
        Fault::BadChild => {
            if let NodeKind::Repeat { child, .. } = &mut nodes[1].kind {
                *child = NodeId(7);
            }
            NodeId(1)
        }
        _ => NodeId(1),
    }
}

#[cfg(test)]
mod storage_tests {
    use super::*;
    struct OwnedStorage {
        nodes: usize,
        texts: usize,
        refuse_nodes: bool,
        refuse_text: bool,
        decoded: usize,
        refuse_decoded: bool,
    }
    struct Faulty(Fault);
    impl CandidateStorage for Faulty {
        fn fault(&self) -> Fault {
            self.0
        }
        fn decoded(&mut self, value: &mut String) -> Result<(), ()> {
            FallibleStorage.decoded(value)
        }
        fn nodes(&mut self, value: &mut Vec<Node>, count: usize) -> Result<(), ()> {
            FallibleStorage.nodes(value, count)
        }
        fn text(&mut self, value: &mut String, count: usize) -> Result<(), ()> {
            FallibleStorage.text(value, count)
        }
    }

    #[test]
    fn inconsistent_stage_outputs_fail_closed() {
        for fault in [
            Fault::BadOrdinal,
            Fault::BadRange,
            Fault::DroppedSuffix,
            Fault::ReorderedSuffix,
        ] {
            let error = parse_with_storage(
                "'ab'{2}",
                &ExactLiteralOptions::default(),
                &mut Faulty(fault),
            )
            .unwrap_err();
            assert_eq!(error.category, Category::CoreRefusal, "{fault:?}");
        }
    }

    #[test]
    fn wrong_binding_bounds_and_simplification_change_observable_matches() {
        let options = ExactLiteralOptions::default();
        let find = |fault, text| {
            compile_with_storage("'ab'{2}", &options, &mut Faulty(fault))
                .unwrap()
                .find(text)
                .unwrap()
        };
        assert_eq!(find(Fault::Sound, "abab"), Some(0..4));
        for (fault, witness) in [
            (Fault::RepeatLastScalar, "abab"),
            (Fault::WrongUpperBound, "ababab"),
            (Fault::ErasedRepeat, "ab"),
        ] {
            assert_ne!(
                find(Fault::Sound, witness),
                find(fault, witness),
                "{fault:?}"
            );
        }
    }

    #[test]
    fn a_malformed_candidate_cannot_bypass_checked_construction() {
        let error = compile_with_storage(
            "'ab'{2}",
            &ExactLiteralOptions::default(),
            &mut Faulty(Fault::BadChild),
        )
        .unwrap_err();
        assert!(matches!(error, ExactLiteralCompileError::Core(_)));
        assert!(!error.to_string().is_empty());
    }

    /// Keeps what the parser was given for each `COUNT` token.
    #[derive(Default)]
    struct ParserInput(Vec<String>);
    impl CandidateStorage for ParserInput {
        fn parser_input(&mut self, tokens: &[Token]) {
            let counts = tokens
                .iter()
                .filter(|t| t.type_name.as_deref() == Some("COUNT"));
            self.0.extend(counts.map(|t| t.value.clone()));
        }
        fn decoded(&mut self, value: &mut String) -> Result<(), ()> {
            FallibleStorage.decoded(value)
        }
        fn nodes(&mut self, value: &mut Vec<Node>, count: usize) -> Result<(), ()> {
            FallibleStorage.nodes(value, count)
        }
        fn text(&mut self, value: &mut String, count: usize) -> Result<(), ()> {
            FallibleStorage.text(value, count)
        }
    }

    /// A refused count may be as long as the source, and the parser copies token
    /// values into its tree. It must receive such a count with no text at all,
    /// whether it then accepts the source or rejects it.
    #[test]
    fn a_refused_count_reaches_the_parser_without_its_text() {
        let seen = |source: &str| {
            let mut input = ParserInput::default();
            let result = parse_with_storage(source, &ExactLiteralOptions::default(), &mut input);
            (input.0, result.is_ok())
        };
        // Positive control: an admitted count keeps its digits.
        assert_eq!(seen("'ab'{2}"), (vec!["2".to_string()], true));
        let long = "9".repeat(4096);
        for source in [
            format!("'a'{{{long}}}"),
            format!(".{{{long}}}"),
            "'a'{257}".to_string(),
            "'a'{0}".to_string(),
            "'a'{02}".to_string(),
        ] {
            assert_eq!(seen(&source), (vec![String::new()], false), "{source:.20}");
        }
    }

    impl CandidateStorage for OwnedStorage {
        fn decoded(&mut self, value: &mut String) -> Result<(), ()> {
            self.decoded += 1;
            if self.refuse_decoded {
                return Err(());
            }
            value.try_reserve(1).map_err(|_| ())
        }
        fn nodes(&mut self, value: &mut Vec<Node>, count: usize) -> Result<(), ()> {
            self.nodes += 1;
            if self.refuse_nodes {
                return Err(());
            }
            value.try_reserve_exact(count).map_err(|_| ())
        }
        fn text(&mut self, value: &mut String, count: usize) -> Result<(), ()> {
            self.texts += 1;
            if self.refuse_text {
                return Err(());
            }
            value.try_reserve_exact(count).map_err(|_| ())
        }
    }
    #[test]
    fn owned_ir_reservation_refusals_keep_lowering_phase_and_span() {
        for (refuse_nodes, refuse_text, calls) in [(true, false, (1, 0)), (false, true, (1, 1))] {
            let mut storage = OwnedStorage {
                nodes: 0,
                texts: 0,
                refuse_nodes,
                refuse_text,
                decoded: 0,
                refuse_decoded: false,
            };
            let error =
                translate_with_storage("'ab'{2}", &ExactLiteralOptions::default(), &mut storage)
                    .unwrap_err();
            let ExactLiteralCompileError::Frontend(error) = error else {
                panic!("wrong stage")
            };
            assert_eq!(error.category, Category::CoreRefusal);
            assert_eq!(error.phase, Phase::Lowering);
            assert_eq!(error.span, 0..7);
            assert_eq!((storage.nodes, storage.texts), calls);
        }
    }
    #[test]
    fn whole_candidate_admission_precedes_owned_reservation_services() {
        for fault in [0, 1, 2] {
            let mut options = ExactLiteralOptions::default();
            match fault {
                0 => options.limits.max_lowering_work = 9,
                1 => options.limits.max_ir_storage_bytes = 137,
                _ => options.limits.max_ir_nodes = 1,
            }
            let mut storage = OwnedStorage {
                nodes: 0,
                texts: 0,
                refuse_nodes: true,
                refuse_text: true,
                decoded: 0,
                refuse_decoded: false,
            };
            let error = translate_with_storage("'ab'{2}", &options, &mut storage).unwrap_err();
            let ExactLiteralCompileError::Frontend(error) = error else {
                panic!("wrong stage")
            };
            assert_eq!(error.category, Category::AnalysisLimit);
            assert_eq!(error.phase, Phase::Lowering);
            assert_eq!(error.span, 0..7);
            assert_eq!((storage.nodes, storage.texts), (0, 0));
        }
    }

    fn owned(refuse_decoded: bool) -> OwnedStorage {
        OwnedStorage {
            nodes: 0,
            texts: 0,
            refuse_nodes: false,
            refuse_text: false,
            decoded: 0,
            refuse_decoded,
        }
    }

    /// Every ledger that guards the decoded body must refuse before the first
    /// reservation: a check moved after the request shows up as a call.
    #[test]
    fn decoded_storage_is_admitted_before_it_is_requested() {
        let cases: [fn(&mut ExactLiteralOptions); 7] = [
            |o| o.limits.max_ast_nodes = 1,
            |o| o.limits.max_ast_storage_bytes = 136,
            |o| o.limits.max_decoding_work = 0,
            |o| o.limits.max_decoding_work = 1,
            |o| o.limits.max_expanded_match_bytes = 1,
            |o| o.source.max_literal_bytes = 0,
            |o| o.limits.max_count = 1,
        ];
        for tighten in cases {
            let mut options = ExactLiteralOptions::default();
            tighten(&mut options);
            let mut storage = owned(true);
            let error = parse_with_storage("'ab'{2}", &options, &mut storage).unwrap_err();
            assert_eq!(error.category, Category::AnalysisLimit, "{options:?}");
            assert_eq!(storage.decoded, 0, "{options:?}");
        }
    }

    #[test]
    fn refused_decoded_storage_is_a_typed_stage_refusal_without_partial_syntax() {
        let options = ExactLiteralOptions::default();
        let mut storage = owned(true);
        let error = parse_with_storage("'ab'{2}", &options, &mut storage).unwrap_err();
        assert_eq!(error.category, Category::CoreRefusal);
        assert_eq!(error.phase, Phase::Decoding);
        assert_eq!(error.span, 0..4);
        assert_eq!(storage.decoded, 1);
        let mut storage = owned(false);
        let syntax = parse_with_storage("'ab'{2}", &options, &mut storage).unwrap();
        assert_eq!((syntax.body(), storage.decoded), ("ab", 2));
    }
}
