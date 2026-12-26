//! No typo in a name the pilot layouts write gets past the layout compiler
//! (UI29 §3.4, #23011, after UI94 Claim T).
//!
//! The layouts and interfaces of the three UI95 pilot components (Button,
//! SegmentedControl, Accordion) are copied into `tests/fixtures/pilots`, so
//! the walk is self-contained. At every place a layout writes a slot, an
//! emit, a `For` binding, `true` or `false`, the name is edited and the
//! layout recompiled: the compile must fail.
//!
//! Three kinds of edit leave a layout that names nothing unbound, and are
//! counted apart, never silently:
//!
//! - **another name**: the edit spells a different declared name (`header` to
//!   `headers`). Only a type check could object;
//! - **a number**: a one-character binding replaced by a digit (`bodies[i]`
//!   to `bodies[1]`);
//! - **the same binding**: a `For` declaration that changes only the case of
//!   its first letter (`index: i` to `index: I`). Emitters declare `i` either
//!   way, so the output is the same.
//!
//! The walk runs at two sizes: a slice on every test run, and every
//! single-character edit under `--ignored`.

use std::collections::BTreeSet;

use moslayout_compiler::{compile, tokenize};

const PILOTS: [(&str, &str, &str); 3] = [
    (
        "Button",
        include_str!("fixtures/pilots/Button.mil"),
        include_str!("fixtures/pilots/Button.mll"),
    ),
    (
        "SegmentedControl",
        include_str!("fixtures/pilots/SegmentedControl.mil"),
        include_str!("fixtures/pilots/SegmentedControl.mll"),
    ),
    (
        "Accordion",
        include_str!("fixtures/pilots/Accordion.mil"),
        include_str!("fixtures/pilots/Accordion.mll"),
    ),
];

const ALPHABET: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_#.";

/// Where one name is written: byte offset, the name, and whether this is a
/// `For`'s `as:` / `index:` declaring it.
struct Place {
    at: usize,
    name: String,
    declares: bool,
}

/// The name an emitter declares for a binder written `name`.
fn bound(name: &str) -> String {
    let mut chars = camel(name).chars().collect::<Vec<_>>();
    if let Some(first) = chars.first_mut() {
        *first = first.to_ascii_lowercase();
    }
    chars.into_iter().collect()
}

/// The names the component declares: slots, emits and `For` bindings.
fn declared(mil: &str, mll: &str) -> BTreeSet<String> {
    let component = mosmodel_compiler::compile(mil)
        .expect("pilot interface")
        .component;
    let mut names: BTreeSet<String> = component.slots.iter().map(|s| s.name.clone()).collect();
    names.extend(component.emits.iter().map(|e| e.name.clone()));
    // A slot's camelCase spelling is the same name.
    let camel: Vec<String> = names.iter().map(|n| camel(n)).collect();
    names.extend(camel);
    let tokens = tokenize(mll).expect("pilot lexes");
    for w in tokens.windows(3) {
        if matches!(w[0].value.as_str(), "as" | "index") && w[1].value == ":" {
            names.insert(w[2].value.clone());
        }
    }
    names
}

fn camel(name: &str) -> String {
    let mut parts = name.split('-');
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let mut chars = part.chars();
        out.extend(chars.next().map(|c| c.to_ascii_uppercase()));
        out.push_str(chars.as_str());
    }
    out
}

/// Every occurrence of a declared name or a boolean literal, found with the
/// compiler's own lexer, so comments are not names. A word followed by `:` is
/// a property name, which the layout compiler has no roster for.
fn places(mll: &str, names: &BTreeSet<String>) -> Vec<Place> {
    let starts: Vec<usize> = std::iter::once(0)
        .chain(mll.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let mut out = Vec::new();
    for token in tokenize(mll).expect("pilot lexes") {
        if !(names.contains(&token.value) || matches!(token.value.as_str(), "true" | "false")) {
            continue;
        }
        let line_start = starts[token.line - 1];
        let at = line_start
            + mll[line_start..]
                .chars()
                .take(token.column - 1)
                .map(char::len_utf8)
                .sum::<usize>();
        assert_eq!(&mll[at..at + token.value.len()], token.value);
        if mll[at + token.value.len()..].trim_start().starts_with(':') {
            continue;
        }
        let before = mll[..at].trim_end();
        out.push(Place {
            at,
            name: token.value,
            declares: before.ends_with("as:") || before.ends_with("index:"),
        });
    }
    out
}

/// Every single edit of `name`, plus a member read off it.
fn all_edits(name: &str) -> BTreeSet<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut out = BTreeSet::from([format!("{name}.x")]);
    let mut add = |v: &[char]| {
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

/// The slice: at every position a deletion, a swap, a substitution, a digit
/// and a `.` put inside, plus one appended letter and a member.
fn sampled_edits(name: &str) -> BTreeSet<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut out = BTreeSet::from([format!("{name}.x"), format!("{name}s")]);
    for i in 0..chars.len() {
        let with = |f: &dyn Fn(&mut Vec<char>)| {
            let mut v = chars.clone();
            f(&mut v);
            v.into_iter().collect::<String>()
        };
        let other = if chars[i] == 'q' { 'z' } else { 'q' };
        out.insert(with(&|v| {
            v.remove(i);
        }));
        out.insert(with(&|v| v[i] = other));
        out.insert(with(&|v| v[i] = '7'));
        out.insert(with(&|v| v.insert(i + 1, '.')));
        if i + 1 < chars.len() {
            out.insert(with(&|v| v.swap(i, i + 1)));
        }
    }
    out.remove(name);
    out
}

#[derive(Default)]
struct Tally {
    tried: usize,
    refused: usize,
    other_name: usize,
    number: usize,
    same_binding: usize,
    survivors: Vec<String>,
}

fn walk(edits: fn(&str) -> BTreeSet<String>, at_least: usize) {
    for (component, mil, mll) in PILOTS {
        let descriptor = mosmodel_compiler::compile(mil)
            .expect("pilot interface")
            .descriptor_json;
        compile(mll, Some(&descriptor)).expect("the unedited pilot compiles");
        let names = declared(mil, mll);
        let places = places(mll, &names);
        assert!(!places.is_empty(), "{component}");

        // Each work item is the text replaced and its replacement. Where a
        // name is indexed, the index is also respelt as a string.
        let mut work: Vec<(usize, usize, String, bool)> = Vec::new();
        for Place { at, name, declares } in &places {
            for edited in edits(name) {
                work.push((*at, name.len(), edited, *declares));
            }
            let rest = &mll[at + name.len()..];
            if rest.starts_with('[') {
                let end = rest.find(']').expect("closed index") + 1;
                let whole = &mll[*at..at + name.len() + end];
                work.push((*at, whole.len(), format!("{whole}[\"x\"]"), false));
                work.push((*at, whole.len(), format!("{name}[\"x\"]"), false));
            }
        }

        let mut tally = Tally::default();
        for (at, len, edited, declares) in work {
            let mut changed = mll.to_string();
            changed.replace_range(at..at + len, &edited);
            tally.tried += 1;
            if compile(&changed, Some(&descriptor)).is_err() {
                tally.refused += 1;
            } else if declares && bound(&edited) == bound(&mll[at..at + len]) {
                tally.same_binding += 1;
            } else if names.contains(&edited) {
                tally.other_name += 1;
            } else if edited.bytes().all(|b| b.is_ascii_digit()) {
                tally.number += 1;
            } else {
                tally
                    .survivors
                    .push(format!("byte {at}: `{}` -> `{edited}`", &mll[at..at + len]));
            }
        }
        println!(
            "{component}: {} places, {} edits, {} refused, {} another name, {} a number, \
             {} the same binding, {} survivors",
            places.len(),
            tally.tried,
            tally.refused,
            tally.other_name,
            tally.number,
            tally.same_binding,
            tally.survivors.len()
        );
        assert!(
            tally.tried >= at_least,
            "{component}: the walk is not vacuous"
        );
        assert!(
            tally.survivors.is_empty(),
            "{component}: {} survivors, first: {:#?}",
            tally.survivors.len(),
            &tally.survivors[..tally.survivors.len().min(40)]
        );
    }
}

#[test]
fn a_slice_of_typos_in_the_pilot_layouts_is_refused() {
    walk(sampled_edits, 20);
}

#[test]
#[ignore = "exhaustive: run with --release -- --ignored"]
fn every_typo_in_the_pilot_layouts_is_refused() {
    walk(all_edits, 100);
}
