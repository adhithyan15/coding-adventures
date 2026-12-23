//! # Parser — regular-expression text into an abstract syntax tree (AST)
//!
//! A regex like `a(b|c)*d` is first parsed into a tree describing its structure:
//! a literal `a`, followed by a *starred group* of the alternation `b|c`,
//! followed by a literal `d`. The [`compile`](crate::program) step then turns
//! that tree into bytecode for the matching VM.
//!
//! This parser handles the structural core of the syntax: literals, `.`, escapes
//! (`\d \w \s` and their negations, plus escaped metacharacters), character
//! classes `[...]`/`[^...]` with ranges, groups `(...)`/`(?:...)`, alternation
//! `|`, the quantifiers `* + ?` and `{m}`/`{m,}`/`{m,n}` (greedy or lazy), the
//! anchors `^ $ \A \z` (see [`Assertion`]), word boundaries `\b \B`, flag
//! groups (`(?m)`, `(?i-s:…)`), and code-point escapes
//! (`\x41`, `\u0041`, `\U{41}`; see [`HexKind`]). Character classes (`\d\w\s`,
//! `\p{Alphabetic|Mark|Nd}`) are Unicode-aware by default (backed by generated
//! tables in `crate::unicode_tables`); `(?-u)` selects the ASCII sets.

use std::fmt;

/// A parse error with a human-readable message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CheckedParseResource {
    ParseSteps,
    AstNodes,
    NestingDepth,
    RepeatBound,
    ParserStorage,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct CheckedParseSpan {
    pub start_byte: usize,
    pub end_byte: usize,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum CheckedInvalidKind {
    SourceSyntax,
    ClassOrBound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CheckedUnsupportedKind {
    Backreference,
    Lookaround,
    Construct,
    Escape,
}

#[derive(Debug)]
pub(crate) enum CheckedParseError {
    Invalid {
        kind: CheckedInvalidKind,
        span: CheckedParseSpan,
    },
    Unsupported {
        feature: &'static str,
        kind: CheckedUnsupportedKind,
        span: CheckedParseSpan,
    },
    Resource {
        resource: CheckedParseResource,
        span: Option<CheckedParseSpan>,
    },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "regex parse error: {}", self.0)
    }
}

/// One inclusive range of characters, e.g. `a-z` is `('a', 'z')`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClassRange {
    pub start: char,
    pub end: char,
}

/// A character class: a set of ranges, possibly negated (`[^...]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Class {
    pub negated: bool,
    pub ranges: Vec<ClassRange>,
}

/// An assertion is a zero-width condition on a position in the input.
///
/// ## The four anchors
///
/// An anchor consumes nothing; it only asks *where we are*. Without the `m`
/// (multi-line) flag, `^` and `$` mean the two ends of the whole text. Under
/// `(?m)` they mean the two ends of any *line*, and a line ends at `\n` and at
/// nothing else (`\r` is an ordinary character). `\A` and `\z` never change.
///
/// Take the text `"ab\ncd\n"`. Its positions are numbered between the
/// characters:
///
/// ```text
///    a   b   \n   c   d   \n
///  0   1   2    3   4   5    6
///  |       |    |       |    |
///  start   |    |       |    end
///          |    |       before the final \n
///          |    after a \n (middle)
///          before a \n (middle)
/// ```
///
/// | position              | `^` | `(?m)^` | `$` | `(?m)$` | `\A` | `\z` |
/// |-----------------------|-----|---------|-----|---------|------|------|
/// | 0, start of text      | yes | yes     | no  | no      | yes  | no   |
/// | 2, before a `\n`      | no  | no      | no  | yes     | no   | no   |
/// | 3, after a `\n`       | no  | yes     | no  | no      | no   | no   |
/// | 5, before final `\n`  | no  | no      | no  | yes     | no   | no   |
/// | 6, end of text        | no  | yes (*) | yes | yes     | no   | yes  |
///
/// (*) Position 6 is "after a `\n`" here because this text ends in one, so it
/// is the start of an empty last line. If the text did not end in `\n`, `(?m)^`
/// would not hold at the end (unless the text were empty, where start and end
/// are the same position and every anchor holds).
///
/// Note row 5: unlike Perl, plain `$` does **not** hold before a final `\n`.
/// The `regex` crate agrees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assertion {
    /// `\A`, or `^` without `(?m)` — the start of the input.
    StartText,
    /// `\z`, or `$` without `(?m)` — the end of the input.
    EndText,
    /// `^` under `(?m)` — the start of the input, or just after a `\n`.
    StartLine,
    /// `$` under `(?m)` — the end of the input, or just before a `\n`.
    EndLine,
    /// `\b` — a word boundary (Unicode word set by default; ASCII under `(?-u)`).
    WordBoundary,
    /// `\B` — a non-word-boundary.
    NotWordBoundary,
}

/// The parsed regular-expression tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ast {
    /// Matches the empty string.
    Empty,
    /// A single literal character.
    Literal(char),
    /// `.` — any character (whether it matches `\n` depends on the dot-all flag,
    /// applied at compile time).
    AnyChar,
    /// A character class (`[...]`, or an escape like `\d`).
    Class(Class),
    /// A zero-width assertion (`^ $ \A \z \b \B`).
    Assert(Assertion),
    /// A sequence: match each child in turn.
    Concat(Vec<Ast>),
    /// An alternation `a|b|c`: match any one child (tried left-to-right).
    Alternate(Vec<Ast>),
    /// A quantified sub-expression. `min`/`max` bound the repetition (`max =
    /// None` means unbounded); `greedy` chooses whether to prefer matching more
    /// (`*`) or fewer (`*?`) repetitions.
    Repeat {
        inner: Box<Ast>,
        min: u32,
        max: Option<u32>,
        greedy: bool,
    },
    /// A group. `capture` is `Some(n)` for a capturing group (the nth pair of
    /// parentheses, 1-based) or `None` for `(?:...)`.
    Group {
        inner: Box<Ast>,
        capture: Option<usize>,
    },
    /// A character-consuming atom (literal, class or `.`) that sits where the
    /// `i` or `s` flag differs from the flags [`parse`] returns, as in the `a`
    /// of `x(?i:a)`. It carries the values in force for this one atom. Only the
    /// legacy profile produces it.
    ///
    /// The `m` flag needs no such node: the parser resolves it on the spot by
    /// choosing which [`Assertion`] `^` or `$` becomes.
    Flagged {
        case_insensitive: bool,
        dot_all: bool,
        inner: Box<Ast>,
    },
}

/// The flags in force at one point of a pattern, mirroring the small subset of
/// the `regex` crate's flags this engine needs.
///
/// Flags are lexically scoped, like variables:
///
/// | written     | applies to                                           |
/// |-------------|------------------------------------------------------|
/// | `(?m)`      | from here to the end of the enclosing group          |
/// | `(?m:…)`    | inside these parentheses only                        |
/// | `(?-m)`     | turns `m` off, from here to the end of the group     |
/// | `(?i-m:…)`  | `i` on and `m` off, inside these parentheses only    |
///
/// "To the end of the enclosing group" crosses `|`: in `(?:a(?i)b|c)d` both `b`
/// and `c` ignore case, and `d` does not.
#[derive(Debug, Clone, Copy)]
pub struct Flags {
    pub case_insensitive: bool,
    pub dot_matches_new_line: bool,
    /// Unicode mode. **On by default**, matching the `regex` crate: `\d \w \s`
    /// are the Unicode classes and `\b` uses Unicode word characters. `(?-u)`
    /// switches them to the ASCII sets.
    pub unicode: bool,
    /// Multi-line mode: `^` and `$` also match at line breaks.
    pub multi_line: bool,
}

impl Default for Flags {
    fn default() -> Self {
        Flags {
            case_insensitive: false,
            dot_matches_new_line: false,
            unicode: true,
            multi_line: false,
        }
    }
}

/// Maximum group/alternation nesting depth. Past this the parser errors instead
/// of recursing, so a pathological pattern like `(((…(a)…)))` cannot overflow the
/// call stack. Matches the spirit of the `regex` crate's default `nest_limit`.
pub(crate) const NEST_LIMIT: u32 = 250;

/// Maximum repetition bound accepted in `{m}`/`{m,n}`. A pattern requesting more
/// (e.g. `a{4000000000}`) is rejected at parse time, so the compiler never tries
/// to expand billions of copies (a memory / CPU DoS).
pub(crate) const REPEAT_LIMIT: u32 = 100_000;

/// The most character-class ranges one parsed pattern may hold (legacy profile).
///
/// ## Why count ranges
///
/// A class is stored as a table of [`ClassRange`]s, 8 bytes each, and a short
/// escape can name a big table: `\w` is 2 bytes of pattern and roughly 800
/// ranges, or 6 KB. Each class *atom written in the pattern* owns one table in
/// the syntax tree, so a 64 KiB pattern of `\w` would hold about 25 million
/// ranges (200 MB). Capping the total at `2^22` holds that to 32 MiB.
///
/// ## Why this also bounds the compiled program
///
/// Repeating an atom does not repeat its table: the compiler makes at most one
/// shared copy per atom in the tree (see `program::SharedClass`). So:
///
/// ```text
///   tree tables     <= 2^22 ranges x 8 bytes = 32 MiB
///   program tables  <= 2^22 ranges x 8 bytes = 32 MiB
///   instructions    <= 200,000 x 24 bytes    = under 5 MiB
/// ```
///
/// The value leaves room for every pattern that fits in the length limit and is
/// built from Engram's widest glob atom, `[\p{Alphabetic}\p{Mark}\p{Nd}_]`.
pub(crate) const MAX_CLASS_RANGES: usize = 1 << 22;

/// While reading one bracket class, merge the ranges collected so far once
/// there are this many. `[\w\w\w…]` adds a whole table per item, so without
/// merging, one 64 KiB class would collect 25 million ranges before the final
/// merge, and the limit above would be checked too late to help.
const CLASS_COMPACT_AT: usize = 1 << 16;

/// Parse `pattern` into an [`Ast`], returning the tree, the number of capturing
/// groups, and the pattern's base flags.
///
/// `initial` holds the *builder's* flags, so that an inline flag can override
/// them (`(?-i)` under `case_insensitive(true)`). The returned [`Flags`] are
/// `initial` as modified by a `(?…)` group at the very start of the pattern.
/// Atoms under different `i`/`s` values are wrapped in [`Ast::Flagged`].
pub fn parse(pattern: &str, initial: Flags) -> Result<(Ast, usize, Flags), ParseError> {
    let mut p = Parser {
        chars: pattern.chars().collect(),
        byte_offsets: Vec::new(),
        pos: 0,
        group_count: 0,
        flags: initial,
        base: initial,
        max_steps: None,
        max_nodes: None,
        max_nesting: NEST_LIMIT as usize,
        steps: 0,
        nodes: 0,
        budget_failure: None,
        checked_profile: false,
        checked_failure: None,
        max_repeat: None,
        number_overflow: false,
        class_ranges: 0,
    };
    p.parse_all()
}

/// Checked-profile parser with source-inspection, AST-node and nesting budgets.
pub(crate) fn parse_checked(
    pattern: &str,
    max_steps: usize,
    max_nodes: usize,
    max_nesting: usize,
    max_repeat: u32,
) -> Result<(Ast, usize, Flags), CheckedParseError> {
    let scalar_count = pattern.chars().count();
    let mut chars = Vec::new();
    chars
        .try_reserve_exact(scalar_count)
        .map_err(|_| CheckedParseError::Resource {
            resource: CheckedParseResource::ParserStorage,
            span: None,
        })?;
    let mut byte_offsets = Vec::new();
    let offset_slots = scalar_count
        .checked_add(1)
        .ok_or(CheckedParseError::Resource {
            resource: CheckedParseResource::ParserStorage,
            span: None,
        })?;
    byte_offsets
        .try_reserve_exact(offset_slots)
        .map_err(|_| CheckedParseError::Resource {
            resource: CheckedParseResource::ParserStorage,
            span: None,
        })?;
    for (byte, scalar) in pattern.char_indices() {
        byte_offsets.push(byte);
        chars.push(scalar);
    }
    byte_offsets.push(pattern.len());
    let mut p = Parser {
        chars,
        byte_offsets,
        pos: 0,
        group_count: 0,
        flags: Flags::default(),
        base: Flags::default(),
        max_steps: Some(max_steps),
        max_nodes: Some(max_nodes),
        max_nesting,
        steps: 0,
        nodes: 0,
        budget_failure: None,
        checked_profile: true,
        checked_failure: None,
        max_repeat: Some(max_repeat),
        number_overflow: false,
        class_ranges: 0,
    };
    let parsed = p.parse_all();
    if let Some(resource) = p.budget_failure {
        return Err(CheckedParseError::Resource {
            resource,
            span: None,
        });
    }
    match parsed {
        Ok(tree) => Ok(tree),
        Err(_error) => match p.checked_failure {
            Some(CheckedFailureKind::Unsupported {
                feature,
                kind,
                span,
            }) => Err(CheckedParseError::Unsupported {
                feature,
                kind,
                span: p.byte_span(span),
            }),
            Some(CheckedFailureKind::Invalid { kind, span }) => Err(CheckedParseError::Invalid {
                kind,
                span: p.byte_span(span),
            }),
            Some(CheckedFailureKind::Resource { resource, span }) => {
                Err(CheckedParseError::Resource {
                    resource,
                    span: span.map(|range| p.byte_span(range)),
                })
            }
            None => {
                let span = p.byte_span((p.pos, p.pos.saturating_add(1)));
                Err(CheckedParseError::Invalid {
                    kind: CheckedInvalidKind::SourceSyntax,
                    span,
                })
            }
        },
    }
}

struct Parser {
    chars: Vec<char>,
    byte_offsets: Vec<usize>,
    pos: usize,
    group_count: usize,
    /// The flags in force at the current position.
    flags: Flags,
    /// The flags the whole program is compiled with.
    base: Flags,
    max_steps: Option<usize>,
    max_nodes: Option<usize>,
    max_nesting: usize,
    steps: usize,
    nodes: usize,
    budget_failure: Option<CheckedParseResource>,
    checked_profile: bool,
    checked_failure: Option<CheckedFailureKind>,
    max_repeat: Option<u32>,
    number_overflow: bool,
    /// Ranges held by the class atoms parsed so far (legacy profile only).
    class_ranges: usize,
}

#[derive(Clone, Copy, Debug)]
enum CheckedFailureKind {
    Invalid {
        kind: CheckedInvalidKind,
        span: (usize, usize),
    },
    Unsupported {
        feature: &'static str,
        kind: CheckedUnsupportedKind,
        span: (usize, usize),
    },
    Resource {
        resource: CheckedParseResource,
        span: Option<(usize, usize)>,
    },
}

impl Parser {
    fn byte_span(&self, chars: (usize, usize)) -> CheckedParseSpan {
        let start_byte = self.byte_offsets.get(chars.0).copied().unwrap_or(0);
        let end_byte = self
            .byte_offsets
            .get(chars.1)
            .copied()
            .unwrap_or_else(|| self.byte_offsets.last().copied().unwrap_or(start_byte));
        CheckedParseSpan {
            start_byte,
            end_byte: end_byte.max(start_byte),
        }
    }

    fn checked_invalid(&mut self, kind: CheckedInvalidKind, start: usize, end: usize) {
        self.checked_failure = Some(CheckedFailureKind::Invalid {
            kind,
            span: (start, end),
        });
    }

    fn checked_unsupported(
        &mut self,
        feature: &'static str,
        kind: CheckedUnsupportedKind,
        start: usize,
        end: usize,
    ) {
        self.checked_failure = Some(CheckedFailureKind::Unsupported {
            feature,
            kind,
            span: (start, end),
        });
    }

    fn checked_resource(&mut self, resource: CheckedParseResource, span: Option<(usize, usize)>) {
        self.checked_failure = Some(CheckedFailureKind::Resource { resource, span });
    }

    fn parse_all(&mut self) -> Result<(Ast, usize, Flags), ParseError> {
        self.parse_leading_flags();
        self.base = self.flags;
        let parsed = self.parse_alternation(0);
        if let Some(reason) = self.budget_failure {
            return Err(ParseError(format!("resource limit: {reason:?}")));
        }
        let ast = parsed?;
        if self.peek().is_some() {
            let c = self.peek().unwrap_or_default();
            return Err(ParseError(format!(
                "unexpected `{c}` at position {}",
                self.pos
            )));
        }
        if let Some(reason) = self.budget_failure {
            return Err(ParseError(format!("resource limit: {reason:?}")));
        }
        Ok((ast, self.group_count, self.base))
    }

    fn charge_step(&mut self) -> bool {
        let Some(limit) = self.max_steps else {
            return true;
        };
        match self.steps.checked_add(1) {
            Some(next) if next <= limit => {
                self.steps = next;
                true
            }
            _ => {
                self.budget_failure = Some(CheckedParseResource::ParseSteps);
                false
            }
        }
    }

    fn charge_node(&mut self) -> Result<(), ParseError> {
        if let Some(limit) = self.max_nodes {
            match self.nodes.checked_add(1) {
                Some(next) if next <= limit => self.nodes = next,
                _ => {
                    self.budget_failure = Some(CheckedParseResource::AstNodes);
                    return Err(ParseError("resource limit: AST nodes".into()));
                }
            }
        }
        Ok(())
    }

    /// Normalize explicit checked classes with a deliberately simple algorithm.
    /// Every comparison and move is charged before it happens; unlike a library
    /// sort, the work limit can stop this loop at an exact counted operation.
    fn make_class_checked(
        &mut self,
        negated: bool,
        mut ranges: Vec<ClassRange>,
    ) -> Result<Class, ParseError> {
        for index in 1..ranges.len() {
            let value = ranges[index];
            let mut destination = index;
            while destination > 0 {
                if !self.charge_step() {
                    return Err(ParseError("resource limit: parse steps".into()));
                }
                if ranges[destination - 1].start <= value.start {
                    break;
                }
                if !self.charge_step() {
                    return Err(ParseError("resource limit: parse steps".into()));
                }
                ranges[destination] = ranges[destination - 1];
                destination -= 1;
            }
            if !self.charge_step() {
                return Err(ParseError("resource limit: parse steps".into()));
            }
            ranges[destination] = value;
        }

        let mut merged: Vec<ClassRange> = Vec::new();
        if merged.try_reserve_exact(ranges.len()).is_err() {
            self.budget_failure = Some(CheckedParseResource::ParserStorage);
            return Err(ParseError("resource limit: parser storage".into()));
        }
        for range in ranges {
            if let Some(last) = merged.last_mut() {
                if !self.charge_step() {
                    return Err(ParseError("resource limit: parse steps".into()));
                }
                if range.start as u32 <= last.end as u32 + 1 {
                    if (range.end as u32) > (last.end as u32) {
                        if !self.charge_step() {
                            return Err(ParseError("resource limit: parse steps".into()));
                        }
                        last.end = range.end;
                    }
                    continue;
                }
            }
            merged.push(range);
        }
        Ok(Class {
            negated,
            ranges: merged,
        })
    }

    fn peek_at(&mut self, index: usize) -> Option<char> {
        if !self.charge_step() {
            return None;
        }
        self.chars.get(index).copied()
    }

    fn peek(&mut self) -> Option<char> {
        self.peek_at(self.pos)
    }
    fn bump(&mut self) -> Option<char> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }
    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    /// Consume a leading `(?flags)` group, e.g. `(?is)`, setting [`Flags`].
    fn parse_leading_flags(&mut self) {
        if self.checked_profile {
            if self.peek_at(0) == Some('(')
                && self.peek_at(1) == Some('?')
                && self.peek_at(2) != Some(':')
            {
                let kind = match self.peek_at(2) {
                    Some('=') | Some('!') => CheckedUnsupportedKind::Lookaround,
                    Some('<') if matches!(self.peek_at(3), Some('=') | Some('!')) => {
                        CheckedUnsupportedKind::Lookaround
                    }
                    Some('R' | '0'..='9' | '>' | '(' | '{' | '&') => {
                        CheckedUnsupportedKind::Construct
                    }
                    Some('P') if matches!(self.peek_at(3), Some('=')) => {
                        CheckedUnsupportedKind::Backreference
                    }
                    Some('P') if matches!(self.peek_at(3), Some('>')) => {
                        CheckedUnsupportedKind::Construct
                    }
                    Some('P') => CheckedUnsupportedKind::Escape,
                    _ => CheckedUnsupportedKind::Escape,
                };
                let feature = match kind {
                    CheckedUnsupportedKind::Lookaround => "lookaround",
                    CheckedUnsupportedKind::Backreference => "backreference",
                    CheckedUnsupportedKind::Construct => "unsupported group construct",
                    CheckedUnsupportedKind::Escape => "inline flags or group construct",
                };
                let mut end = 3.min(self.chars.len());
                if (kind == CheckedUnsupportedKind::Lookaround && self.peek_at(2) == Some('<'))
                    || kind == CheckedUnsupportedKind::Backreference
                    || (self.peek_at(2) == Some('P') && matches!(self.peek_at(3), Some('=' | '>')))
                {
                    end = 4.min(self.chars.len());
                }
                self.checked_unsupported(feature, kind, 0, end);
            }
            return;
        }
        // Only a `(?<letters>)` at position 0 is treated as a global flag set.
        if self.peek_at(self.pos) != Some('(') || self.peek_at(self.pos + 1) != Some('?') {
            return;
        }
        // Scan the flag letters up to the closing `)`; bail if it looks like a
        // non-flag construct such as `(?:`. A `-` negates the flags that follow
        // it (e.g. `(?i-u)` = case-insensitive, Unicode off).
        let mut j = self.pos + 2;
        let mut f = self.flags;
        let mut on = true;
        while let Some(c) = self.peek_at(j) {
            match c {
                '-' => on = false,
                'i' => f.case_insensitive = on,
                's' => f.dot_matches_new_line = on,
                'u' => f.unicode = on,
                'm' => f.multi_line = on,
                'U' | 'x' => {} // accepted, no effect in this engine
                ')' => {
                    self.flags = f;
                    self.pos = j + 1;
                    return;
                }
                _ => return, // not a pure flag group (e.g. `(?:`)
            }
            j += 1;
        }
    }

    /// Read the letters of a flag group, the `(?` already consumed, up to and
    /// including its `)` or `:`. Returns the resulting flags and whether it was
    /// a `:`, that is, a scoped group.
    ///
    /// Only `i`, `m` and `s` can change in the middle of a pattern. `u` changes
    /// what `\b` means and `U`/`x` are not implemented, so those stay confined
    /// to the leading group (see [`parse_leading_flags`](Self::parse_leading_flags)).
    fn parse_flag_letters(&mut self) -> Result<(Flags, bool), ParseError> {
        let error = |why: &str| Err(ParseError(why.to_string()));
        let mut flags = self.flags;
        let mut on = true;
        // Letters already named, so `(?ii)` and `(?i-i)` can be refused.
        let mut seen = String::new();
        let mut dangling = false;
        loop {
            let Some(c) = self.bump() else {
                return error("unclosed flag group `(?`");
            };
            match c {
                ')' | ':' => {
                    if dangling {
                        return error("flag negation `-` with no flag after it");
                    }
                    if c == ')' && seen.is_empty() {
                        return error("empty flag group `(?)`");
                    }
                    return Ok((flags, c == ':'));
                }
                '-' if on => {
                    on = false;
                    dangling = true;
                    continue;
                }
                '-' => return error("repeated `-` in a flag group"),
                'i' | 'm' | 's' if seen.contains(c) => {
                    return Err(ParseError(format!("flag `{c}` given twice")))
                }
                'i' => flags.case_insensitive = on,
                'm' => flags.multi_line = on,
                's' => flags.dot_matches_new_line = on,
                'u' | 'U' | 'x' => {
                    return Err(ParseError(format!(
                        "flag `{c}` is only supported in a `(?…)` at the start of the pattern"
                    )))
                }
                other => return Err(ParseError(format!("unsupported group flag `(?{other}`"))),
            }
            seen.push(c);
            dangling = false;
        }
    }

    /// If a flag *directive* such as `(?m)` starts here, consume it, switch the
    /// current flags and return `true`. A directive is not an item: it matches
    /// nothing and cannot be repeated, so `(?m)*` is an error. Scoped groups
    /// (`(?m:…)`) and everything else are left for [`parse_group`](Self::parse_group).
    fn eat_flag_directive(&mut self) -> Result<bool, ParseError> {
        if self.checked_profile
            || self.peek() != Some('(')
            || self.peek_at(self.pos + 1) != Some('?')
            || !self.peek_at(self.pos + 2).is_some_and(is_flag_start)
        {
            return Ok(false);
        }
        let start = self.pos;
        self.pos += 2;
        let (flags, scoped) = self.parse_flag_letters()?;
        if scoped {
            self.pos = start;
            return Ok(false);
        }
        self.flags = flags;
        Ok(true)
    }

    /// Count a class atom's ranges against [`MAX_CLASS_RANGES`], as soon as the
    /// atom is built, so at most one table past the limit is ever held. The
    /// checked profile budgets class storage itself and is not affected.
    fn charge_class_ranges(&mut self, atom: &Ast) -> Result<(), ParseError> {
        let Ast::Class(class) = atom else {
            return Ok(());
        };
        if self.checked_profile {
            return Ok(());
        }
        // Cannot overflow: the running total is at most the limit, and one
        // class has fewer ranges than there are code points.
        self.class_ranges += class.ranges.len();
        if self.class_ranges > MAX_CLASS_RANGES {
            return Err(ParseError(format!(
                "compiled program too large (> {MAX_CLASS_RANGES} character-class ranges)"
            )));
        }
        Ok(())
    }

    /// Record on a character-consuming atom any `i`/`s` value that differs from
    /// the program-wide one. Everything else passes through untouched.
    fn apply_scoped_flags(&mut self, atom: Ast) -> Result<Ast, ParseError> {
        let differs = match atom {
            Ast::Literal(_) | Ast::Class(_) => {
                self.flags.case_insensitive != self.base.case_insensitive
            }
            Ast::AnyChar => self.flags.dot_matches_new_line != self.base.dot_matches_new_line,
            _ => false,
        };
        if !differs {
            return Ok(atom);
        }
        self.charge_node()?;
        Ok(Ast::Flagged {
            case_insensitive: self.flags.case_insensitive,
            dot_all: self.flags.dot_matches_new_line,
            inner: Box::new(atom),
        })
    }

    /// `alternation := concat ('|' concat)*`
    fn parse_alternation(&mut self, depth: u32) -> Result<Ast, ParseError> {
        let mut branches = vec![self.parse_concat(depth)?];
        while self.eat('|') {
            branches.push(self.parse_concat(depth)?);
        }
        if branches.len() == 1 {
            Ok(branches.pop().unwrap())
        } else {
            self.charge_node()?;
            Ok(Ast::Alternate(branches))
        }
    }

    /// `concat := (flag-directive | repeat)*`
    fn parse_concat(&mut self, depth: u32) -> Result<Ast, ParseError> {
        let mut items = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            if !self.eat_flag_directive()? {
                items.push(self.parse_repeat(depth)?);
            }
        }
        Ok(match items.len() {
            0 => {
                self.charge_node()?;
                Ast::Empty
            }
            1 => items.pop().unwrap(),
            _ => {
                self.charge_node()?;
                Ast::Concat(items)
            }
        })
    }

    /// `repeat := atom quantifier?`
    fn parse_repeat(&mut self, depth: u32) -> Result<Ast, ParseError> {
        self.charge_node()?;
        let atom = self.parse_atom(depth)?;
        self.charge_class_ranges(&atom)?;
        let atom = self.apply_scoped_flags(atom)?;
        let (min, max) = match self.peek() {
            Some('*') => {
                self.bump();
                (0, None)
            }
            Some('+') => {
                self.bump();
                (1, None)
            }
            Some('?') => {
                self.bump();
                (0, Some(1))
            }
            Some('{') => match self.try_parse_bound()? {
                Some(bound) => bound,
                None if self.checked_profile => {
                    return Err(ParseError("malformed repetition bound".into()));
                }
                None => return Ok(atom), // legacy profile treats malformed `{` literally
            },
            _ => return Ok(atom),
        };
        // Lazy and possessive suffixes remain legacy-only. Checked profile
        // rejects them at the parser site that recognizes the suffix.
        let suffix = self.peek();
        if self.checked_profile && matches!(suffix, Some('?' | '+')) {
            let start = self.pos;
            let (feature, kind) = if suffix == Some('?') {
                ("lazy quantifier", CheckedUnsupportedKind::Escape)
            } else {
                ("possessive quantifier", CheckedUnsupportedKind::Construct)
            };
            self.checked_unsupported(feature, kind, start, start + 1);
            return Err(ParseError(format!(
                "unsupported {} quantifier suffix",
                if suffix == Some('?') {
                    "lazy"
                } else {
                    "possessive"
                }
            )));
        }
        let greedy = !self.eat('?');
        self.charge_node()?;
        Ok(Ast::Repeat {
            inner: Box::new(atom),
            min,
            max,
            greedy,
        })
    }

    /// Parse `{m}`, `{m,}`, or `{m,n}`. Returns `None` (and does not consume) if
    /// the `{` does not begin a valid bound, so it can be treated as a literal.
    fn try_parse_bound(&mut self) -> Result<Option<(u32, Option<u32>)>, ParseError> {
        let save = self.pos;
        self.bump(); // consume '{'
        let min = self.parse_number();
        if self.checked_profile && self.number_overflow {
            if self.peek() == Some('}') {
                self.bump();
            }
            self.checked_invalid(CheckedInvalidKind::ClassOrBound, save, self.pos);
            return Err(ParseError("repetition bound overflows u32".into()));
        }
        let bound = match self.peek() {
            Some('}') if min.is_some() => {
                self.bump();
                Some((min.unwrap(), Some(min.unwrap())))
            }
            Some(',') if min.is_some() => {
                self.bump();
                let max = self.parse_number();
                if self.checked_profile && self.number_overflow {
                    if self.peek() == Some('}') {
                        self.bump();
                    }
                    self.checked_invalid(CheckedInvalidKind::ClassOrBound, save, self.pos);
                    return Err(ParseError("repetition bound overflows u32".into()));
                }
                if self.eat('}') {
                    Some((min.unwrap(), max))
                } else {
                    None
                }
            }
            _ => None,
        };
        if bound.is_none() {
            let mut consumed = self.pos;
            if self.checked_profile && self.peek() == Some('}') {
                self.bump();
                consumed = self.pos;
            }
            self.pos = save; // not a bound — restore for literal handling
            if self.checked_profile {
                self.checked_invalid(
                    CheckedInvalidKind::ClassOrBound,
                    save,
                    consumed.max(save + 1),
                );
            }
        }
        if let Some((lo, hi)) = bound {
            if let Some(hi) = hi {
                if lo > hi {
                    if self.checked_profile {
                        self.checked_invalid(CheckedInvalidKind::ClassOrBound, save, self.pos);
                    }
                    return Err(ParseError(format!("invalid bound {{{lo},{hi}}}")));
                }
                if !self.checked_profile && hi > REPEAT_LIMIT {
                    return Err(ParseError(format!("repetition bound {hi} too large")));
                }
            }
            if !self.checked_profile && lo > REPEAT_LIMIT {
                return Err(ParseError(format!("repetition bound {lo} too large")));
            }
            if self.checked_profile
                && self
                    .max_repeat
                    .is_some_and(|limit| lo > limit || hi.is_some_and(|maximum| maximum > limit))
            {
                self.checked_resource(CheckedParseResource::RepeatBound, Some((save, self.pos)));
                return Err(ParseError("resource limit: repetition bound".into()));
            }
        }
        Ok(bound)
    }

    fn parse_number(&mut self) -> Option<u32> {
        let start = self.pos;
        let mut value = 0u32;
        let mut overflow = false;
        while let Some(c) = self.peek() {
            if !c.is_ascii_digit() {
                break;
            }
            self.bump();
            match value
                .checked_mul(10)
                .and_then(|n| n.checked_add(c as u32 - '0' as u32))
            {
                Some(next) if !overflow => value = next,
                _ => overflow = true,
            }
        }
        if self.pos == start || overflow {
            self.number_overflow = overflow;
            return None;
        }
        self.number_overflow = false;
        Some(value)
    }

    /// `atom := group | class | '.' | '^' | '$' | escape | literal`
    fn parse_atom(&mut self, depth: u32) -> Result<Ast, ParseError> {
        match self.peek() {
            Some('(') => self.parse_group(depth),
            Some('[') => self.parse_class(),
            Some('.') => {
                self.bump();
                Ok(Ast::AnyChar)
            }
            // Which anchor `^`/`$` is depends on `m` *here*, so it is settled
            // now and the matcher needs no flag.
            Some('^') => {
                self.bump();
                Ok(Ast::Assert(if self.flags.multi_line {
                    Assertion::StartLine
                } else {
                    Assertion::StartText
                }))
            }
            Some('$') => {
                self.bump();
                Ok(Ast::Assert(if self.flags.multi_line {
                    Assertion::EndLine
                } else {
                    Assertion::EndText
                }))
            }
            Some('\\') => self.parse_escape(),
            Some(c @ (']' | '}' | '{')) if self.checked_profile => {
                let start = self.pos;
                self.checked_invalid(
                    if c == '{' {
                        CheckedInvalidKind::ClassOrBound
                    } else {
                        CheckedInvalidKind::SourceSyntax
                    },
                    start,
                    start + 1,
                );
                Err(ParseError("reserved metacharacter must be escaped".into()))
            }
            Some('*' | '+' | '?') => {
                if self.checked_profile {
                    let start = self.pos;
                    self.checked_invalid(CheckedInvalidKind::SourceSyntax, start, start + 1);
                }
                Err(ParseError("quantifier with nothing to repeat".to_string()))
            }
            Some(c) => {
                self.bump();
                Ok(Ast::Literal(c))
            }
            None => Ok(Ast::Empty),
        }
    }

    fn parse_group(&mut self, depth: u32) -> Result<Ast, ParseError> {
        let group_start = self.pos;
        if depth as usize + 1 > self.max_nesting || depth >= NEST_LIMIT {
            if self.checked_profile {
                self.checked_resource(
                    CheckedParseResource::NestingDepth,
                    Some((group_start, group_start + 1)),
                );
            }
            return Err(ParseError("resource limit: nesting depth".into()));
        }
        self.bump(); // '('
                     // Flags set inside a group end with it.
        let outer_flags = self.flags;
        let capture = if self.peek() == Some('?') {
            self.bump(); // '?'
            match self.bump() {
                Some(':') => None,
                // A scoped flag group: `(?m:…)`, `(?i-s:…)`. Directives such as
                // `(?m)` never reach here; `parse_concat` consumes them.
                Some(c) if !self.checked_profile && is_flag_start(c) => {
                    self.pos -= 1;
                    let (flags, _) = self.parse_flag_letters()?;
                    self.flags = flags;
                    None
                }
                other => {
                    if self.checked_profile {
                        let kind = match other {
                            Some('=') | Some('!') => CheckedUnsupportedKind::Lookaround,
                            Some('<') if matches!(self.peek(), Some('=') | Some('!')) => {
                                CheckedUnsupportedKind::Lookaround
                            }
                            Some('P') if self.peek() == Some('=') => {
                                CheckedUnsupportedKind::Backreference
                            }
                            Some('R' | '0'..='9' | '>' | '(' | '{' | '&') => {
                                CheckedUnsupportedKind::Construct
                            }
                            Some('P') if self.peek() == Some('>') => {
                                CheckedUnsupportedKind::Construct
                            }
                            _ => CheckedUnsupportedKind::Escape,
                        };
                        let feature = match kind {
                            CheckedUnsupportedKind::Lookaround => "lookaround",
                            CheckedUnsupportedKind::Backreference => "backreference",
                            CheckedUnsupportedKind::Construct => {
                                "recursive or other group construct"
                            }
                            CheckedUnsupportedKind::Escape => {
                                "inline flag or unsupported group construct"
                            }
                        };
                        let mut end = self.pos;
                        if (other == Some('<') && matches!(self.peek(), Some('=' | '!')))
                            || (other == Some('P') && matches!(self.peek(), Some('=' | '>')))
                        {
                            end = end.saturating_add(1).min(self.chars.len());
                        }
                        self.checked_unsupported(feature, kind, group_start, end);
                    }
                    return Err(ParseError(format!(
                        "unsupported group flag `(?{}`",
                        other.map(String::from).unwrap_or_default()
                    )));
                }
            }
        } else {
            self.group_count += 1;
            Some(self.group_count)
        };
        let inner = self.parse_alternation(depth + 1)?;
        self.flags = outer_flags;
        if !self.eat(')') {
            if self.checked_profile {
                self.checked_invalid(
                    CheckedInvalidKind::SourceSyntax,
                    group_start,
                    group_start + 1,
                );
            }
            return Err(ParseError("unclosed group `(`".to_string()));
        }
        Ok(Ast::Group {
            inner: Box::new(inner),
            capture,
        })
    }

    fn parse_escape(&mut self) -> Result<Ast, ParseError> {
        let escape_start = self.pos;
        self.bump(); // '\\'
        let Some(c) = self.bump() else {
            if self.checked_profile {
                self.checked_invalid(
                    CheckedInvalidKind::SourceSyntax,
                    escape_start,
                    escape_start + 1,
                );
            }
            return Err(ParseError("trailing backslash".into()));
        };
        if self.checked_profile
            && !matches!(
                c,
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
        {
            let is_named_backreference = c == 'k' && self.peek() == Some('<');
            if is_named_backreference {
                self.bump(); // '<'
                while self.peek().is_some_and(|ch| ch != '>') {
                    self.bump();
                }
                if self.peek() == Some('>') {
                    self.bump();
                }
            }
            let is_backreference = c.is_ascii_digit() || is_named_backreference;
            let feature = if is_backreference {
                "backreference"
            } else {
                "escape"
            };
            let kind = if is_backreference {
                CheckedUnsupportedKind::Backreference
            } else {
                CheckedUnsupportedKind::Escape
            };
            self.checked_unsupported(feature, kind, escape_start, self.pos);
            return Err(ParseError(format!("unsupported {feature} `\\{c}`")));
        }
        let u = self.flags.unicode;
        Ok(match c {
            'd' => Ast::Class(digit_class(u, false)),
            'D' => Ast::Class(digit_class(u, true)),
            'w' => Ast::Class(word_class(u, false)),
            'W' => Ast::Class(word_class(u, true)),
            's' => Ast::Class(space_class(u, false)),
            'S' => Ast::Class(space_class(u, true)),
            'p' => Ast::Class(self.parse_unicode_property(false)?),
            'P' => Ast::Class(self.parse_unicode_property(true)?),
            'b' => Ast::Assert(Assertion::WordBoundary),
            'B' => Ast::Assert(Assertion::NotWordBoundary),
            'n' => Ast::Literal('\n'),
            'r' => Ast::Literal('\r'),
            't' => Ast::Literal('\t'),
            'f' => Ast::Literal('\u{0C}'),
            'v' => Ast::Literal('\u{0B}'),
            '0' => Ast::Literal('\0'),
            // Not available inside a class: a class holds characters, and an
            // anchor is a position.
            'A' => Ast::Assert(Assertion::StartText),
            'z' => Ast::Assert(Assertion::EndText),
            'x' => Ast::Literal(self.parse_hex_escape(HexKind::X)?),
            'u' => Ast::Literal(self.parse_hex_escape(HexKind::UnicodeShort)?),
            'U' => Ast::Literal(self.parse_hex_escape(HexKind::UnicodeLong)?),
            // Escaped punctuation is that literal character (this covers every
            // metacharacter); anything else is an error.
            other if is_escapable_literal(other) => Ast::Literal(other),
            other => return Err(unknown_escape(other)),
        })
    }

    /// Read the digits of a `\x`, `\u` or `\U` escape, the letter already
    /// consumed, and return the character it names. Only the legacy profile gets
    /// here: the checked profile refuses the letter first.
    fn parse_hex_escape(&mut self, kind: HexKind) -> Result<char, ParseError> {
        let letter = kind.letter();
        let braced = self.eat('{');
        let max_digits = if braced {
            MAX_BRACED_DIGITS
        } else {
            kind.digits()
        };
        // At most eight hex digits are ever accumulated, and `FFFF_FFFF` is
        // `u32::MAX`, so this cannot overflow.
        let mut value = 0u32;
        let mut count = 0usize;
        // The brace-less form stops after its fixed width, so that in `\x414`
        // the last `4` is an ordinary literal. The braced form runs to `}`.
        while braced || count < max_digits {
            let Some(c) = self.bump() else {
                if braced {
                    return Err(ParseError(format!("unclosed `\\{letter}{{`")));
                }
                return Err(too_few_digits(kind));
            };
            if braced && c == '}' {
                break;
            }
            let Some(digit) = c.to_digit(16) else {
                return Err(ParseError(format!(
                    "invalid hex digit `{c}` in `\\{letter}` escape"
                )));
            };
            if count == max_digits {
                return Err(ParseError(format!(
                    "too many hex digits in `\\{letter}{{…}}` (at most {MAX_BRACED_DIGITS})"
                )));
            }
            value = value * 16 + digit;
            count += 1;
        }
        if count == 0 {
            return Err(ParseError(format!("empty braces in `\\{letter}{{}}`")));
        }
        let Some(c) = char::from_u32(value) else {
            let why = if (0xD800..=0xDFFF).contains(&value) {
                "is a surrogate, not a character"
            } else {
                "is above U+10FFFF"
            };
            return Err(ParseError(format!(
                "`\\{letter}` escape U+{value:04X} {why}"
            )));
        };
        // `(?-u)\xFF` means "the raw byte FF" to `regex`, which refuses it when
        // matching a `&str`. Matching U+00FF instead would be a different
        // answer, so refuse it too.
        if !self.flags.unicode && !braced && kind == HexKind::X && value > 0x7F {
            return Err(ParseError(format!(
                "`\\x{value:02X}` is a raw byte under `(?-u)`, which cannot match text"
            )));
        }
        Ok(c)
    }

    /// Parse the `{Name}` after a `\p`/`\P` into a (possibly negated) class. Only
    /// the Unicode general properties Engram's search patterns use are supported:
    /// `Alphabetic`, `Mark` (a.k.a. `M`), and `Nd`.
    fn parse_unicode_property(&mut self, negated: bool) -> Result<Class, ParseError> {
        if !self.eat('{') {
            return Err(ParseError("expected `{` after `\\p`".to_string()));
        }
        let mut name = String::new();
        while let Some(c) = self.peek() {
            if c == '}' {
                break;
            }
            name.push(c);
            self.bump();
        }
        if !self.eat('}') {
            return Err(ParseError("unclosed `\\p{`".to_string()));
        }
        let table: &[(u32, u32)] = match name.as_str() {
            "Alphabetic" | "Alpha" => crate::unicode_tables::ALPHABETIC,
            "Mark" | "M" => crate::unicode_tables::MARK,
            "Nd" | "Decimal_Number" => crate::unicode_tables::ND,
            other => {
                return Err(ParseError(format!(
                    "unsupported Unicode property `{other}`"
                )))
            }
        };
        Ok(make_class(negated, table_to_ranges(table)))
    }

    fn parse_class(&mut self) -> Result<Ast, ParseError> {
        let class_start = self.pos;
        self.bump(); // '['
        let negated = self.eat('^');
        let mut ranges: Vec<ClassRange> = Vec::new();
        // A `]` immediately after `[` or `[^` is a literal `]`.
        let mut first = true;
        let mut compact_at = CLASS_COMPACT_AT;
        loop {
            // A union does not care when it is merged, so merging early changes
            // no match. Doubling the threshold keeps the total work linear-ish.
            // The checked profile counts its merge steps, so it is left alone.
            if !self.checked_profile && ranges.len() >= compact_at {
                ranges = make_class(false, ranges).ranges;
                compact_at = CLASS_COMPACT_AT.max(ranges.len() * 2);
            }
            match self.peek() {
                None => {
                    if self.checked_profile {
                        self.checked_invalid(
                            CheckedInvalidKind::SourceSyntax,
                            class_start,
                            class_start + 1,
                        );
                    }
                    return Err(ParseError("unclosed character class `[`".to_string()));
                }
                Some(']') if first && self.checked_profile => {
                    let pos = self.pos;
                    self.checked_invalid(CheckedInvalidKind::ClassOrBound, pos, pos + 1);
                    return Err(ParseError("empty or leading-`]` class".into()));
                }
                Some(']') if !first => {
                    self.bump();
                    break;
                }
                _ => {}
            }
            first = false;
            if self.checked_profile && self.peek() == Some('-') {
                let pos = self.pos;
                self.checked_invalid(CheckedInvalidKind::ClassOrBound, pos, pos + 1);
                return Err(ParseError("unescaped leading class hyphen".into()));
            }
            let lo_start = self.pos;
            let lo = self.class_char()?;
            let lo_escaped = self.chars.get(lo_start) == Some(&'\\');
            match lo {
                ClassItem::Range(r) => ranges.extend(r), // `\d` etc. inside a class
                ClassItem::Char(c) => {
                    if self.checked_profile
                        && self.peek() == Some('-')
                        && self.peek_at(self.pos + 1) == Some(']')
                    {
                        let pos = self.pos;
                        self.checked_invalid(CheckedInvalidKind::ClassOrBound, pos, pos + 1);
                        return Err(ParseError("unescaped trailing class hyphen".into()));
                    }
                    // A checked range requires two unescaped scalar endpoints.
                    if self.peek() == Some('-') && self.peek_at(self.pos + 1) != Some(']') {
                        if self.checked_profile && lo_escaped {
                            self.checked_invalid(
                                CheckedInvalidKind::ClassOrBound,
                                lo_start,
                                self.pos + 1,
                            );
                            return Err(ParseError(
                                "escaped class item cannot be a range endpoint".into(),
                            ));
                        }
                        self.bump(); // '-'
                        let hi_start = self.pos;
                        match self.class_char()? {
                            ClassItem::Char(hi) => {
                                if self.checked_profile && self.chars.get(hi_start) == Some(&'\\') {
                                    self.checked_invalid(
                                        CheckedInvalidKind::ClassOrBound,
                                        lo_start,
                                        self.pos,
                                    );
                                    return Err(ParseError(
                                        "escaped class item cannot be a range endpoint".into(),
                                    ));
                                }
                                if (c as u32) > (hi as u32) {
                                    if self.checked_profile {
                                        self.checked_invalid(
                                            CheckedInvalidKind::ClassOrBound,
                                            lo_start,
                                            self.pos,
                                        );
                                    }
                                    return Err(ParseError(format!(
                                        "invalid class range {c}-{hi}"
                                    )));
                                }
                                ranges.push(ClassRange { start: c, end: hi });
                            }
                            ClassItem::Range(_) => {
                                if self.checked_profile {
                                    self.checked_invalid(
                                        CheckedInvalidKind::ClassOrBound,
                                        lo_start,
                                        self.pos,
                                    );
                                }
                                return Err(ParseError(
                                    "class escape cannot be a range endpoint".to_string(),
                                ));
                            }
                        }
                    } else {
                        ranges.push(ClassRange { start: c, end: c });
                    }
                }
            }
        }
        let class = if self.max_steps.is_some() {
            self.make_class_checked(negated, ranges)?
        } else {
            make_class(negated, ranges)
        };
        Ok(Ast::Class(class))
    }

    /// One element inside `[...]`: a literal char or an embedded class escape.
    fn class_char(&mut self) -> Result<ClassItem, ParseError> {
        let u = self.flags.unicode;
        let item_start = self.pos;
        match self.bump() {
            Some('-') if self.checked_profile => {
                self.checked_invalid(CheckedInvalidKind::ClassOrBound, item_start, item_start + 1);
                Err(ParseError(
                    "unescaped class hyphen must be escaped or used as a range".into(),
                ))
            }
            Some('\\') => {
                let Some(c) = self.bump() else {
                    if self.checked_profile {
                        self.checked_invalid(
                            CheckedInvalidKind::SourceSyntax,
                            item_start,
                            item_start + 1,
                        );
                    }
                    return Err(ParseError("trailing backslash in class".into()));
                };
                if self.checked_profile && !matches!(c, ']' | '\\' | '-' | '^') {
                    self.checked_unsupported(
                        "class escape",
                        CheckedUnsupportedKind::Escape,
                        item_start,
                        self.pos,
                    );
                    return Err(ParseError(format!("unsupported class escape `\\{c}`")));
                }
                Ok(match c {
                    'd' => ClassItem::from(digit_class(u, false)),
                    'D' => ClassItem::from(digit_class(u, true)),
                    'w' => ClassItem::from(word_class(u, false)),
                    'W' => ClassItem::from(word_class(u, true)),
                    's' => ClassItem::from(space_class(u, false)),
                    'S' => ClassItem::from(space_class(u, true)),
                    'p' => ClassItem::from(self.parse_unicode_property(false)?),
                    'P' => {
                        let mut class = self.parse_unicode_property(true)?;
                        // Fold first, complement second (see `ClassItem`).
                        if u && self.flags.case_insensitive {
                            class = case_fold_closure(class);
                        }
                        ClassItem::from(class)
                    }
                    'n' => ClassItem::Char('\n'),
                    'r' => ClassItem::Char('\r'),
                    't' => ClassItem::Char('\t'),
                    'f' => ClassItem::Char('\u{0C}'),
                    'v' => ClassItem::Char('\u{0B}'),
                    // A code point is an ordinary class character, so it can
                    // also be either end of a range: `[\x00-\x1F]`.
                    'x' => ClassItem::Char(self.parse_hex_escape(HexKind::X)?),
                    'u' => ClassItem::Char(self.parse_hex_escape(HexKind::UnicodeShort)?),
                    'U' => ClassItem::Char(self.parse_hex_escape(HexKind::UnicodeLong)?),
                    // `\b`, `\B` and `\0` end up here too: inside a class they
                    // are not literals, and there is no position to assert.
                    other if is_escapable_literal(other) => ClassItem::Char(other),
                    other => return Err(unknown_escape(other)),
                })
            }
            Some(c) => Ok(ClassItem::Char(c)),
            None => Err(ParseError("unexpected end of character class".to_string())),
        }
    }
}

/// Convert a static Unicode range table into `ClassRange`s (skipping any range
/// that would touch surrogate code points, which the tables never do).
fn table_to_ranges(table: &[(u32, u32)]) -> Vec<ClassRange> {
    table
        .iter()
        .filter_map(|&(lo, hi)| {
            Some(ClassRange {
                start: char::from_u32(lo)?,
                end: char::from_u32(hi)?,
            })
        })
        .collect()
}

/// Build a [`Class`] with its ranges sorted by start and overlapping/adjacent
/// ranges merged, so membership can be tested by binary search — important
/// because a Unicode class like `\w` has hundreds of ranges.
fn make_class(negated: bool, mut ranges: Vec<ClassRange>) -> Class {
    ranges.sort_by_key(|r| r.start);
    let mut merged: Vec<ClassRange> = Vec::with_capacity(ranges.len());
    for r in ranges {
        if let Some(last) = merged.last_mut() {
            // Merge if overlapping or directly adjacent (end+1 == next.start).
            if r.start as u32 <= last.end as u32 + 1 {
                if (r.end as u32) > (last.end as u32) {
                    last.end = r.end;
                }
                continue;
            }
        }
        merged.push(r);
    }
    // Give back the room merging freed. The class limit counts ranges held, so
    // spare capacity (ten `\w` in one class reserve ten tables) must not stay.
    merged.shrink_to_fit();
    Class {
        negated,
        ranges: merged,
    }
}

/// The three spellings of a code-point escape. They differ only in how many
/// digits the brace-less form takes; all three share the braced form.
///
/// | escape       | brace-less digits | example      | braced (1 to 8 digits) |
/// |--------------|-------------------|--------------|------------------------|
/// | `\x`         | exactly 2         | `\x41`       | `\x{41}`               |
/// | `\u`         | exactly 4         | `\u0041`     | `\u{41}`               |
/// | `\U`         | exactly 8         | `\U00000041` | `\U{41}`               |
///
/// All six examples are `A`. Hex digits may be either case.
///
/// ## Why surrogates are refused
///
/// U+D800..=U+DFFF are reserved for UTF-16, which uses them in pairs to encode
/// characters above U+FFFF. Alone they are not characters ("Unicode scalar
/// values"): a Rust `char` cannot hold one and a `str` cannot contain one. A
/// pattern naming one could never match, and is almost certainly a mistake
/// (often an attempt to write a surrogate pair), so it is an error. Values above
/// U+10FFFF lie outside Unicode and are refused for the same reason.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HexKind {
    X,
    UnicodeShort,
    UnicodeLong,
}

impl HexKind {
    fn letter(self) -> char {
        match self {
            HexKind::X => 'x',
            HexKind::UnicodeShort => 'u',
            HexKind::UnicodeLong => 'U',
        }
    }

    /// Digits taken by the brace-less form.
    fn digits(self) -> usize {
        match self {
            HexKind::X => 2,
            HexKind::UnicodeShort => 4,
            HexKind::UnicodeLong => 8,
        }
    }
}

/// Most digits accepted between braces: enough for any `u32`. (`regex` also
/// accepts longer runs padded with leading zeros.)
const MAX_BRACED_DIGITS: usize = 8;

fn too_few_digits(kind: HexKind) -> ParseError {
    ParseError(format!(
        "too few hex digits in `\\{}` escape: expected {}",
        kind.letter(),
        kind.digits()
    ))
}

/// An element parsed inside `[...]`.
///
/// A class is the **union** of its items, optionally negated as a whole by a
/// leading `^`. A negated shorthand (`\D \W \S \P{..}`) is itself a set, "every
/// scalar value *except* these", so inside a class it must contribute its
/// **complement** to the union. The two negations are independent: the inner one
/// is applied to the item's ranges here, the outer one stays on
/// [`Class::negated`] and is applied by the VM after the membership test.
///
/// Where `x` is the input character and "x is space" is the only fact that
/// matters:
///
/// | pattern    | set the class stands for       | x = `' '` | x = `'a'` |
/// |------------|--------------------------------|-----------|-----------|
/// | `[\s]`     | space                          | match     | no        |
/// | `[\S]`     | not space                      | no        | match     |
/// | `[^\s]`    | not (space)                    | no        | match     |
/// | `[^\S]`    | not (not space) = space        | match     | no        |
/// | `[\s\S]`   | space or not space = all       | match     | match     |
/// | `[^\s\S]`  | not all = nothing              | no        | no        |
///
/// The one flag that cannot be ignored is inversion: `[\S]` cannot be written as
/// "the ranges of `\s`, with `negated` set", because a sibling item (`[\S\n]`)
/// must be *added* to the complement, not subtracted from it.
///
/// ## Case folding
///
/// Under `(?i)` the VM asks whether any case-fold mate of `x` is in the class.
/// That is right for every item whose set is closed under folding (`\d \w \s`
/// and their complements). It is not right for `\P{M}`: U+0345 is a Mark whose
/// fold mates (`ι`, `Ι`) are letters. The `regex` crate folds a property first
/// and complements second, so `(?i)[\P{M}]` excludes `ι`; see
/// [`case_fold_closure`].
enum ClassItem {
    Char(char),
    /// The ranges an embedded class escape contributes to the union, already
    /// complemented if the escape was a negated one.
    Range(Vec<ClassRange>),
}

impl ClassItem {
    fn from(class: Class) -> Self {
        ClassItem::Range(if class.negated {
            complement(&class.ranges)
        } else {
            class.ranges
        })
    }
}

/// Every Unicode scalar value *not* covered by `ranges`, which must be sorted and
/// disjoint (as [`make_class`] leaves them).
///
/// We walk left to right, emitting the gap before each range:
///
/// ```text
///   '\0' ....[ r1 ]........[ r2 ]..... char::MAX
///   ^^^^^^^^^      ^^^^^^^^      ^^^^^ these gaps are the complement
/// ```
///
/// `char` has a hole at the surrogates U+D800..=U+DFFF, so "one before" and
/// "one after" step over it.
fn complement(ranges: &[ClassRange]) -> Vec<ClassRange> {
    let mut gaps = Vec::with_capacity(ranges.len() + 1);
    // The first scalar not yet accounted for; `None` once past `char::MAX`.
    let mut next = Some('\0');
    for r in ranges {
        if let Some(start) = next.filter(|&n| n < r.start) {
            let end = match r.start {
                '\u{E000}' => Some('\u{D7FF}'),
                c => char::from_u32(c as u32 - 1),
            };
            gaps.extend(end.map(|end| ClassRange { start, end }));
        }
        next = match r.end {
            '\u{D7FF}' => Some('\u{E000}'),
            c => char::from_u32(c as u32 + 1),
        };
    }
    gaps.extend(next.map(|start| ClassRange {
        start,
        end: char::MAX,
    }));
    gaps
}

/// Add to `class` every case-fold mate of its members, keeping `negated`.
///
/// We walk the fold table (a few thousand orbits) instead of the class, which
/// can hold well over a hundred thousand characters.
fn case_fold_closure(class: Class) -> Class {
    let mut ranges = class.ranges.clone();
    for orbit in crate::casefold::ORBITS {
        let touches = orbit.iter().any(|&c| {
            // First range that does not end before `c`; is `c` inside it?
            let i = class.ranges.partition_point(|r| r.end < c);
            class.ranges.get(i).is_some_and(|r| r.start <= c)
        });
        if touches {
            ranges.extend(orbit.iter().map(|&c| ClassRange { start: c, end: c }));
        }
    }
    make_class(class.negated, ranges)
}

/// Whether `c`, right after `(?`, begins a flag group (rather than `(?:`,
/// `(?=`, `(?<name>` and friends).
fn is_flag_start(c: char) -> bool {
    matches!(c, 'i' | 'm' | 's' | 'u' | 'U' | 'x' | '-' | ')')
}

/// Whether `\c` may stand for the literal `c`. This is the `regex` crate's rule:
/// any ASCII character that is not a letter or digit, except `<` and `>`.
/// Letters and digits are reserved because `\q` or `\1` read as if they mean
/// something, and silently matching `q` or `1` gives a wrong answer. `\<` and
/// `\>` are word-start and word-end assertions in `regex`, which this engine
/// does not implement.
fn is_escapable_literal(c: char) -> bool {
    c.is_ascii() && !c.is_ascii_alphanumeric() && c != '<' && c != '>'
}

fn unknown_escape(c: char) -> ParseError {
    ParseError(format!("unsupported escape `\\{c}`"))
}

// --- Class definitions for `\d \w \s` — Unicode (default) or ASCII (`(?-u)`) ---

fn ascii(start: char, end: char) -> ClassRange {
    ClassRange { start, end }
}

/// `\d`: Unicode `\p{Nd}` in Unicode mode, else ASCII `[0-9]`.
fn digit_class(unicode: bool, negated: bool) -> Class {
    let ranges = if unicode {
        table_to_ranges(crate::unicode_tables::DIGIT)
    } else {
        vec![ascii('0', '9')]
    };
    make_class(negated, ranges)
}

/// `\w`: Unicode word characters in Unicode mode, else ASCII `[0-9A-Za-z_]`.
fn word_class(unicode: bool, negated: bool) -> Class {
    let ranges = if unicode {
        table_to_ranges(crate::unicode_tables::WORD)
    } else {
        vec![
            ascii('0', '9'),
            ascii('A', 'Z'),
            ascii('a', 'z'),
            ascii('_', '_'),
        ]
    };
    make_class(negated, ranges)
}

/// `\s`: Unicode whitespace in Unicode mode, else ASCII `[\t\n\x0B\x0C\r ]`.
fn space_class(unicode: bool, negated: bool) -> Class {
    let ranges = if unicode {
        table_to_ranges(crate::unicode_tables::SPACE)
    } else {
        vec![ascii('\t', '\r'), ascii(' ', ' ')]
    };
    make_class(negated, ranges)
}

#[cfg(test)]
mod class_set_tests {
    use super::*;

    fn r(start: char, end: char) -> ClassRange {
        ClassRange { start, end }
    }

    #[test]
    fn complement_handles_the_edges_and_the_surrogate_hole() {
        let all = [r('\0', char::MAX)];
        assert_eq!(complement(&[]), all);
        assert_eq!(complement(&all), []);
        assert_eq!(
            complement(&[r('\0', '\u{D7FF}')]),
            [r('\u{E000}', char::MAX)]
        );
        assert_eq!(
            complement(&[r('\u{E000}', char::MAX)]),
            [r('\0', '\u{D7FF}')]
        );
        assert_eq!(
            complement(&[r('b', 'c')]),
            [r('\0', 'a'), r('d', char::MAX)]
        );
    }

    /// `ClassItem` folds only `\P{..}` items before complementing them. That is
    /// enough only while the shorthand sets are closed under case folding.
    #[test]
    fn shorthand_classes_are_closed_under_case_folding() {
        for class in [
            digit_class(true, false),
            word_class(true, false),
            space_class(true, false),
        ] {
            assert_eq!(case_fold_closure(class.clone()), class);
        }
    }
}
