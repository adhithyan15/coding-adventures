//! P0c extends the literal bridge with positive ASCII sets, not regex transpilation.
//! The shared grammar establishes source structure; literal values become
//! public literal/set IR nodes with their original spans. Only the VM's checked constructor
//! may turn that description into an executable pattern.
use crate::{
    classes::{self, Atom},
    diagnostic, Category, Diagnostic, Phase, SourceLimits, MAX_PIECES,
};
use safex_vm::ir::{
    AmbiguityPolicy, CaseMode, MatchPolicy, Node, Policies, ScopePolicy, Span, IR_VERSION,
};
use safex_vm::{CheckedPattern, Extent, Limits, MatchError, NodeId, NodeKind, Pattern};
use std::ops::Range;

pub const MATCH_PROFILE: &str = "pomsky-v0.12.0-p0c-ascii-set-cpu";

/// Scope constrains the computation before it runs, rather than filtering the
/// first returned match. Unsupported per-line semantics cannot be requested.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    WholeText,
    AtStart,
    Search,
}
impl Scope {
    fn extent(self) -> Extent {
        match self {
            Self::WholeText => Extent::WholeText,
            Self::AtStart => Extent::AtStart,
            Self::Search => Extent::Search,
        }
    }
}

/// Source, translation and VM budgets are independent caller inputs.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub source: SourceLimits,
    pub vm: Limits,
    pub scope: Scope,
    /// Includes every literal/set atom and a sequence root when one is needed.
    pub max_ir_nodes: usize,
    /// Written class items across the complete source, including duplicates.
    pub max_class_items: usize,
    /// Canonical emitted ranges across every class, before IR allocation.
    pub max_class_ranges: usize,
    /// Shared conversion, decoded-byte, ASCII membership and IR work ledger.
    pub max_translation_work: usize,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            source: SourceLimits::default(),
            vm: Limits::default(),
            scope: Scope::WholeText,
            max_ir_nodes: 4096,
            max_class_items: 4096,
            max_class_ranges: 4096,
            max_translation_work: 256 * 1024,
        }
    }
}

/// Public IR is an inert candidate, never an executable certificate.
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
            Self::Frontend(error) => error.code,
            Self::Core(error) => error.id.as_str(),
        }
    }
    pub fn profile(&self) -> &'static str {
        MATCH_PROFILE
    }
    pub fn span(&self) -> Range<usize> {
        match self {
            Self::Frontend(error) => error.span.clone(),
            Self::Core(error) => error.span.map_or(0..0, |s| s.start..s.end),
        }
    }
}
impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Frontend(error) => error.fmt(f),
            Self::Core(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for CompileError {}

fn frontend(mut error: Diagnostic) -> CompileError {
    error.profile = MATCH_PROFILE;
    CompileError::Frontend(error)
}
fn lower_error(
    code: &'static str,
    category: Category,
    span: Range<usize>,
    message: &'static str,
) -> CompileError {
    frontend(diagnostic(code, category, Phase::Lowering, span, message))
}

/// A CPU pattern with only Boolean/selected-span Pomsky operations qualified.
/// Generic core operations retain the core contract, not extra dialect claims.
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
        self.checked.find(text).map(|one| one.map(|m| m.span))
    }
    pub fn translation(&self) -> &Translation {
        &self.translation
    }
    pub fn checked(&self) -> &CheckedPattern {
        &self.checked
    }
}

/// Translate unchanged admitted source into target-independent candidate IR.
pub fn translate(source: &str, options: &Options) -> Result<Translation, CompileError> {
    translate_rule(source, options, Rule::Sound)
}

/// Always enter the checked VM constructor; syntax success is insufficient.
///
/// ```
/// use safex_pomsky::{compile, Options, Scope};
/// let pattern = compile("'hello' '🙂'", &Options { scope: Scope::Search, ..Options::default() }).unwrap();
/// assert_eq!(pattern.find("xhello🙂!"), Ok(Some(1..10)));
/// ```
pub fn compile(source: &str, options: &Options) -> Result<CompiledPattern, CompileError> {
    compile_rule(source, options, Rule::Sound)
}
fn compile_rule(
    source: &str,
    options: &Options,
    rule: Rule,
) -> Result<CompiledPattern, CompileError> {
    let translation = translate_rule(source, options, rule)?;
    let checked =
        CheckedPattern::compile(&translation.pattern, options.vm).map_err(|mut error| {
            // A whole-program refusal still points to the caller's source. Never
            // discard its typed core diagnostic or reinterpret refusal as no-match.
            error.span.get_or_insert(Span {
                start: 0,
                end: source.len(),
            });
            CompileError::Core(error)
        })?;
    Ok(CompiledPattern {
        checked,
        translation,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rule {
    Sound,
    #[cfg(test)]
    WrongScope,
    #[cfg(test)]
    ReverseSequence,
    #[cfg(test)]
    OmitBudget,
    #[cfg(test)]
    BadChild,
    #[cfg(test)]
    RefuseStorage,
    #[cfg(test)]
    RefuseSequenceStorage,
    #[cfg(test)]
    OmitCrEmission,
    #[cfg(test)]
    AllCrAsLf,
    #[cfg(test)]
    BadUtf8,
}

fn translate_rule(
    source: &str,
    options: &Options,
    _rule: Rule,
) -> Result<Translation, CompileError> {
    let (atoms, mut work) = classes::parse(source, options).map_err(frontend)?;
    let count = atoms.len();
    let needed = count.saturating_add(usize::from(count > 1));
    let budget = options.max_ir_nodes.min(MAX_PIECES);
    let fits = count > 0 && needed <= budget;
    #[cfg(test)]
    let fits = fits || _rule == Rule::OmitBudget;
    if !fits {
        return Err(lower_error(
            "SFX-POM-009",
            Category::AnalysisLimit,
            0..source.len(),
            "IR node budget exceeded",
        ));
    }
    if let Some(empty) = atoms.iter().find_map(|atom| match atom {
        Atom::Literal(l) if l.value.is_empty() => Some(l),
        _ => None,
    }) {
        return Err(lower_error(
            "SFX-POM-010",
            Category::UnsupportedSemantics,
            empty.span.clone(),
            "empty literals are outside the P0b semantic profile",
        ));
    }
    work.charge(
        needed.saturating_add(if count > 1 { count } else { 0 }),
        0..source.len(),
    )
    .map_err(frontend)?;
    let reserve = needed;
    #[cfg(test)]
    let reserve = if _rule == Rule::RefuseStorage {
        usize::MAX
    } else {
        reserve
    };
    let mut nodes = Vec::new();
    nodes.try_reserve_exact(reserve).map_err(|_| {
        lower_error(
            "SFX-POM-008",
            Category::CoreRefusal,
            0..source.len(),
            "IR storage refused",
        )
    })?;
    for atom in atoms {
        let span = atom.span();
        let kind = match atom {
            Atom::Literal(literal) => NodeKind::Literal {
                text: emitted_literal(literal.value, &literal.span, _rule)?,
                case: CaseMode::Exact,
            },
            Atom::Set { ranges, .. } => NodeKind::Set { ranges },
        };
        nodes.push(Node {
            span: Span {
                start: span.start,
                end: span.end,
            },
            kind,
        });
    }
    let root = if count == 1 {
        NodeId(0)
    } else {
        let mut children = Vec::new();
        let reserve = count;
        #[cfg(test)]
        let reserve = if _rule == Rule::RefuseSequenceStorage {
            usize::MAX
        } else {
            reserve
        };
        children.try_reserve_exact(reserve).map_err(|_| {
            lower_error(
                "SFX-POM-008",
                Category::CoreRefusal,
                0..source.len(),
                "IR sequence storage refused",
            )
        })?;
        children.extend((0..count).map(NodeId));
        #[cfg(test)]
        if _rule == Rule::ReverseSequence {
            children.reverse();
        }
        #[cfg(test)]
        if _rule == Rule::BadChild {
            children[0] = NodeId(count);
        }
        nodes.push(Node {
            span: Span {
                start: 0,
                end: source.len(),
            },
            kind: NodeKind::Seq(children),
        });
        NodeId(count)
    };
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
        profile: MATCH_PROFILE,
        scope: options.scope,
    })
}

#[cfg(test)]
mod tests;

/// The pinned foreign compiler rewrites CR during each literal's codegen,
/// after quote decoding. This state resets per literal, not per sequence.
/// Reuse owned UTF-8 storage: only ASCII CR/LF bytes change or disappear, so
/// copied multibyte scalars stay intact and the output never grows. The
/// consumed next scalar can be copied bytewise because its UTF-8 continuation
/// bytes can never equal ASCII CR/LF. A consumed second CR is copied unchanged.
fn emitted_literal(
    value: String,
    span: &Range<usize>,
    _rule: Rule,
) -> Result<String, CompileError> {
    #[cfg(test)]
    if _rule == Rule::OmitCrEmission {
        return Ok(value);
    }
    #[cfg(test)]
    if _rule == Rule::AllCrAsLf {
        return Ok(value.replace('\r', "\n"));
    }
    let mut bytes = value.into_bytes();
    let mut written = 0;
    let mut consumed = false;
    for read in 0..bytes.len() {
        let byte = bytes[read];
        if consumed {
            consumed = false;
            if byte == b'\n' {
                continue;
            }
            bytes[written] = byte;
        } else if byte == b'\r' {
            bytes[written] = b'\n';
            consumed = true;
        } else {
            bytes[written] = byte;
        }
        written += 1;
    }
    bytes.truncate(written);
    #[cfg(test)]
    if _rule == Rule::BadUtf8 {
        if let Some(first) = bytes.first_mut() {
            *first = 0xff;
        }
    }
    String::from_utf8(bytes).map_err(|_| {
        lower_error(
            "SFX-POM-008",
            Category::CoreRefusal,
            span.clone(),
            "literal emission produced invalid UTF-8",
        )
    })
}
