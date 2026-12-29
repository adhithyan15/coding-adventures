//! R0b lowers the existing raw syntax tree, not a regex string. Every explicit
//! raw group keeps its own sequence node and source span. Candidate IR remains
//! inert until the checked VM constructor independently admits it.
use crate::{
    diagnostic, parse, AsciiClass, Category, Diagnostic, Expression, ExpressionKind, Phase,
    SourceLimits, MAX_PIECES,
};
use safex_vm::ir::{
    AmbiguityPolicy, CaseMode, MatchPolicy, Node, Policies, ScopePolicy, Span, IR_VERSION,
};
use safex_vm::{CheckedPattern, Extent, Limits, MatchError, NodeId, NodeKind, Pattern};
use std::ops::Range;
mod choice;
pub use choice::{
    compile_choices, translate_choices, ChoiceCompileError, ChoiceOptions, CHOICE_MATCH_PROFILE,
};

pub const MATCH_PROFILE: &str = "rosie-v1.4.1-r0c-ascii-class-cpu";
pub const MAX_LOWERING_WORK: usize = 4 * MAX_PIECES;

/// Rosie starts at the beginning of its input. Other scopes are explicit host
/// operation constraints, applied before matching rather than post-filtering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    AtStart,
    WholeText,
    Search,
}
impl Scope {
    fn extent(self) -> Extent {
        match self {
            Self::AtStart => Extent::AtStart,
            Self::WholeText => Extent::WholeText,
            Self::Search => Extent::Search,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub source: SourceLimits,
    pub vm: Limits,
    pub scope: Scope,
    pub max_ir_nodes: usize,
    /// One unit per AST node, child edge and class item in each of two walks.
    pub max_lowering_work: usize,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            source: SourceLimits::default(),
            vm: Limits::default(),
            scope: Scope::AtStart,
            max_ir_nodes: 4096,
            max_lowering_work: 16_384,
        }
    }
}
#[derive(Clone, Debug)]
pub struct Translation {
    pub pattern: Pattern,
    pub profile: &'static str,
    pub scope: Scope,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompileError {
    Frontend(Diagnostic),
    Core(safex_vm::CompileError),
}
impl CompileError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Frontend(e) => e.code,
            Self::Core(e) => e.id.as_str(),
        }
    }
    pub fn profile(&self) -> &'static str {
        MATCH_PROFILE
    }
    pub fn span(&self) -> Range<usize> {
        match self {
            Self::Frontend(e) => e.span.clone(),
            Self::Core(e) => e.span.map_or(0..0, |s| s.start..s.end),
        }
    }
}
impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Frontend(e) => e.fmt(f),
            Self::Core(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for CompileError {}
fn frontend(mut e: Diagnostic) -> CompileError {
    e.profile = MATCH_PROFILE;
    CompileError::Frontend(e)
}
fn failure(
    code: &'static str,
    category: Category,
    span: Range<usize>,
    text: &'static str,
) -> CompileError {
    frontend(diagnostic(code, category, Phase::Lowering, span, text))
}
fn storage(span: Range<usize>) -> CompileError {
    failure(
        "SFX-ROS-013",
        Category::CoreRefusal,
        span,
        "candidate IR storage or structure refused",
    )
}

/// Only Boolean and selected-span operations are part of this experimental
/// Rosie profile. Generic checked-core access grants no extra dialect claim.
#[derive(Debug)]
pub struct CompiledPattern {
    checked: CheckedPattern,
    translation: Translation,
}
impl CompiledPattern {
    pub fn is_match(&self, text: &str) -> Result<bool, MatchError> {
        self.checked.is_match(text)
    }
    pub fn find(&self, text: &str) -> Result<Option<Range<usize>>, MatchError> {
        self.checked.find(text).map(|m| m.map(|m| m.span))
    }
    pub fn translation(&self) -> &Translation {
        &self.translation
    }
    pub fn checked(&self) -> &CheckedPattern {
        &self.checked
    }
}

pub fn translate(source: &str, options: &Options) -> Result<Translation, CompileError> {
    translate_under(source, options, Rule::Sound)
}
/// Compile source unchanged through bounded shared syntax and checked VM IR.
///
/// ```
/// use safex_rosie::{compile, Options, Scope};
/// let pattern = compile(r#"{"a" {"b"}}"#, &Options { scope: Scope::Search, ..Options::default() }).unwrap();
/// assert_eq!(pattern.find("🙂ab!"), Ok(Some(4..6)));
/// ```
pub fn compile(source: &str, options: &Options) -> Result<CompiledPattern, CompileError> {
    compile_under(source, options, Rule::Sound)
}
fn compile_under(
    source: &str,
    options: &Options,
    rule: Rule,
) -> Result<CompiledPattern, CompileError> {
    let translation = translate_under(source, options, rule)?;
    checked_translation(source, options, translation)
}
fn checked_translation(
    source: &str,
    options: &Options,
    translation: Translation,
) -> Result<CompiledPattern, CompileError> {
    let checked = CheckedPattern::compile(&translation.pattern, options.vm).map_err(|mut e| {
        e.span.get_or_insert(Span {
            start: 0,
            end: source.len(),
        });
        CompileError::Core(e)
    })?;
    Ok(CompiledPattern {
        checked,
        translation,
    })
}

/// These are owned choices, absent from the production enum. No shared parser,
/// VM state, process allocator or foreign frontend is changed to inject faults.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rule {
    Sound,
    #[cfg(test)]
    WrongScope,
    #[cfg(test)]
    ReverseChildren,
    #[cfg(test)]
    ShiftSpan,
    #[cfg(test)]
    OmitNodeBudget,
    #[cfg(test)]
    OmitWorkBudget,
    #[cfg(test)]
    BadChild,
    #[cfg(test)]
    RefuseNodes,
    #[cfg(test)]
    RefuseLinks,
    #[cfg(test)]
    WrongClass,
    #[cfg(test)]
    NoncanonicalClass,
    #[cfg(test)]
    RefuseClassStorage,
    #[cfg(test)]
    SkipWidthCheck,
    #[cfg(test)]
    OmitWidthWork,
    #[cfg(test)]
    OmitChoiceBudget,
}
struct Work {
    spent: usize,
    bound: usize,
    _rule: Rule,
}
impl Work {
    fn charge(&mut self, amount: usize, span: Range<usize>) -> Result<(), CompileError> {
        let fits = amount <= self.bound.saturating_sub(self.spent);
        #[cfg(test)]
        let fits = fits || self._rule == Rule::OmitWorkBudget;
        if !fits {
            return Err(failure(
                "SFX-ROS-012",
                Category::AnalysisLimit,
                span,
                "lowering work limit exceeded",
            ));
        }
        self.spent += amount;
        Ok(())
    }
}

/// The first walk charges before inspecting each node/edge, admits the node
/// count, and does not allocate IR. R0a already limits recursion to 32 groups.
fn size(
    expression: &Expression,
    count: &mut usize,
    cap: usize,
    work: &mut Work,
    _rule: Rule,
) -> Result<(), CompileError> {
    work.charge(1, expression.span.clone())?;
    *count += 1;
    let fits = *count <= cap;
    #[cfg(test)]
    let fits = fits || _rule == Rule::OmitNodeBudget;
    if !fits {
        return Err(failure(
            "SFX-ROS-011",
            Category::AnalysisLimit,
            expression.span.clone(),
            "IR node limit exceeded",
        ));
    }
    if let ExpressionKind::AsciiClass(class) = &expression.kind {
        work.charge(class.item_count(), expression.span.clone())?;
    }
    if let ExpressionKind::RawGroup(children) | ExpressionKind::Choice(children) = &expression.kind
    {
        for child in children {
            work.charge(1, child.span.clone())?;
            size(child, count, cap, work, _rule)?;
        }
    }
    Ok(())
}

fn translate_under(
    source: &str,
    options: &Options,
    _rule: Rule,
) -> Result<Translation, CompileError> {
    let ast = parse(source, &options.source).map_err(frontend)?;
    let work = Work {
        spent: 0,
        bound: options.max_lowering_work.min(MAX_LOWERING_WORK),
        _rule,
    };
    lower(ast, options, _rule, work, MATCH_PROFILE)
}
fn lower(
    ast: crate::Syntax,
    options: &Options,
    _rule: Rule,
    mut work: Work,
    profile: &'static str,
) -> Result<Translation, CompileError> {
    let mut count = 0usize;
    let before_size = work.spent;
    size(
        &ast.root,
        &mut count,
        options.max_ir_nodes.min(MAX_PIECES),
        &mut work,
        _rule,
    )?;
    if count == 0 {
        return Err(storage(ast.root.span.clone()));
    }
    // The sizing cost includes all nodes/edges/class items. Admit its matching
    // emission cost before reserving any candidate node/link/class storage.
    // Literals move; classes never expand into a node per possible codepoint.
    work.charge(work.spent - before_size, ast.root.span.clone())?;
    let reserve = count;
    #[cfg(test)]
    let reserve = if _rule == Rule::RefuseNodes {
        usize::MAX
    } else {
        reserve
    };
    let mut nodes = Vec::new();
    nodes
        .try_reserve_exact(reserve)
        .map_err(|_| storage(ast.root.span.clone()))?;
    let root = emit(ast.root, &mut nodes, _rule)?;
    let extent = options.scope.extent();
    #[cfg(test)]
    let extent = if _rule == Rule::WrongScope {
        Extent::Search
    } else {
        extent
    };
    Ok(Translation {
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
        profile,
        scope: options.scope,
    })
}

/// Postorder makes every ordinary child id precede its parent. Raw groups are
/// retained even when they have one child, so inspection keeps their spans.
fn emit(
    expression: Expression,
    nodes: &mut Vec<Node>,
    _rule: Rule,
) -> Result<NodeId, CompileError> {
    #[allow(unused_mut)]
    let mut span = Span {
        start: expression.span.start,
        end: expression.span.end,
    };
    let kind = match expression.kind {
        ExpressionKind::Literal(text) => {
            #[cfg(test)]
            if _rule == Rule::ShiftSpan {
                span.start += 1;
            }
            NodeKind::Literal {
                text,
                case: CaseMode::Exact,
            }
        }
        ExpressionKind::AsciiClass(class) => {
            let reserve = match &class {
                AsciiClass::List(items) => items.len(),
                AsciiClass::Range { .. } => 1,
            };
            #[cfg(test)]
            let reserve = if _rule == Rule::RefuseClassStorage {
                usize::MAX
            } else {
                reserve
            };
            let mut ranges: Vec<(u32, u32)> = Vec::new();
            ranges
                .try_reserve_exact(reserve)
                .map_err(|_| storage(span.start..span.end))?;
            match class {
                AsciiClass::Range { first, last } => {
                    ranges.push((u32::from(first), u32::from(last)))
                }
                AsciiClass::List(mut items) => {
                    // At most 63 distinct ASCII alphanumeric/underscore values.
                    // In-place ordering is bounded; coalescing makes the public
                    // candidate canonical before the core independently checks it.
                    items.sort_unstable();
                    for item in items {
                        let point = u32::from(item);
                        if let Some(last) = ranges.last_mut().filter(|last| last.1 + 1 == point) {
                            last.1 = point;
                        } else {
                            ranges.push((point, point));
                        }
                    }
                }
            }
            #[cfg(test)]
            if _rule == Rule::WrongClass {
                ranges[0].0 += 1;
            }
            #[cfg(test)]
            if _rule == Rule::NoncanonicalClass {
                ranges.reverse();
            }
            NodeKind::Set { ranges }
        }
        ExpressionKind::RawGroup(children) => {
            emit_links(children, nodes, span.start..span.end, false, _rule)?
        }
        ExpressionKind::Choice(children) => {
            emit_links(children, nodes, span.start..span.end, true, _rule)?
        }
    };
    let id = NodeId(nodes.len());
    nodes.push(Node { span, kind });
    Ok(id)
}

fn emit_links(
    children: Vec<Expression>,
    nodes: &mut Vec<Node>,
    span: Range<usize>,
    choice: bool,
    _rule: Rule,
) -> Result<NodeKind, CompileError> {
    let reserve = children.len();
    #[cfg(test)]
    let reserve = if _rule == Rule::RefuseLinks {
        usize::MAX
    } else {
        reserve
    };
    let mut links = Vec::new();
    links
        .try_reserve_exact(reserve)
        .map_err(|_| storage(span.clone()))?;
    for child in children {
        links.push(emit(child, nodes, _rule)?);
    }
    #[cfg(test)]
    if _rule == Rule::ReverseChildren {
        links.reverse();
    }
    #[cfg(test)]
    if _rule == Rule::BadChild {
        links[0] = NodeId(usize::MAX);
    }
    Ok(if choice {
        NodeKind::Choice(links)
    } else {
        NodeKind::Seq(links)
    })
}

#[cfg(test)]
mod tests;
