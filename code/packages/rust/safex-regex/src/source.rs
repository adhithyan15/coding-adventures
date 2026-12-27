//! # A SafeX source rendering (SAFEX20 §4)
//!
//! `explain` offers the pattern written as SafeX source, where the parsed tree
//! has a spelling there. For `^[a-z]+(-\d{2})?$`:
//!
//! ```text
//! pattern translated:
//!   whole text
//!   at least 1 of lowercase ascii letter
//!   optional ("-", exactly 2 of digit)
//! ```
//!
//! It is a **reading**, not a promise of the same results: SafeX finds the
//! leftmost-longest match and refuses ambiguity, while the regex finds the
//! leftmost-first one. So it is offered only for a pattern that passed the
//! ambiguity check. It is not compiled here (the SafeX front end is another
//! crate, which this one does not depend on).
//!
//! The walk uses its own stack, and the output is capped.

use crate::ast::{children, Assertion, Ast, Kind};
use crate::options::ApiMode;
use crate::ranges;
use crate::unicode_tables as unicode;
use std::fmt::Write as _;

const MAX_BYTES: usize = 4_096;
const MAX_ITEMS: usize = 16;

/// How a rendered piece may be used.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Matches nothing but the empty string: there is no such step.
    Empty,
    /// May stand anywhere, including under a count.
    Atom,
    /// One step.
    Step,
    /// Several steps.
    Steps,
}

struct Piece {
    text: String,
    shape: Shape,
}

impl Piece {
    fn new(text: String, shape: Shape) -> Self {
        Self { text, shape }
    }

    fn atom(self) -> String {
        match self.shape {
            Shape::Atom => self.text,
            _ => format!("({})", self.text),
        }
    }
}

fn quoted(c: char) -> String {
    match c {
        '"' => "\\\"".into(),
        '\\' => "\\\\".into(),
        '\n' => "\\n".into(),
        '\t' => "\\t".into(),
        ' '..='~' => c.into(),
        _ => format!("\\u{{{:X}}}", u32::from(c)),
    }
}

fn literal(text: &str) -> String {
    let body: String = text.chars().map(quoted).collect();
    format!("\"{body}\"")
}

fn named(set: &[(u32, u32)]) -> Option<&'static str> {
    let full = [(0, 0xD7FF), (0xE000, 0x10_FFFF)];
    let table: [(&str, &[(u32, u32)]); 14] = [
        ("digit", &[(0x30, 0x39)]),
        ("ascii letter", &[(0x41, 0x5A), (0x61, 0x7A)]),
        ("uppercase ascii letter", &[(0x41, 0x5A)]),
        ("lowercase ascii letter", &[(0x61, 0x7A)]),
        ("space", &[(0x20, 0x20)]),
        ("tab", &[(0x09, 0x09)]),
        ("whitespace", &[(0x09, 0x0D), (0x20, 0x20)]),
        ("hex digit", &[(0x30, 0x39), (0x41, 0x46), (0x61, 0x66)]),
        ("letter", unicode::LETTER),
        ("uppercase letter", unicode::UPPERCASE_LETTER),
        ("lowercase letter", unicode::LOWERCASE_LETTER),
        ("unicode whitespace", unicode::WHITE_SPACE),
        ("any character", &full),
        (
            "any character except a line break",
            &[(0, 9), (0x0B, 0x0C), (0x0E, 0xD7FF), (0xE000, 0x10_FFFF)],
        ),
    ];
    table
        .iter()
        .find(|(_, ranges)| *ranges == set)
        .map(|&(name, _)| name)
}

/// The set as a list of literals and ranges.
fn items(set: &[(u32, u32)]) -> Option<Vec<String>> {
    if set.len() > MAX_ITEMS {
        return None;
    }
    let mut out = Vec::new();
    for &(low, high) in set {
        let (low, high) = (char::from_u32(low)?, char::from_u32(high)?);
        if low == high {
            out.push(literal(&low.to_string()));
        } else {
            out.push(format!(
                "from {} to {}",
                literal(&low.to_string()),
                literal(&high.to_string())
            ));
        }
    }
    Some(out)
}

fn class(set: &[(u32, u32)]) -> Option<Piece> {
    if let Some(name) = named(set) {
        // A named set ending in words is still one atom.
        return Some(Piece::new(name.into(), Shape::Atom));
    }
    let negated = ranges::negate(set);
    let (text, one) = if negated.len() < set.len() {
        let mut text = "any character".to_owned();
        for item in items(&negated)? {
            let _ = write!(text, " except {item}");
        }
        (text, false)
    } else {
        let items = items(set)?;
        (items.join(" or "), items.len() == 1)
    };
    Some(if one {
        Piece::new(text, Shape::Atom)
    } else {
        Piece::new(format!("({text})"), Shape::Atom)
    })
}

fn assertion(assertion: &Assertion) -> Option<Piece> {
    let fixed = |text: &str| Some(Piece::new(text.to_owned(), Shape::Step));
    let window = |direction: &str, others: &[(u32, u32)]| {
        let set = class(others)?.text;
        let set = set.trim_start_matches('(').trim_end_matches(')');
        Some(Piece::new(
            format!("not {direction} {}", format_args!("({set})")),
            Shape::Step,
        ))
    };
    match assertion {
        Assertion::TextStart => fixed("start of text"),
        Assertion::TextEnd => fixed("end of text"),
        Assertion::LineStartCrlf => fixed("start of line"),
        Assertion::LineEndCrlf => fixed("end of line"),
        Assertion::LineStart { others } => window("after", others),
        Assertion::LineEnd { others } => window("before", others),
        // SafeX writes word boundaries on a step (`as a whole word`), not as
        // a position.
        Assertion::AsciiWord { .. } | Assertion::Word { .. } => None,
    }
}

fn counted(min: u32, max: Option<u32>, body: Piece) -> Option<Piece> {
    if body.shape == Shape::Empty || max == Some(0) {
        return Some(Piece::new(String::new(), Shape::Empty));
    }
    if (min, max) == (1, Some(1)) {
        return Some(body);
    }
    let body = body.atom();
    let text = match (min, max) {
        (0, Some(1)) => format!("optional {body}"),
        (0, None) => format!("any number of {body}"),
        (min, None) => format!("at least {min} of {body}"),
        (0, Some(max)) => format!("at most {max} of {body}"),
        (min, Some(max)) if min == max => format!("exactly {min} of {body}"),
        (min, Some(max)) => format!("between {min} and {max} of {body}"),
    };
    Some(Piece::new(text, Shape::Step))
}

/// One step after another.
fn sequence(parts: Vec<Piece>) -> Piece {
    let mut parts: Vec<Piece> = parts
        .into_iter()
        .filter(|p| p.shape != Shape::Empty)
        .collect();
    match parts.len() {
        0 => Piece::new(String::new(), Shape::Empty),
        1 => parts.remove(0),
        _ => {
            let texts: Vec<String> = parts.into_iter().map(|p| p.text).collect();
            Piece::new(texts.join(", "), Shape::Steps)
        }
    }
}

fn choice(parts: Vec<Piece>) -> Piece {
    let all = parts.len();
    let mut branches: Vec<String> = parts
        .into_iter()
        .filter(|p| p.shape != Shape::Empty)
        .map(Piece::atom)
        .collect();
    let optional = branches.len() < all;
    let body = match branches.len() {
        0 => return Piece::new(String::new(), Shape::Empty),
        1 => Piece::new(branches.remove(0), Shape::Atom),
        _ => Piece::new(format!("either {}", branches.join(" or ")), Shape::Step),
    };
    if optional {
        Piece::new(format!("optional {}", body.atom()), Shape::Step)
    } else {
        body
    }
}

fn step(ast: &Ast, root: usize) -> Option<Piece> {
    let mut done: Vec<Piece> = Vec::new();
    let mut tasks = vec![(root, false)];
    let mut bytes = 0_usize;
    while let Some((index, ready)) = tasks.pop() {
        let node = &ast.nodes[index];
        if !ready {
            tasks.push((index, true));
            tasks.extend(children(&node.kind).iter().rev().map(|&c| (c, false)));
            continue;
        }
        let piece = match &node.kind {
            Kind::Char(c) => Piece::new(literal(&c.to_string()), Shape::Atom),
            Kind::Class(set) => class(set)?,
            Kind::Assert(a) => assertion(a)?,
            Kind::Concat(c) => {
                let parts = done.split_off(done.len() - c.len());
                // Adjacent literals read better as one.
                let mut merged: Vec<Piece> = Vec::new();
                for (part, &child) in parts.into_iter().zip(c) {
                    let both_literal = matches!(ast.nodes[child].kind, Kind::Char(_))
                        && merged.last().is_some_and(|last| {
                            last.shape == Shape::Atom
                                && last.text.starts_with('"')
                                && last.text.ends_with('"')
                        });
                    match merged.last_mut() {
                        Some(last) if both_literal => {
                            last.text.pop();
                            last.text.push_str(&part.text[1..]);
                        }
                        _ => merged.push(part),
                    }
                }
                sequence(merged)
            }
            Kind::Alt(c) => choice(done.split_off(done.len() - c.len())),
            Kind::Capture { group, .. } => {
                let body = done.pop()?;
                if body.shape == Shape::Empty {
                    return None;
                }
                let body = if body.shape == Shape::Steps {
                    body.atom()
                } else {
                    body.text
                };
                Piece::new(format!("capture group_{group}: {body}"), Shape::Step)
            }
            Kind::Repeat { min, max, .. } => counted(*min, *max, done.pop()?)?,
        };
        bytes = bytes.saturating_add(piece.text.len());
        if piece.text.len() > MAX_BYTES || bytes > MAX_BYTES * 16 {
            return None;
        }
        done.push(piece);
    }
    done.pop()
}

fn is(ast: &Ast, index: usize, start: bool) -> bool {
    matches!(
        (&ast.nodes[index].kind, start),
        (Kind::Assert(Assertion::TextStart), true) | (Kind::Assert(Assertion::TextEnd), false)
    )
}

/// The whole pattern, or `None` where SafeX has no spelling for part of it.
pub(crate) fn render(ast: &Ast, api: ApiMode) -> Option<String> {
    // The top level is one step per line; `^...$` becomes the scope.
    let mut top: Vec<usize> = match &ast.nodes[ast.root].kind {
        Kind::Concat(items) => items.clone(),
        _ => vec![ast.root],
    };
    let mut scope = match api {
        ApiMode::Search => "anywhere in the text",
        ApiMode::AtStart => "at the start of the text",
        ApiMode::FullMatch => "whole text",
    };
    if api != ApiMode::FullMatch && top.first().is_some_and(|&n| is(ast, n, true)) {
        top.remove(0);
        scope = "at the start of the text";
    }
    if scope == "at the start of the text" && top.last().is_some_and(|&n| is(ast, n, false)) {
        top.pop();
        scope = "whole text";
    }
    let mut out = format!("pattern translated:\n  {scope}\n");
    let mut run = String::new();
    let mut steps = 0;
    let flush = |run: &mut String, out: &mut String| {
        if !run.is_empty() {
            let _ = writeln!(out, "  {}", literal(run));
            run.clear();
        }
    };
    for index in top {
        if let Kind::Char(c) = ast.nodes[index].kind {
            run.push(c);
            steps += 1;
        } else {
            let piece = step(ast, index)?;
            if piece.shape == Shape::Empty {
                continue;
            }
            flush(&mut run, &mut out);
            let _ = writeln!(out, "  {}", piece.text);
            steps += 1;
        }
        if out.len() + run.len() > MAX_BYTES {
            return None;
        }
    }
    flush(&mut run, &mut out);
    (steps > 0).then_some(out)
}
