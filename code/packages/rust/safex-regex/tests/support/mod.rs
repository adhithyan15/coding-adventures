//! # Test-side generators: random patterns and random texts
//!
//! The patterns are written as regex **source**, piece by piece, from a small
//! grammar that stays mostly inside the allowlist; anything the front end
//! refuses is skipped by the caller and counted. The texts come from two
//! places: `safex_vm::generate` (examples and near misses derived from the
//! translated pattern) and random strings over an alphabet chosen to sit on
//! class edges (case variants, line terminators, word characters).

#![allow(dead_code)]

use coding_adventures_test_bootstrap::prng::SplitMix64;
use safex_vm::generate::{GenerationLimits, Generator, Rng};
use safex_vm::Pattern;
use std::io::{Read, Write};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

pub struct Seeded(pub SplitMix64);

impl Rng for Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0.bounded(n)
    }
}

impl Seeded {
    pub fn new(seed: u64) -> Self {
        Self(SplitMix64::new(seed))
    }

    pub fn pick<'a>(&mut self, list: &[&'a str]) -> &'a str {
        list[self.0.bounded(list.len() as u64) as usize]
    }

    pub fn chance(&mut self, one_in: u64) -> bool {
        self.0.bounded(one_in) == 0
    }
}

/// Which dialect the source is written for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    Rust,
    Es,
}

const LITERALS: &[&str] = &[
    "a",
    "b",
    "c",
    "a",
    "b",
    "k",
    "s",
    "K",
    "1",
    "0",
    " ",
    "_",
    "-",
    "=",
    r"\.",
    r"\n",
    "é",
    "Σ",
    "中",
    "😀",
    r"\x41",
    r"\u{1F600}",
];
const CLASSES: &[&str] = &[
    "[ab]",
    "[^ab]",
    "[a-c]",
    "[^a-c\\n]",
    "[0-9]",
    "[a\\-z]",
    "[-a]",
    "[a-]",
    "[\\d_]",
    "[^\\s]",
    "[\\w.]",
    "[^\\W1]",
    "[é-ë]",
    "[\\x00-\\x7F]",
    "[A-Za-z]",
];
const SHORTHANDS: &[&str] = &[
    ".", r"\d", r"\D", r"\w", r"\W", r"\s", r"\S", r"\p{L}", r"\p{Lu}", r"\P{Ll}", r"\p{Nd}",
];
const RUST_ONLY: &[&str] = &[
    "[[:alpha:]]",
    "[[:^digit:]x]",
    "[]a]",
    "[^]a]",
    "[a&b]",
    r"\pL",
    r"\a",
    r"\-",
    "}",
    "]",
    r"(?i:a)",
    r"(?i)s",
    r"(?s:.)",
    r"(?-u:\w)",
    r"(?-u:\d)",
    r"(?-u:\s)",
    r"(?i-u:k)",
];
const ES_ONLY: &[&str] = &["[^]", r"\cJ", r"\0", r"\/", r"[\b]", r"😀"];
const ASSERTIONS: &[&str] = &["^", "$", r"\b", r"\B"];
const RUST_ASSERTIONS: &[&str] = &[
    r"\A",
    r"\z",
    "(?m:^)",
    "(?m:$)",
    "(?mR:^)",
    "(?mR:$)",
    r"(?-u:\b)",
    r"(?-u:\B)",
];
const QUANTIFIERS: &[&str] = &[
    "*", "+", "?", "{2}", "{1,}", "{0,2}", "{1,3}", "{3}", "{0}", "{2,4}",
];

fn atom(g: &mut Seeded, syntax: Syntax, depth: u32) -> String {
    let roll = g.0.bounded(if depth == 0 { 8 } else { 12 });
    match roll {
        0..=3 => g.pick(LITERALS).to_owned(),
        4 | 5 => g.pick(CLASSES).to_owned(),
        6 => g.pick(SHORTHANDS).to_owned(),
        7 => match syntax {
            Syntax::Rust => g.pick(RUST_ONLY).to_owned(),
            Syntax::Es => g.pick(ES_ONLY).to_owned(),
        },
        8 => format!("({})", alternation(g, syntax, depth - 1)),
        _ => format!("(?:{})", alternation(g, syntax, depth - 1)),
    }
}

fn sequence(g: &mut Seeded, syntax: Syntax, depth: u32) -> String {
    let mut out = String::new();
    for _ in 0..g.0.bounded(4) {
        if g.chance(9) {
            out += match syntax {
                Syntax::Rust if g.chance(2) => g.pick(RUST_ASSERTIONS),
                _ => g.pick(ASSERTIONS),
            };
            continue;
        }
        out += &atom(g, syntax, depth);
        if g.chance(3) {
            out += g.pick(QUANTIFIERS);
        }
    }
    out
}

fn alternation(g: &mut Seeded, syntax: Syntax, depth: u32) -> String {
    let mut out = sequence(g, syntax, depth);
    while g.chance(4) {
        out.push('|');
        out += &sequence(g, syntax, depth);
    }
    out
}

/// A random pattern in the dialect's syntax.
pub fn pattern(g: &mut Seeded, syntax: Syntax) -> String {
    alternation(g, syntax, 3)
}

/// Host flags for the pattern.
pub fn flags(g: &mut Seeded, syntax: Syntax) -> &'static str {
    match syntax {
        Syntax::Rust => g.pick(&["", "", "", "", "i", "m", "s", "mR", "ms", "im"]),
        Syntax::Es => g.pick(&["u", "u", "u", "u", "iu", "mu", "su", "imu"]),
    }
}

const ALPHABET: &[&str] = &[
    "a", "b", "c", "a", "b", "A", "B", "k", "K", "\u{212A}", "s", "S", "\u{17F}", "0", "1", "9",
    " ", "\t", "\n", "\r", "_", "-", ".", "=", "z", "é", "ë", "É", "σ", "Σ", "ς", "中", "😀",
    "\u{85}", "\u{A0}", "\u{2028}", "\u{FEFF}", "\0", "\x07", "\x08", "/", "}", "]", "x", "&",
    "\u{0663}",
];

pub fn random_text(g: &mut Seeded) -> String {
    let mut out = String::new();
    for _ in 0..g.0.bounded(9) {
        out += g.pick(ALPHABET);
    }
    out
}

/// Texts for one translated pattern: derived examples and near misses, plus
/// random ones and examples surrounded by noise.
pub fn texts(g: &mut Seeded, pattern: &Pattern) -> (Vec<String>, usize) {
    let budget = GenerationLimits {
        max_candidates: 100,
        max_results: 8,
        max_text_bytes: 48,
        max_work: 100_000,
        max_vm_steps: 1_000_000,
        max_states: 1_000,
        max_state_bytes: 1 << 20,
        max_length: 48,
        random_examples: 3,
    };
    let mut out: Vec<String> = Vec::new();
    if let Ok(generator) = Generator::new(pattern, safex_vm::Limits::default(), budget) {
        if let Ok(examples) = generator.examples(g) {
            if let Ok(near) = generator.near_misses(&examples) {
                out.extend(near.misses.into_iter().take(4).map(|m| m.text));
            }
            out.extend(examples.examples.into_iter().take(5).map(|e| e.text));
        }
    }
    let derived = out.len();
    for i in 0..derived.min(3) {
        let noisy = format!("{}{}{}", random_text(g), out[i], random_text(g));
        out.push(noisy);
    }
    for _ in 0..5 {
        out.push(random_text(g));
    }
    (out, derived)
}

/// Run an oracle on `input`, waiting at most `patience`. `None` if it did not
/// finish: the child is then stopped, and the caller has **no** answer, which
/// it must never read as agreement.
///
/// # Panics
///
/// If the program cannot be started or stops reading its input.
pub fn run_bounded(command: &mut Command, input: Vec<u8>, patience: Duration) -> Option<Output> {
    let deadline = Instant::now() + patience;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the oracle is on the PATH");
    let mut stdin = child.stdin.take().expect("piped");
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let mut stdout = child.stdout.take().expect("piped");
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let read = stdout.read_to_end(&mut all);
        let _ = send.send(read.map(|_| all));
    });
    // The output ends when the oracle does; a hung one never sends it.
    let stdout = receive.recv_timeout(patience);
    let status = loop {
        match child.try_wait().expect("a child can be waited for") {
            Some(status) if stdout.is_ok() => break Some(status),
            _ if Instant::now() >= deadline => break None,
            _ => std::thread::sleep(Duration::from_micros(500)),
        }
    };
    let Some(status) = status else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    writer
        .join()
        .expect("the writer ran")
        .expect("the oracle read its input");
    Some(Output {
        status,
        stdout: stdout.expect("checked").expect("readable output"),
        stderr: Vec::new(),
    })
}
