//! No typo passes (UI95 section 4.4, after UI94 Claim T).
//!
//! Every single-character edit (delete, insert, substitute, swap of two
//! neighbours) of every roster name in the three pilots, on both sides:
//!
//! - in the contract's `--| [VER04aa]` lines, and
//! - at every place a component source writes the name.
//!
//! Each edit must be refused. The one excuse is an edit that turns a name into
//! another name the component already declares *and* leaves every roster as it
//! was (for instance one of several states of a theme becoming another); those
//! are counted and printed, never silently dropped.
//!
//! The space is finite and walked completely. The functions under test are the
//! ones the gate itself calls; only the file and type check of the unchanged
//! contract is done once instead of once per edit.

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

fn contract_side(files: &ComponentFiles) -> Tally {
    let declared = extract(&files.sources).expect("pilot sources");
    let text = contract_text(files);
    let lines: Vec<&str> = text.split('\n').collect();
    let mut work = Vec::new();
    for (line, start, name) in contract_names(&text) {
        for edited in edits(&name) {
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

fn source_side(files: &ComponentFiles) -> Tally {
    let declared = extract(&files.sources).expect("pilot sources");
    let known: BTreeSet<String> = declared
        .rosters
        .values()
        .flatten()
        .map(|n| n.trim_start_matches(['#', '.']).to_string())
        .collect();
    let mut work = Vec::new();
    for (file, at, name) in source_names(&files.sources, &declared) {
        for edited in edits(&name) {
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

fn verdict(side: &str, export: &str, tally: Tally) {
    println!(
        "{side} {export}: {} edits, {} refused, {} equivalent, {} survivors",
        tally.tried,
        tally.caught,
        tally.equivalent,
        tally.survivors.len()
    );
    assert!(tally.tried > 1000, "the walk is not vacuous");
    assert!(
        tally.survivors.is_empty(),
        "{} survivors, first: {:#?}",
        tally.survivors.len(),
        &tally.survivors[..tally.survivors.len().min(60)]
    );
    assert_eq!(tally.caught + tally.equivalent, tally.tried);
}

// Both walks take minutes without optimization, so a debug `cargo test`
// reports them as ignored (not run); the BUILD file runs them in release.
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "not run in debug builds; BUILD runs --release"
)]
fn every_typo_in_a_contract_name_is_refused() {
    for files in pilots() {
        verdict("contract", &files.export, contract_side(&files));
    }
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "not run in debug builds; BUILD runs --release"
)]
fn every_typo_in_a_source_name_is_refused() {
    for files in pilots() {
        verdict("source", &files.export, source_side(&files));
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
        for (at, _) in line.match_indices("n\"") {
            let mut changed = line.to_string();
            changed.remove(at + 2);
            let mut mutated = files.clone();
            mutated.contract = text.replacen(line, &changed, 1).into_bytes();
            assert!(!check_component(&mutated).is_empty(), "{changed}");
        }
    }
}
