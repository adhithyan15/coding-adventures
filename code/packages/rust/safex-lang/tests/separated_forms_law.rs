//! SAFEX20 §7.5, the law of lists **written out by hand**, by brute force:
//! no way of writing a list that splits two ways may be accepted.
//!
//! An item `X` and a separator `S` are each one or two steps from a small
//! stock over `a`, `b` and `,`. The stock holds separators that can be empty
//! or partly empty, and runs that could "fill" an item. The list `X` by `S`
//! is then written out every way below, with four kinds of repetition `R`.
//!
//! ```text
//!   the oracle                              the compiler
//!   every reading of every text of up       is every writing of this list
//!   to 6 characters: does one split?  ───>  refused?
//! ```
//!
//! The law is asked **one way**. A writing that is refused though the list
//! splits one way is only counted.
//!
//! | Name | Written | |
//! |---|---|---|
//! | forward | `X, R(S X)` | |
//! | mirrored | `R(X S), X` | |
//! | terminated | `X, R(S X), S` | |
//! | mirrored, terminated | `R(X S), X, S` | |
//! | regrouped, terminated | `X, S, R(X S)` | the list is `(X S)+` |
//! | led | `S, R(X S), X` | |
//! | led, forward | `S, X, R(S X)` | |
//! | regrouped, led | `R(S X), S, X` | the list is `(S X)+` |
//! | two written | `X, S, X, R(S X)` | |
//! | two, regrouped | `X, S, X, S, R(X S)` | |
//! | turned `t` | the body of the repetition started `t` steps into `X S` | cuts inside `X` or `S` |
//!
//! Turning is asked only of the unterminated list. A terminated list whose
//! body is cut inside an item is not read as that list (SAFEX20 §7.5).
//!
//! Two shapes are accepted on purpose, and the oracle knows them:
//!
//! - `S` that is only copies of `X`, or a run of the one character class `X`
//!   is, is a repetition in steps and not a list;
//! - a **filling run** between exactly two items (`alnum, optional (between 0
//!   and 61 of (alnum or "-"), alnum)`, a DNS label). Such a text can be
//!   "cut" at the run, which may be nothing. It cannot be **read** two ways:
//!   the items are of a fixed length and stand at the two ends. So only the
//!   second question is asked of it. With no bound on the items that stops
//!   being true, and both are asked.

mod support;

use safex_lang::{compile, Options, Parameters};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use support::Rng;

/// The longest list text the oracle writes out.
const LENGTH: usize = 6;

/// One step: between `min` and `max` characters of `set`.
#[derive(Clone, Copy, PartialEq)]
struct Step {
    min: usize,
    max: Option<usize>,
    set: &'static str,
}

const fn step(min: usize, max: Option<usize>, set: &'static str) -> Step {
    Step { min, max, set }
}

const STOCK: [Step; 10] = [
    step(1, Some(1), "a"),
    step(1, Some(1), ","),
    step(1, Some(1), "b"),
    step(1, Some(1), "a,"),
    step(0, Some(1), "a"),
    step(0, Some(1), ","),
    step(0, Some(2), ","),
    step(0, Some(3), "a,"),
    step(0, None, "a"),
    step(1, None, "a"),
];

impl Step {
    fn source(&self) -> String {
        let quoted: Vec<String> = self.set.chars().map(|c| format!("\"{c}\"")).collect();
        let set = match quoted.as_slice() {
            [one] => one.clone(),
            many => format!("({})", many.join(" or ")),
        };
        match (self.min, self.max) {
            (1, Some(1)) => set,
            (0, Some(1)) => format!("optional {set}"),
            (0, Some(n)) => format!("at most {n} of {set}"),
            (0, None) => format!("any number of {set}"),
            (a, None) => format!("at least {a} of {set}"),
            (a, Some(b)) => format!("between {a} and {b} of {set}"),
        }
    }
}

fn source(steps: &[Step]) -> String {
    let parts: Vec<String> = steps.iter().map(Step::source).collect();
    parts.join(", ")
}

/// Every string of at most [`LENGTH`] characters the steps match.
fn words(steps: &[Step]) -> BTreeSet<String> {
    let mut all = BTreeSet::from([String::new()]);
    for step in steps {
        let mut next = BTreeSet::new();
        let mut run = BTreeSet::from([String::new()]);
        for count in 0..=step.max.unwrap_or(LENGTH).min(LENGTH) {
            if count >= step.min {
                next.extend(
                    all.iter()
                        .flat_map(|a| run.iter().map(move |b| format!("{a}{b}")))
                        .filter(|w| w.len() <= LENGTH),
                );
            }
            run = run
                .iter()
                .flat_map(|w| step.set.chars().map(move |c| format!("{w}{c}")))
                .filter(|w| w.len() <= LENGTH)
                .collect();
        }
        all = next;
    }
    all
}

/// What the oracle found.
#[derive(Clone, Copy, Default)]
struct Truth {
    /// A match of the separator holds a character of an item.
    cut: bool,
    /// One text has two readings.
    readings: bool,
}

/// Every reading of every short text of the list with `bounds` items.
fn oracle(items: &BTreeSet<String>, separators: &BTreeSet<String>, bounds: Bounds) -> Truth {
    let mut truth = Truth::default();
    let mut seen: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
    let nothing = BTreeSet::from([String::new()]);
    let mut stack = vec![(String::new(), Vec::<(usize, usize)>::new())];
    while let Some((text, spans)) = stack.pop() {
        if spans.len() >= bounds.0 {
            truth.cut |= separators.iter().filter(|s| !s.is_empty()).any(|s| {
                (0..text.len()).any(|i| {
                    text[i..].starts_with(s.as_str())
                        && spans.iter().any(|&(a, b)| i < b && a < i + s.len())
                })
            });
            let first = seen.entry(text.clone()).or_insert_with(|| spans.clone());
            truth.readings |= *first != spans;
            if truth.cut && truth.readings {
                break;
            }
        }
        if bounds.1.is_some_and(|max| spans.len() == max) {
            continue;
        }
        let befores = if spans.is_empty() {
            &nothing
        } else {
            separators
        };
        for before in befores {
            for item in items {
                let start = text.len() + before.len();
                if start + item.len() > LENGTH {
                    continue;
                }
                let mut spans = spans.clone();
                spans.push((start, start + item.len()));
                stack.push((format!("{text}{before}{item}"), spans));
            }
        }
    }
    truth
}

/// The least and most items.
type Bounds = (usize, Option<usize>);

/// One way of writing the list out.
struct Writing {
    name: String,
    body: String,
    bounds: Bounds,
    /// One item, an optional round, and nothing else.
    two_at_most: bool,
}

const REPETITIONS: [&str; 4] = ["any number of", "optional", "at most 2 of", "at least 1 of"];

fn writings(item: &[Step], separator: &[Step]) -> Vec<Writing> {
    let (x, s) = (item.to_vec(), separator.to_vec());
    let cat = |parts: &[&Vec<Step>]| -> Vec<Step> {
        parts.iter().flat_map(|p| p.iter().copied()).collect()
    };
    let (sx, xs) = (cat(&[&s, &x]), cat(&[&x, &s]));
    // (name, before, body, after, items written beside the repetition)
    let mut shapes = vec![
        ("forward", x.clone(), sx.clone(), vec![], 1),
        ("mirrored", vec![], xs.clone(), x.clone(), 1),
        ("terminated", x.clone(), sx.clone(), s.clone(), 1),
        ("mirrored, terminated", vec![], xs.clone(), xs.clone(), 1),
        ("regrouped, terminated", xs.clone(), xs.clone(), vec![], 1),
        ("led", s.clone(), xs.clone(), x.clone(), 1),
        ("led, forward", sx.clone(), sx.clone(), vec![], 1),
        ("regrouped, led", vec![], sx.clone(), sx.clone(), 1),
        ("two written", cat(&[&x, &s, &x]), sx.clone(), vec![], 2),
        ("two, regrouped", cat(&[&xs, &xs]), xs.clone(), vec![], 2),
    ]
    .into_iter()
    .map(|(name, a, b, c, n)| (name.to_owned(), a, b, c, n))
    .collect::<Vec<_>>();
    // `X (S X)(S X)`, the middle `|X S|` steps repeated instead of one round.
    let word = cat(&[&x, &sx, &sx]);
    let n = sx.len();
    for t in 1..n {
        shapes.push((
            format!("turned {t}"),
            word[..t].to_vec(),
            word[t..t + n].to_vec(),
            word[t + n..].to_vec(),
            2,
        ));
    }
    let mut made = Vec::new();
    for (name, before, body, after, written) in shapes {
        for count in REPETITIONS {
            let bounds = match count {
                "optional" => (written, Some(written + 1)),
                "at most 2 of" => (written, Some(written + 2)),
                "at least 1 of" => (written + 1, None),
                _ => (written, None),
            };
            let middle = format!("{count} ({})", source(&body));
            let parts: Vec<String> = [source(&before), middle, source(&after)]
                .into_iter()
                .filter(|p| !p.is_empty())
                .collect();
            made.push(Writing {
                name: name.clone(),
                body: parts.join(", "),
                bounds,
                two_at_most: count == "optional" && matches!(name.as_str(), "forward" | "mirrored"),
            });
        }
    }
    made
}

/// The accepted-on-purpose run: see the module documentation.
fn fills(separator: &[Step], item: &[Step]) -> bool {
    matches!(separator, [run] if run.min == 0
        && run.max != Some(1)
        && item.iter().all(|x| x.min == 1 && x.max == Some(1)
            && x.set.chars().all(|c| run.set.contains(c))))
}

#[derive(Default)]
struct Tally {
    refused: usize,
    accepted: usize,
    /// Refused though the list splits one way.
    over: usize,
}

#[derive(Default)]
struct Law {
    by_name: BTreeMap<String, Tally>,
    accepted_split: Vec<String>,
}

impl Law {
    fn pair(&mut self, item: &[Step], separator: &[Step]) {
        // An item that can be nothing is its own case (SAFEX20 §7.5).
        if words(item).contains("") {
            return;
        }
        if separator.len().is_multiple_of(item.len())
            && separator.chunks(item.len()).all(|c| c == item)
        {
            return;
        }
        // `"a", at most 3 of "a"`: a run of the item's own characters is more
        // copies of it, so `X, optional (S, X)` is one repetition in steps
        // (`at most 4 of "a"`) before any list is looked for.
        if let ([x], [s]) = (item, separator) {
            if x.set == s.set {
                return;
            }
        }
        let (items, separators) = (words(item), words(separator));
        let options = Options::default();
        let mut truths: HashMap<Bounds, Truth> = HashMap::new();
        for writing in writings(item, separator) {
            let truth = *truths
                .entry(writing.bounds)
                .or_insert_with(|| oracle(&items, &separators, writing.bounds));
            let exempt = writing.two_at_most && fills(separator, item);
            let splits = truth.readings || (truth.cut && !exempt);
            let pattern = format!("pattern p:\n    whole text\n    {}\n", writing.body);
            let accepted = compile(&pattern, None, &Parameters::new(), &options).is_ok();
            let tally = self.by_name.entry(writing.name.clone()).or_default();
            if accepted {
                tally.accepted += 1;
                if splits {
                    self.accepted_split.push(format!(
                        "{}: {}   (item {}; separator {})",
                        writing.name,
                        writing.body,
                        source(item),
                        source(separator)
                    ));
                }
            } else {
                tally.refused += 1;
                tally.over += usize::from(!splits && !truth.cut);
            }
        }
    }

    fn judge(&self) {
        let mut total = Tally::default();
        for (name, t) in &self.by_name {
            println!(
                "{name}: {} refused ({} though the list splits one way), {} accepted",
                t.refused, t.over, t.accepted
            );
            total.refused += t.refused;
            total.accepted += t.accepted;
        }
        println!(
            "total: {} writings, {} refused, {} accepted, {} accepted that split two ways",
            total.refused + total.accepted,
            total.refused,
            total.accepted,
            self.accepted_split.len()
        );
        let shown: Vec<&String> = self.accepted_split.iter().take(20).collect();
        assert!(
            self.accepted_split.is_empty(),
            "accepted, but the list splits two ways ({} writings): {shown:#?}",
            self.accepted_split.len()
        );
        // Both answers are common, or the law says little.
        assert!(
            total.accepted * 40 > total.refused && total.refused * 10 > total.accepted,
            "a weak sample"
        );
    }
}

/// Every sequence of one or two steps of the stock.
fn sequences() -> Vec<Vec<Step>> {
    let mut made: Vec<Vec<Step>> = STOCK.iter().map(|&a| vec![a]).collect();
    for a in STOCK {
        made.extend(STOCK.iter().map(|&b| vec![a, b]));
    }
    made
}

/// Pairs that have been accepted wrongly before, and a fixed random sample.
#[test]
fn no_writing_of_a_splitting_list_is_accepted() {
    let [a, comma, _b, either, opt_a, opt_comma, _commas, run, ..] = STOCK;
    let mut law = Law::default();
    for (item, separator) in [
        // Filling runs.
        (vec![a], vec![run]),
        (vec![a, comma], vec![run]),
        (vec![either], vec![run]),
        // Regroupings.
        (vec![a], vec![comma, opt_a]),
        (vec![a, comma], vec![comma]),
        (vec![a], vec![comma, comma]),
        (vec![a, comma], vec![opt_comma]),
        (vec![a, either], vec![comma]),
    ] {
        law.pair(&item, &separator);
    }
    let all = sequences();
    let mut rng = Rng::new(1);
    for _ in 0..150 {
        let item = rng.pick(&all).clone();
        let separator = rng.pick(&all).clone();
        law.pair(&item, &separator);
    }
    law.judge();
}

/// Every pair of the stock.
#[test]
#[ignore = "long: run in release"]
fn no_writing_of_a_splitting_list_is_accepted_at_length() {
    let all = sequences();
    let mut law = Law::default();
    for item in &all {
        for separator in &all {
            law.pair(item, separator);
        }
    }
    law.judge();
}
