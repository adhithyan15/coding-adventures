//! # A differential against PCRE2 (local only, ignored by default)
//!
//! Every example must match and every near miss must not, **in PCRE2**: an
//! engine that shares nothing with SafeX. Patterns are written out in PCRE2
//! syntax and run through the `pcre2test` program, so this needs PCRE2
//! installed and is not part of the build:
//!
//! ```text
//! cargo test -p safex-vm --test pcre2_generation -- --ignored --nocapture
//! ```
//!
//! Only membership is compared. `each line` is left out (PCRE2 cannot keep a
//! body inside a line), as are stops, windows, equality and nesting, which
//! have no exact counterpart here.

mod support;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use safex_vm::generate::{GenerationLimits, Generator, Rng};
use safex_vm::ir::{NodeId, PositionKind};
use safex_vm::{Extent, Limits, NodeKind, Pattern};
use std::fmt::Write as _;
use std::io::Write as _;
use std::process::{Command, Stdio};
use support::generate::Gen;

const SEED: u64 = 0x5AFE_2400_0002;
const CASES: u64 = 10_000;

struct Seeded(SplitMix64);

impl Rng for Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0.bounded(n)
    }
}

fn escaped(c: u32) -> String {
    format!("\\x{{{c:X}}}")
}

/// Recursion is fine here: generated trees are at most four deep.
fn render(pattern: &Pattern, node: NodeId) -> String {
    let all = |c: &[NodeId], sep: &str| {
        let parts: Vec<String> = c.iter().map(|&n| render(pattern, n)).collect();
        format!("(?:{})", parts.join(sep))
    };
    match &pattern.nodes[node.0].kind {
        NodeKind::Literal { text, .. } => text.chars().map(|c| escaped(c.into())).collect(),
        NodeKind::Set { ranges } => {
            let body: String = ranges
                .iter()
                .map(|&(a, b)| format!("{}-{}", escaped(a), escaped(b)))
                .collect();
            format!("[{body}]")
        }
        NodeKind::Seq(c) => all(c, ""),
        NodeKind::Choice(c) => all(c, "|"),
        NodeKind::Repeat {
            child, min, max, ..
        } => {
            let max = max.map(|m| m.to_string()).unwrap_or_default();
            format!("(?:{}){{{min},{max}}}", render(pattern, *child))
        }
        NodeKind::Capture { child, .. } => format!("(?:{})", render(pattern, *child)),
        NodeKind::Position(kind) => match kind {
            PositionKind::StartOfText => r"(?:\A)",
            PositionKind::EndOfText => r"(?:\z)",
            PositionKind::StartOfLine(_) => "(?m:^)",
            PositionKind::EndOfLine(_) => "(?m:$)",
            PositionKind::WordBoundary => r"\b",
            PositionKind::NotWordBoundary => r"\B",
            other => panic!("{other:?}"),
        }
        .to_owned(),
        other => panic!("not generated here: {other:?}"),
    }
}

/// PCRE2's answers for `subjects`, or `None` for one it gave up on.
fn pcre2(source: &str, subjects: &[&str]) -> Vec<Option<bool>> {
    let mut input = format!("/{source}/utf,newline=anycrlf,alt_circumflex\n");
    for subject in subjects {
        input.push_str("    ");
        for c in subject.chars() {
            write!(input, "\\x{{{:X}}}", u32::from(c)).unwrap();
        }
        if subject.is_empty() {
            // A lone backslash is how pcre2test spells the empty subject.
            input.push('\\');
        }
        input.push('\n');
    }
    input.push('\n');
    let mut child = Command::new("pcre2test")
        .arg("-q")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("pcre2test is installed");
    let mut stdin = child.stdin.take().expect("piped");
    // Written from a thread of its own, so neither side blocks the other.
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let output = child.wait_with_output().expect("pcre2test ran");
    writer.join().unwrap().expect("pcre2test read its input");
    let answers: Vec<Option<bool>> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            if line.starts_with(" 0:") {
                Some(Some(true))
            } else if line.starts_with("No match") {
                Some(Some(false))
            } else if line.starts_with("Failed:") || line.starts_with("Error ") {
                Some(None)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(answers.len(), subjects.len(), "{source}: unread output");
    answers
}

#[test]
#[ignore = "needs pcre2test on the PATH; run locally"]
fn examples_and_near_misses_agree_with_pcre2() {
    let budget = GenerationLimits {
        max_results: 40,
        random_examples: 8,
        ..GenerationLimits::default()
    };
    let (mut patterns, mut examples, mut misses, mut gave_up) = (0, 0, 0, 0);
    for index in 0..CASES {
        let (pattern, _) = support::compile_either(Gen::new(SEED + index).pattern());
        if matches!(pattern.extent, Extent::EachLine(_)) {
            continue;
        }
        let body = render(&pattern, pattern.root);
        let source = match pattern.extent {
            Extent::WholeText => format!(r"\A(?:{body})\z"),
            Extent::AtStart => format!(r"\A(?:{body})"),
            _ => body,
        };
        let generator = Generator::new(&pattern, Limits::default(), budget).unwrap();
        let found = generator
            .examples(&mut Seeded(SplitMix64::new(index)))
            .unwrap();
        let near = generator.near_misses(&found).unwrap();
        let expected: Vec<(&str, bool)> = found
            .examples
            .iter()
            .map(|e| (e.text.as_str(), true))
            .chain(near.misses.iter().map(|m| (m.text.as_str(), false)))
            .collect();
        if expected.is_empty() {
            continue;
        }
        patterns += 1;
        let subjects: Vec<&str> = expected.iter().map(|e| e.0).collect();
        for ((text, matches), answer) in expected.iter().zip(pcre2(&source, &subjects)) {
            match answer {
                Some(answer) => assert_eq!(
                    answer, *matches,
                    "seed {SEED:#x} case {index}: {source} on {text:?}"
                ),
                None => gave_up += 1,
            }
        }
        examples += found.examples.len();
        misses += near.misses.len();
    }
    println!(
        "pcre2 differential: {patterns} patterns, {examples} examples, \
         {misses} near misses, {gave_up} given up by PCRE2"
    );
    assert!(patterns > CASES / 2 && examples > 1_000 && misses > 1_000);
}
