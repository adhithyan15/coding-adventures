//! The law of SAFEX20 §7.5, by brute force.
//!
//! For random small item and separator languages over `a`, `b` and `,`, this
//! writes out **every** reading of every list text up to a length bound, and
//! asks the two questions of the section directly:
//!
//! - does a non-empty match of the separator hold a character of an item?
//! - does one text have two readings with its items elsewhere?
//!
//! The compiler must refuse exactly the lists for which either is so, and its
//! witness must be a shortest one.
//!
//! An item may look one character behind and one ahead, so the brute force
//! also puts every short surrounding text around the list.
//!
//! The same law is asked of the lists **written out by hand**, in every
//! [`Form`] below, in one direction strictly: none that splits two ways is
//! accepted. The other direction is only counted, form by form, and held to a
//! ceiling. Grouping does not hide a shape, so one text can be read as more
//! than one list: `X, any number of (S, X), S` is also `any number of (X, S)`
//! and is refused if either reading splits two ways.

mod support;

use safex_lang::{compile, Code, Options, Parameters};
use std::collections::{BTreeSet, HashMap};
use support::Rng;

/// The longest list text the brute force writes out at first.
const LENGTH: usize = 7;
/// And for a witness longer than that.
const REACH: usize = 10;
/// The most items it gives one list.
const ITEMS: usize = 6;
const LETTERS: [char; 3] = ['a', 'b', ','];

/// A tiny language, rendered as SafeX and enumerated here by separate code.
#[derive(Clone, Debug)]
enum G {
    Text(String),
    Seq(Box<G>, Box<G>),
    Either(Box<G>, Box<G>),
    Optional(Box<G>),
    /// One or more characters of a set.
    Many(Vec<char>),
}

impl G {
    fn random(rng: &mut Rng, depth: usize, letters: &[char]) -> G {
        let kinds = if depth == 0 { 1 } else { 5 };
        match rng.below(kinds) {
            0 => {
                let length = 1 + rng.below(2);
                G::Text((0..length).map(|_| *rng.pick(letters)).collect())
            }
            1 => G::Seq(
                Box::new(G::random(rng, depth - 1, letters)),
                Box::new(G::random(rng, depth - 1, letters)),
            ),
            2 => G::Either(
                Box::new(G::random(rng, depth - 1, letters)),
                Box::new(G::random(rng, depth - 1, letters)),
            ),
            3 => G::Optional(Box::new(G::random(rng, depth - 1, letters))),
            _ => {
                let mut set = vec![*rng.pick(letters)];
                let other = *rng.pick(letters);
                if other != set[0] {
                    set.push(other);
                }
                G::Many(set)
            }
        }
    }

    fn source(&self) -> String {
        match self {
            G::Text(t) => format!("\"{t}\""),
            G::Seq(a, b) => format!("({}, {})", a.source(), b.source()),
            G::Either(a, b) => format!("(either {} or {})", a.source(), b.source()),
            G::Optional(x) => format!("(optional {})", x.source()),
            G::Many(set) => {
                let list: Vec<String> = set.iter().map(|c| format!("\"{c}\"")).collect();
                format!("(at least 1 of ({}))", list.join(" or "))
            }
        }
    }

    /// The steps as written, groups opened: what two pieces are compared
    /// by when a list is written out.
    fn steps(&self) -> Vec<String> {
        match self {
            G::Seq(a, b) => [a.steps(), b.steps()].concat(),
            // `optional optional x` is `optional x`.
            G::Optional(x) => match x.steps().as_slice() {
                [one] if one.starts_with("(optional ") => vec![one.clone()],
                inner => vec![format!("(optional {})", inner.join(", "))],
            },
            G::Either(a, b) => {
                let (a, b) = (a.steps(), b.steps());
                // A choice of two characters is the set of them.
                let one = |x: &[String]| x.len() == 1 && x[0].len() == 3;
                if one(&a) && one(&b) {
                    let mut set = [a[0].clone(), b[0].clone()];
                    set.sort();
                    vec![set.join("")]
                } else {
                    vec![format!("(either {a:?} or {b:?})")]
                }
            }
            G::Text(_) => vec![self.source()],
            G::Many(set) => {
                let mut set = set.clone();
                set.sort_unstable();
                vec![format!("many {set:?}")]
            }
        }
    }

    /// Every string of at most `length` characters.
    fn words(&self, length: usize) -> BTreeSet<String> {
        let join = |a: &BTreeSet<String>, b: &BTreeSet<String>| -> BTreeSet<String> {
            a.iter()
                .flat_map(|x| b.iter().map(move |y| format!("{x}{y}")))
                .filter(|w| w.len() <= length)
                .collect()
        };
        match self {
            G::Text(t) => BTreeSet::from([t.clone()]),
            G::Seq(a, b) => join(&a.words(length), &b.words(length)),
            G::Either(a, b) => a.words(length).union(&b.words(length)).cloned().collect(),
            G::Optional(x) => {
                let mut words = x.words(length);
                words.insert(String::new());
                words
            }
            G::Many(set) => {
                let one: BTreeSet<String> = set.iter().map(char::to_string).collect();
                let mut all = one.clone();
                let mut last = one.clone();
                for _ in 1..length {
                    last = join(&last, &one);
                    all.extend(last.iter().cloned());
                }
                all
            }
        }
    }
}

/// `(negated, character)`.
type Look = Option<(bool, char)>;

/// How a list is written.
#[derive(Clone, Copy, Debug)]
enum Form {
    /// `separated by`
    Declared,
    /// `X, … of (S, X)`
    Forward,
    /// `… of (X, S), X`
    Mirrored,
    /// `X, … of (S, X), S`: a terminator after the last item.
    Terminated,
    /// `… of (X, S), X, S`: the same, mirrored.
    MirroredTerminated,
    /// `S, … of (X, S), X`: a separator before the first item.
    Led,
    /// `S, X, … of (S, X)`: the same, forward.
    LedForward,
    /// `X, S, X, … of (S, X)`: a second item written out.
    TwoWritten,
}

/// Every way of writing a list out, and the most percent of the judged cases
/// that may be refused though the whole list splits one way.
///
/// The measured rates over seeds 1 to 11 are in SAFEX20 §7.5.
const BY_HAND: [(Form, usize); 7] = [
    (Form::Forward, 1),
    (Form::Mirrored, 1),
    (Form::Terminated, 15),
    (Form::MirroredTerminated, 15),
    (Form::Led, 15),
    (Form::LedForward, 15),
    (Form::TwoWritten, 1),
];

/// Any small language, or one written in several steps with optional parts,
/// such as `optional " ", ",", optional " "`.
fn separator(rng: &mut Rng) -> G {
    if !rng.chance(30) {
        return G::random(rng, 1, &LETTERS);
    }
    let text = |rng: &mut Rng| G::Text(rng.pick(&LETTERS).to_string());
    let mut made = text(rng);
    if rng.chance(70) {
        made = G::Seq(Box::new(G::Optional(Box::new(text(rng)))), Box::new(made));
    }
    if rng.chance(50) {
        made = G::Seq(Box::new(made), Box::new(G::Optional(Box::new(text(rng)))));
    }
    made
}

struct Case {
    item: G,
    behind: Look,
    ahead: Look,
    separator: G,
    bounds: (usize, Option<usize>),
}

fn look(rng: &mut Rng, chance: usize) -> Look {
    rng.chance(chance)
        .then(|| (rng.chance(50), *rng.pick(&LETTERS)))
}

impl Case {
    fn random(rng: &mut Rng) -> Case {
        let bounds = match rng.below(6) {
            0 => (1, None),
            1 => (0, None),
            2 => (2, Some(2)),
            3 => (1, Some(3)),
            // Written out, `X, at least 1 of (S, X)`.
            4 => (2, None),
            _ => (3, Some(4)),
        };
        Case {
            item: G::random(rng, 2, &LETTERS),
            behind: look(rng, 12),
            ahead: look(rng, 12),
            separator: separator(rng),
            bounds,
        }
    }

    fn parts(&self) -> (String, String) {
        let word = |negated: bool| if negated { "not " } else { "" };
        let mut item = Vec::new();
        if let Some((negated, c)) = self.behind {
            item.push(format!("{}after \"{c}\"", word(negated)));
        }
        item.push(self.item.source());
        if let Some((negated, c)) = self.ahead {
            item.push(format!("{}before \"{c}\"", word(negated)));
        }
        let item = format!("({})", item.join(", "));
        (item, self.separator.source())
    }

    /// Is the item refused by itself? It then holds a list of its own, such
    /// as `"ba", optional ("a", "ba")`, which is judged wherever it stands
    /// (SAFEX20 §7.5) and is not what the brute force writes out.
    fn item_holds_a_list(&self, options: &Options) -> bool {
        let source = format!("pattern p:\n    whole text\n    {}\n", self.parts().0);
        compile(&source, None, &Parameters::new(), options)
            .is_err_and(|e| e.0[0].code == Code::AmbiguousSeparator)
    }

    /// The list written out, if its bounds need a repetition to say: a
    /// fixed pair, `X, S, X`, is a sequence and is not judged as a list.
    fn by_hand(&self, form: Form) -> Option<String> {
        let (item, separator) = self.parts();
        let (min, max) = self.bounds;
        // An `optional` around the list is not counted in its bounds, so an
        // empty item read as no item is not seen (SAFEX20 §7.5).
        if min == 0 && self.item.words(0).contains("") {
            return None;
        }
        // `X, any number of (X, X)` is a repetition in steps, not a list: a
        // separator that is only copies of the item, step for step.
        if self.behind.is_none() && self.ahead.is_none() {
            let (item, separator) = (self.item.steps(), self.separator.steps());
            if separator.len() % item.len() == 0 && separator.chunks(item.len()).all(|c| c == item)
            {
                return None;
            }
        }
        // With no item at all, a terminator or a leading separator makes the
        // whole thing one bare repetition: `optional (X, any number of
        // (S, X), S)` is `any number of (X, S)`, which is not a list
        // (SAFEX20 §7.5).
        let one_sided = matches!(
            form,
            Form::Terminated | Form::MirroredTerminated | Form::Led | Form::LedForward
        );
        if min == 0 && one_sided {
            return None;
        }
        // The copies besides those written out.
        let written = if matches!(form, Form::TwoWritten) {
            2
        } else {
            1
        };
        if written == 2 && min < 2 {
            return None;
        }
        let least = min.saturating_sub(written);
        let most = match max {
            None => None,
            Some(max) => Some(max.checked_sub(written)?),
        };
        let count = match (least, most) {
            (0, None) => "any number of".to_owned(),
            (a, None) => format!("at least {a} of"),
            (0, Some(b)) if b > 0 => format!("at most {b} of"),
            (a, Some(b)) if a == b => return None,
            (a, Some(b)) => format!("between {a} and {b} of"),
        };
        let forward = format!("{item}, {count} ({separator}, {item})");
        let mirrored = format!("{count} ({item}, {separator}), {item}");
        let list = match form {
            Form::Declared => return None,
            Form::Forward => forward,
            Form::Mirrored => mirrored,
            Form::Terminated => format!("{forward}, {separator}"),
            Form::MirroredTerminated => format!("{mirrored}, {separator}"),
            Form::Led => format!("{separator}, {mirrored}"),
            Form::LedForward => format!("{separator}, {forward}"),
            Form::TwoWritten => {
                format!("{item}, {separator}, {item}, {count} ({separator}, {item})")
            }
        };
        let list = if min == 0 {
            format!("optional ({list})")
        } else {
            list
        };
        Some(format!("pattern p:\n    whole text\n    {list}\n"))
    }

    fn source(&self) -> String {
        let (item, separator) = self.parts();
        let list = match self.bounds {
            (1, None) => format!("{item}, repeated, separated by {separator}"),
            (0, None) => format!("any number of {item}, separated by {separator}"),
            (a, Some(b)) if a == b => format!("exactly {a} of {item}, separated by {separator}"),
            (a, b) => format!(
                "between {a} and {} of {item}, separated by {separator}",
                b.unwrap_or(ITEMS)
            ),
        };
        format!("pattern p:\n    whole text\n    {list}\n")
    }

    /// The lengths of the shortest list texts showing a cut, and two
    /// readings.
    fn brute(&self, length: usize) -> (Option<usize>, Option<usize>) {
        let items: Vec<String> = self.item.words(length).into_iter().collect();
        let separators: Vec<String> = self.separator.words(length).into_iter().collect();
        let max = self.bounds.1.unwrap_or(ITEMS).min(ITEMS);
        // Every reading of every text: where its items are.
        let mut readings: Vec<(String, Vec<(usize, usize)>)> = Vec::new();
        let mut stack: Vec<(String, Vec<(usize, usize)>)> = vec![(String::new(), Vec::new())];
        while let Some((text, spans)) = stack.pop() {
            if spans.len() >= self.bounds.0 {
                readings.push((text.clone(), spans.clone()));
            }
            if spans.len() == max {
                continue;
            }
            let befores: &[String] = if spans.is_empty() {
                &[String::new()]
            } else {
                &separators
            };
            for separator in befores {
                for item in &items {
                    let start = text.len() + separator.len();
                    if start + item.len() > length {
                        continue;
                    }
                    let mut spans = spans.clone();
                    spans.push((start, start + item.len()));
                    stack.push((format!("{text}{separator}{item}"), spans));
                }
            }
        }
        let mut around = vec![String::new()];
        if self.behind.is_some() || self.ahead.is_some() {
            around.extend(LETTERS.iter().map(char::to_string));
        }
        let (mut cut, mut two): (Option<usize>, Option<usize>) = (None, None);
        for before in &around {
            for after in &around {
                let mut first: HashMap<&str, &[(usize, usize)]> = HashMap::new();
                for (text, spans) in &readings {
                    let whole = format!("{before}{text}{after}").into_bytes();
                    let at = before.len();
                    let holds = spans.iter().all(|&(a, b)| {
                        self.behind.is_none_or(|(negated, c)| {
                            (at + a > 0 && whole[at + a - 1] == c as u8) != negated
                        }) && self.ahead.is_none_or(|(negated, c)| {
                            (whole.get(at + b) == Some(&(c as u8))) != negated
                        })
                    });
                    if !holds {
                        continue;
                    }
                    let shorter = |best: Option<usize>| best.is_none_or(|n| text.len() < n);
                    if shorter(cut) {
                        let reaches = separators.iter().filter(|s| !s.is_empty()).any(|s| {
                            (0..text.len()).any(|i| {
                                text[i..].starts_with(s.as_str())
                                    && spans
                                        .iter()
                                        .any(|&(a, b)| a < b && i < b && a < i + s.len())
                            })
                        });
                        if reaches {
                            cut = Some(text.len());
                        }
                    }
                    let known = first.entry(text).or_insert(spans);
                    if *known != spans.as_slice() && shorter(two) {
                        two = Some(text.len());
                    }
                }
            }
        }
        (cut, two)
    }
}

/// The list text of the witness, from the first line of the help.
fn witness_length(help: &str) -> usize {
    let line = help.lines().next().expect("a line");
    let from = line.find('"').expect("a quote") + 1;
    // The next one closes it: the letters here need no escape.
    line[from..].find('"').expect("a quote")
}

/// `ceiling`: the most percent of the judged cases that may be refused though
/// the list splits one way.
fn run(seed: u64, cases: usize, form: Form, ceiling: usize) {
    let mut rng = Rng::new(seed);
    let options = Options::default();
    let (mut clean, mut cuts, mut twos, mut longer, mut other) = (0, 0, 0, 0, 0);
    let (mut looked, mut judged, mut over) = (0, 0, 0);
    let by_hand = !matches!(form, Form::Declared);
    for index in 0..cases {
        let case = Case::random(&mut rng);
        let source = match form {
            Form::Declared => case.source(),
            _ => match case.by_hand(form) {
                Some(source) => source,
                None => continue,
            },
        };
        judged += 1;
        if case.item_holds_a_list(&options) {
            other += 1;
            continue;
        }
        let verdict = compile(&source, None, &Parameters::new(), &options);
        let found = match &verdict {
            Ok(p) => {
                // A list that splits two ways is an error, so a harmless
                // warning about its separator is only left where the check
                // for it had to set look-arounds aside (SAFEX20 §7.5).
                assert!(
                    p.warnings.iter().all(
                        |d| d.code != Code::AmbiguousSeparatorW || d.message.contains("may be")
                    ),
                    "{source}"
                );
                None
            }
            Err(e)
                if e.0[0].code == Code::AmbiguousSeparator
                    && e.0[0].message.starts_with("this separated list") =>
            {
                Some(witness_length(e.0[0].help.as_deref().expect("a witness")))
            }
            // Refused by another rule first, such as overlapping branches.
            Err(_) => {
                other += 1;
                continue;
            }
        };
        looked += usize::from(case.behind.is_some() || case.ahead.is_some());
        let (mut cut, mut two) = case.brute(LENGTH);
        // A witness past that is judged by writing out further.
        if let Some(n) = found {
            if cut.is_none() && n > LENGTH && n <= REACH {
                (cut, two) = case.brute(n);
            }
        }
        let at = format!("case {index}, seed {seed}:\n{source}");
        match (found, cut, two) {
            (None, None, None) => clean += 1,
            (None, _, _) => panic!("accepted, but {cut:?} {two:?}\n{at}"),
            // A witness past the brute force's reach cannot be judged here.
            (Some(n), None, _) if n > REACH => longer += 1,
            (Some(_), None, None) if by_hand => over += 1,
            (Some(_), None, None) => panic!("refused, but it splits one way\n{at}"),
            (Some(n), Some(shortest), _) => {
                // Written out, a smaller list inside may be the one reported.
                assert!(by_hand || n == shortest, "not a shortest cut\n{at}");
                cuts += 1;
            }
            (Some(n), None, Some(shortest)) => {
                assert!(
                    by_hand || n == shortest,
                    "not a shortest second reading\n{at}"
                );
                twos += 1;
            }
        }
    }
    println!(
        "{form:?}, seed {seed}: {judged} cases, {clean} one way, {cuts} by a cut, {twos} by two readings, \
         {longer} past the bound, {other} refused by another rule, {looked} judged with a \
         look-around, {over} refused though the whole list splits one way"
    );
    assert!(
        clean * 20 > judged && cuts * 4 > judged && twos > 0,
        "a weak sample"
    );
    // A written-out list is often refused with a witness longer than the
    // brute force reaches: at most 3 in a hundred for `separated by`, and 10
    // for the written forms. A list written wholly in copies of the body is
    // read with the item at either end of it, and the witness for the other
    // end is often long (seeds 1 to 11 reach 9.4 in a hundred).
    let long_part = if by_hand { 10 } else { 33 };
    assert!(
        judged * 4 > cases && longer * long_part < judged && other * 3 < judged,
        "too many unjudged"
    );
    assert!(
        over * 100 <= judged * ceiling,
        "over-refused {over} of {judged}, more than {ceiling} in a hundred"
    );
}

/// Is the witness of `help` the empty text?
fn empty_text(help: &str) -> bool {
    help.lines()
        .next()
        .is_some_and(|l| l.contains("the text \"\" "))
}

/// A sufficient condition, stated apart from the property: a separator is one
/// literal holding, exactly once, a character that no item can hold. Then
/// every match of it is a separator of the list, so the list splits one way.
///
/// One case lies outside it: where the list may have no item and an item may
/// be empty, the empty text is no item or one. That is checked too.
fn holds_a_separator_of_its_own(seed: u64, cases: usize) {
    let mut rng = Rng::new(seed);
    let options = Options::default();
    let mut judged = 0;
    for index in 0..cases {
        let mut case = Case::random(&mut rng);
        case.item = G::random(&mut rng, 3, &['a', 'b']);
        let mut around =
            || -> String { (0..rng.below(3)).map(|_| *rng.pick(&['a', 'b'])).collect() };
        case.separator = G::Text(format!("{},{}", around(), around()));
        let empty_twice = case.bounds.0 == 0
            && case.behind.is_none()
            && case.ahead.is_none()
            && case.item.words(0).contains("");
        let source = case.source();
        if case.item_holds_a_list(&options) {
            continue;
        }
        match compile(&source, None, &Parameters::new(), &options) {
            Ok(_) => {
                assert!(!empty_twice, "no item, or one empty item\n{source}");
                judged += 1;
            }
            // Refused by another rule first, such as overlapping branches.
            Err(e) if empty_twice => assert!(e.0[0].code != Code::AmbiguityCheckLimit, "{e}"),
            // With a look-around the empty text may or may not be two ways.
            Err(e) if case.bounds.0 == 0 && e.0[0].help.as_deref().is_some_and(empty_text) => {}
            Err(e) => assert!(
                !e.0[0].message.starts_with("this separated list")
                    && !e.0[0].message.contains("separated list splits"),
                "case {index}, seed {seed}:\n{source}{e}"
            ),
        }
    }
    println!("own separator, seed {seed}: {judged} of {cases} accepted, none refused as split");
    assert!(judged * 2 > cases, "a weak sample");
}

#[test]
fn a_character_no_item_holds_makes_the_list_split_one_way() {
    holds_a_separator_of_its_own(1, 300);
}

#[test]
fn the_verdict_is_the_brute_force_verdict() {
    run(1, 400, Form::Declared, 0);
}

#[test]
fn a_list_written_out_by_hand_gets_the_brute_force_verdict() {
    for (form, ceiling) in BY_HAND {
        run(1, 400, form, ceiling);
    }
}

/// The same over many more cases; a gate, not part of the ordinary run.
#[test]
#[ignore = "long: run in release"]
fn the_verdict_is_the_brute_force_verdict_at_length() {
    for seed in 2..12 {
        run(seed, 2000, Form::Declared, 0);
        // A written form costs far more to judge: its witnesses are longer.
        for (form, ceiling) in BY_HAND {
            run(seed, 500, form, ceiling);
        }
        holds_a_separator_of_its_own(seed, 2000);
    }
}
