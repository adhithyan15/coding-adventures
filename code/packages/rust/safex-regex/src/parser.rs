//! # The parser: one pass, an explicit stack
//!
//! Regex syntax nests through groups, and a recursive-descent parser would
//! nest its own calls with them: a pattern of a million `(` would be a stack
//! overflow. So the open groups live in a `Vec` of [`Frame`]s instead, with a
//! depth limit, and the parser is a flat loop:
//!
//! ```text
//! "a(b|c)*"
//!   a    atom into frame 0
//!   (    push frame 1
//!   b    atom into frame 1
//!   |    frame 1: finish a branch
//!   c    atom
//!   )    pop frame 1: its two branches become one atom of frame 0
//!   *    wrap frame 0's last atom
//! ```
//!
//! ## The allowlist
//!
//! Every construct the parser does not name is refused. When it can tell
//! where the refused construct ends, it notes a diagnostic, puts a stand-in
//! atom there and carries on, so one pass reports every problem. A tree with
//! diagnostics is never lowered. Only a budget stops the parse early.

use crate::ast::{Assertion, Ast, Kind, Node, Set};
use crate::diag::{Code, Diagnostic};
use crate::options::{CaptureMode, Dialect, Options};
use crate::ranges::{self, Ranges};
use crate::readings::{self, Family, Shorthand, Written, ASCII_DIGIT, ASCII_SPACE, ASCII_WORD};
use crate::unicode_tables as unicode;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// ECMAScript's `\w` and `\b` word set under `iu`: the two non-ASCII letters
/// that fold to ASCII ones are word characters too.
const ASCII_WORD_FOLDED: &[(u32, u32)] = &[
    (0x30, 0x39),
    (0x41, 0x5A),
    (0x5F, 0x5F),
    (0x61, 0x7A),
    (0x17F, 0x17F),
    (0x212A, 0x212A),
];
/// ECMAScript `\s`: `WhiteSpace` (which includes U+FEFF) and
/// `LineTerminator`. Unlike Unicode `White_Space` it has no U+0085.
const ES_SPACE: &[(u32, u32)] = &[
    (0x09, 0x0D),
    (0x20, 0x20),
    (0xA0, 0xA0),
    (0x1680, 0x1680),
    (0x2000, 0x200A),
    (0x2028, 0x2029),
    (0x202F, 0x202F),
    (0x205F, 0x205F),
    (0x3000, 0x3000),
    (0xFEFF, 0xFEFF),
];
const LF: &[(u32, u32)] = &[(0x0A, 0x0A)];
const CR_LF: &[(u32, u32)] = &[(0x0A, 0x0A), (0x0D, 0x0D)];
const ES_TERMINATORS: &[(u32, u32)] = &[(0x0A, 0x0A), (0x0D, 0x0D), (0x2028, 0x2029)];
/// The POSIX bracket classes, all ASCII.
const POSIX: &[(&str, &[(u32, u32)])] = &[
    ("alnum", &[(0x30, 0x39), (0x41, 0x5A), (0x61, 0x7A)]),
    ("alpha", &[(0x41, 0x5A), (0x61, 0x7A)]),
    ("ascii", &[(0x00, 0x7F)]),
    ("blank", &[(0x09, 0x09), (0x20, 0x20)]),
    ("cntrl", &[(0x00, 0x1F), (0x7F, 0x7F)]),
    ("digit", ASCII_DIGIT),
    ("graph", &[(0x21, 0x7E)]),
    ("lower", &[(0x61, 0x7A)]),
    ("print", &[(0x20, 0x7E)]),
    (
        "punct",
        &[(0x21, 0x2F), (0x3A, 0x40), (0x5B, 0x60), (0x7B, 0x7E)],
    ),
    ("space", ASCII_SPACE),
    ("upper", &[(0x41, 0x5A)]),
    ("word", ASCII_WORD),
    ("xdigit", &[(0x30, 0x39), (0x41, 0x46), (0x61, 0x66)]),
];

/// The flags in force at a point of the pattern.
#[derive(Clone, Copy, Debug)]
struct Flags {
    ignore_case: bool,
    multi_line: bool,
    dot_all: bool,
    crlf: bool,
    /// Rust's `u` (on by default). Always true for ECMAScript.
    unicode: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Root,
    Plain,
    Capture(usize),
    /// A refused group: parsed for its problems, then replaced by a stand-in.
    Refused,
}

/// What the last item was, which decides what a quantifier means.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Last {
    Nothing,
    Atom,
    Assertion,
}

struct Frame {
    start: usize,
    saved: Flags,
    group: Group,
    branches: Vec<usize>,
    items: Vec<usize>,
    branch_start: usize,
    last: Last,
}

/// An escape sequence, decoded.
enum Escape {
    Char(char),
    /// `\d`, `\w`, `\s`, `\p{..}`: a set, possibly complemented.
    Shorthand {
        set: &'static [(u32, u32)],
        negated: bool,
        /// A `\p{..}` property.
        property: bool,
        /// Which other readings other engines give it.
        family: Family,
    },
    Boundary {
        negated: bool,
    },
    TextStart,
    TextEnd,
    Refused(Code),
}

/// The outcome of a parse: a tree, and what was wrong with the source.
pub(crate) struct Parsed {
    pub(crate) ast: Ast,
    pub(crate) diagnostics: Vec<Diagnostic>,
    /// The whole tree was read (no budget stopped the parse).
    pub(crate) complete: bool,
    /// The first `\d`, `\w`, `\s` or `\b`, whose meaning differs by dialect.
    pub(crate) shorthand: Option<Range<usize>>,
    /// The first `$` outside multi-line mode.
    pub(crate) dollar: Option<Range<usize>>,
    /// The first construct whose meaning depends on the Unicode version.
    pub(crate) unicode: Option<Range<usize>>,
}

struct Parser<'p> {
    source: &'p str,
    at: usize,
    options: &'p Options<'p>,
    flags: Flags,
    ast: Ast,
    names: BTreeSet<String>,
    diagnostics: Vec<Diagnostic>,
    frames: Vec<Frame>,
    ranges: usize,
    stopped: bool,
    shorthand: Option<Range<usize>>,
    dollar: Option<Range<usize>>,
    unicode: Option<Range<usize>>,
    stand_in: Option<usize>,
    /// Built-in tables already charged: borrowed, so they cost once.
    tables: BTreeSet<(usize, usize)>,
    /// The widened set of each construct already widened: its source text,
    /// with the `i` and `u` flags it was under.
    widenings: BTreeMap<(&'p str, bool, bool), Option<usize>>,
    /// Ranges held by the widened sets.
    widened_ranges: usize,
    /// Where each capture group's `(` is.
    group_starts: Vec<usize>,
    /// Rust only: groups repeated zero times.
    dead: BTreeSet<usize>,
}

/// Parse `source` as `options.dialect`, reading the host flags first.
pub(crate) fn parse(source: &str, options: &Options<'_>) -> Parsed {
    let mut parser = Parser {
        source,
        at: 0,
        options,
        flags: Flags {
            ignore_case: false,
            multi_line: false,
            dot_all: false,
            crlf: false,
            unicode: true,
        },
        ast: Ast::default(),
        names: BTreeSet::new(),
        diagnostics: Vec::new(),
        frames: Vec::new(),
        ranges: 0,
        stopped: false,
        shorthand: None,
        dollar: None,
        unicode: None,
        stand_in: None,
        tables: BTreeSet::new(),
        widenings: BTreeMap::new(),
        widened_ranges: 0,
        group_starts: Vec::new(),
        dead: BTreeSet::new(),
    };
    if source.len() > options.front.max_pattern_bytes {
        parser.stop(Code::SourceLimit, 0..source.len());
    } else {
        parser.host_flags();
        parser.run();
    }
    // `regex` has no slot for a zero-times group after the last live one.
    while parser.dead.contains(&parser.ast.group_names.len()) {
        parser.ast.group_names.pop();
    }
    Parsed {
        complete: !parser.stopped,
        shorthand: parser.shorthand,
        dollar: parser.dollar,
        unicode: parser.unicode,
        ast: parser.ast,
        diagnostics: parser.diagnostics,
    }
}

impl<'p> Parser<'p> {
    fn es(&self) -> bool {
        self.options.dialect == Dialect::EcmaScript
    }

    fn refuse(&mut self, code: Code, span: Range<usize>) {
        self.probe(
            2,
            code.as_str()
                .bytes()
                .fold(0_u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b))),
        );
        self.diagnostics.push(Diagnostic::new(code, span));
    }

    /// A budget ran out: nothing further is read.
    fn stop(&mut self, code: Code, span: Range<usize>) {
        if !self.stopped {
            self.refuse(code, span);
            self.stopped = true;
        }
    }

    fn host_flags(&mut self) {
        let es = self.es();
        let flags = self.options.flags;
        let mut seen = BTreeSet::new();
        let mut bad = flags.len() > 16;
        let mut sets = false;
        for flag in flags.chars().take(16) {
            bad |= !seen.insert(flag);
            match flag {
                'i' => self.flags.ignore_case = true,
                'm' => self.flags.multi_line = true,
                's' => self.flags.dot_all = true,
                'u' => {}
                'R' if !es => self.flags.crlf = true,
                'd' if es => {}
                'v' if es => {
                    sets = true;
                    bad = true;
                }
                _ => bad = true,
            }
        }
        if bad {
            self.refuse(Code::Flag, 0..0);
        }
        if es && !sets && !seen.contains(&'u') {
            self.refuse(Code::UnicodeFlagRequired, 0..0);
        }
    }

    /// Tell a test's probe that a branch ran: `area` says where, `detail`
    /// which one.
    fn probe(&self, area: u32, detail: u32) {
        if let Some(probe) = self.options.probe {
            probe.reached(area << 16 | (detail & 0xFFFF));
        }
    }

    /// How deeply nested the cursor is, for the probe: 0 to 4.
    fn nesting(&self) -> u32 {
        self.frames.len().min(5).saturating_sub(1) as u32
    }

    fn peek(&self) -> Option<char> {
        self.source[self.at..].chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        Some(c)
    }

    fn eat(&mut self, c: char) -> bool {
        let found = self.peek() == Some(c);
        if found {
            self.at += c.len_utf8();
        }
        found
    }

    fn looking_at(&self, prefix: &str) -> bool {
        self.source[self.at..].starts_with(prefix)
    }

    /// Consume up to and including `end`, or everything.
    fn skip_past(&mut self, end: char) {
        match self.source[self.at..].find(end) {
            Some(found) => self.at += found + end.len_utf8(),
            None => self.at = self.source.len(),
        }
    }

    // --- Building the tree ----------------------------------------------

    fn node(&mut self, kind: Kind, span: Range<usize>) -> usize {
        if self.ast.nodes.len() >= self.options.front.max_nodes {
            self.stop(Code::ParseLimit, span.clone());
            // Nothing is lowered once stopped, so any index will do.
            return 0;
        }
        let nodes = &self.ast.nodes;
        let (nullable, has_capture) = match &kind {
            Kind::Char(_) | Kind::Class(_) => (false, false),
            Kind::Assert(_) => (true, false),
            Kind::Concat(c) => (
                c.iter().all(|&n| nodes[n].nullable),
                c.iter().any(|&n| nodes[n].has_capture),
            ),
            Kind::Alt(c) => (
                c.iter().any(|&n| nodes[n].nullable),
                c.iter().any(|&n| nodes[n].has_capture),
            ),
            Kind::Capture { child, .. } => (nodes[*child].nullable, true),
            Kind::Repeat { child, min, .. } => (
                *min == 0 || nodes[*child].nullable,
                nodes[*child].has_capture,
            ),
        };
        self.ast.nodes.push(Node {
            kind,
            span,
            nullable,
            has_capture,
        });
        self.ast.nodes.len() - 1
    }

    /// Charge `count` class ranges before they are built.
    fn charge(&mut self, count: usize, span: &Range<usize>) -> bool {
        self.ranges = self.ranges.saturating_add(count);
        if self.ranges > self.options.front.max_total_ranges {
            self.stop(Code::ParseLimit, span.clone());
        }
        !self.stopped
    }

    /// Charge a borrowed table the first time it is used.
    fn charge_table(&mut self, set: &'static [(u32, u32)], span: &Range<usize>) -> bool {
        if self.tables.insert((set.as_ptr() as usize, set.len())) {
            return self.charge(set.len(), span);
        }
        !self.stopped
    }

    fn push_item(&mut self, node: usize, last: Last) {
        if self.stopped {
            return;
        }
        if let Some(frame) = self.frames.last_mut() {
            frame.items.push(node);
            frame.last = last;
        }
    }

    fn atom(&mut self, kind: Kind, start: usize) -> Option<usize> {
        let node = self.node(kind, start..self.at);
        self.push_item(node, Last::Atom);
        (!self.stopped).then_some(node)
    }

    /// Record what engines other than the dialect's might read at `node`,
    /// which is spelled from `start` to the cursor. Rust only: an ECMAScript
    /// pattern is analysed for ECMAScript engines, whose sets are these.
    fn widen(
        &mut self,
        node: Option<usize>,
        start: usize,
        characters: &[(u32, u32)],
        vertical: bool,
        shorthands: &[Shorthand],
        negated: bool,
    ) {
        let (ignore_case, unicode) = (self.flags.ignore_case, self.flags.unicode);
        let same = !vertical
            && !(ignore_case && !unicode)
            && shorthands
                .iter()
                .all(|&(family, ..)| family == Family::Exact);
        let Some(node) = node else {
            return;
        };
        if self.es() || same || self.ast.widening_incomplete {
            return;
        }
        let source: &'p str = self.source;
        let key = (&source[start..self.at], ignore_case, unicode);
        let index = if let Some(&index) = self.widenings.get(&key) {
            index
        } else {
            let own = match &self.ast.nodes[node].kind {
                Kind::Char(c) => vec![(u32::from(*c), u32::from(*c))],
                Kind::Class(set) => set.to_vec(),
                _ => return,
            };
            let written = Written {
                characters,
                vertical,
                ignore_case,
                unicode,
            };
            let set = readings::widest(&written, shorthands, negated, &own);
            let index = (set != own).then(|| {
                self.widened_ranges = self.widened_ranges.saturating_add(set.len());
                self.ast.widened.push(Cow::Owned(set));
                self.ast.widened.len() - 1
            });
            self.widenings.insert(key, index);
            // Beyond this, say that silence means nothing rather than keep on.
            let most = self.options.front.max_total_ranges.saturating_mul(4);
            self.ast.widening_incomplete = self.widened_ranges > most;
            index
        };
        if let Some(index) = index {
            self.ast.analysed_as.insert(node, index);
        }
    }

    /// Where a refused construct was, so that what follows still parses. One
    /// node serves every such place, so that refusals do not use up the node
    /// budget and cut the list of them short.
    fn stand_in(&mut self, start: usize) {
        let node = match self.stand_in {
            Some(node) => node,
            None => self.node(Kind::Char('\0'), start..self.at),
        };
        self.stand_in = Some(node);
        self.push_item(node, Last::Atom);
    }

    fn assertion(&mut self, assertion: Assertion, start: usize) {
        let span = start..self.at;
        let affordable = match &assertion {
            Assertion::LineStart { others } | Assertion::LineEnd { others } => {
                self.charge(others.len(), &span)
            }
            Assertion::Word {
                word: Cow::Borrowed(word),
                ..
            } => self.charge_table(word, &span),
            _ => !self.stopped,
        };
        if affordable {
            let node = self.node(Kind::Assert(assertion), start..self.at);
            self.push_item(node, Last::Assertion);
        }
    }

    /// A literal scalar, widened to its case variants under `i`.
    fn literal(&mut self, c: char, start: usize) {
        if self.flags.ignore_case && !c.is_ascii() {
            self.unicode.get_or_insert(start..self.at);
        }
        if !self.flags.ignore_case {
            self.atom(Kind::Char(c), start);
            return;
        }
        let one = [(u32::from(c), u32::from(c))];
        let node = if c.is_ascii_alphabetic() {
            let folded = ranges::fold_ascii(one.to_vec(), self.flags.unicode);
            self.class(folded, start)
        } else {
            if self.flags.unicode && ranges::is_cased_non_ascii(c) {
                self.refuse(Code::CaseFolding, start..self.at);
            }
            self.atom(Kind::Char(c), start)
        };
        // `(?i-u)` folds ASCII alone; the other engines fold by Unicode.
        if !self.flags.unicode && (ranges::is_cased_non_ascii(c) || c.is_ascii_alphabetic()) {
            self.widen(node, start, &one, false, &[], false);
        }
    }

    /// The node made, unless the class was refused or the parse stopped.
    fn class(&mut self, set: Ranges, start: usize) -> Option<usize> {
        if set.is_empty() {
            self.refuse(Code::EmptyClass, start..self.at);
            self.stand_in(start);
            return None;
        }
        if !self.charge(set.len(), &(start..self.at)) {
            return None;
        }
        self.atom(Kind::Class(Cow::Owned(set)), start)
    }

    /// A built-in table used whole, borrowed rather than copied.
    fn table(&mut self, set: &'static [(u32, u32)], start: usize) -> Option<usize> {
        if !self.charge_table(set, &(start..self.at)) {
            return None;
        }
        self.atom(Kind::Class(Cow::Borrowed(set)), start)
    }

    fn finish_branch(&mut self, end: usize) {
        let Some(frame) = self.frames.last_mut() else {
            return;
        };
        let start = frame.branch_start;
        let mut items = std::mem::take(&mut frame.items);
        let branch = match items.len() {
            1 => items.remove(0),
            _ => self.node(Kind::Concat(items), start..end),
        };
        if let Some(frame) = self.frames.last_mut() {
            frame.branches.push(branch);
            frame.branch_start = end + 1;
            frame.last = Last::Nothing;
        }
    }

    /// Pop the innermost frame and return the node for its contents.
    fn close(&mut self, end: usize) -> Option<(Frame, usize)> {
        self.finish_branch(end);
        let mut frame = self.frames.pop()?;
        let mut branches = std::mem::take(&mut frame.branches);
        let body = match branches.len() {
            1 => branches.remove(0),
            _ => self.node(Kind::Alt(branches), frame.start..end),
        };
        self.flags = frame.saved;
        Some((frame, body))
    }

    fn open(&mut self, group: Group, start: usize) {
        if self.frames.len() > self.options.front.max_group_depth {
            return self.stop(Code::ParseLimit, start..self.at);
        }
        let kind = match group {
            Group::Root => 0,
            Group::Plain => 1,
            Group::Capture(_) => 2,
            Group::Refused => 3,
        };
        self.probe(3, kind << 4 | self.nesting());
        self.frames.push(Frame {
            start,
            saved: self.flags,
            group,
            branches: Vec::new(),
            items: Vec::new(),
            branch_start: self.at,
            last: Last::Nothing,
        });
    }

    fn run(&mut self) {
        self.open(Group::Root, 0);
        while !self.stopped {
            let start = self.at;
            let Some(c) = self.next() else {
                break;
            };
            // What kind of thing starts here, how deep, and after what.
            let after = self.frames.last().map_or(0, |f| f.last as u32);
            self.probe(1, u32::from(c).min(0x7F) << 6 | self.nesting() << 2 | after);
            match c {
                '(' => self.group(start),
                ')' => self.end_group(start),
                '|' => self.finish_branch(start),
                '*' | '+' | '?' | '{' => self.quantifier(c, start),
                '[' => self.bracket(start),
                '.' => self.dot(start),
                '^' => self.line_anchor(true, start),
                '$' => self.line_anchor(false, start),
                '\\' => self.escape_atom(start),
                ']' | '}' if self.es() => {
                    self.refuse(Code::Syntax, start..self.at);
                }
                _ => self.literal(c, start),
            }
        }
        if self.stopped {
            return;
        }
        while self.frames.len() > 1 {
            let unclosed = self.frames.last().map_or(0, |f| f.start);
            self.refuse(Code::Syntax, unclosed..unclosed + 1);
            self.close(self.source.len());
        }
        if let Some((_, root)) = self.close(self.source.len()) {
            self.ast.root = root;
        }
    }

    fn end_group(&mut self, start: usize) {
        if self.frames.len() <= 1 {
            return self.refuse(Code::Syntax, start..self.at);
        }
        let Some((frame, body)) = self.close(start) else {
            return;
        };
        if self.stopped {
            return;
        }
        let span = frame.start..self.at;
        match frame.group {
            Group::Capture(group) if self.options.captures == CaptureMode::Keep => {
                let node = self.node(Kind::Capture { group, child: body }, span);
                self.push_item(node, Last::Atom);
            }
            Group::Refused => {
                self.ast.refused.push(body);
                self.stand_in(frame.start);
            }
            _ => {
                // The group itself is no node; its body answers for it.
                if let Some(node) = self.ast.nodes.get_mut(body) {
                    node.span = span;
                }
                self.push_item(body, Last::Atom);
            }
        }
    }

    // --- Groups ---------------------------------------------------------

    fn group(&mut self, start: usize) {
        if self.looking_at("*") {
            self.skip_past(')');
            self.refuse(Code::ControlVerb, start..self.at);
            return self.stand_in(start);
        }
        if !self.eat('?') {
            return self.capture(None, start);
        }
        for (prefix, code) in [
            ("=", Code::Lookahead),
            ("!", Code::Lookahead),
            ("<=", Code::Lookbehind),
            ("<!", Code::Lookbehind),
            (">", Code::AtomicGroup),
            ("|", Code::NotAllowed),
        ] {
            if self.looking_at(prefix) {
                self.at += prefix.len();
                self.refuse(code, start..self.at);
                return self.open(Group::Refused, start);
            }
        }
        if self.eat(':') {
            return self.open(Group::Plain, start);
        }
        if self.looking_at("(") {
            // `(?(1)a|b)`: the condition parses as a group inside.
            self.refuse(Code::Conditional, start..self.at + 1);
            return self.open(Group::Refused, start);
        }
        let es = self.es();
        if !es && self.looking_at("P=") {
            self.skip_past(')');
            self.refuse(Code::Backreference, start..self.at);
            return self.stand_in(start);
        }
        if self.looking_at("<") || (!es && self.looking_at("P<")) {
            self.eat('P');
            self.at += 1;
            return self.named(start);
        }
        let recursion = self.looking_at("P>")
            || self
                .peek()
                .is_some_and(|c| matches!(c, 'R' | '&' | '+' | '0'..='9'))
            || (self.looking_at("-")
                && self.source[self.at + 1..].starts_with(|c: char| c.is_ascii_digit()));
        let other = match self.peek() {
            _ if recursion => Some(Code::Recursion),
            Some('#') => Some(Code::NotAllowed),
            Some('C') => Some(Code::ControlVerb),
            _ => None,
        };
        if let Some(code) = other {
            self.skip_past(')');
            self.refuse(code, start..self.at);
            return self.stand_in(start);
        }
        self.inline_flags(start);
    }

    fn named(&mut self, start: usize) {
        let from = self.at;
        let es = self.es();
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || (es && c == '$');
        while self.peek().is_some_and(word) {
            self.at += 1;
        }
        let name = &self.source[from..self.at];
        let first_ok = name.starts_with(|c: char| !c.is_ascii_digit());
        if !first_ok || !self.eat('>') {
            // Non-ASCII and escaped names are valid in the dialects but not on
            // this list; anything else is malformed.
            let unlisted = self.peek().is_some_and(|c| {
                !c.is_ascii() || (es && c == '\\') || (!es && matches!(c, '.' | '[' | ']'))
            });
            let code = if unlisted {
                Code::NotAllowed
            } else {
                Code::Syntax
            };
            self.skip_past('>');
            self.refuse(code, start..self.at);
            return self.open(Group::Refused, start);
        }
        self.capture(Some(name.to_owned()), start);
    }

    fn capture(&mut self, name: Option<String>, start: usize) {
        if self.ast.group_names.len() >= self.options.front.max_groups {
            return self.stop(Code::ParseLimit, start..self.at);
        }
        if let Some(name) = &name {
            if !self.names.insert(name.clone()) {
                self.refuse(Code::Syntax, start..self.at);
            }
        }
        self.ast.group_names.push(name);
        self.group_starts.push(start);
        self.open(Group::Capture(self.ast.group_names.len()), start);
    }

    /// `(?imsRux-imsRux)` or `(?flags:...)`, Rust only.
    fn inline_flags(&mut self, start: usize) {
        let mut flags = self.flags;
        let mut on = true;
        let mut seen = BTreeSet::new();
        let mut since_dash = true;
        let mut unsupported = self.es();
        loop {
            match self.next() {
                Some(':') => break self.open(Group::Plain, start),
                Some(')') => {
                    if seen.is_empty() {
                        self.refuse(Code::Syntax, start..self.at);
                    }
                    if let Some(frame) = self.frames.last_mut() {
                        frame.last = Last::Nothing;
                    }
                    break;
                }
                Some('-') if on => {
                    on = false;
                    since_dash = false;
                    continue;
                }
                Some(flag @ ('i' | 'm' | 's' | 'R' | 'U' | 'u' | 'x')) => {
                    if !seen.insert(flag) {
                        self.refuse(Code::Syntax, start..self.at);
                    }
                    since_dash = true;
                    match flag {
                        'i' => flags.ignore_case = on,
                        'm' => flags.multi_line = on,
                        's' => flags.dot_all = on,
                        'R' => flags.crlf = on,
                        'u' => flags.unicode = on,
                        _ => unsupported |= on,
                    }
                    continue;
                }
                _ => {
                    self.refuse(Code::Syntax, start..self.at);
                    self.skip_past(')');
                    return self.stand_in(start);
                }
            }
        }
        if !since_dash {
            self.refuse(Code::Syntax, start..self.at);
        }
        if unsupported {
            self.refuse(Code::Flag, start..self.at);
        }
        // A `(...)` frame saved the flags before these; set them after.
        self.flags = flags;
    }

    // --- Quantifiers ----------------------------------------------------

    /// The digits at the cursor, saturating. `None` if there are none.
    fn number(&mut self) -> Option<u32> {
        let mut value = None;
        while let Some(digit) = self.peek().and_then(|c| c.to_digit(10)) {
            self.at += 1;
            value = Some(
                value
                    .unwrap_or(0_u32)
                    .saturating_mul(10)
                    .saturating_add(digit),
            );
        }
        value
    }

    /// The bounds after `{`, or `None` if this is not `{m}`, `{m,}`, `{m,n}`.
    fn bounds(&mut self) -> Option<(u32, Option<u32>)> {
        let min = self.number()?;
        let max = if self.eat(',') {
            self.number()
        } else {
            Some(min)
        };
        self.eat('}').then_some((min, max))
    }

    fn quantifier(&mut self, c: char, start: usize) {
        let (min, max) = match c {
            '*' => (0, None),
            '+' => (1, None),
            '?' => (0, Some(1)),
            _ => match self.bounds() {
                Some(bounds) => bounds,
                None => return self.refuse(Code::Syntax, start..self.at),
            },
        };
        let lazy = self.eat('?');
        let operator = start..self.at;
        // What follows a quantifier may not be another one.
        if self.eat('+') {
            self.refuse(Code::Possessive, start..self.at);
        } else {
            while let Some(more @ ('*' | '?' | '{' | '+')) = self.peek() {
                let from = self.at;
                self.at += 1;
                if more == '{' {
                    self.bounds();
                }
                self.refuse(Code::StackedQuantifier, from..self.at);
            }
        }
        if max.is_some_and(|max| max < min) {
            return self.refuse(Code::Syntax, operator);
        }
        let optional = max != Some(min);
        let (mut min, mut max) = (min, max);
        if min.max(max.unwrap_or(0)) > self.options.front.max_repeat {
            // Keep a loop in its place, so that `explain` still sees one.
            self.refuse(Code::RepeatLimit, operator.clone());
            (min, max) = (min.min(4), None);
        }
        let Some(frame) = self.frames.last_mut() else {
            return;
        };
        match frame.last {
            Last::Nothing => return self.refuse(Code::Syntax, operator),
            Last::Assertion => return self.refuse(Code::RepeatedAssertion, operator),
            Last::Atom => {}
        }
        let Some(child) = frame.items.pop() else {
            return self.refuse(Code::Syntax, operator);
        };
        if lazy && optional {
            self.refuse(Code::Lazy, operator.clone());
        }
        let node = &self.ast.nodes[child];
        let (from, nullable, has_capture) = (node.span.start, node.nullable, node.has_capture);
        let quantified = match &node.kind {
            Kind::Char(_) => 0,
            Kind::Class(_) => 1,
            Kind::Concat(_) => 2,
            Kind::Alt(_) => 3,
            Kind::Capture { .. } => 4,
            Kind::Repeat { .. } => 5,
            Kind::Assert(_) => 6,
        };
        let shape = min.min(4) << 8 | max.map_or(7, |m| m.min(6)) << 4;
        self.probe(
            4,
            shape | quantified << 1 | u32::from(lazy) | u32::from(nullable) << 12,
        );
        if self.es() && nullable && optional {
            self.refuse(Code::EmptyIteration, operator.clone());
        }
        if has_capture && max.is_none_or(|max| max > 1) {
            self.refuse(Code::CaptureInRepetition, from..operator.end);
        }
        if !self.es() && max == Some(0) && has_capture {
            let first = self.group_starts.partition_point(|&at| at < from);
            self.dead.extend(first + 1..=self.group_starts.len());
        }
        let end = self.at;
        let node = self.node(Kind::Repeat { child, min, max }, from..end);
        self.push_item(node, Last::Atom);
        // A second quantifier was already reported above.
    }

    // --- Atoms ----------------------------------------------------------

    fn dot(&mut self, start: usize) {
        if !self.flags.unicode {
            self.refuse(Code::NotScalar, start..self.at);
        }
        let excluded = match (self.flags.dot_all, self.es(), self.flags.crlf) {
            (true, ..) => &[],
            (false, true, _) => ES_TERMINATORS,
            (false, false, true) => CR_LF,
            (false, false, false) => LF,
        };
        self.class(ranges::negate(excluded), start);
    }

    fn line_anchor(&mut self, at_start: bool, start: usize) {
        let assertion = if !self.flags.multi_line {
            if at_start {
                Assertion::TextStart
            } else {
                self.dollar.get_or_insert(start..self.at);
                Assertion::TextEnd
            }
        } else if !self.es() && self.flags.crlf {
            if at_start {
                Assertion::LineStartCrlf
            } else {
                Assertion::LineEndCrlf
            }
        } else {
            let terminators = if self.es() { ES_TERMINATORS } else { LF };
            let others: Set = Cow::Owned(ranges::negate(terminators));
            if at_start {
                Assertion::LineStart { others }
            } else {
                Assertion::LineEnd { others }
            }
        };
        self.assertion(assertion, start);
    }

    fn escape_atom(&mut self, start: usize) {
        let escape = self.escape(false);
        if matches!(
            escape,
            Escape::Boundary { .. }
                | Escape::Shorthand {
                    property: false,
                    ..
                }
        ) {
            self.shorthand.get_or_insert(start..self.at);
        }
        let by_table = match &escape {
            Escape::Shorthand { property: true, .. } => true,
            Escape::Shorthand { .. } | Escape::Boundary { .. } => !self.es() && self.flags.unicode,
            _ => false,
        };
        if by_table {
            self.unicode.get_or_insert(start..self.at);
        }
        match escape {
            Escape::Char(c) => {
                // `\v` is one character to Rust, a class to PCRE and Perl.
                let vertical = &self.source[start..self.at] == "\\v";
                self.literal(c, start);
                if vertical && !self.stopped {
                    let node = self.ast.nodes.len() - 1;
                    self.widen(Some(node), start, &[(0x0B, 0x0B)], true, &[], false);
                }
            }
            Escape::Shorthand {
                set,
                negated,
                property,
                family,
            } => {
                if negated && !self.flags.unicode {
                    self.refuse(Code::NotScalar, start..self.at);
                }
                if property && self.flags.ignore_case {
                    self.refuse(Code::CaseFolding, start..self.at);
                }
                let node = if !negated && !self.flags.ignore_case {
                    self.table(set, start)
                } else {
                    let set = self.shorthand(set, negated);
                    self.class(set, start)
                };
                self.widen(node, start, &[], false, &[(family, set, negated)], false);
            }
            Escape::Boundary { negated } => {
                let es = self.es();
                let assertion = match (es, self.flags.unicode, self.flags.ignore_case) {
                    (false, true, _) => Assertion::Word {
                        negated,
                        word: Cow::Borrowed(unicode::WORD),
                    },
                    (true, _, true) => Assertion::Word {
                        negated,
                        word: Cow::Borrowed(ASCII_WORD_FOLDED),
                    },
                    _ => Assertion::AsciiWord { negated },
                };
                self.assertion(assertion, start);
            }
            Escape::TextStart => self.assertion(Assertion::TextStart, start),
            Escape::TextEnd => self.assertion(Assertion::TextEnd, start),
            Escape::Refused(code) => {
                self.refuse(code, start..self.at);
                self.stand_in(start);
            }
        }
    }

    /// A shorthand's set under the current flags: folded first, complemented
    /// afterwards, so `(?i)\W` never matches a case variant of a word
    /// character.
    fn shorthand(&self, set: &[(u32, u32)], negated: bool) -> Ranges {
        let mut set = set.to_vec();
        if self.flags.ignore_case {
            set = ranges::fold_ascii(set, self.flags.unicode);
        }
        if negated {
            set = ranges::negate(&set);
        }
        set
    }

    /// Up to `limit` hex digits (exactly `limit` when `exact`).
    fn hex(&mut self, limit: usize, exact: bool) -> Option<u32> {
        let mut value = 0_u32;
        let mut count = 0;
        while count < limit {
            let Some(digit) = self.peek().and_then(|c| c.to_digit(16)) else {
                break;
            };
            self.at += 1;
            value = value.saturating_mul(16).saturating_add(digit);
            count += 1;
        }
        (count > 0 && (!exact || count == limit)).then_some(value)
    }

    /// `{H...}` after `\x`, `\u` or `\U`.
    fn braced_hex(&mut self) -> Option<u32> {
        let value = self.hex(usize::MAX, false)?;
        self.eat('}').then_some(value)
    }

    fn code_point(&mut self, value: Option<u32>) -> Escape {
        match value {
            None => Escape::Refused(Code::Syntax),
            Some(0xD800..=0xDFFF) => Escape::Refused(Code::NotScalar),
            Some(v) if v > 0x7F && !self.flags.unicode => Escape::Refused(Code::NotScalar),
            Some(v) => char::from_u32(v).map_or(Escape::Refused(Code::Syntax), Escape::Char),
        }
    }

    /// Decode what follows a `\`.
    fn escape(&mut self, in_class: bool) -> Escape {
        let es = self.es();
        let Some(c) = self.next() else {
            return Escape::Refused(Code::Syntax);
        };
        let shorthand = |family, set, upper: bool| Escape::Shorthand {
            set,
            negated: upper,
            property: false,
            family,
        };
        let unicode = self.flags.unicode;
        let flags = u32::from(in_class) << 9 | u32::from(es) << 8 | u32::from(unicode) << 7;
        self.probe(5, flags | u32::from(c).min(0x7F));
        match c {
            'd' | 'D' => {
                let set = if !es && unicode {
                    unicode::DECIMAL_NUMBER
                } else {
                    ASCII_DIGIT
                };
                shorthand(Family::Digit, set, c == 'D')
            }
            'w' | 'W' => {
                let set = match (es, unicode) {
                    (false, true) => unicode::WORD,
                    _ => ASCII_WORD,
                };
                shorthand(Family::Word, set, c == 'W')
            }
            's' | 'S' => {
                let set = match (es, unicode) {
                    (true, _) => ES_SPACE,
                    (false, true) => unicode::WHITE_SPACE,
                    (false, false) => ASCII_SPACE,
                };
                shorthand(Family::Space, set, c == 'S')
            }
            'p' | 'P' => self.property(c == 'P'),
            'n' => Escape::Char('\n'),
            'r' => Escape::Char('\r'),
            't' => Escape::Char('\t'),
            'f' => Escape::Char('\x0C'),
            'v' => Escape::Char('\x0B'),
            'a' if !es => Escape::Char('\x07'),
            'b' if in_class && es => Escape::Char('\x08'),
            'b' | 'B' if !in_class => {
                // Rust's `\b{start}` and friends; `\b{2}` is a repetition.
                if !es
                    && self.looking_at("{")
                    && !self.source[self.at + 1..].starts_with(|c: char| c.is_ascii_digit())
                {
                    self.skip_past('}');
                    return Escape::Refused(Code::WordBoundaryKind);
                }
                Escape::Boundary { negated: c == 'B' }
            }
            '<' | '>' if !es && !in_class => Escape::Refused(Code::WordBoundaryKind),
            'A' if !es && !in_class => Escape::TextStart,
            'z' if !es && !in_class => Escape::TextEnd,
            '0' if es && !self.peek().is_some_and(|d| d.is_ascii_digit()) => Escape::Char('\0'),
            '1'..='9' if !in_class => {
                while self.peek().is_some_and(|d| d.is_ascii_digit()) {
                    self.at += 1;
                }
                Escape::Refused(Code::Backreference)
            }
            'k' if !in_class => {
                if self.eat('<') {
                    self.skip_past('>');
                } else if self.eat('{') {
                    self.skip_past('}');
                }
                Escape::Refused(Code::Backreference)
            }
            'g' if !in_class => {
                if self.eat('<') {
                    self.skip_past('>');
                    Escape::Refused(Code::Recursion)
                } else {
                    Escape::Refused(Code::Backreference)
                }
            }
            'c' if es => match self.next() {
                Some(letter) if letter.is_ascii_alphabetic() => {
                    Escape::Char(char::from(letter as u8 % 32))
                }
                _ => Escape::Refused(Code::Syntax),
            },
            'x' => {
                let value = if !es && self.eat('{') {
                    self.braced_hex()
                } else {
                    self.hex(2, true)
                };
                self.code_point(value)
            }
            'u' => {
                let value = if self.eat('{') {
                    self.braced_hex()
                } else {
                    let first = self.hex(4, true);
                    self.surrogate_pair(first)
                };
                self.code_point(value)
            }
            'U' if !es => {
                let value = if self.eat('{') {
                    self.braced_hex()
                } else {
                    self.hex(8, true)
                };
                self.code_point(value)
            }
            // Identity escapes. ECMAScript in `u` mode allows only syntax
            // characters; Rust allows any ASCII that is not a letter, digit,
            // `<` or `>`.
            _ if es && ("^$\\.*+?()[]{}|/".contains(c) || (in_class && c == '-')) => {
                Escape::Char(c)
            }
            _ if !es && c.is_ascii() && !c.is_ascii_alphanumeric() && !"<>".contains(c) => {
                Escape::Char(c)
            }
            'G' | 'Z' | 'K' | 'X' | 'R' | 'Q' | 'E' | 'h' | 'H' | 'V' | 'N' | 'o' | 'C' => {
                Escape::Refused(Code::NotAllowed)
            }
            _ => Escape::Refused(Code::Syntax),
        }
    }

    /// In `u` mode `😀` is one code point.
    fn surrogate_pair(&mut self, first: Option<u32>) -> Option<u32> {
        let high = first?;
        if !self.es() || !(0xD800..=0xDBFF).contains(&high) || !self.looking_at("\\u") {
            return Some(high);
        }
        let back = self.at;
        self.at += 2;
        match self.hex(4, true) {
            Some(low @ 0xDC00..=0xDFFF) => Some(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00)),
            _ => {
                self.at = back;
                Some(high)
            }
        }
    }

    /// `\p{Name}` or `\pL`.
    fn property(&mut self, negated: bool) -> Escape {
        let es = self.es();
        let name = if self.eat('{') {
            let from = self.at;
            let Some(length) = self.source[from..].find('}') else {
                self.at = self.source.len();
                return Escape::Refused(Code::Syntax);
            };
            self.at = from + length + 1;
            &self.source[from..from + length]
        } else if !es {
            let from = self.at;
            if self.next().is_none() {
                return Escape::Refused(Code::Syntax);
            }
            &self.source[from..self.at]
        } else {
            return Escape::Refused(Code::Syntax);
        };
        if !self.flags.unicode {
            return Escape::Refused(Code::NotAllowed);
        }
        let category = name
            .strip_prefix("General_Category=")
            .or_else(|| name.strip_prefix("gc="));
        let set = match (category.unwrap_or(name), category.is_some()) {
            ("L" | "Letter", _) => unicode::LETTER,
            ("Lu" | "Uppercase_Letter", _) => unicode::UPPERCASE_LETTER,
            ("Ll" | "Lowercase_Letter", _) => unicode::LOWERCASE_LETTER,
            ("Nd" | "Decimal_Number", _) => unicode::DECIMAL_NUMBER,
            ("White_Space", false) => unicode::WHITE_SPACE,
            _ => return Escape::Refused(Code::UnicodeProperty),
        };
        Escape::Shorthand {
            set,
            negated,
            property: true,
            family: Family::Exact,
        }
    }

    // --- Bracket classes ------------------------------------------------

    /// Skip the rest of a class that cannot be read, counting nested
    /// brackets.
    fn skip_class(&mut self) {
        let mut depth = 1_usize;
        while depth > 0 {
            match self.next() {
                Some('\\') => {
                    self.next();
                }
                Some('[') if !self.es() => depth += 1,
                Some(']') => depth -= 1,
                Some(_) => {}
                None => break,
            }
        }
    }

    /// One item of a class: a character, or a set.
    fn class_item(&mut self) -> Escape {
        match self.next() {
            Some('\\') => self.escape(true),
            Some(c) => Escape::Char(c),
            None => Escape::Refused(Code::Syntax),
        }
    }

    /// `[:name:]` or `[:^name:]` at the cursor (just before the `[`).
    fn posix(&mut self) -> Option<(&'static [(u32, u32)], bool)> {
        let rest = self.source[self.at..].strip_prefix("[:")?;
        let (negated, rest) = match rest.strip_prefix('^') {
            Some(rest) => (true, rest),
            None => (false, rest),
        };
        let (name, set) = POSIX.iter().find(|(name, _)| {
            rest.strip_prefix(name)
                .is_some_and(|after| after.starts_with(":]"))
        })?;
        self.at = self.source.len() - rest.len() + name.len() + 2;
        Some((set, negated))
    }

    /// Admit one written literal, range or shorthand before materializing it.
    /// Leading Rust literals use this same counter; the closing delimiter is
    /// syntax, not an item. Checking before addition also prevents overflow.
    fn admit_class_item(&mut self, items: &mut usize, start: usize) -> bool {
        if *items >= self.options.front.max_class_items {
            self.stop(Code::ParseLimit, start..self.at);
            return false;
        }
        *items += 1;
        true
    }

    fn bracket(&mut self, start: usize) {
        let es = self.es();
        let negated = self.eat('^');
        // Characters and ranges written in the class, and the shorthand sets,
        // each of which is added once however often it is written.
        let mut written: Ranges = Vec::new();
        let mut shorthands: Ranges = Vec::new();
        let mut used = BTreeSet::new();
        // For the widened set: each shorthand once, and whether `\v` is here.
        let mut families: BTreeSet<Shorthand> = BTreeSet::new();
        let mut vertical = false;
        let mut items = 0_usize;
        let mut problems = Vec::new();
        if !es {
            while self.eat('-') {
                if !self.admit_class_item(&mut items, start) {
                    return;
                }
                written.push((0x2D, 0x2D));
            }
            if written.is_empty() && self.eat(']') {
                if !self.admit_class_item(&mut items, start) {
                    return;
                }
                written.push((0x5D, 0x5D));
            }
        }
        loop {
            if self.eat(']') {
                break;
            }
            let at = self.at;
            if !self.admit_class_item(&mut items, start) {
                return;
            }
            if self.peek().is_none() {
                return self.refuse(Code::Syntax, start..self.at);
            }
            let mut posix = None;
            if !es {
                if self.looking_at("[") {
                    posix = self.posix();
                    if posix.is_none() {
                        self.skip_class();
                        self.refuse(Code::ClassOperation, at..self.at);
                        return self.stand_in(start);
                    }
                }
                if posix.is_none() && ["&&", "--", "~~"].iter().any(|op| self.looking_at(op)) {
                    self.skip_class();
                    self.refuse(Code::ClassOperation, start..self.at);
                    return self.stand_in(start);
                }
            }
            let item = match posix {
                Some((set, negated)) => Escape::Shorthand {
                    set,
                    negated,
                    property: false,
                    family: if set == [(0x00, 0x7F)] {
                        Family::Exact
                    } else {
                        Family::Posix
                    },
                },
                None => self.class_item(),
            };
            // `\v`, alone or at either end of a range.
            vertical |= !es && self.source[at..self.at] == *"\\v";
            let item_kind = match &item {
                Escape::Char(c) => u32::from(!c.is_ascii()),
                Escape::Shorthand { negated, .. } => 2 + u32::from(*negated),
                Escape::Refused(_) => 4,
                _ => 5,
            };
            self.probe(
                6,
                item_kind << 2 | u32::from(negated) << 1 | u32::from(posix.is_some()),
            );
            // Is a range starting here?
            let dash = self.looking_at("-")
                && !self.source[self.at + 1..].starts_with(']')
                && (es || !self.source[self.at + 1..].starts_with('-'));
            match item {
                Escape::Char(low) if dash => {
                    self.at += 1;
                    let end = self.at;
                    let high = self.class_item();
                    vertical |= !es && self.source[end..self.at] == *"\\v";
                    let high = match high {
                        Escape::Char(high) => high,
                        Escape::Refused(code) => {
                            problems.push(Diagnostic::new(code, at..self.at));
                            continue;
                        }
                        _ => {
                            problems.push(Diagnostic::new(Code::Syntax, at..self.at));
                            continue;
                        }
                    };
                    if high < low {
                        problems.push(Diagnostic::new(Code::Syntax, at..self.at));
                        continue;
                    }
                    written.push((low.into(), high.into()));
                }
                Escape::Char(c) => written.push((c.into(), c.into())),
                Escape::Shorthand {
                    set,
                    negated,
                    property,
                    family,
                } => {
                    families.insert((family, set, negated));
                    if dash {
                        problems.push(Diagnostic::new(Code::Syntax, at..self.at + 1));
                    }
                    if negated && !self.flags.unicode {
                        problems.push(Diagnostic::new(Code::NotScalar, at..self.at));
                    }
                    if property && self.flags.ignore_case {
                        problems.push(Diagnostic::new(Code::CaseFolding, at..self.at));
                    }
                    if property || (!es && self.flags.unicode) {
                        self.unicode.get_or_insert(at..self.at);
                    }
                    if used.insert((set.as_ptr() as usize, set.len(), negated)) {
                        let set = self.shorthand(set, negated);
                        if !self.charge(set.len(), &(start..self.at)) {
                            return;
                        }
                        shorthands.extend(set);
                    }
                }
                Escape::Refused(code) => problems.push(Diagnostic::new(code, at..self.at)),
                Escape::Boundary { .. } | Escape::TextStart | Escape::TextEnd => {
                    problems.push(Diagnostic::new(Code::Syntax, at..self.at));
                }
            }
        }
        if !self.flags.unicode && (negated || written.iter().any(|&(_, high)| high > 0x7F)) {
            problems.push(Diagnostic::new(Code::NotScalar, start..self.at));
        }
        if self.flags.ignore_case {
            if written.iter().any(|&(_, high)| high > 0x7F) {
                self.unicode.get_or_insert(start..self.at);
            }
            if self.flags.unicode && ranges::has_cased_non_ascii(&written) {
                problems.push(Diagnostic::new(Code::CaseFolding, start..self.at));
            }
            written = ranges::fold_ascii(written, self.flags.unicode);
        }
        // Folded or not makes no difference to what `widest` does with them.
        let characters = written.clone();
        written.extend(shorthands);
        let mut set = ranges::canonical(written);
        if negated {
            set = ranges::negate(&set);
        }
        if problems.is_empty() {
            let node = self.class(set, start);
            let families: Vec<Shorthand> = families.into_iter().collect();
            self.widen(node, start, &characters, vertical, &families, negated);
        } else {
            self.diagnostics.append(&mut problems);
            self.stand_in(start);
        }
    }
}
