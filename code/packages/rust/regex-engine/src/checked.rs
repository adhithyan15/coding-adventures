//! # Checked SafeX compilation boundary
//!
//! This module is separate from the compatibility-oriented [`Regex`](crate::Regex)
//! API. A checked value can only be made by the budgeted compiler below; runtime
//! operations are added only when their own independent accounting is available.

use crate::{ast, program::Program};
use std::fmt;

pub(crate) mod runtime;
pub use runtime::{MatchError, MatchLimits, MatchMode};

/// Independent compile-time resource ceilings for checked patterns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompileLimits {
    /// UTF-8 bytes in the source, checked before collecting Unicode scalars.
    pub max_source_bytes: usize,
    /// Checked preprocessing, parser inspections, and class normalization steps.
    pub max_parse_steps: usize,
    /// AST nodes, charged before storing a node.
    pub max_ast_nodes: usize,
    /// Group nesting depth.
    pub max_nesting: usize,
    /// Capturing groups retained by the compiled VM representation.
    pub max_capture_groups: usize,
    /// Largest minimum or maximum repetition bound.
    pub max_repeat: u32,
    /// Compiler actions, including AST visits and emitted instructions.
    pub max_compile_steps: usize,
    /// Emitted VM instructions.
    pub max_instructions: usize,
    /// Conservative compiled storage estimate in bytes.
    pub max_program_bytes: usize,
}

impl Default for CompileLimits {
    fn default() -> Self {
        Self {
            max_source_bytes: 4_096,
            max_parse_steps: 67_108_864,
            max_ast_nodes: 16_384,
            max_nesting: 64,
            max_capture_groups: 256,
            max_repeat: 100_000,
            max_compile_steps: 65_536,
            max_instructions: 8_192,
            max_program_bytes: 4_194_304,
        }
    }
}

/// The independently metered compile resource which was exhausted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompileResource {
    SourceBytes,
    ParseSteps,
    AstNodes,
    NestingDepth,
    CaptureGroups,
    RepeatBound,
    CompileSteps,
    Instructions,
    ProgramBytes,
    UnsupportedConfiguration,
}

/// Stable identifier for a checked-pattern diagnostic class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticId {
    SourceSyntax,
    UnsupportedBackreference,
    UnsupportedLookaround,
    UnsupportedConstruct,
    UnsupportedEscape,
    InvalidClassOrBound,
    SourceBytesLimit,
    ParseLimit,
    RepeatLimit,
    CompileLimit,
    CompilerInvariant,
}

impl DiagnosticId {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SourceSyntax => "SFX-SRC-001",
            Self::UnsupportedBackreference => "SFX-REJ-001",
            Self::UnsupportedLookaround => "SFX-REJ-002",
            Self::UnsupportedConstruct => "SFX-REJ-003",
            Self::UnsupportedEscape => "SFX-REJ-004",
            Self::InvalidClassOrBound => "SFX-REJ-005",
            Self::SourceBytesLimit => "SFX-LIM-001",
            Self::ParseLimit => "SFX-LIM-002",
            Self::RepeatLimit => "SFX-LIM-003",
            Self::CompileLimit => "SFX-LIM-004",
            Self::CompilerInvariant => "SFX-INT-001",
        }
    }
}

/// Half-open UTF-8 byte interval in the source passed to `compile`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceSpan {
    pub start_byte: usize,
    pub end_byte: usize,
}

/// A checked compilation failure. Invalid syntax and excluded syntax are distinct
/// from a resource ceiling; callers must not treat any of them as `NoMatch`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompileError {
    InvalidPattern {
        message: String,
        start: usize,
        end: usize,
        diagnostic_id: DiagnosticId,
        span: Option<SourceSpan>,
    },
    Unsupported {
        feature: String,
        start: usize,
        end: usize,
        diagnostic_id: DiagnosticId,
        span: Option<SourceSpan>,
    },
    ResourceLimitExceeded {
        resource: CompileResource,
        diagnostic_id: DiagnosticId,
        span: Option<SourceSpan>,
    },
    CompilerInvariant {
        diagnostic_id: DiagnosticId,
    },
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPattern {
                message,
                start,
                end,
                diagnostic_id,
                ..
            } => {
                write!(
                    f,
                    "{}: invalid pattern at {start}..{end}: {message}",
                    diagnostic_id.as_str()
                )
            }
            Self::Unsupported {
                feature,
                start,
                end,
                diagnostic_id,
                ..
            } => {
                write!(
                    f,
                    "{}: unsupported {feature} at {start}..{end}",
                    diagnostic_id.as_str()
                )
            }
            Self::ResourceLimitExceeded {
                resource,
                diagnostic_id,
                ..
            } => {
                write!(
                    f,
                    "{}: compile resource limit exceeded: {resource:?}",
                    diagnostic_id.as_str()
                )
            }
            Self::CompilerInvariant { diagnostic_id } => {
                write!(
                    f,
                    "{}: checked compiler invariant violated",
                    diagnostic_id.as_str()
                )
            }
        }
    }
}

impl std::error::Error for CompileError {}

impl CompileError {
    pub const fn diagnostic_id(&self) -> DiagnosticId {
        match self {
            Self::InvalidPattern { diagnostic_id, .. }
            | Self::Unsupported { diagnostic_id, .. }
            | Self::ResourceLimitExceeded { diagnostic_id, .. } => *diagnostic_id,
            Self::CompilerInvariant { diagnostic_id } => *diagnostic_id,
        }
    }

    pub const fn source_span(&self) -> Option<SourceSpan> {
        match self {
            Self::InvalidPattern { span, .. }
            | Self::Unsupported { span, .. }
            | Self::ResourceLimitExceeded { span, .. } => *span,
            Self::CompilerInvariant { .. } => None,
        }
    }
}

/// A program accepted by the checked grammar and compile limits.
///
/// Fields are private and there is no conversion from the legacy regex API.
#[derive(Debug)]
pub struct CheckedPattern {
    program: Program,
}

impl CheckedPattern {
    /// Parse and compile `source` under independently configured limits.
    pub fn compile(source: &str, limits: CompileLimits) -> Result<Self, CompileError> {
        // The compatibility parser/compiler retain their documented hard caps.
        // Reject configurations that advertise larger values rather than
        // letting those implementation caps surface as syntax failures.
        if limits.max_repeat > ast::REPEAT_LIMIT
            || limits.max_capture_groups > crate::program::MAX_GROUPS
            || limits.max_nesting > ast::NEST_LIMIT as usize
        {
            return Err(limit(CompileResource::UnsupportedConfiguration));
        }
        // This is the first allocation boundary: do not decode or copy source
        // until its original UTF-8 byte length has passed the caller's budget.
        if source.len() > limits.max_source_bytes {
            return Err(limit(CompileResource::SourceBytes));
        }

        // Charge a conservative preprocessing bound from the already checked
        // UTF-8 byte length before scanning the source to count scalars. The
        // parser later receives only the remainder after this fixed charge.
        let normalize_bound = source
            .len()
            .checked_mul(16)
            .and_then(|n| n.checked_add(16))
            .ok_or_else(|| limit(CompileResource::ParseSteps))?;
        if normalize_bound >= limits.max_parse_steps {
            return Err(limit(CompileResource::ParseSteps));
        }

        // Check exact scalar-based workspace before the parser allocates its
        // scalar vector and byte-offset table.
        let source_scalars = source.chars().count();
        let preprocessing_bytes = source_scalars
            .checked_mul(std::mem::size_of::<char>() + std::mem::size_of::<usize>())
            .and_then(|bytes| bytes.checked_add(std::mem::size_of::<usize>()))
            .ok_or_else(|| limit(CompileResource::ProgramBytes))?;
        if preprocessing_bytes > limits.max_program_bytes {
            return Err(limit(CompileResource::ProgramBytes));
        }
        // At most one leaf per source scalar, plus group/repeat/alternation and
        // concatenation wrappers. This upper bound is admitted before AST growth.
        let ast_bound = source_scalars
            .checked_mul(4)
            .and_then(|n| n.checked_add(1))
            .ok_or_else(|| limit(CompileResource::AstNodes))?;
        check_source_nesting(source, limits.max_nesting)?;
        if let Some(span) = first_capture_group_over_limit(source, limits.max_capture_groups) {
            return Err(limit_at(CompileResource::CaptureGroups, Some(span)));
        }

        // Bound peak owned storage before building either AST or bytecode. Each
        // emitted instruction is charged 128 bytes (including geometric Vec
        // growth), AST nodes include vector spare capacity, and explicit ranges
        // include parser sort/merge buffers and instruction payload copies.
        let range_bound = class_range_bound(source)?;
        let storage_bound = limits
            .max_instructions
            .checked_mul(128)
            .and_then(|n| {
                n.checked_add(ast_bound.checked_mul(std::mem::size_of::<ast::Ast>() * 2)?)
            })
            .and_then(|n| {
                n.checked_add(range_bound.checked_mul(std::mem::size_of::<ast::ClassRange>() * 3)?)
            })
            .and_then(|n| {
                let slots = limits.max_capture_groups.checked_mul(2)?.checked_add(2)?;
                n.checked_add(slots.checked_mul(std::mem::size_of::<usize>())?)
            })
            .and_then(|n| {
                n.checked_add(
                    source_scalars
                        .checked_mul(std::mem::size_of::<char>() + std::mem::size_of::<usize>())?,
                )
                .and_then(|n| n.checked_add(std::mem::size_of::<usize>()))
            })
            .ok_or_else(|| limit(CompileResource::ProgramBytes))?;
        if storage_bound > limits.max_program_bytes {
            return Err(limit(CompileResource::ProgramBytes));
        }
        // This envelope bounds parser storage before AST construction. The
        // expansion-weighted class payload is charged after parse and before
        // the compiler clones those ranges into instructions.

        let parse_limit = limits.max_parse_steps - normalize_bound;
        let (tree, groups, flags) = ast::parse_checked(
            source,
            parse_limit,
            limits.max_ast_nodes,
            limits.max_nesting,
            limits.max_repeat,
        )
        .map_err(|e| match e {
            ast::CheckedParseError::Resource { resource, span } => {
                let resource = match resource {
                    ast::CheckedParseResource::ParseSteps => CompileResource::ParseSteps,
                    ast::CheckedParseResource::AstNodes => CompileResource::AstNodes,
                    ast::CheckedParseResource::NestingDepth => CompileResource::NestingDepth,
                    ast::CheckedParseResource::RepeatBound => CompileResource::RepeatBound,
                    ast::CheckedParseResource::ParserStorage => CompileResource::ProgramBytes,
                };
                limit_at(
                    resource,
                    span.map(|span| SourceSpan {
                        start_byte: span.start_byte,
                        end_byte: span.end_byte,
                    }),
                )
            }
            ast::CheckedParseError::Invalid { kind, span } => CompileError::InvalidPattern {
                message: match kind {
                    ast::CheckedInvalidKind::SourceSyntax => "malformed pattern syntax".into(),
                    ast::CheckedInvalidKind::ClassOrBound => {
                        "malformed class or repetition bound".into()
                    }
                },
                start: span.start_byte,
                end: span.end_byte,
                diagnostic_id: match kind {
                    ast::CheckedInvalidKind::SourceSyntax => DiagnosticId::SourceSyntax,
                    ast::CheckedInvalidKind::ClassOrBound => DiagnosticId::InvalidClassOrBound,
                },
                span: Some(SourceSpan {
                    start_byte: span.start_byte,
                    end_byte: span.end_byte,
                }),
            },
            ast::CheckedParseError::Unsupported {
                feature,
                kind,
                span,
            } => CompileError::Unsupported {
                feature: feature.into(),
                start: span.start_byte,
                end: span.end_byte,
                diagnostic_id: match kind {
                    ast::CheckedUnsupportedKind::Backreference => {
                        DiagnosticId::UnsupportedBackreference
                    }
                    ast::CheckedUnsupportedKind::Lookaround => DiagnosticId::UnsupportedLookaround,
                    ast::CheckedUnsupportedKind::Construct => DiagnosticId::UnsupportedConstruct,
                    ast::CheckedUnsupportedKind::Escape => DiagnosticId::UnsupportedEscape,
                },
                span: Some(SourceSpan {
                    start_byte: span.start_byte,
                    end_byte: span.end_byte,
                }),
            },
        })?;
        if repeat_limit_exceeded(&tree, limits.max_repeat) {
            return Err(limit(CompileResource::RepeatBound));
        }
        let weighted_ranges = weighted_class_ranges(&tree)?;
        let compiled_bytes = storage_bound
            .checked_add(
                weighted_ranges
                    .checked_mul(std::mem::size_of::<ast::ClassRange>() * 2)
                    .ok_or_else(|| limit(CompileResource::ProgramBytes))?,
            )
            .ok_or_else(|| limit(CompileResource::ProgramBytes))?;
        if compiled_bytes > limits.max_program_bytes {
            return Err(limit(CompileResource::ProgramBytes));
        }
        let program = crate::program::compile_checked(
            &tree,
            groups,
            flags,
            limits.max_compile_steps,
            limits.max_instructions,
        )
        .map_err(map_checked_compile_error)?;
        Ok(Self { program })
    }
}

fn map_checked_compile_error(error: crate::program::CheckedCompileError) -> CompileError {
    match error {
        crate::program::CheckedCompileError::Instructions => limit(CompileResource::Instructions),
        crate::program::CheckedCompileError::CompileSteps => limit(CompileResource::CompileSteps),
        crate::program::CheckedCompileError::Invariant => CompileError::CompilerInvariant {
            diagnostic_id: DiagnosticId::CompilerInvariant,
        },
    }
}

fn limit(resource: CompileResource) -> CompileError {
    limit_at(resource, None)
}

fn limit_at(resource: CompileResource, span: Option<SourceSpan>) -> CompileError {
    let diagnostic_id = match resource {
        CompileResource::SourceBytes => DiagnosticId::SourceBytesLimit,
        CompileResource::ParseSteps
        | CompileResource::AstNodes
        | CompileResource::NestingDepth
        | CompileResource::CaptureGroups => DiagnosticId::ParseLimit,
        CompileResource::RepeatBound => DiagnosticId::RepeatLimit,
        CompileResource::CompileSteps
        | CompileResource::Instructions
        | CompileResource::ProgramBytes
        | CompileResource::UnsupportedConfiguration => DiagnosticId::CompileLimit,
    };
    CompileError::ResourceLimitExceeded {
        resource,
        diagnostic_id,
        span,
    }
}

fn check_source_nesting(source: &str, max_depth: usize) -> Result<(), CompileError> {
    let mut depth = 0usize;
    let mut in_class = false;
    let mut escaped = false;
    for (byte, ch) in source.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '[' if !in_class => in_class = true,
            ']' if in_class => in_class = false,
            '(' if !in_class => {
                depth = depth
                    .checked_add(1)
                    .ok_or_else(|| limit(CompileResource::NestingDepth))?;
                if depth > max_depth {
                    return Err(limit_at(
                        CompileResource::NestingDepth,
                        Some(SourceSpan {
                            start_byte: byte,
                            end_byte: byte + ch.len_utf8(),
                        }),
                    ));
                }
            }
            ')' if !in_class => depth = depth.saturating_sub(1),
            _ => {}
        }
        let _ = byte;
    }
    Ok(())
}

fn first_capture_group_over_limit(source: &str, max_groups: usize) -> Option<SourceSpan> {
    let mut count = 0usize;
    let mut in_class = false;
    let mut escaped = false;
    let mut chars = source.char_indices().peekable();
    while let Some((byte, ch)) = chars.next() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '[' if !in_class => in_class = true,
            ']' if in_class => in_class = false,
            '(' if !in_class && chars.peek().map(|(_, next)| *next) != Some('?') => {
                count += 1;
                if count > max_groups {
                    return Some(SourceSpan {
                        start_byte: byte,
                        end_byte: byte + ch.len_utf8(),
                    });
                }
            }
            _ => {}
        }
    }
    None
}

fn class_range_bound(source: &str) -> Result<usize, CompileError> {
    let _ = source;
    Ok(source.chars().count())
}

fn repeat_limit_exceeded(ast: &ast::Ast, maximum: u32) -> bool {
    match ast {
        ast::Ast::Repeat {
            inner, min, max, ..
        } => {
            *min > maximum
                || max.is_some_and(|bound| bound > maximum)
                || repeat_limit_exceeded(inner, maximum)
        }
        ast::Ast::Concat(nodes) | ast::Ast::Alternate(nodes) => nodes
            .iter()
            .any(|node| repeat_limit_exceeded(node, maximum)),
        ast::Ast::Group { inner, .. } => repeat_limit_exceeded(inner, maximum),
        _ => false,
    }
}

fn weighted_class_ranges(ast: &ast::Ast) -> Result<usize, CompileError> {
    let fail = || limit(CompileResource::ProgramBytes);
    Ok(match ast {
        ast::Ast::Class(class) => class.ranges.len(),
        ast::Ast::Concat(nodes) | ast::Ast::Alternate(nodes) => {
            let mut total = 0usize;
            for node in nodes {
                total = total
                    .checked_add(weighted_class_ranges(node)?)
                    .ok_or_else(fail)?;
            }
            total
        }
        ast::Ast::Group { inner, .. } => weighted_class_ranges(inner)?,
        ast::Ast::Repeat {
            inner, min, max, ..
        } => {
            let copies = max.unwrap_or(min.saturating_add(1)).max(*min) as usize;
            weighted_class_ranges(inner)?
                .checked_mul(copies)
                .ok_or_else(fail)?
        }
        _ => 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_limits_accept_simple_pattern() {
        assert!(CheckedPattern::compile("^ab+$", CompileLimits::default()).is_ok());
    }

    #[test]
    fn source_limit_is_checked_before_parsing() {
        let limits = CompileLimits {
            max_source_bytes: 2,
            ..CompileLimits::default()
        };
        assert_eq!(
            CheckedPattern::compile("abc", limits).unwrap_err(),
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::SourceBytes,
                diagnostic_id: DiagnosticId::SourceBytesLimit,
                span: None,
            }
        );
    }

    #[test]
    fn source_and_parser_budget_boundaries_are_distinct() {
        let exact_source = CompileLimits {
            max_source_bytes: 1,
            ..CompileLimits::default()
        };
        assert!(CheckedPattern::compile("a", exact_source).is_ok());
        let exact_steps = CompileLimits {
            max_parse_steps: 40,
            ..CompileLimits::default()
        };
        assert!(CheckedPattern::compile("a", exact_steps).is_ok());
        let below_steps = CompileLimits {
            max_parse_steps: 39,
            ..CompileLimits::default()
        };
        assert_eq!(
            CheckedPattern::compile("a", below_steps).unwrap_err(),
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::ParseSteps,
                diagnostic_id: DiagnosticId::ParseLimit,
                span: None,
            }
        );
    }

    #[test]
    fn ast_nesting_compiler_and_instruction_budgets_fail_closed() {
        let ast_exact = CompileLimits {
            max_ast_nodes: 1,
            ..CompileLimits::default()
        };
        assert!(CheckedPattern::compile("a", ast_exact).is_ok());
        let ast_below = CompileLimits {
            max_ast_nodes: 0,
            ..CompileLimits::default()
        };
        assert_eq!(
            CheckedPattern::compile("a", ast_below).unwrap_err(),
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::AstNodes,
                diagnostic_id: DiagnosticId::ParseLimit,
                span: None,
            }
        );
        let nesting = CompileLimits {
            max_nesting: 1,
            ..CompileLimits::default()
        };
        assert!(CheckedPattern::compile("(a)", nesting).is_ok());
        let nesting_below = CompileLimits {
            max_nesting: 0,
            ..CompileLimits::default()
        };
        assert_eq!(
            CheckedPattern::compile("(a)", nesting_below).unwrap_err(),
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::NestingDepth,
                diagnostic_id: DiagnosticId::ParseLimit,
                span: Some(SourceSpan {
                    start_byte: 0,
                    end_byte: 1
                }),
            }
        );
        let compile_exact = CompileLimits {
            max_compile_steps: 11,
            ..CompileLimits::default()
        };
        assert!(CheckedPattern::compile("a", compile_exact).is_ok());
        let compile_below = CompileLimits {
            max_compile_steps: 10,
            ..CompileLimits::default()
        };
        assert_eq!(
            CheckedPattern::compile("a", compile_below).unwrap_err(),
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::CompileSteps,
                diagnostic_id: DiagnosticId::CompileLimit,
                span: None,
            }
        );
        let repeated_class_exact = CompileLimits {
            max_compile_steps: 24,
            ..CompileLimits::default()
        };
        assert!(CheckedPattern::compile("[a-b]{2,3}", repeated_class_exact).is_ok());
        let repeated_class_below = CompileLimits {
            max_compile_steps: 23,
            ..CompileLimits::default()
        };
        assert!(matches!(
            CheckedPattern::compile("[a-b]{2,3}", repeated_class_below),
            Err(CompileError::ResourceLimitExceeded {
                resource: CompileResource::CompileSteps,
                diagnostic_id: DiagnosticId::CompileLimit,
                span: None,
            })
        ));
        let zero_copy_exact = CompileLimits {
            max_compile_steps: 10,
            ..CompileLimits::default()
        };
        assert!(CheckedPattern::compile("a{0}", zero_copy_exact).is_ok());
        let zero_copy_below = CompileLimits {
            max_compile_steps: 9,
            ..CompileLimits::default()
        };
        assert!(matches!(
            CheckedPattern::compile("a{0}", zero_copy_below),
            Err(CompileError::ResourceLimitExceeded {
                resource: CompileResource::CompileSteps,
                diagnostic_id: DiagnosticId::CompileLimit,
                span: None,
            })
        ));
        let instruction_exact = CompileLimits {
            max_instructions: 4,
            ..CompileLimits::default()
        };
        assert!(CheckedPattern::compile("a", instruction_exact).is_ok());
        let instruction_below = CompileLimits {
            max_instructions: 3,
            ..CompileLimits::default()
        };
        assert_eq!(
            CheckedPattern::compile("a", instruction_below).unwrap_err(),
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::Instructions,
                diagnostic_id: DiagnosticId::CompileLimit,
                span: None,
            }
        );
    }

    #[test]
    fn program_memory_ceiling_is_preflighted_at_the_boundary() {
        let defaults = CompileLimits::default();
        let ast_bound = 5usize;
        let exact_bytes = defaults.max_instructions * 128
            + ast_bound * std::mem::size_of::<ast::Ast>() * 2
            + (defaults.max_capture_groups * 2 + 2) * std::mem::size_of::<usize>()
            + std::mem::size_of::<ast::ClassRange>() * 3
            + std::mem::size_of::<usize>() * 2
            + std::mem::size_of::<char>();
        let exact = CompileLimits {
            max_program_bytes: exact_bytes,
            ..defaults
        };
        assert!(CheckedPattern::compile("a", exact).is_ok());
        let below = CompileLimits {
            max_program_bytes: exact_bytes - 1,
            ..defaults
        };
        assert_eq!(
            CheckedPattern::compile("a", below).unwrap_err(),
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::ProgramBytes,
                diagnostic_id: DiagnosticId::CompileLimit,
                span: None,
            }
        );
    }

    #[test]
    fn scalar_and_byte_offset_storage_includes_the_sentinel_slot() {
        let defaults = CompileLimits::default();
        for source in ["", "é"] {
            let scalars = source.chars().count();
            let ast_bound = scalars * 4 + 1;
            let exact_bytes = defaults.max_instructions * 128
                + ast_bound * std::mem::size_of::<ast::Ast>() * 2
                + scalars * std::mem::size_of::<ast::ClassRange>() * 3
                + (defaults.max_capture_groups * 2 + 2) * std::mem::size_of::<usize>()
                + scalars * std::mem::size_of::<char>()
                + (scalars + 1) * std::mem::size_of::<usize>();
            let exact = CompileLimits {
                max_program_bytes: exact_bytes,
                ..defaults
            };
            assert!(CheckedPattern::compile(source, exact).is_ok(), "{source:?}");

            let one_byte_short = CompileLimits {
                max_program_bytes: exact_bytes - 1,
                ..defaults
            };
            assert_eq!(
                CheckedPattern::compile(source, one_byte_short).unwrap_err(),
                CompileError::ResourceLimitExceeded {
                    resource: CompileResource::ProgramBytes,
                    diagnostic_id: DiagnosticId::CompileLimit,
                    span: None,
                },
                "{source:?}"
            );
        }
    }

    #[test]
    fn repeated_class_ranges_are_charged_before_emission() {
        let defaults = CompileLimits::default();
        let source = "[az]{10}";
        let scalars = source.chars().count();
        let ast_bound = scalars * 4 + 1;
        let parser_storage = defaults.max_instructions * 128
            + ast_bound * std::mem::size_of::<ast::Ast>() * 2
            + scalars * std::mem::size_of::<ast::ClassRange>() * 3
            + (defaults.max_capture_groups * 2 + 2) * std::mem::size_of::<usize>()
            + scalars * (std::mem::size_of::<usize>() + std::mem::size_of::<char>())
            + std::mem::size_of::<usize>();
        let expanded_class_ranges = 20; // two non-adjacent ranges emitted ten times
        let exact_bytes =
            parser_storage + expanded_class_ranges * std::mem::size_of::<ast::ClassRange>() * 2;
        let exact = CompileLimits {
            max_program_bytes: exact_bytes,
            ..defaults
        };
        assert!(CheckedPattern::compile(source, exact).is_ok());
        let below = CompileLimits {
            max_program_bytes: exact_bytes - 1,
            ..defaults
        };
        assert_eq!(
            CheckedPattern::compile(source, below).unwrap_err(),
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::ProgramBytes,
                diagnostic_id: DiagnosticId::CompileLimit,
                span: None,
            }
        );
    }

    #[test]
    fn capture_group_limit_is_checked_before_parse() {
        let exact = CompileLimits {
            max_capture_groups: 1,
            ..CompileLimits::default()
        };
        assert!(CheckedPattern::compile("(a)", exact).is_ok());
        assert_eq!(
            CheckedPattern::compile("((a))", exact).unwrap_err(),
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::CaptureGroups,
                diagnostic_id: DiagnosticId::ParseLimit,
                span: Some(SourceSpan {
                    start_byte: 1,
                    end_byte: 2
                }),
            }
        );

        let exact_one_over = CompileLimits {
            max_capture_groups: 1,
            ..CompileLimits::default()
        };
        assert!(CheckedPattern::compile("(a)", exact_one_over).is_ok());
        for (source, span) in [
            (
                "(a)(b)",
                SourceSpan {
                    start_byte: 3,
                    end_byte: 4,
                },
            ),
            (
                "é(a)(b)",
                SourceSpan {
                    start_byte: 5,
                    end_byte: 6,
                },
            ),
        ] {
            let error = CheckedPattern::compile(source, exact_one_over).unwrap_err();
            assert!(matches!(
                error,
                CompileError::ResourceLimitExceeded {
                    resource: CompileResource::CaptureGroups,
                    ..
                }
            ));
            assert_eq!(error.source_span(), Some(span), "{source:?}");
        }

        let no_captures = CompileLimits {
            max_capture_groups: 0,
            ..CompileLimits::default()
        };
        for source in ["(?:a)", r"\(", "[(]"] {
            assert!(
                CheckedPattern::compile(source, no_captures).is_ok(),
                "{source:?}"
            );
        }
    }

    #[test]
    fn unknown_escape_and_backreference_are_unsupported() {
        for (source, feature) in [(r"\q", "escape"), (r"(a)\1", "backreference")] {
            assert!(matches!(
                CheckedPattern::compile(source, CompileLimits::default()),
                Err(CompileError::Unsupported { feature: found, .. }) if found == feature
            ));
        }
    }

    #[test]
    fn unknown_property_and_lookaround_are_unsupported_but_malformed_syntax_is_invalid() {
        assert!(matches!(
            CheckedPattern::compile(r"\p{NoSuchProperty}", CompileLimits::default()),
            Err(CompileError::Unsupported { .. })
        ));
        assert!(matches!(
            CheckedPattern::compile("(?=a)", CompileLimits::default()),
            Err(CompileError::Unsupported { .. })
        ));
        assert!(matches!(
            CheckedPattern::compile("[", CompileLimits::default()),
            Err(CompileError::InvalidPattern { .. })
        ));
        assert!(matches!(
            CheckedPattern::compile("a{999999999999999999999999}", CompileLimits::default()),
            Err(CompileError::InvalidPattern { .. })
        ));
    }

    #[test]
    fn checked_v0_rejects_legacy_shorthands_flags_boundaries_and_lazy_repeats() {
        for source in [r"\d", r"\bword\b", r"\p{Alphabetic}", "(?i)a", "a*?", "a*+"] {
            assert!(
                matches!(
                    CheckedPattern::compile(source, CompileLimits::default()),
                    Err(CompileError::Unsupported { .. })
                ),
                "{source:?}"
            );
        }
        assert!(CheckedPattern::compile(r"(?:ab|cd)[a-z]*^$.", CompileLimits::default()).is_ok());
    }

    #[test]
    fn repetition_minimum_has_its_own_configured_ceiling() {
        let exact = CompileLimits {
            max_repeat: 2,
            max_instructions: 32,
            max_program_bytes: 32_768,
            ..CompileLimits::default()
        };
        assert!(CheckedPattern::compile("a{2,}", exact).is_ok());
        assert_eq!(
            CheckedPattern::compile("a{3,}", exact).unwrap_err(),
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::RepeatBound,
                diagnostic_id: DiagnosticId::RepeatLimit,
                span: Some(SourceSpan {
                    start_byte: 1,
                    end_byte: 5
                }),
            }
        );
    }

    #[test]
    fn legacy_api_refuses_unknown_escapes_but_keeps_punctuation_ones() {
        // Since 0.7.0 both profiles refuse `\q`. The legacy profile still takes
        // escaped punctuation literally, which checked v0 does not (below).
        assert!(crate::Regex::new(r"\q").is_err());
        assert!(crate::Regex::new(r"\#").is_ok());
    }

    #[test]
    fn checked_v0_rejects_legacy_literal_fallbacks() {
        for source in [
            r"\#", r"\&", r"\~", "a{}", "{2}", "a]", "a}", "[]a]", "[a-]",
        ] {
            assert!(
                CheckedPattern::compile(source, CompileLimits::default()).is_err(),
                "checked v0 accepted {source:?}"
            );
        }
        assert!(CheckedPattern::compile(r"\#", CompileLimits::default()).is_err());
        assert!(CheckedPattern::compile(r"[a\-]", CompileLimits::default()).is_ok());
        assert!(CheckedPattern::compile("[^^]", CompileLimits::default()).is_ok());
        assert!(crate::Regex::new(r"\#").is_ok());
    }

    #[test]
    fn checked_rejects_limit_configs_above_engine_hard_caps() {
        let repeat = CompileLimits {
            max_repeat: ast::REPEAT_LIMIT + 1,
            ..CompileLimits::default()
        };
        let repeat_error = CheckedPattern::compile("a{100001}", repeat).unwrap_err();
        assert!(matches!(
            &repeat_error,
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::UnsupportedConfiguration,
                ..
            }
        ));
        assert_eq!(repeat_error.diagnostic_id(), DiagnosticId::CompileLimit);
        assert_eq!(repeat_error.source_span(), None);
        let groups = CompileLimits {
            max_capture_groups: crate::program::MAX_GROUPS + 1,
            ..CompileLimits::default()
        };
        let groups_error = CheckedPattern::compile("(a)", groups).unwrap_err();
        assert!(matches!(
            &groups_error,
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::UnsupportedConfiguration,
                ..
            }
        ));
        assert_eq!(groups_error.diagnostic_id(), DiagnosticId::CompileLimit);
        assert_eq!(groups_error.source_span(), None);
        let nesting = CompileLimits {
            max_nesting: ast::NEST_LIMIT as usize + 1,
            ..CompileLimits::default()
        };
        let nesting_error = CheckedPattern::compile("a", nesting).unwrap_err();
        assert!(matches!(
            &nesting_error,
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::UnsupportedConfiguration,
                ..
            }
        ));
        assert_eq!(nesting_error.diagnostic_id(), DiagnosticId::CompileLimit);
        assert_eq!(nesting_error.source_span(), None);
    }

    #[test]
    fn checked_parser_rejects_all_lazy_and_possessive_suffix_forms() {
        for source in [
            "a??", "a*?", "a+?", "a{1}?", "a{1,2}?", "a{1,}?", "a*+", "a{1,2}+", "a{1,}+",
        ] {
            assert!(
                matches!(
                    CheckedPattern::compile(source, CompileLimits::default()),
                    Err(CompileError::Unsupported { .. })
                ),
                "{source:?}"
            );
        }
        assert!(matches!(
            CheckedPattern::compile(")(?=a", CompileLimits::default()),
            Err(CompileError::InvalidPattern { .. })
        ));
        assert!(matches!(
            CheckedPattern::compile("(?=a", CompileLimits::default()),
            Err(CompileError::Unsupported { .. })
        ));
    }

    #[test]
    fn checked_parser_accepts_escaped_literals_and_exact_class_contexts() {
        for source in [
            r"\+?", r"\**", r"\??", r"\{{0}", r"\}{1}", r"[\-]", "[[a]", "[a^]",
        ] {
            assert!(
                CheckedPattern::compile(source, CompileLimits::default()).is_ok(),
                "{source:?}"
            );
        }
        for source in [r"[\--a]", "[]a]", "[-a]", "[a-]"] {
            assert!(
                matches!(
                    CheckedPattern::compile(source, CompileLimits::default()),
                    Err(CompileError::InvalidPattern { .. })
                ),
                "{source:?}"
            );
        }
    }

    #[test]
    fn checked_parser_keeps_an_unconditional_nesting_ceiling() {
        let shallow_group = CompileLimits {
            max_nesting: 1,
            ..CompileLimits::default()
        };
        assert!(CheckedPattern::compile("(a*)", shallow_group).is_ok());

        let limits = CompileLimits {
            max_nesting: ast::NEST_LIMIT as usize,
            ..CompileLimits::default()
        };
        let accepted = format!(
            "{}a{}",
            "(".repeat(ast::NEST_LIMIT as usize),
            ")".repeat(ast::NEST_LIMIT as usize)
        );
        assert!(CheckedPattern::compile(&accepted, limits).is_ok());
        let deepest_wrapped_ast = format!(
            "{}a{}",
            "(".repeat(ast::NEST_LIMIT as usize),
            ")*".repeat(ast::NEST_LIMIT as usize)
        );
        assert!(CheckedPattern::compile(&deepest_wrapped_ast, limits).is_ok());
        let rejected = format!(
            "{}a{}",
            "(".repeat(ast::NEST_LIMIT as usize + 1),
            ")".repeat(ast::NEST_LIMIT as usize + 1)
        );
        assert!(matches!(
            CheckedPattern::compile(&rejected, limits),
            Err(CompileError::ResourceLimitExceeded {
                resource: CompileResource::NestingDepth,
                ..
            })
        ));
    }

    #[test]
    fn diagnostics_pin_stable_ids_and_utf8_byte_spans() {
        assert!(CheckedPattern::compile("abc", CompileLimits::default()).is_ok());

        let cases = [
            (
                ")(?=a",
                DiagnosticId::SourceSyntax,
                SourceSpan {
                    start_byte: 0,
                    end_byte: 1,
                },
            ),
            (
                "(?=a)",
                DiagnosticId::UnsupportedLookaround,
                SourceSpan {
                    start_byte: 0,
                    end_byte: 3,
                },
            ),
            (
                "(?<=a)",
                DiagnosticId::UnsupportedLookaround,
                SourceSpan {
                    start_byte: 0,
                    end_byte: 4,
                },
            ),
            (
                r"\q",
                DiagnosticId::UnsupportedEscape,
                SourceSpan {
                    start_byte: 0,
                    end_byte: 2,
                },
            ),
            (
                "é\\q",
                DiagnosticId::UnsupportedEscape,
                SourceSpan {
                    start_byte: 2,
                    end_byte: 4,
                },
            ),
            (
                "a{}",
                DiagnosticId::InvalidClassOrBound,
                SourceSpan {
                    start_byte: 1,
                    end_byte: 3,
                },
            ),
            (
                "[z-a]",
                DiagnosticId::InvalidClassOrBound,
                SourceSpan {
                    start_byte: 1,
                    end_byte: 4,
                },
            ),
            (
                "(a",
                DiagnosticId::SourceSyntax,
                SourceSpan {
                    start_byte: 0,
                    end_byte: 1,
                },
            ),
            (
                "[",
                DiagnosticId::SourceSyntax,
                SourceSpan {
                    start_byte: 0,
                    end_byte: 1,
                },
            ),
            (
                "[]a]",
                DiagnosticId::InvalidClassOrBound,
                SourceSpan {
                    start_byte: 1,
                    end_byte: 2,
                },
            ),
            (
                "a{4294967296}",
                DiagnosticId::InvalidClassOrBound,
                SourceSpan {
                    start_byte: 1,
                    end_byte: 13,
                },
            ),
        ];
        for (source, id, span) in cases {
            let error = CheckedPattern::compile(source, CompileLimits::default()).unwrap_err();
            assert_eq!(error.diagnostic_id(), id, "{source:?}");
            assert_eq!(error.source_span(), Some(span), "{source:?}");
            match error {
                CompileError::InvalidPattern { start, end, .. }
                | CompileError::Unsupported { start, end, .. } => {
                    assert_eq!((start, end), (span.start_byte, span.end_byte));
                }
                other => panic!("expected source diagnostic for {source:?}, got {other:?}"),
            }
        }
        assert_eq!(
            DiagnosticId::UnsupportedBackreference.as_str(),
            "SFX-REJ-001"
        );
        assert_eq!(DiagnosticId::UnsupportedLookaround.as_str(), "SFX-REJ-002");
        assert_eq!(DiagnosticId::InvalidClassOrBound.as_str(), "SFX-REJ-005");
        for (source, expected_id) in [
            (r"\1", DiagnosticId::UnsupportedBackreference),
            (r"\k<name>", DiagnosticId::UnsupportedBackreference),
            ("(?P=name)", DiagnosticId::UnsupportedBackreference),
            ("a{1,2}?", DiagnosticId::UnsupportedEscape),
            ("a{1,2}+", DiagnosticId::UnsupportedConstruct),
            ("(?i)", DiagnosticId::UnsupportedEscape),
        ] {
            let error = CheckedPattern::compile(source, CompileLimits::default()).unwrap_err();
            assert!(matches!(error, CompileError::Unsupported { .. }));
            assert_eq!(error.diagnostic_id(), expected_id, "{source:?}");
            assert!(error.source_span().is_some(), "{source:?}");
        }
        assert_eq!(
            CheckedPattern::compile(r"\k<name>", CompileLimits::default())
                .unwrap_err()
                .source_span(),
            Some(SourceSpan {
                start_byte: 0,
                end_byte: 3
            })
        );
    }

    #[test]
    fn diagnostics_keep_resource_exhaustion_separate_and_span_source_limits() {
        let repetition = CompileLimits {
            max_repeat: 2,
            ..CompileLimits::default()
        };
        let error = CheckedPattern::compile("a{3}", repetition).unwrap_err();
        assert!(matches!(
            error,
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::RepeatBound,
                ..
            }
        ));
        assert_eq!(error.diagnostic_id(), DiagnosticId::RepeatLimit);
        assert_eq!(
            error.source_span(),
            Some(SourceSpan {
                start_byte: 1,
                end_byte: 4
            })
        );

        let parse_work = CompileLimits {
            max_parse_steps: 0,
            ..CompileLimits::default()
        };
        let error = CheckedPattern::compile("abc", parse_work).unwrap_err();
        assert!(matches!(
            error,
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::ParseSteps,
                ..
            }
        ));
        assert_eq!(error.diagnostic_id(), DiagnosticId::ParseLimit);
        assert_eq!(error.source_span(), None);

        let source_limit = CompileLimits {
            max_source_bytes: 2,
            ..CompileLimits::default()
        };
        let error = CheckedPattern::compile("abc", source_limit).unwrap_err();
        assert_eq!(error.diagnostic_id(), DiagnosticId::SourceBytesLimit);
        assert_eq!(error.source_span(), None);
    }

    #[test]
    fn compiler_invariant_is_a_span_free_internal_diagnostic() {
        let error = map_checked_compile_error(crate::program::CheckedCompileError::Invariant);
        assert_eq!(error.diagnostic_id(), DiagnosticId::CompilerInvariant);
        assert_eq!(error.diagnostic_id().as_str(), "SFX-INT-001");
        assert_eq!(error.source_span(), None);
        assert_eq!(
            error.to_string(),
            "SFX-INT-001: checked compiler invariant violated"
        );
        assert!(matches!(error, CompileError::CompilerInvariant { .. }));
    }
}
