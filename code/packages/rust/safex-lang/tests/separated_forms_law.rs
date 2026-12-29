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
//! # Two repetitions of one body
//!
//! A second law writes the body **twice**, `R1` and `R2` each any number of,
//! optional or at least 1 (nine pairs), with the two adjacent (`R1, R2`) or
//! with one round written out between them. Judging only the first of them
//! hid lists that split two ways, so each must be judged from its own side.
//! Its stock also has literals of two characters (`"a,"`, `"k;"`) and a
//! choice of literals, which are one step each and not a set of characters.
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

use safex_lang::{compile, Code, Options, Parameters};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use support::Rng;

/// The longest list text the oracle writes out.
const LENGTH: usize = 6;

/// One step: between `min` and `max` times one of the things it names.
#[derive(Clone, Copy, PartialEq)]
struct Step {
    min: usize,
    max: Option<usize>,
    /// The characters of a set, when `literals` is empty.
    set: &'static str,
    /// Or whole literals: one is a literal, several are `either`.
    literals: &'static [&'static str],
}

const fn step(min: usize, max: Option<usize>, set: &'static str) -> Step {
    Step {
        min,
        max,
        set,
        literals: &[],
    }
}

/// Exactly one of the literals, each kept whole.
const fn literals(literals: &'static [&'static str]) -> Step {
    Step {
        min: 1,
        max: Some(1),
        set: "",
        literals,
    }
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
    /// The texts one time through the step may be.
    fn choices(&self) -> Vec<String> {
        if self.literals.is_empty() {
            self.set.chars().map(String::from).collect()
        } else {
            self.literals.iter().map(|&l| l.to_owned()).collect()
        }
    }

    fn source(&self) -> String {
        let quoted: Vec<String> = self.choices().iter().map(|c| format!("\"{c}\"")).collect();
        let set = match quoted.as_slice() {
            [one] => one.clone(),
            many if self.literals.is_empty() => format!("({})", many.join(" or ")),
            many => format!("(either {})", many.join(" or ")),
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
                .flat_map(|w| step.choices().into_iter().map(move |c| format!("{w}{c}")))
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

/// A list written out: its steps before the repetition, the repeated body,
/// the steps after, and how many items are written outside the body.
type Shape = (String, Vec<Step>, Vec<Step>, Vec<Step>, usize);

/// The ways of writing a list of `item` by `separator` (see the module
/// documentation).
fn shapes(item: &[Step], separator: &[Step]) -> Vec<Shape> {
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
    shapes
}

/// The steps before, one repetition and the steps after, as source. An empty
/// part is left out.
fn joined(parts: &[String]) -> String {
    let parts: Vec<&str> = parts
        .iter()
        .map(String::as_str)
        .filter(|p| !p.is_empty())
        .collect();
    parts.join(", ")
}

fn writings(item: &[Step], separator: &[Step]) -> Vec<Writing> {
    let mut made = Vec::new();
    for (name, before, body, after, written) in shapes(item, separator) {
        for count in REPETITIONS {
            let (low, high) = count_bounds(count);
            let bounds = (written + low, high.map(|h| written + h));
            let middle = format!("{count} ({})", source(&body));
            made.push(Writing {
                name: name.clone(),
                body: joined(&[source(&before), middle, source(&after)]),
                bounds,
                two_at_most: count == "optional" && matches!(name.as_str(), "forward" | "mirrored"),
            });
        }
    }
    made
}

/// The least and most rounds one repetition adds.
fn count_bounds(count: &str) -> Bounds {
    match count {
        "optional" => (0, Some(1)),
        "at most 2 of" => (0, Some(2)),
        "at least 1 of" => (1, None),
        _ => (0, None),
    }
}

/// The repetitions the two-repetition law writes, in every pair.
const PAIRED: [&str; 3] = ["any number of", "optional", "at least 1 of"];

/// Every writing with **two** repetitions of the body: adjacent, or with one
/// round written out between them. That round is one more item.
fn twice_writings(item: &[Step], separator: &[Step]) -> Vec<Writing> {
    let mut made = Vec::new();
    for (name, before, body, after, written) in shapes(item, separator) {
        for first in PAIRED {
            for second in PAIRED {
                for apart in [false, true] {
                    let ((a, b), (c, d)) = (count_bounds(first), count_bounds(second));
                    let written = written + usize::from(apart);
                    let between = if apart { source(&body) } else { String::new() };
                    let round = source(&body);
                    made.push(Writing {
                        name: format!("{name}{}", if apart { ", apart" } else { ", twice" }),
                        body: joined(&[
                            source(&before),
                            format!("{first} ({round})"),
                            between,
                            format!("{second} ({round})"),
                            source(&after),
                        ]),
                        bounds: (written + a + c, b.zip(d).map(|(b, d)| written + b + d)),
                        two_at_most: false,
                    });
                }
            }
        }
    }
    made
}

/// The accepted-on-purpose run: see the module documentation.
fn fills(separator: &[Step], item: &[Step]) -> bool {
    matches!(separator, [run] if run.min == 0
        && run.max != Some(1)
        && item.iter().all(|x| x.min == 1 && x.max == Some(1)
            && x.choices().iter().all(|w| w.chars().all(|c| run.set.contains(c)))))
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
    /// Ask the law of every writing `written` makes of this list.
    fn pair(
        &mut self,
        item: &[Step],
        separator: &[Step],
        written: fn(&[Step], &[Step]) -> Vec<Writing>,
    ) {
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
            if x.literals.is_empty() && s.literals.is_empty() && x.set == s.set {
                return;
            }
        }
        let (items, separators) = (words(item), words(separator));
        let options = Options::default();
        let mut truths: HashMap<Bounds, Truth> = HashMap::new();
        for writing in written(item, separator) {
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

/// Every sequence of one or two steps of a stock.
fn sequences_of(stock: &[Step]) -> Vec<Vec<Step>> {
    let mut made: Vec<Vec<Step>> = stock.iter().map(|&a| vec![a]).collect();
    for &a in stock {
        made.extend(stock.iter().map(|&b| vec![a, b]));
    }
    made
}

/// Every sequence of one or two steps of the first law's stock.
fn sequences() -> Vec<Vec<Step>> {
    sequences_of(&STOCK)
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
        law.pair(&item, &separator, writings);
    }
    let all = sequences();
    let mut rng = Rng::new(1);
    for _ in 0..150 {
        let item = rng.pick(&all).clone();
        let separator = rng.pick(&all).clone();
        law.pair(&item, &separator, writings);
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
            law.pair(item, separator, writings);
        }
    }
    law.judge();
}

/// The stock of the two-repetition law: single characters, an optional one, a
/// run, a two-character literal and a choice of literals.
const TWICE_STOCK: [Step; 8] = [
    step(1, Some(1), "a"),
    step(1, Some(1), ","),
    step(1, Some(1), "a,"),
    step(0, Some(1), ","),
    step(1, None, "a"),
    literals(&["a,"]),
    literals(&["k;", "j"]),
    literals(&[";"]),
];

/// Lists with the body written twice that were once accepted though they
/// split two ways, each as the source that was accepted.
fn refused_as_split(body: &str) {
    let source = format!("pattern p:\n    whole text\n    {body}\n");
    let Err(found) = compile(&source, None, &Parameters::new(), &Options::default()) else {
        panic!("accepted, but it splits two ways: {body}");
    };
    assert_eq!(
        found.0[0].code,
        Code::AmbiguousSeparator,
        "{body}: {found:?}"
    );
}

/// `R(X S), R(X S), X, S`: only the second repetition stands beside `X, S`.
#[test]
fn a_second_repetition_before_a_terminated_list_is_judged() {
    refused_as_split(
        "any number of ((\"a\" or \",\"), \",\"), any number of ((\"a\" or \",\"), \",\"), \
         \"a\" or \",\", \",\"",
    );
}

/// An `optional` round, then any number of the same one.
#[test]
fn a_repetition_after_an_optional_one_is_judged() {
    let x = "(at least 1 of (\"a\" or \";\"))";
    refused_as_split(&format!(
        "optional ({x}, \";\"), any number of ({x}, \";\"), {x}, \";\""
    ));
}

/// The same with an `optional` round second, over every letter.
#[test]
fn an_optional_repetition_after_another_is_judged() {
    let x = "(at least 1 of (letter or \",\"))";
    refused_as_split(&format!(
        "any number of ({x}, \",\"), optional ({x}, \",\"), {x}, \",\""
    ));
}

/// Led by its separator, with an item that is a choice of literals.
#[test]
fn a_second_repetition_of_a_led_list_is_judged() {
    let x = "(either \"k;\" or \"j\")";
    refused_as_split(&format!(
        "\";\", any number of ({x}, \";\"), any number of ({x}, \";\"), {x}"
    ));
}

/// Led by its separator, with a literal item that ends in it.
#[test]
fn a_second_repetition_of_a_literal_item_is_judged() {
    refused_as_split("\",\", any number of (\"a,\", \",\"), any number of (\"a,\", \",\"), \"a,\"");
}

/// The lists behind the named cases, and a fixed random sample.
#[test]
fn no_writing_of_a_splitting_list_with_two_repetitions_is_accepted() {
    let [a, comma, either, _opt_comma, _run, a_comma, kj, semi] = TWICE_STOCK;
    let mut law = Law::default();
    for (item, separator) in [
        (vec![either], vec![comma]),
        (vec![a_comma], vec![comma]),
        (vec![kj], vec![semi]),
        (vec![a, comma], vec![comma]),
    ] {
        law.pair(&item, &separator, twice_writings);
    }
    let all = sequences_of(&TWICE_STOCK);
    let mut rng = Rng::new(2);
    for _ in 0..30 {
        let item = rng.pick(&all).clone();
        let separator = rng.pick(&all).clone();
        law.pair(&item, &separator, twice_writings);
    }
    law.judge();
}

/// Many more pairs of the two-repetition stock. All of them are 5,184 pairs
/// of about 200 writings each, too slow for a gate, so this is a fixed sample.
#[test]
#[ignore = "long: run in release"]
fn no_writing_of_a_splitting_list_with_two_repetitions_is_accepted_at_length() {
    let all = sequences_of(&TWICE_STOCK);
    let mut rng = Rng::new(3);
    let mut law = Law::default();
    for _ in 0..600 {
        let item = rng.pick(&all).clone();
        let separator = rng.pick(&all).clone();
        law.pair(&item, &separator, twice_writings);
    }
    law.judge();
}
