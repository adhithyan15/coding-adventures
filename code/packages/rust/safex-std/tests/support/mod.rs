//! What every built-in's tests share.
//!
//! ```text
//!   the standard's examples ──▶ vectors       accept / reject, by hand
//!   the standard's grammar  ──▶ oracle (Rust) ──▶ differential: random text
//!                                                 and near misses
//!   the built-in            ──▶ explain       unambiguous, linear
//!                           ──▶ work          metered steps against length
//! ```
//!
//! The oracles (`oracles.rs`) are hand-written from the standards, not from
//! the SafeX text, so that one mistake is unlikely to be made twice. They are
//! not proofs: the same author read the same documents for both.

#![allow(dead_code)]

pub mod oracles;

use safex_lang::{check_snippet, explain_with, Modules, Options, Parameters};
use safex_std::{lock, BuiltIn, StdLoader};
use std::time::Instant;

pub use safex_lang::CompiledPattern;

/// The built-in of this name.
pub fn built_in(name: &str) -> &'static BuiltIn {
    BuiltIn::named(name).unwrap_or_else(|| panic!("no built-in {name}"))
}

/// Its `whole text` pattern, with default limits and pinned modules.
pub fn whole(name: &str) -> CompiledPattern {
    built_in(name)
        .compile(&Options::default())
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

pub fn accepts(pattern: &CompiledPattern, text: &str) -> bool {
    pattern
        .is_match(text)
        .unwrap_or_else(|e| panic!("{e} on {} bytes", text.len()))
}

/// Hand-checked vectors. Each is also put to the oracle, which must agree.
pub fn vectors(name: &str, oracle: fn(&str) -> bool, accept: &[&str], reject: &[&str]) {
    let pattern = whole(name);
    for (texts, expected) in [(accept, true), (reject, false)] {
        for text in texts {
            assert_eq!(accepts(&pattern, text), expected, "{name}: {text:?}");
            assert_eq!(oracle(text), expected, "{name} oracle: {text:?}");
        }
    }
    println!(
        "{name}: {} accepted and {} rejected vectors",
        accept.len(),
        reject.len()
    );
}

/// A small fixed-seed generator (xorshift64*).
pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n.max(1)
    }
}

/// A near miss of a seed, or a random word. `pieces` is the alphabet; a piece
/// may be several characters, so that structure is reached.
pub fn generate(rng: &mut Rng, seeds: &[&str], pieces: &[&str]) -> String {
    if seeds.is_empty() || rng.below(4) == 0 {
        return (0..rng.below(16))
            .map(|_| pieces[rng.below(pieces.len())])
            .collect();
    }
    let mut text: Vec<char> = seeds[rng.below(seeds.len())].chars().collect();
    // Zero edits leaves the seed; most have one, so most are near misses.
    let edits = [0, 1, 1, 1, 2, 2, 3][rng.below(7)];
    for _ in 0..edits {
        let at = rng.below(text.len() + 1);
        let piece: Vec<char> = pieces[rng.below(pieces.len())].chars().collect();
        match rng.below(5) {
            0 => {
                text.splice(at..at, piece);
            }
            1 if at < text.len() => {
                text.remove(at);
            }
            2 if at < text.len() => {
                text.splice(at..=at, piece);
            }
            // Repeat a stretch: lengths and counts go over their limits.
            3 => {
                let end = (at + 1 + rng.below(8)).min(text.len());
                let again: Vec<char> = text[at..end].to_vec();
                for _ in 0..=rng.below(3) {
                    text.splice(at..at, again.iter().copied());
                }
            }
            _ => text.truncate(at),
        }
    }
    text.into_iter().collect()
}

/// How many generated texts were accepted and rejected, and where the
/// built-in and the oracle first differ.
pub fn compare(
    pattern: &CompiledPattern,
    oracle: fn(&str) -> bool,
    seeds: &[&str],
    pieces: &[&str],
    cases: usize,
) -> (usize, usize, Option<String>) {
    let mut rng = Rng(0x5AFE_57D0_0000_0001);
    let (mut yes, mut no) = (0, 0);
    for text in seeds
        .iter()
        .map(|s| (*s).to_owned())
        .chain((0..cases).map(|_| generate(&mut rng, seeds, pieces)))
    {
        let found = accepts(pattern, &text);
        if found != oracle(&text) {
            return (yes, no, Some(text));
        }
        if found {
            yes += 1;
        } else {
            no += 1;
        }
    }
    (yes, no, None)
}

/// The differential: no disagreement, with enough of each answer to mean
/// something; and a **control**, a slightly wrong oracle that the same run
/// must catch.
pub fn differential(
    name: &str,
    oracle: fn(&str) -> bool,
    wrong: fn(&str) -> bool,
    seeds: &[&str],
    pieces: &[&str],
) {
    const CASES: usize = 40_000;
    let pattern = whole(name);
    let (yes, no, difference) = compare(&pattern, oracle, seeds, pieces, CASES);
    assert_eq!(difference, None, "{name}: they disagree");
    assert!(yes > CASES / 40 && no > CASES / 10, "{name}: {yes} / {no}");
    let (.., caught) = compare(&pattern, wrong, seeds, pieces, CASES);
    assert!(caught.is_some(), "{name}: the control was not caught");
    println!(
        "{name}: {} texts, {yes} accepted, {no} rejected, 0 disagreements; control caught on {:?}",
        yes + no,
        caught.unwrap_or_default()
    );
}

/// Every string over `alphabet` up to `length` characters.
pub fn exhaustive(name: &str, oracle: fn(&str) -> bool, alphabet: &[char], length: usize) {
    let pattern = whole(name);
    let mut texts = vec![String::new()];
    let (mut from, mut total, mut yes) = (0, 0, 0);
    for _ in 0..length {
        let to = texts.len();
        for i in from..to {
            for &c in alphabet {
                let mut next = texts[i].clone();
                next.push(c);
                texts.push(next);
            }
        }
        from = to;
    }
    for text in &texts {
        let found = accepts(&pattern, text);
        assert_eq!(found, oracle(text), "{name}: {text:?}");
        total += 1;
        yes += usize::from(found);
    }
    println!(
        "{name}: all {total} strings up to {length} characters, {yes} accepted, 0 disagreements"
    );
}

/// `explain` finds nothing to report, every public snippet of the module
/// passes `check_snippet`, and the report says the pattern is unambiguous.
pub fn explains_clean(name: &str) {
    explains(name, &[]);
}

/// As [`explains_clean`], but the harmless-split warnings are reported as not
/// analysed, and that is the only issue.
pub fn explains_with_unchecked_warnings(name: &str) {
    explains(name, &["SFX-LIM-007-W"]);
}

fn explains(name: &str, expected: &[&str]) {
    let built_in = built_in(name);
    let library = StdLoader::new();
    let lock = lock();
    let modules = Modules::from_loader(&library).pinned(&lock);
    let options = Options::default();
    let report = explain_with(
        &built_in.whole_text_source(),
        &Parameters::new(),
        &options,
        &modules,
    )
    .unwrap_or_else(|e| panic!("{name}: {e}"));
    assert!(report.contains("unambiguous by the check"), "{report}");
    assert_eq!(
        report.contains("issues: none found"),
        expected.is_empty(),
        "{report}"
    );
    assert!(report.contains("linear"), "{report}");
    let source = safex_std::source(built_in.module()).unwrap_or_default();
    let checked = check_snippet(source, name, &Parameters::new(), &options, &modules)
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let found: Vec<&str> = checked.warnings.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(found, expected, "{name}");
}

/// The built-in in a search, `anywhere in the text`: every start is live, so
/// this is where hostile text costs most.
pub fn search(name: &str) -> CompiledPattern {
    let b = built_in(name);
    let source = b
        .whole_text_source()
        .replace("whole text", "anywhere in the text");
    let library = StdLoader::new();
    safex_lang::compile_with(
        &source,
        None,
        &Parameters::new(),
        &Options::default(),
        &Modules::from_loader(&library),
    )
    .unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// Work against length, for validation and for finding every match.
///
/// `shape(n)` is a hostile text of about `n` bytes.
///
/// The **metered** steps are deterministic, so they carry the assertion: eight
/// times the text costs at most twelve times the steps (and a constant), where
/// quadratic work would cost sixty-four times. The slack is for a look-ahead,
/// which is cheaper near the end of a short text. The
/// wall time is printed and not asserted: the machine may be loaded.
pub fn linear(label: &str, name: &str, shape: impl Fn(usize) -> String) {
    let patterns = [("whole", whole(name)), ("search", search(name))];
    for (kind, pattern) in patterns {
        measure(&format!("{name} {kind} {label}"), kind, &pattern, &shape);
    }
}

fn measure(label: &str, kind: &str, pattern: &CompiledPattern, shape: &dyn Fn(usize) -> String) {
    let mut row = format!("{label}:");
    let mut steps = Vec::new();
    for n in [1 << 10, 1 << 13, 1 << 16, 1 << 19] {
        let text = shape(n);
        let started = Instant::now();
        let usage = if kind == "whole" {
            pattern.checked.is_match_with_usage(&text).map(|r| r.1)
        } else {
            pattern.checked.find_all_with_usage(&text).map(|r| r.1)
        };
        // A budget running out is a typed error, which is an answer; it must
        // not happen below the largest size.
        let usage = match usage {
            Ok(usage) => usage,
            Err(e) => {
                assert!(steps.len() >= 2, "{label}: {e} at {} bytes", text.len());
                row.push_str(&format!(" [{} B: {e}]", text.len()));
                break;
            }
        };
        row.push_str(&format!(
            " [{} B: {} steps, {:?}]",
            text.len(),
            usage.steps,
            started.elapsed()
        ));
        steps.push(usage.steps);
    }
    println!("{row}");
    for pair in steps.windows(2) {
        assert!(pair[1] <= 12 * pair[0] + 10_000, "{row}");
    }
}
