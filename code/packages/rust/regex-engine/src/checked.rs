//! # Checked SafeX compilation boundary
//!
//! This module is separate from the compatibility-oriented [`Regex`](crate::Regex)
//! API. A checked value can only be made by the budgeted compiler below; runtime
//! operations are added only when their own independent accounting is available.

use crate::{ast, program::Program};
use std::fmt;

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

/// A checked compilation failure. Invalid syntax and excluded syntax are distinct
/// from a resource ceiling; callers must not treat any of them as `NoMatch`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompileError {
    InvalidPattern {
        message: String,
        start: usize,
        end: usize,
    },
    Unsupported {
        feature: String,
        start: usize,
        end: usize,
    },
    ResourceLimitExceeded {
        resource: CompileResource,
    },
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPattern {
                message,
                start,
                end,
            } => {
                write!(f, "invalid pattern at {start}..{end}: {message}")
            }
            Self::Unsupported {
                feature,
                start,
                end,
            } => {
                write!(f, "unsupported {feature} at {start}..{end}")
            }
            Self::ResourceLimitExceeded { resource } => {
                write!(f, "compile resource limit exceeded: {resource:?}")
            }
        }
    }
}

impl std::error::Error for CompileError {}

/// A program accepted by the checked grammar and compile limits.
///
/// Fields are private and there is no conversion from the legacy regex API.
#[derive(Debug)]
pub struct CheckedPattern {
    // Read only by the separately metered runtime slice, which is intentionally
    // not part of this compile-only API yet.
    #[allow(dead_code)]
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

        // Check scalar-based workspace before syntax scanning allocates its
        // offset table or the parser allocates its source vector.
        let source_scalars = source.chars().count();
        let preprocessing_bytes = source_scalars
            .checked_mul(std::mem::size_of::<(usize, char)>())
            .ok_or_else(|| limit(CompileResource::ProgramBytes))?;
        if preprocessing_bytes > limits.max_program_bytes {
            return Err(limit(CompileResource::ProgramBytes));
        }
        let normalize_bound = source_scalars
            .checked_mul(16)
            .and_then(|n| n.checked_add(16))
            .ok_or_else(|| limit(CompileResource::ParseSteps))?;
        if normalize_bound >= limits.max_parse_steps {
            return Err(limit(CompileResource::ParseSteps));
        }
        // At most one leaf per source scalar, plus group/repeat/alternation and
        // concatenation wrappers. This upper bound is admitted before AST growth.
        let ast_bound = source_scalars
            .checked_mul(4)
            .and_then(|n| n.checked_add(1))
            .ok_or_else(|| limit(CompileResource::AstNodes))?;
        strict_syntax(source, limits.max_repeat)?;
        check_source_nesting(source, limits.max_nesting)?;
        if count_capture_groups(source) > limits.max_capture_groups {
            return Err(limit(CompileResource::CaptureGroups));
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
                n.checked_add(source_scalars.checked_mul(
                    std::mem::size_of::<(usize, char)>() + std::mem::size_of::<char>(),
                )?)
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
        )
        .map_err(|e| match e {
            ast::CheckedParseError::Resource(resource) => limit(match resource {
                ast::CheckedParseResource::ParseSteps => CompileResource::ParseSteps,
                ast::CheckedParseResource::AstNodes => CompileResource::AstNodes,
                ast::CheckedParseResource::NestingDepth => CompileResource::NestingDepth,
                ast::CheckedParseResource::ParserStorage => CompileResource::ProgramBytes,
            }),
            ast::CheckedParseError::Invalid(error) => CompileError::InvalidPattern {
                message: error.to_string(),
                start: 0,
                end: source.len(),
            },
            ast::CheckedParseError::Unsupported(error) => CompileError::Unsupported {
                feature: error.to_string(),
                start: 0,
                end: source.len(),
            },
        })?;
        if tree_depth(&tree) > limits.max_nesting {
            return Err(limit(CompileResource::NestingDepth));
        }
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
        .map_err(|error| match error {
            crate::program::CheckedCompileError::Instructions => {
                limit(CompileResource::Instructions)
            }
            crate::program::CheckedCompileError::CompileSteps => {
                limit(CompileResource::CompileSteps)
            }
            crate::program::CheckedCompileError::Invalid(error) => CompileError::InvalidPattern {
                message: error.to_string(),
                start: 0,
                end: source.len(),
            },
        })?;
        Ok(Self { program })
    }
}

fn limit(resource: CompileResource) -> CompileError {
    CompileError::ResourceLimitExceeded { resource }
}

/// A checked profile rejects unknown escapes instead of treating them as
/// escaped literals. This scanner is deliberately narrow: the compatibility
/// parser still owns grammar and diagnostics for accepted constructs.
fn strict_syntax(source: &str, max_repeat: u32) -> Result<(), CompileError> {
    let chars: Vec<(usize, char)> = source.char_indices().collect();
    let mut in_class = false;
    let mut class_items = 0usize;
    let mut trailing_unescaped_hyphen = false;
    let mut class_first_position = false;
    let mut i = 0;
    while i < chars.len() {
        let (byte, ch) = chars[i];
        match ch {
            '[' if !in_class => {
                in_class = true;
                class_items = 0;
                trailing_unescaped_hyphen = false;
                class_first_position = true;
            }
            ']' if in_class => {
                if class_items == 0 {
                    return Err(invalid_syntax("empty or leading-`]` class", byte, byte + 1));
                }
                if trailing_unescaped_hyphen {
                    return Err(invalid_syntax(
                        "unescaped trailing class hyphen",
                        chars[i - 1].0,
                        byte + 1,
                    ));
                }
                in_class = false;
            }
            ']' => return Err(invalid_syntax("unescaped `]`", byte, byte + 1)),
            '}' if !in_class => return Err(invalid_syntax("unescaped `}`", byte, byte + 1)),
            '-' if in_class && class_items == 0 => {
                return Err(invalid_syntax(
                    "unescaped leading class hyphen",
                    byte,
                    byte + 1,
                ));
            }
            '(' if !in_class && chars.get(i + 1).is_some_and(|entry| entry.1 == '?') => {
                if chars.get(i + 2).is_none_or(|entry| entry.1 != ':') {
                    return Err(CompileError::Unsupported {
                        feature: "inline flag or lookaround".into(),
                        start: byte,
                        end: chars
                            .get(i + 2)
                            .map_or(source.len(), |entry| entry.0 + entry.1.len_utf8()),
                    });
                }
            }
            '*' | '+' | '?' | '}' if chars.get(i + 1).is_some_and(|entry| entry.1 == '?') => {
                return Err(CompileError::Unsupported {
                    feature: "lazy quantifier".into(),
                    start: byte,
                    end: chars[i + 1].0 + 1,
                });
            }
            '*' | '+' | '?' | '}' if chars.get(i + 1).is_some_and(|entry| entry.1 == '+') => {
                return Err(CompileError::Unsupported {
                    feature: "possessive quantifier".into(),
                    start: byte,
                    end: chars[i + 1].0 + chars[i + 1].1.len_utf8(),
                });
            }
            '\\' => {
                let Some(&(_, escaped)) = chars.get(i + 1) else {
                    return Err(CompileError::InvalidPattern {
                        message: "trailing backslash".into(),
                        start: byte,
                        end: byte + 1,
                    });
                };
                let accepted = if in_class {
                    matches!(escaped, ']' | '\\' | '-' | '^')
                } else {
                    matches!(
                        escaped,
                        '.' | '*'
                            | '+'
                            | '?'
                            | '('
                            | ')'
                            | '['
                            | ']'
                            | '{'
                            | '}'
                            | '|'
                            | '^'
                            | '$'
                            | '\\'
                            | '-'
                    )
                };
                if !accepted {
                    let feature = if escaped.is_ascii_digit() {
                        "backreference"
                    } else {
                        "escape"
                    };
                    return Err(CompileError::Unsupported {
                        feature: feature.into(),
                        start: byte,
                        end: chars[i + 1].0 + escaped.len_utf8(),
                    });
                }
                if in_class {
                    class_items += 1;
                }
                if in_class {
                    trailing_unescaped_hyphen = false;
                    class_first_position = false;
                }
                i += 1;
            }
            '{' if !in_class => {
                let quantified_atom_precedes = i
                    .checked_sub(1)
                    .and_then(|p| chars.get(p))
                    .is_some_and(|(_, previous)| {
                        matches!(previous, '.' | '^' | '$' | ')' | ']')
                            || !matches!(
                                previous,
                                '.' | '^'
                                    | '$'
                                    | '|'
                                    | '?'
                                    | '*'
                                    | '+'
                                    | '{'
                                    | '}'
                                    | '('
                                    | '['
                                    | ']'
                                    | ')'
                                    | '\\'
                            )
                            || (i >= 2 && chars[i - 2].1 == '\\')
                    });
                if !quantified_atom_precedes {
                    return Err(invalid_syntax(
                        "repetition has no preceding atom",
                        byte,
                        byte + 1,
                    ));
                }
                let mut j = i + 1;
                let first_start = j;
                while chars.get(j).is_some_and(|entry| entry.1.is_ascii_digit()) {
                    j += 1;
                }
                let first_digits = j > first_start;
                if chars.get(j).is_some_and(|entry| entry.1 == ',') {
                    j += 1;
                    while chars.get(j).is_some_and(|entry| entry.1.is_ascii_digit()) {
                        j += 1;
                    }
                } else if !first_digits {
                    return Err(invalid_syntax("malformed repetition bound", byte, byte + 1));
                }
                if !chars.get(j).is_some_and(|entry| entry.1 == '}') {
                    return Err(invalid_syntax(
                        "malformed repetition bound",
                        byte,
                        chars
                            .get(j)
                            .map_or(source.len(), |entry| entry.0 + entry.1.len_utf8()),
                    ));
                }
                if !first_digits {
                    return Err(invalid_syntax(
                        "repetition minimum is missing",
                        byte,
                        chars[j].0 + 1,
                    ));
                }
                i = j;
            }
            '-' if in_class => {
                class_items += 1;
                trailing_unescaped_hyphen = true;
                class_first_position = false;
            }
            '^' if in_class && class_first_position => {
                class_first_position = false;
            }
            _ if in_class => {
                class_items += 1;
                trailing_unescaped_hyphen = false;
                class_first_position = false;
            }
            _ => {}
        }
        i += 1;
    }
    // `parse_number` in the compatibility parser treats overflowing decimal
    // text as if it were not a quantifier. Reject that ambiguity before calling
    // it, so an overflowing bound cannot silently become literal syntax.
    if in_class {
        return Err(invalid_syntax(
            "unclosed character class",
            source.len().saturating_sub(1),
            source.len(),
        ));
    }
    let mut bounds_in_class = false;
    let mut bounds_escaped = false;
    for index in 0..chars.len() {
        let current = chars[index].1;
        if bounds_escaped {
            bounds_escaped = false;
            continue;
        }
        if current == '\\' {
            bounds_escaped = true;
            continue;
        }
        if current == '[' {
            bounds_in_class = true;
            continue;
        }
        if bounds_in_class && current == ']' {
            bounds_in_class = false;
            continue;
        }
        if bounds_in_class || current != '{' {
            continue;
        }
        let mut j = index + 1;
        let start = j;
        let mut value = 0u32;
        let mut overflow = false;
        while let Some((_, digit)) = chars.get(j).copied().filter(|(_, c)| c.is_ascii_digit()) {
            if let Some(next) = value
                .checked_mul(10)
                .and_then(|v| v.checked_add(digit as u32 - '0' as u32))
            {
                value = next;
            } else {
                overflow = true;
            }
            j += 1;
        }
        if start < j && matches!(chars.get(j).map(|pair| pair.1), Some('}' | ',')) {
            if overflow {
                return Err(CompileError::InvalidPattern {
                    message: "repetition bound overflows u32".into(),
                    start: chars[start].0,
                    end: chars[j - 1].0 + chars[j - 1].1.len_utf8(),
                });
            }
            if value > max_repeat {
                return Err(limit(CompileResource::RepeatBound));
            }
            if chars.get(j).is_some_and(|pair| pair.1 == ',') {
                j += 1;
                let max_start = j;
                let mut max_value = 0u32;
                while let Some((_, digit)) =
                    chars.get(j).copied().filter(|(_, c)| c.is_ascii_digit())
                {
                    max_value = max_value
                        .checked_mul(10)
                        .and_then(|v| v.checked_add(digit as u32 - '0' as u32))
                        .ok_or_else(|| CompileError::InvalidPattern {
                            message: "repetition bound overflows u32".into(),
                            start: chars[max_start].0,
                            end: chars[j].0 + digit.len_utf8(),
                        })?;
                    j += 1;
                }
                if max_start < j
                    && chars.get(j).is_some_and(|pair| pair.1 == '}')
                    && max_value > max_repeat
                {
                    return Err(limit(CompileResource::RepeatBound));
                }
            }
            continue;
        }
    }
    Ok(())
}

fn invalid_syntax(message: &str, start: usize, end: usize) -> CompileError {
    CompileError::InvalidPattern {
        message: message.into(),
        start,
        end,
    }
}

fn tree_depth(ast: &ast::Ast) -> usize {
    match ast {
        ast::Ast::Concat(nodes) | ast::Ast::Alternate(nodes) => {
            nodes.iter().map(tree_depth).max().unwrap_or(0)
        }
        ast::Ast::Repeat { inner, .. } | ast::Ast::Group { inner, .. } => 1 + tree_depth(inner),
        _ => 0,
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
                    return Err(limit(CompileResource::NestingDepth));
                }
            }
            ')' if !in_class => depth = depth.saturating_sub(1),
            _ => {}
        }
        let _ = byte;
    }
    Ok(())
}

fn count_capture_groups(source: &str) -> usize {
    let mut count = 0usize;
    let mut in_class = false;
    let mut escaped = false;
    let chars: Vec<char> = source.chars().collect();
    for (index, ch) in chars.iter().copied().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '[' if !in_class => in_class = true,
            ']' if in_class => in_class = false,
            '(' if !in_class && chars.get(index + 1) != Some(&'?') => count += 1,
            _ => {}
        }
    }
    count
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
                resource: CompileResource::SourceBytes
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
                resource: CompileResource::ParseSteps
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
                resource: CompileResource::AstNodes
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
                resource: CompileResource::NestingDepth
            }
        );
        let compile_exact = CompileLimits {
            max_compile_steps: 5,
            ..CompileLimits::default()
        };
        assert!(CheckedPattern::compile("a", compile_exact).is_ok());
        let compile_below = CompileLimits {
            max_compile_steps: 4,
            ..CompileLimits::default()
        };
        assert_eq!(
            CheckedPattern::compile("a", compile_below).unwrap_err(),
            CompileError::ResourceLimitExceeded {
                resource: CompileResource::CompileSteps
            }
        );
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
                resource: CompileResource::Instructions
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
            + std::mem::size_of::<(usize, char)>()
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
                resource: CompileResource::ProgramBytes
            }
        );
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
            + scalars * (std::mem::size_of::<(usize, char)>() + std::mem::size_of::<char>());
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
                resource: CompileResource::ProgramBytes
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
                resource: CompileResource::CaptureGroups
            }
        );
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
                resource: CompileResource::RepeatBound
            }
        );
    }

    #[test]
    fn legacy_api_keeps_compatibility_escape_behavior() {
        assert!(crate::Regex::new(r"\q").is_ok());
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
        assert!(matches!(
            CheckedPattern::compile("a{100001}", repeat),
            Err(CompileError::ResourceLimitExceeded {
                resource: CompileResource::UnsupportedConfiguration
            })
        ));
        let groups = CompileLimits {
            max_capture_groups: crate::program::MAX_GROUPS + 1,
            ..CompileLimits::default()
        };
        assert!(matches!(
            CheckedPattern::compile("(a)", groups),
            Err(CompileError::ResourceLimitExceeded {
                resource: CompileResource::UnsupportedConfiguration
            })
        ));
        let nesting = CompileLimits {
            max_nesting: ast::NEST_LIMIT as usize + 1,
            ..CompileLimits::default()
        };
        assert!(matches!(
            CheckedPattern::compile("a", nesting),
            Err(CompileError::ResourceLimitExceeded {
                resource: CompileResource::UnsupportedConfiguration
            })
        ));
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
        let rejected = format!(
            "{}a{}",
            "(".repeat(ast::NEST_LIMIT as usize + 1),
            ")".repeat(ast::NEST_LIMIT as usize + 1)
        );
        assert!(matches!(
            CheckedPattern::compile(&rejected, limits),
            Err(CompileError::ResourceLimitExceeded {
                resource: CompileResource::NestingDepth
            })
        ));
    }
}
