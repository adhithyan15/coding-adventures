//! # `explain`: what a pattern means, in words (SAFEX20 §8)
//!
//! The reading is produced from the typed tree; the captures, scope and cost
//! from the compiled program. Every piece of source text is escaped.
//!
//! The cost line is **modelled** (SAFEX20 §9), not proved, and says so.

use crate::ast::*;
use crate::check::max_chars;
use crate::compiler::{
    admit_parameter_values, admit_parameters, analyse, compared, file_rules, has_list,
    rounds_to_probe, Options, Parameters, Unchecked, MAX_COMPARED, MAX_ROUND_PROBES,
};
use crate::diag::{Code, Diagnostic, Diagnostics};
use crate::link::{hidden, Library};
use crate::loader::Modules;
use crate::print::{self, literal};
use std::collections::BTreeMap;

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
        .map(|s| literal(s))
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
        AtomKind::Char(c, k) => format!("{}{}", literal(c), case(*k)),
        AtomKind::OneOf(l) => format!("one of {}", words(l)),
        AtomKind::Range(a, b) => {
            format!("character from {} to {}", literal(a), literal(b))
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
    crate::work::tick(1);
    match &s.kind {
        StepKind::Text(t, k) => format!("{}{}", literal(t), case(*k)),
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
                Stops::One(s) => literal(s),
                Stops::OneOf(l) => format!("any of {}", words(l)),
                Stops::LineStartingWith(s) => format!("a line starting with {}", literal(s)),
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
        StepKind::Use { target, args } if args.is_empty() => {
            format!("the snippet {}", target.text)
        }
        StepKind::Use { target, args } => format!(
            "the snippet {} given ({})",
            target.text,
            args.iter().map(step).collect::<Vec<_>>().join("; ")
        ),
        StepKind::Nested {
            open,
            close,
            depth,
            inner,
        } => format!(
            "{} and {} nested at most {depth} deep around {}",
            literal(open),
            literal(close),
            step(inner)
        ),
        StepKind::Wrapped { open, close, item } => format!(
            "{}, either bare or between {} and {}",
            step(item),
            literal(open),
            literal(close)
        ),
    }
}

/// The most capture names listed for one pattern, and the most characters of
/// one. Linking can make far more of both than the source has.
const MAX_LISTED_CAPTURES: usize = 32;
const MAX_LISTED_NAME: usize = 80;

/// The captures line: the first names, then how many more there are. Only the
/// listed ones are ever built.
fn captures(steps: &[Step]) -> Option<String> {
    let mut listed: Vec<(&str, String)> = Vec::new();
    let mut more = 0_usize;
    // The full names behind each cut form, in the order met.
    let mut cut: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for s in every_step(steps) {
        let StepKind::Capture { name, body, .. } = &s.kind else {
            continue;
        };
        if hidden(&name.text) {
            continue;
        }
        if listed.len() == MAX_LISTED_CAPTURES {
            more += 1;
            continue;
        }
        let bound = max_chars(body).map_or_else(
            || "no length bound".to_owned(),
            |n| format!("at most {n} characters"),
        );
        let full = name.text.as_str();
        if let Some((end, _)) = full.char_indices().nth(MAX_LISTED_NAME) {
            let same = cut.entry(&full[..end]).or_default();
            if !same.contains(&full) {
                same.push(full);
            }
        }
        listed.push((full, bound));
    }
    let listed: Vec<String> = listed
        .into_iter()
        .map(|(full, bound)| {
            let Some((end, _)) = full.char_indices().nth(MAX_LISTED_NAME) else {
                return format!("{full} ({bound})");
            };
            let shown = &full[..end];
            // Names that would read the same are numbered.
            let same = cut.get(shown).map_or(&[][..], Vec::as_slice);
            match same.iter().position(|&other| other == full) {
                Some(at) if same.len() > 1 => format!("{shown}…~{} ({bound})", at + 1),
                _ => format!("{shown}… ({bound})"),
            }
        })
        .collect();
    if listed.is_empty() {
        return None;
    }
    let mut line = listed.join("; ");
    if more > 0 {
        line.push_str(&format!("; and {more} more"));
    }
    Some(line)
}

/// Does the pattern use a parameter that has no value? Asked of the tree,
/// never of printed text: a literal may say anything.
fn waits(steps: &[Step], parameters: &Parameters) -> bool {
    every_step(steps)
        .iter()
        .any(|s| matches!(&s.kind, StepKind::Param(name) if !parameters.contains_key(&name.text)))
}

/// Does a capture hold `rest of line`?
fn captures_rest_of_line(steps: &[Step]) -> Option<Span> {
    every_step(steps)
        .into_iter()
        .filter(|s| matches!(s.kind, StepKind::Capture { .. }))
        .find_map(|capture| {
            every_step(std::slice::from_ref(capture))
                .into_iter()
                .find(|s| matches!(s.kind, StepKind::RestOfLine))
                .map(|s| s.span)
        })
}

/// Writes diagnostics until the file's budget for them is spent. A pattern
/// with issues never reads as one without.
struct Report<'a> {
    source: &'a str,
    /// [`crate::ExplainLimits::max_report_bytes`].
    limit: usize,
    /// Something was left out because the report was full.
    dropped: bool,
    left: usize,
    out: String,
}

impl Report<'_> {
    fn diagnostics(&mut self, found: &[Diagnostic]) {
        let shown = found.len().min(self.left);
        self.left -= shown;
        for d in &found[..shown] {
            if self.out.len() >= self.limit {
                // The report may be exactly `limit` long, so its length alone
                // does not show that something is missing.
                self.dropped = true;
                return;
            }
            self.out.push_str(&d.render(self.source));
            self.out.push('\n');
        }
        if shown < found.len() {
            self.out.push_str(&format!(
                "  and {} more diagnostics, not shown\n",
                found.len() - shown
            ));
        }
    }
}

/// Explain every pattern in `source`.
///
/// Parameters need no values: a pattern that uses one is explained, and the
/// checks that wait for the value are listed.
///
/// The whole call shares one budget ([`crate::ExplainLimits`]). A pattern past
/// it is read out and marked `NOT ANALYSED`, never "no issues".
///
/// # Errors
///
/// When source parsing or host parameter admission fails. A bounded pattern
/// that is refused is still
/// explained, with its diagnostics.
pub fn explain(
    source: &str,
    parameters: &Parameters,
    options: &Options,
) -> Result<String, Diagnostics> {
    explain_with(source, parameters, options, &Modules::none())
}

/// [`explain`], with modules to import from. It also lists the resolved set.
///
/// # Errors
///
/// When the source or its modules do not load and resolve.
pub fn explain_with(
    source: &str,
    parameters: &Parameters,
    options: &Options,
    modules: &Modules<'_>,
) -> Result<String, Diagnostics> {
    admit_parameters(parameters, options)?;
    let library = Library::load(source, modules, options)?;
    let file = library.root();
    admit_parameter_values(&file.parameters, parameters, options)?;
    let file_issues = file_rules(file, parameters, options);
    let limits = options.explain;
    // An analysed pattern runs the check twice, and once more for each
    // compared capture. Every run gets an equal share of the file's steps,
    // never more than one compilation would.
    let runs: u64 = file
        .patterns
        .iter()
        .take(limits.max_patterns)
        .map(|p| {
            // Linked one at a time and dropped: snippets add comparisons and
            // repetitions.
            let Ok(linked) = library.link(p) else {
                return 0;
            };
            let steps = &linked.pattern.steps;
            let compared = compared(steps).len().min(MAX_COMPARED);
            let rounds = rounds_to_probe(steps).len().min(MAX_ROUND_PROBES);
            2 + (compared + rounds + usize::from(has_list(steps))) as u64
        })
        .sum();
    let share =
        (limits.max_ambiguity_check_steps / runs.max(1)).min(options.vm.max_ambiguity_check_steps);
    let mut shared = *options;
    shared.vm.max_ambiguity_check_steps = share;
    let reduced = share < options.vm.max_ambiguity_check_steps;

    let mut report = Report {
        source,
        left: limits.max_diagnostics,
        limit: limits.max_report_bytes,
        dropped: false,
        out: String::new(),
    };
    report.diagnostics(&file_issues);
    let resolved = library.resolved();
    if !resolved.is_empty() {
        report.out.push_str(if library.pinned() {
            "modules, checked against the lock:\n"
        } else {
            "modules (the set is unpinned: no lock was given):\n"
        });
        for (id, hash, taken) in resolved {
            let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
            report
                .out
                .push_str(&format!("  {id} sha256:{hex}: {}\n", taken.join(", ")));
        }
    }
    for (index, pattern) in file.patterns.iter().enumerate() {
        if report.out.len() >= limits.max_report_bytes {
            report.out.push_str(&format!(
                "{} more patterns NOT SHOWN\n",
                file.patterns.len() - index
            ));
            break;
        }
        let scope = pattern.scope.map_or("no scope", print::scope);
        report
            .out
            .push_str(&format!("pattern {} ({scope})\n", pattern.name.text));
        let subject = match pattern.scope {
            Some(Scope::WholeText) => "a text that is",
            Some(Scope::Anywhere) => "the leftmost, then longest, piece of text that is",
            Some(Scope::AtStart) => "the longest start of the text that is",
            Some(Scope::EachLine | Scope::EachLineUnicode) => "a line that is",
            None => "",
        };
        report.out.push_str(&format!(
            "  reads: {subject} {}\n",
            sequence(&pattern.steps)
        ));
        if index >= limits.max_patterns {
            report.out.push_str(
                "  NOT ANALYSED: explain's budget for one file is spent; compile this pattern \
                 on its own\n",
            );
            continue;
        }

        let linked = match library.link(pattern) {
            Ok(linked) => linked,
            Err(e) => {
                report.out.push_str("  refused\n  issues:\n");
                report.diagnostics(&e.0);
                continue;
            }
        };
        let pattern = &linked.pattern;
        if let Some(names) = captures(&pattern.steps) {
            report.out.push_str(&format!("  captures: {names}\n"));
        }
        let mut issues: Vec<Diagnostic>;
        // What was not looked at. A pattern is called clean only if this is
        // empty.
        let mut skipped: Vec<&str> = Vec::new();
        // A stand-in value would prove nothing about the real one, so nothing
        // is compiled until the values are there.
        if waits(&pattern.steps, parameters) {
            issues = crate::check::check(pattern, &file.parameters, options.max_same_text_length);
            report
                .out
                .push_str("  deferred until the parameters have values\n");
            skipped.extend(["the ambiguity check", "expansion", "every budget"]);
        } else {
            let (result, unchecked_prefix) =
                analyse(pattern, &file.parameters, parameters, &shared);
            if unchecked_prefix.is_some() {
                skipped.push("how the text before a compared capture can be split");
            }
            match result {
                Ok(c) => {
                    let p = c.checked.weighted_size();
                    report.out.push_str(&format!(
                        "  cost: linear (modelled, not proved); at most {p} x (N + 1) steps for \
                         N characters; iteration at most 3 x that while the memo fits\n  \
                         policy: {:?}, unambiguous by the check\n",
                        c.checked.policies().match_policy
                    ));
                    issues = c.warnings;
                    if !shared.warnings
                        || issues.iter().any(|d| d.code == Code::WarningsNotAnalysed)
                    {
                        skipped.push("harmless splits (warnings)");
                    }
                }
                Err(e) => {
                    report.out.push_str("  refused\n");
                    let check_ran_out = e.0.iter().any(|d| d.code == Code::AmbiguityCheckLimit);
                    if check_ran_out {
                        skipped.push("the ambiguity check, which ran out of budget");
                    }
                    if reduced && (check_ran_out || unchecked_prefix == Some(Unchecked::Budget)) {
                        skipped.push(
                            "explain's share of the budget was small: compile this pattern on \
                             its own",
                        );
                    }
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
        let issues = linked.localize(&library, issues);
        let skipped = skipped.join("; ");
        if !issues.is_empty() {
            report.out.push_str("  issues:\n");
            report.diagnostics(&issues);
            if !skipped.is_empty() {
                report.out.push_str(&format!("  NOT ANALYSED: {skipped}\n"));
            }
        } else if !skipped.is_empty() {
            report.out.push_str(&format!(
                "  issues: none from the language rules; NOT ANALYSED: {skipped}\n"
            ));
        } else if !file_issues.is_empty() {
            report.out.push_str(
                "  issues: none in this pattern, but the file is refused (see the top)\n",
            );
        } else {
            report.out.push_str("  issues: none found\n");
        }
    }
    Ok(cut(report.out, limits.max_report_bytes, report.dropped))
}

/// The report, no longer than `limit` and the notice. A report that was cut
/// says so: a pattern whose issues were cut off must not read as clean.
fn cut(mut report: String, limit: usize, dropped: bool) -> String {
    if report.len() <= limit && !dropped {
        return report;
    }
    let mut end = limit.min(report.len());
    while !report.is_char_boundary(end) {
        end -= 1;
    }
    report.truncate(end);
    report.push_str(
        "\n… the report is cut at its size limit: what follows was NOT SHOWN, and may hold \
         issues. Explain or compile those patterns on their own.\n",
    );
    report
}
