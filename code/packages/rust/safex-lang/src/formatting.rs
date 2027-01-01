//! # Typed tree → canonical source
//!
//! One step per line, four spaces per block. `parse(print(file)) == file` for
//! every file the parser can produce, apart from one shape the syntax cannot
//! write: inside parentheses steps are separated by commas, and a `one of`
//! list takes every following literal. `tests/roundtrip.rs` checks the law on
//! generated trees.

use crate::ast::*;
use crate::lexsafe;

/// `text` as a SafeX literal, with every invisible or control character
/// written as `\u{…}`.
pub fn literal(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() || lexsafe::is_invisible(c) || lexsafe::is_line_separator(c) => {
                out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn list(items: &[String]) -> String {
    items
        .iter()
        .map(|s| literal(s))
        .collect::<Vec<_>>()
        .join(", ")
}

fn case(c: Case) -> &'static str {
    match c {
        Case::Exact => "",
        Case::IgnoreAscii => " ignoring case",
        Case::IgnoreUnicode => " ignoring case (Unicode)",
    }
}

fn atom(a: &SetAtom) -> String {
    match &a.kind {
        AtomKind::Named(n) => n.words().to_owned(),
        AtomKind::Char(c, k) => format!("{}{}", literal(c), case(*k)),
        AtomKind::OneOf(l) => format!("one of {}", list(l)),
        AtomKind::Range(a, b) => format!("from {} to {}", literal(a), literal(b)),
    }
}

/// A set as written.
pub fn set(s: &SetExpr) -> String {
    let mut out = atom(&s.first);
    for (op, a) in &s.rest {
        out.push_str(match op {
            SetOp::Or => " or ",
            SetOp::Except => " except ",
        });
        out.push_str(&atom(a));
    }
    out
}

/// A count as written, without the `of`.
pub fn count(c: Count) -> String {
    match c {
        Count::Exactly(n) => format!("exactly {n}"),
        Count::Between(m, n) => format!("between {m} and {n}"),
        Count::AtLeast(n) => format!("at least {n}"),
        Count::AtMost(n) => format!("at most {n}"),
        Count::Any => "any number".to_owned(),
    }
}

fn anchor(a: Anchor) -> &'static str {
    match a {
        Anchor::StartOfLine => "start of line",
        Anchor::EndOfLine => "end of line",
        Anchor::StartOfText => "start of text",
        Anchor::EndOfText => "end of text",
    }
}

/// A step that is not a block, on one line.
pub fn step(s: &Step) -> String {
    crate::work::tick(1);
    match &s.kind {
        StepKind::Text(t, k) => format!("{}{}", literal(t), case(*k)),
        StepKind::Param(n) => format!("the text of {}", n.text),
        StepKind::Set(e) => set(e),
        StepKind::Plural(p) => p.words().to_owned(),
        StepKind::Optional(x) => format!("optional {}", step(x)),
        StepKind::Repeat {
            count: c,
            item,
            separator,
        } => {
            let mut out = format!("{} of {}", count(*c), step(item));
            if let Some(sep) = separator {
                out.push_str(&format!(", separated by {}", step(sep)));
            }
            out
        }
        StepKind::Separated { item, separator } => {
            format!("{}, repeated, separated by {}", step(item), step(separator))
        }
        StepKind::InlineEither(b) => format!(
            "either {}",
            b.iter().map(step).collect::<Vec<_>>().join(" or ")
        ),
        // Blocks are printed by `block`; on one line they have no form.
        StepKind::BlockEither(_) => String::from("either:"),
        StepKind::AllOf(_) => String::from("all of:"),
        StepKind::Group(steps) => format!(
            "({})",
            steps.iter().map(step).collect::<Vec<_>>().join(", ")
        ),
        StepKind::Capture {
            name,
            count: counted,
            body,
            trimmed,
        } => format!(
            "capture {}: {}{}{}",
            name.text,
            if *counted { "count of " } else { "" },
            step(body),
            if *trimmed { ", trimmed" } else { "" }
        ),
        StepKind::Context {
            behind,
            negated,
            child,
        } => format!(
            "{}{} {}",
            if *negated { "not " } else { "" },
            if *behind { "after" } else { "before" },
            step(child)
        ),
        StepKind::RestOfLine => "rest of line".to_owned(),
        StepKind::RestOfText => "rest of text".to_owned(),
        StepKind::LineBreak { unicode } => {
            if *unicode {
                "unicode line break".to_owned()
            } else {
                "line break".to_owned()
            }
        }
        StepKind::Position(a) => anchor(*a).to_owned(),
        StepKind::UpTo {
            include: include_stop,
            stops,
        } => {
            let stops = match stops {
                Stops::One(s) => literal(s),
                Stops::OneOf(l) => format!("one of {}", list(l)),
                Stops::LineStartingWith(s) => format!("a line starting with {}", literal(s)),
            };
            format!(
                "text up to {}{stops}",
                if *include_stop { "and including " } else { "" }
            )
        }
        StepKind::WholeWord { item, word } => {
            let mut out = format!("{} as a whole word", step(item));
            if let Some(w) = word {
                out.push_str(&format!(", where word characters are {}", set(w)));
            }
            out
        }
        StepKind::Except { item, except } => format!("{}, except {}", step(item), step(except)),
        StepKind::SameName(n) => format!("the same {}", n.text),
        StepKind::SameText(n) => format!("the same text as {}", n.text),
        StepKind::SameCount {
            counted,
            name,
            at_least,
        } => format!(
            "{} {} as {}",
            if *at_least {
                "at least as many"
            } else {
                "the same count of"
            },
            step(counted),
            name.text
        ),
        StepKind::RunSame(n) => format!("a run of the same character, at least {n} long"),
        StepKind::Use { target, args } if args.is_empty() => target.text.clone(),
        StepKind::Use { target, args } => format!(
            "{} ({})",
            target.text,
            args.iter().map(step).collect::<Vec<_>>().join(", ")
        ),
        StepKind::Nested {
            open,
            close,
            depth,
            inner,
        } => format!(
            "nested {} and {}, at most {depth} deep, containing {}",
            literal(open),
            literal(close),
            step(inner)
        ),
        StepKind::Wrapped { open, close, item } => format!(
            "optionally wrapped in {} and {}: {}",
            literal(open),
            literal(close),
            step(item)
        ),
    }
}

fn block(steps: &[Step], depth: usize, out: &mut String) {
    let pad = "    ".repeat(depth);
    for s in steps {
        match &s.kind {
            StepKind::BlockEither(branches) => {
                for (i, b) in branches.iter().enumerate() {
                    let word = if i == 0 { "either" } else { "or" };
                    out.push_str(&format!("{pad}{word}:\n"));
                    block(b, depth + 1, out);
                }
            }
            StepKind::AllOf(b) => {
                out.push_str(&format!("{pad}all of:\n"));
                block(b, depth + 1, out);
            }
            _ => {
                out.push_str(&pad);
                out.push_str(&step(s));
                out.push('\n');
            }
        }
    }
}

/// A scope line.
pub fn scope(s: Scope) -> &'static str {
    match s {
        Scope::WholeText => "whole text",
        Scope::Anywhere => "anywhere in the text",
        Scope::AtStart => "at the start of the text",
        Scope::EachLine => "each line",
        Scope::EachLineUnicode => "each line (Unicode line breaks)",
    }
}

/// The whole file.
pub fn file(f: &File) -> String {
    let mut out = String::new();
    if let Some(v) = f.version {
        out.push_str(&format!("safex {v}\n"));
    }
    for i in &f.imports {
        let module = literal(&i.module);
        match &i.prefix {
            Some(p) => out.push_str(&format!("use {module} as {}\n", p.text)),
            None => {
                let names: Vec<String> = i
                    .names
                    .iter()
                    .map(|(n, alias)| match alias {
                        Some(a) => format!("{} as {}", n.text, a.text),
                        None => n.text.clone(),
                    })
                    .collect();
                out.push_str(&format!("use {} from {module}\n", names.join(", ")));
            }
        }
    }
    for p in &f.parameters {
        out.push_str(&format!("parameter {}\n", p.text));
    }
    for s in &f.snippets {
        if s.private {
            out.push_str("private ");
        }
        out.push_str(&format!("snippet {}", s.name.text));
        if !s.formals.is_empty() {
            let formals: Vec<&str> = s.formals.iter().map(|f| f.text.as_str()).collect();
            out.push_str(&format!(" ({})", formals.join(", ")));
        }
        out.push_str(":\n");
        block(&s.steps, 1, &mut out);
    }
    for p in &f.patterns {
        out.push_str(&format!("pattern {}:\n", p.name.text));
        if let Some(s) = p.scope {
            out.push_str(&format!("    {}\n", scope(s)));
        }
        block(&p.steps, 1, &mut out);
    }
    out
}
