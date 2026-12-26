//! No typo passes (UI95 section 4.4, after UI94 Claim T).
//!
//! Every place the three pilots write a roster name, on both sides:
//!
//! - in the contract's `--| [VER04aa]` lines, and
//! - at every place a component source writes the name.
//!
//! Each edit there must be refused. The one excuse is an edit that turns a
//! name into another name the component already declares *and* leaves every
//! roster as it was; those are counted and printed, never silently dropped.
//!
//! The same walk runs at two sizes:
//!
//! - **The slice** (every `cargo test`, so every build): every contract
//!   occurrence, and in the sources the first occurrence of each kind (file,
//!   name, character before and after), with four edits each: `.x` put after the name, a substitution,
//!   a `.` put inside (the `lab.el` shape), and in turn a deletion, an
//!   insertion or a swap of neighbours. Where in the name the edit lands moves
//!   by one from place to place, so positions are sampled and nothing is
//!   random.
//! - **The exhaustive walk** (`--ignored`, meant for the full builds of
//!   `main`): every single-character delete, insert, substitute and swap over
//!   the whole alphabet, about 230,000 edits.
//!
//! The functions under test are the ones the gate itself calls; only the file
//! and type check of the unchanged contract is done once, not once per edit.

mod common;

use std::collections::BTreeSet;

use common::{contract_text, pilots};
use mosaic_warrant_gate::contract::{read_proposed, with_contract, Contract};
use mosaic_warrant_gate::sources::{extract, Declared, Sources};
use mosaic_warrant_gate::{check_component, names, ComponentFiles};

const ALPHABET: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_#.";

/// Every single edit of `name`, without `name` itself.
fn edits(name: &str) -> BTreeSet<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut out = BTreeSet::new();
    let mut add = |v: &Vec<char>| {
        out.insert(v.iter().collect::<String>());
    };
    for i in 0..=chars.len() {
        for c in ALPHABET.chars() {
            let mut v = chars.clone();
            v.insert(i, c);
            add(&v);
            if i < chars.len() {
                let mut v = chars.clone();
                v[i] = c;
                add(&v);
            }
        }
        if i < chars.len() {
            let mut v = chars.clone();
            v.remove(i);
            add(&v);
        }
        if i + 1 < chars.len() {
            let mut v = chars.clone();
            v.swap(i, i + 1);
            add(&v);
        }
    }
    out.remove(name);
    out
}

/// How many edits to make at the `n`th occurrence of `name`.
type Pick = fn(&str, usize) -> BTreeSet<String>;

fn exhaustive(name: &str, _n: usize) -> BTreeSet<String> {
    let mut out = edits(name);
    out.insert(format!("{name}.x"));
    out
}

/// The four edits of the slice, at a position that moves with `n`: always a
/// substitution, a `.` put inside and `.x` put after, and in turn a deletion, an insertion or
/// a swap of two neighbours.
fn sliced(name: &str, n: usize) -> BTreeSet<String> {
    let chars: Vec<char> = name.chars().collect();
    let at = n % chars.len();
    let with = |f: &dyn Fn(&mut Vec<char>)| {
        let mut v = chars.clone();
        f(&mut v);
        v.into_iter().collect::<String>()
    };
    let other = if chars[at] == 'q' { 'z' } else { 'q' };
    let in_turn = match n % 3 {
        0 => with(&|v| {
            v.remove(at);
        }),
        1 => with(&|v| v.insert(at, other)),
        // A swap of equal neighbours is no edit; `out.remove` drops it.
        _ if chars.len() > 1 => {
            let i = n % (chars.len() - 1);
            with(&|v| v.swap(i, i + 1))
        }
        _ => with(&|v| v.push(other)),
    };
    let mut out = BTreeSet::from([
        with(&|v| v[at] = other),
        with(&|v| v.insert(at.max(1), '.')),
        // A member read off the name. No pilot writes a member, so there is
        // no existing one to misspell.
        format!("{name}.x"),
        in_turn,
    ]);
    out.remove(name);
    out
}

/// `(tried, caught, equivalent, survivors)`.
#[derive(Default)]
struct Tally {
    tried: usize,
    caught: usize,
    equivalent: usize,
    survivors: Vec<String>,
}

impl Tally {
    fn merge(&mut self, other: Tally) {
        self.tried += other.tried;
        self.caught += other.caught;
        self.equivalent += other.equivalent;
        self.survivors.extend(other.survivors);
    }
}

/// Spread the items over the cores. Each worker parses the unchanged contract
/// once (its syntax tree borrows, so it cannot be shared) and keeps its own
/// tally.
fn in_parallel<T: Sync>(
    files: &ComponentFiles,
    items: &[T],
    run: impl Fn(&Contract<'_>, &T, &mut Tally) + Sync,
) -> Tally {
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get());
    let mut total = Tally::default();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|w| {
                let run = &run;
                scope.spawn(move || {
                    let mut tally = Tally::default();
                    with_parsed(files, |parsed| {
                        for item in items.iter().skip(w).step_by(workers) {
                            run(parsed, item, &mut tally);
                        }
                    });
                    tally
                })
            })
            .collect();
        for handle in handles {
            total.merge(handle.join().expect("worker"));
        }
    });
    total
}

/// Byte offsets `(line index, start, name)` of every name written on a
/// `--| [VER04aa]` line: each `n"..."` and each bare member of a record or
/// payload row. The kernel's `Role` line is the prelude's business.
fn contract_names(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = BTreeSet::new();
    for (index, line) in text.lines().enumerate() {
        if !line.trim_start().starts_with("--| [VER04aa]") || line.contains("mosaic.role") {
            continue;
        }
        // Walk quote to quote: a name ending in `n` also reads `n"`.
        let mut from = 0;
        while let Some(at) = line[from..].find("n\"") {
            let start = from + at + 2;
            let end = start + line[start..].find('"').expect("closed name");
            out.insert((index, start, line[start..end].to_string()));
            from = end + 1;
        }
        for roster in read_proposed(line).rosters {
            for member in roster.members {
                let at = member.column - 1;
                if !line[at..].starts_with("n\"") {
                    out.insert((index, at, member.text));
                }
            }
        }
    }
    out.into_iter().collect()
}

fn contract_side(files: &ComponentFiles, pick: Pick) -> Tally {
    let declared = extract(&files.sources).expect("pilot sources");
    let text = contract_text(files);
    let lines: Vec<&str> = text.split('\n').collect();
    let mut work = Vec::new();
    for (n, (line, start, name)) in contract_names(&text).into_iter().enumerate() {
        for edited in pick(&name, n) {
            work.push((line, start, name.len(), edited));
        }
    }
    in_parallel(files, &work, |parsed, (line, start, len, edited), tally| {
        let mut changed: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        changed[*line].replace_range(*start..*start + *len, edited);
        let comments = read_proposed(&changed.join("\n"));
        tally.tried += 1;
        if !comments.problems.is_empty() {
            tally.caught += 1;
            return;
        }
        // A comment edit cannot alter the declarations.
        let contract = Contract {
            path: parsed.path,
            text: parsed.text,
            file: parsed.file,
            comments,
            header_line: parsed.header_line,
            typed: parsed.typed,
        };
        let mut out = Vec::new();
        names::check(&contract, &declared, &mut out);
        if out.is_empty() {
            tally
                .survivors
                .push(format!("contract line {}: {}", line + 1, changed[*line]));
        } else {
            tally.caught += 1;
        }
    })
}

/// Run `run` on the parsed (unchanged) contract of `files`.
fn with_parsed(files: &ComponentFiles, run: impl FnOnce(&Contract<'_>)) {
    let mut out = Vec::new();
    with_contract(&files.contract_path, &files.contract, &mut out, |c, _| {
        run(c)
    })
    .expect("pilot contract parses");
}

#[derive(Clone, Copy, PartialEq)]
enum File {
    Mil,
    Mll,
    Theme(&'static str),
    ThemeName(&'static str),
}

fn replaced(sources: &Sources, file: File, at: usize, len: usize, new: &str) -> Sources {
    let mut s = sources.clone();
    match file {
        File::Mil => s.mil.1.replace_range(at..at + len, new),
        File::Mll => s.mll.1.replace_range(at..at + len, new),
        File::Theme(t) => s
            .themes
            .get_mut(t)
            .expect("theme")
            .1
            .replace_range(at..at + len, new),
        File::ThemeName(t) => {
            let body = s.themes.remove(t).expect("theme");
            s.themes.insert(new.to_string(), body);
        }
    }
    s
}

/// Every occurrence of a declared name in a source, found with that source's
/// own lexer (so comments and strings are not names). Property names are not
/// roster names (UI95 4.2 has no roster for them) and are left out.
fn source_names(sources: &Sources, declared: &Declared) -> Vec<(File, usize, String)> {
    let names: BTreeSet<String> = declared
        .rosters
        .values()
        .flatten()
        .map(|n| n.trim_start_matches(['#', '.']).to_string())
        .collect();
    let mut out = Vec::new();
    macro_rules! scan {
        ($file:expr, $text:expr, $tokens:expr) => {
            let starts: Vec<usize> = std::iter::once(0)
                .chain($text.match_indices('\n').map(|(i, _)| i + 1))
                .collect();
            for token in $tokens.expect("source lexes") {
                if !names.contains(&token.value) {
                    continue;
                }
                let line_start = starts[token.line - 1];
                let column: usize = $text[line_start..]
                    .chars()
                    .take(token.column - 1)
                    .map(char::len_utf8)
                    .sum();
                let at = line_start + column;
                assert_eq!(&$text[at..at + token.value.len()], token.value);
                // `label : ...` is a layout or style *property*, which may
                // be spelt like a slot but is not a roster name.
                let rest = $text[at + token.value.len()..].trim_start_matches(' ');
                if rest.starts_with(':') && !matches!($file, File::Mil) {
                    continue;
                }
                out.push(($file, at, token.value.clone()));
            }
        };
    }
    scan!(
        File::Mil,
        sources.mil.1,
        mosmodel_compiler::tokenize(&sources.mil.1)
    );
    scan!(
        File::Mll,
        sources.mll.1,
        moslayout_compiler::tokenize(&sources.mll.1)
    );
    for theme in ["light", "dark"] {
        let text = &sources.themes[theme].1;
        scan!(File::Theme(theme), text, mosstyle_compiler::tokenize(text));
        out.push((File::ThemeName(theme), 0, theme.to_string()));
    }
    out
}

/// The first of each *kind* of place: one file, one name, the same character
/// before it and after it (`slot: label`, `( bodies[`, `part header {`).
/// Another occurrence of the same kind is read by the same code.
fn one_of_each_kind(
    sources: &Sources,
    found: Vec<(File, usize, String)>,
) -> Vec<(File, usize, String)> {
    let mut seen = Vec::new();
    found
        .into_iter()
        .filter(|(file, at, name)| {
            let text = match file {
                File::Mil => &sources.mil.1,
                File::Mll => &sources.mll.1,
                File::Theme(t) => &sources.themes[*t].1,
                File::ThemeName(_) => return true,
            };
            let before = text[..*at].trim_end().chars().last();
            let after = text[at + name.len()..].trim_start().chars().next();
            let kind = (*file, name.clone(), before, after);
            let new = !seen.contains(&kind);
            if new {
                seen.push(kind);
            }
            new
        })
        .collect()
}

/// Where a layout indexes a name (`bodies[i]`), read a member off it spelt as
/// an index: `bodies[i]["x"]` and `bodies["x"]`. The span replaced is the
/// whole indexed expression.
fn index_edits(
    sources: &Sources,
    places: &[(File, usize, String)],
) -> Vec<(File, usize, String, String)> {
    let mut out = Vec::new();
    for (file, at, name) in places {
        let rest = &sources.mll.1[if matches!(file, File::Mll) {
            at + name.len()..
        } else {
            continue;
        }];
        let Some(end) = rest.starts_with('[').then(|| rest.find(']')).flatten() else {
            continue;
        };
        let whole = format!("{name}{}", &rest[..=end]);
        for edited in [format!("{whole}[\"x\"]"), format!("{name}[\"x\"]")] {
            out.push((File::Mll, *at, whole.clone(), edited));
        }
    }
    out
}

fn source_side(files: &ComponentFiles, pick: Pick, sliced: bool) -> Tally {
    let declared = extract(&files.sources).expect("pilot sources");
    let known: BTreeSet<String> = declared
        .rosters
        .values()
        .flatten()
        .map(|n| n.trim_start_matches(['#', '.']).to_string())
        .collect();
    let mut work = Vec::new();
    let mut places = source_names(&files.sources, &declared);
    if sliced {
        places = one_of_each_kind(&files.sources, places);
    }
    work.extend(index_edits(&files.sources, &places));
    for (n, (file, at, name)) in places.into_iter().enumerate() {
        for edited in pick(&name, n) {
            work.push((file, at, name.clone(), edited));
        }
    }
    in_parallel(files, &work, |parsed, (file, at, name, edited), tally| {
        let changed = replaced(&files.sources, *file, *at, name.len(), edited);
        tally.tried += 1;
        let Ok(new) = extract(&changed) else {
            tally.caught += 1;
            return;
        };
        let mut out = Vec::new();
        names::check(parsed, &new, &mut out);
        if !out.is_empty() {
            tally.caught += 1;
        } else if known.contains(edited) && new.rosters == declared.rosters {
            tally.equivalent += 1;
        } else {
            let text = match file {
                File::Mil => "mil".to_string(),
                File::Mll => "mll".to_string(),
                File::Theme(t) => format!("{t}.msl"),
                File::ThemeName(_) => "theme file name".to_string(),
            };
            tally
                .survivors
                .push(format!("{text} byte {at}: `{name}` -> `{edited}`"));
        }
    })
}

fn verdict(side: &str, export: &str, tally: Tally, at_least: usize) {
    println!(
        "{side} {export}: {} edits, {} refused, {} equivalent, {} survivors",
        tally.tried,
        tally.caught,
        tally.equivalent,
        tally.survivors.len()
    );
    assert!(tally.tried >= at_least, "the walk is not vacuous");
    assert!(
        tally.survivors.is_empty(),
        "{} survivors, first: {:#?}",
        tally.survivors.len(),
        &tally.survivors[..tally.survivors.len().min(60)]
    );
    assert_eq!(tally.caught + tally.equivalent, tally.tried);
}

#[test]
fn a_slice_of_typos_in_contract_names_is_refused() {
    for files in pilots() {
        let tally = contract_side(&files, sliced);
        verdict("contract slice", &files.export, tally, 40);
    }
}

#[test]
fn a_slice_of_typos_in_source_names_is_refused() {
    for files in pilots() {
        let tally = source_side(&files, sliced, true);
        verdict("source slice", &files.export, tally, 40);
    }
}

/// The places that once let a typo through are in the slice: names read
/// inside an expression (`( bodies[i] )`) and references the layout compiler
/// reads as an expression once a `.` lands in them (`slot: lab.el`).
#[test]
fn the_slice_reaches_every_place_that_once_let_a_typo_through() {
    let files = common::accordion();
    let declared = extract(&files.sources).expect("pilot sources");
    let found = one_of_each_kind(&files.sources, source_names(&files.sources, &declared));
    assert!(!index_edits(&files.sources, &found).is_empty());
    for (files, names) in [
        (common::button(), &["label", "disabled", "onClick"][..]),
        (common::accordion(), &["bodies"][..]),
    ] {
        let declared = extract(&files.sources).expect("pilot sources");
        let found = one_of_each_kind(&files.sources, source_names(&files.sources, &declared));
        for name in names {
            assert!(
                found
                    .iter()
                    .enumerate()
                    .any(|(n, (file, _, f))| matches!(file, File::Mll)
                        && f == name
                        && sliced(f, n).iter().any(|e| e.contains('.'))),
                "{name}"
            );
        }
    }
}

// Minutes of work even when optimized, so not run by default. The full builds
// of `main` are meant to run these with `--release -- --ignored`.
#[test]
#[ignore = "exhaustive: not run here; run with --release -- --ignored"]
fn every_typo_in_a_contract_name_is_refused() {
    for files in pilots() {
        let tally = contract_side(&files, exhaustive);
        verdict("contract", &files.export, tally, 10_000);
    }
}

#[test]
#[ignore = "exhaustive: not run here; run with --release -- --ignored"]
fn every_typo_in_a_source_name_is_refused() {
    for files in pilots() {
        let tally = source_side(&files, exhaustive, false);
        verdict("source", &files.export, tally, 10_000);
    }
}

/// The kernel `Role` line lives in the prelude: any edit of it breaks byte
/// identity, which the whole gate reports.
#[test]
fn every_deletion_in_the_role_names_is_refused() {
    for files in pilots() {
        let text = contract_text(&files);
        let line = text
            .lines()
            .find(|l| l.contains("mosaic.role"))
            .expect("role line");
        // Two of the names: each case is a whole check of the component.
        for (at, _) in line.match_indices("n\"").take(2) {
            let mut changed = line.to_string();
            changed.remove(at + 2);
            let mut mutated = files.clone();
            mutated.contract = text.replacen(line, &changed, 1).into_bytes();
            assert!(!check_component(&mutated).is_empty(), "{changed}");
        }
    }
}
