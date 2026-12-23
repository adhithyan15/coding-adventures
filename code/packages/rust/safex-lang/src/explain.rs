//! # `explain`: what a pattern means, in words (SAFEX20 §8)
//!
//! The reading is produced from the typed tree; the captures, scope and cost
//! from the compiled program. Every piece of source text is escaped.
//!
//! The cost line is **modelled** (SAFEX20 §9), not proved, and says so.

use crate::ast::*;
use crate::check::max_chars;
use crate::compile::{compile_pattern, file_rules, Options, Parameters};
use crate::diag::{quoted, Code, Diagnostic, Diagnostics};
use crate::front;
use crate::print;

fn case(c: Case) -> &'static str {
    match c {
        Case::Exact => "",
        Case::IgnoreAscii => " in either ASCII case",
        Case::IgnoreUnicode => " in any case (Unicode folding)",
    }
}

fn words(items: &[String]) -> String {
    items
        .iter()
        .map(|s| quoted(s))
        .collect::<Vec<_>>()
        .join(", ")
}

fn atom(a: &SetAtom) -> String {
    match &a.kind {
        AtomKind::Named(n) => match n {
            NamedSet::Digit => "digit 0-9".to_owned(),
            NamedSet::AsciiLetter => "ASCII letter".to_owned(),
            NamedSet::UppercaseAsciiLetter => "uppercase ASCII letter".to_owned(),
            NamedSet::LowercaseAsciiLetter => "lowercase ASCII letter".to_owned(),
            NamedSet::Letter => "letter of any language".to_owned(),
            other => other.words().to_owned(),
        },
        AtomKind::Char(c, k) => format!("{}{}", quoted(c), case(*k)),
        AtomKind::OneOf(l) => format!("one of {}", words(l)),
        AtomKind::Range(a, b) => {
            format!("character from {} to {}", quoted(a), quoted(b))
        }
    }
}

fn set(s: &SetExpr) -> String {
    let mut out = atom(&s.first);
    for (op, a) in &s.rest {
        out.push_str(match op {
            SetOp::Or => " or ",
            SetOp::Except => " but not ",
        });
        out.push_str(&atom(a));
    }
    out
}

fn often(c: Count) -> String {
    match c {
        Count::Exactly(n) => format!("exactly {n} times"),
        Count::Between(m, n) => format!("{m} to {n} times, both included"),
        Count::AtLeast(n) => format!("{n} or more times"),
        Count::AtMost(n) => format!("at most {n} times"),
        Count::Any => "any number of times, maybe none".to_owned(),
    }
}

fn sequence(steps: &[Step]) -> String {
    steps.iter().map(step).collect::<Vec<_>>().join(", then ")
}

/// One step in words.
pub fn step(s: &Step) -> String {
    match &s.kind {
        StepKind::Text(t, k) => format!("{}{}", quoted(t), case(*k)),
        StepKind::Param(n) => format!("the value of parameter {}, taken literally", n.text),
        StepKind::Set(e) => format!("one character: {}", set(e)),
        StepKind::Plural(p) => format!("one or more {}", p.words().trim_end_matches(" run")),
        StepKind::Optional(x) => format!("optionally {}", step(x)),
        StepKind::Repeat {
            count,
            item,
            separator,
        } => {
            let mut out = format!("({}) {}", step(item), often(*count));
            if let Some(sep) = separator {
                out.push_str(&format!(", with ({}) between", step(sep)));
            }
            out
        }
        StepKind::Separated { item, separator } => format!(
            "one or more of ({}) with ({}) between",
            step(item),
            step(separator)
        ),
        StepKind::InlineEither(b) => format!(
            "either {}",
            b.iter().map(step).collect::<Vec<_>>().join(" or ")
        ),
        StepKind::BlockEither(b) => format!(
            "either {}",
            b.iter()
                .map(|s| format!("[{}]", sequence(s)))
                .collect::<Vec<_>>()
                .join(" or ")
        ),
        StepKind::AllOf(b) => format!("text that satisfies all of: {}", sequence(b)),
        StepKind::Group(steps) => format!("[{}]", sequence(steps)),
        StepKind::Capture {
            name,
            body,
            trimmed,
            count,
        } => format!(
            "{}{} ({}{})",
            name.text,
            if *count { " (a count)" } else { "" },
            step(body),
            if *trimmed {
                ", with surrounding whitespace removed"
            } else {
                ""
            }
        ),
        StepKind::Context {
            behind,
            negated,
            child,
        } => format!(
            "(a check: the text {} here {} {})",
            if *behind { "ending" } else { "starting" },
            if *negated { "is not" } else { "is" },
            step(child)
        ),
        StepKind::RestOfLine => "the rest of the line".to_owned(),
        StepKind::RestOfText => "the rest of the text".to_owned(),
        StepKind::LineBreak { unicode } => {
            if *unicode {
                "a line break (including U+0085, U+2028 and U+2029)".to_owned()
            } else {
                "a line break (CR LF, LF or CR)".to_owned()
            }
        }
        StepKind::Position(a) => format!(
            "(at the {})",
            match a {
                Anchor::StartOfLine => "start of a line",
                Anchor::EndOfLine => "end of a line",
                Anchor::StartOfText => "start of the text",
                Anchor::EndOfText => "end of the text",
            }
        ),
        StepKind::UpTo { include, stops } => {
            let stop = match stops {
                Stops::One(s) => quoted(s),
                Stops::OneOf(l) => format!("any of {}", words(l)),
                Stops::LineStartingWith(s) => format!("a line starting with {}", quoted(s)),
            };
            if *include {
                format!("everything up to and including the first {stop}")
            } else {
                format!("everything before the first {stop}")
            }
        }
        StepKind::WholeWord { item, word } => format!(
            "{} as a whole word (word characters: {})",
            step(item),
            word.as_ref()
                .map_or_else(|| "ASCII letter or digit or \"_\"".to_owned(), set)
        ),
        StepKind::Except { item, except } => {
            format!("{} but not {}", step(item), step(except))
        }
        StepKind::SameName(n) => format!("the same choice as {}", n.text),
        StepKind::SameText(n) => format!("the same text as {}", n.text),
        StepKind::SameCount {
            counted,
            name,
            at_least,
        } => format!(
            "({}) {} as many times as {}",
            step(counted),
            if *at_least { "at least" } else { "exactly" },
            name.text
        ),
        StepKind::RunSame(n) => format!("one character repeated {n} or more times"),
        StepKind::Nested {
            open,
            close,
            depth,
            inner,
        } => format!(
            "{} and {} nested at most {depth} deep around {}",
            quoted(open),
            quoted(close),
            step(inner)
        ),
        StepKind::Wrapped { open, close, item } => format!(
            "{}, either bare or between {} and {}",
            step(item),
            quoted(open),
            quoted(close)
        ),
    }
}

/// Captures in source order with their length bound.
fn captures(steps: &[Step], out: &mut Vec<String>) {
    let mut stack: Vec<&Step> = steps.iter().rev().collect();
    while let Some(s) = stack.pop() {
        let mut children: Vec<&Step> = Vec::new();
        match &s.kind {
            StepKind::Capture { name, body, .. } => {
                let bound = max_chars(body).map_or_else(
                    || "no length bound".to_owned(),
                    |n| format!("at most {n} characters"),
                );
                out.push(format!("{} ({bound})", name.text));
                children.push(body);
            }
            StepKind::Optional(x) => children.push(x),
            StepKind::Repeat { item, .. } | StepKind::WholeWord { item, .. } => children.push(item),
            StepKind::InlineEither(b) | StepKind::Group(b) | StepKind::AllOf(b) => {
                children.extend(b)
            }
            StepKind::BlockEither(b) => children.extend(b.iter().flatten()),
            StepKind::Wrapped { item, .. } => children.push(item),
            _ => {}
        }
        stack.extend(children.into_iter().rev());
    }
}

fn uses_parameter(steps: &[Step]) -> bool {
    print::file(&File {
        parameters: Vec::new(),
        patterns: vec![PatternDecl {
            name: Name::new("p"),
            scope: None,
            steps: steps.to_vec(),
        }],
    })
    .contains("the text of ")
}

/// Does a capture hold `rest of line`?
fn captures_rest_of_line(steps: &[Step]) -> Option<Span> {
    let mut stack: Vec<(&Step, bool)> = steps.iter().map(|s| (s, false)).collect();
    while let Some((s, inside)) = stack.pop() {
        match &s.kind {
            StepKind::RestOfLine if inside => return Some(s.span),
            StepKind::Capture { body, .. } => stack.push((body, true)),
            StepKind::Optional(x) => stack.push((x, inside)),
            StepKind::Group(b) | StepKind::InlineEither(b) => {
                stack.extend(b.iter().map(|s| (s, inside)))
            }
            StepKind::BlockEither(b) => stack.extend(b.iter().flatten().map(|s| (s, inside))),
            _ => {}
        }
    }
    None
}

/// Explain every pattern in `source`.
///
/// Parameters need no values: a pattern that uses one is explained, and the
/// checks that wait for the value are listed.
///
/// # Errors
///
/// Only when the source does not parse. A pattern that is refused is still
/// explained, with its diagnostics.
pub fn explain(
    source: &str,
    parameters: &Parameters,
    options: &Options,
) -> Result<String, Diagnostics> {
    let file = front::parse(source, &options.source)?;
    let file_issues = file_rules(&file, parameters, options);
    let mut out = String::new();
    for d in &file_issues {
        out.push_str(&format!("{}\n", d.render(source)));
    }
    for pattern in &file.patterns {
        let scope = pattern.scope.map_or("no scope", print::scope);
        out.push_str(&format!("pattern {} ({scope})\n", pattern.name.text));
        let subject = match pattern.scope {
            Some(Scope::WholeText) => "a text that is",
            Some(Scope::Anywhere) => "the leftmost, then longest, piece of text that is",
            Some(Scope::AtStart) => "the longest start of the text that is",
            Some(Scope::EachLine | Scope::EachLineUnicode) => "a line that is",
            None => "",
        };
        out.push_str(&format!(
            "  reads: {subject} {}\n",
            sequence(&pattern.steps)
        ));
        let mut names = Vec::new();
        captures(&pattern.steps, &mut names);
        if !names.is_empty() {
            out.push_str(&format!("  captures: {}\n", names.join("; ")));
        }

        let mut issues: Vec<Diagnostic>;
        let waiting = uses_parameter(&pattern.steps)
            && file
                .parameters
                .iter()
                .any(|p| !parameters.contains_key(&p.text));
        // A stand-in value would prove nothing about the real one, so nothing
        // is compiled until the values are there.
        if waiting {
            issues = crate::check::check(pattern, &file.parameters, options.max_same_text_length);
            out.push_str(
                "  deferred until the parameters have values: the ambiguity check, \
                 expansion and every budget\n",
            );
        } else {
            match compile_pattern(pattern, &file.parameters, parameters, options) {
                Ok(c) => {
                    let p = c.checked.weighted_size();
                    out.push_str(&format!(
                        "  cost: linear (modelled, not proved); at most {p} x (N + 1) steps for \
                         N characters; iteration at most 3 x that while the memo fits\n  \
                         policy: {:?}, unambiguous by the check\n",
                        c.checked.policies().match_policy
                    ));
                    issues = c.warnings;
                }
                Err(e) => {
                    out.push_str("  refused\n");
                    issues = e.0;
                }
            }
        }
        if !matches!(pattern.scope, Some(Scope::EachLineUnicode)) {
            if let Some(span) = captures_rest_of_line(&pattern.steps) {
                issues.push(Diagnostic::new(
                    Code::LineSeparatorInRest,
                    span,
                    "this `rest of line` capture can hold U+0085, U+2028 or U+2029, which \
                     some consumers treat as line breaks",
                ));
            }
        }
        if issues.is_empty() {
            out.push_str("  issues: none found\n");
        } else {
            out.push_str("  issues:\n");
            for d in issues {
                out.push_str(&format!("{}\n", d.render(source)));
            }
        }
    }
    Ok(out)
}
