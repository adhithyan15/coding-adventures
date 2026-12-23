//! # The ECMAScript front end against a real JavaScript engine
//!
//! Local only, ignored by default: it needs `node` on the PATH.
//!
//! ```text
//! cargo test -p safex-regex --test node_differential -- --ignored --nocapture
//! ```
//!
//! Each accepted pattern is compiled by `new RegExp` in Node and compared on
//! the same texts: the first match and its groups under each API mode, and
//! `matchAll` where the front end offers `find_all`. Text crosses the pipe as
//! hex, and offsets come back in UTF-8 bytes.

mod support;

use safex_regex::{compile, ApiMode, Options};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::process::{Command, Stdio};
use support::{flags, pattern, texts, Seeded, Syntax};

const SEED: u64 = 0x5AFE_2700_0002;
const PATTERNS: u64 = 12_000;

const SCRIPT: &str = r#"
const dec = h => Buffer.from(h, 'hex').toString('utf8');
const lines = require('fs').readFileSync(0, 'utf8').split('\n').filter(l => l);
const out = [];
for (const line of lines) {
  const [mode, flags, pat, ...subjects] = line.split('\t');
  let source = dec(pat);
  let f = flags + 'd';
  if (mode === 'full') source = '(?<![^])(?:' + source + ')(?![^])';
  if (mode !== 'search') f += 'y';
  let re;
  try { re = new RegExp(source, f); } catch (e) { out.push('error ' + e.message); continue; }
  const all = [];
  for (const h of subjects) {
    const text = dec(h);
    let split = false;
    const at = i => {
      const c = text.charCodeAt(i);
      if (c >= 0xDC00 && c <= 0xDFFF) split = true;
      return Buffer.byteLength(text.slice(0, i), 'utf8');
    };
    const show = m => m.indices.map(p => p ? at(p[0]) + ',' + at(p[1]) : '-').join(';');
    re.lastIndex = 0;
    const m = re.exec(text);
    let cell = m ? show(m) : 'none';
    if (mode === 'search') {
      const g = new RegExp(source, flags + 'dg');
      cell += '|' + [...text.matchAll(g)].map(m => show(m).split(';')[0]).join(';');
    }
    all.push(split ? 'split' : cell);
  }
  out.push(all.join('\t'));
}
process.stdout.write(out.join('\n') + '\n');
"#;

fn hex(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn span(range: &std::ops::Range<usize>) -> String {
    format!("{},{}", range.start, range.end)
}

#[test]
#[ignore = "needs node on the PATH; run locally"]
fn accepted_ecmascript_patterns_agree_with_node() {
    let mut input = String::new();
    let mut expected = Vec::new();
    let mut accepted = 0;
    let mut case = 0_u64;
    let mut refused: BTreeMap<&str, u64> = BTreeMap::new();
    while accepted < PATTERNS {
        case += 1;
        let mut g = Seeded::new(SEED + case);
        let source = pattern(&mut g, Syntax::Es);
        let flags = flags(&mut g, Syntax::Es);
        let (api, mode) = match g.0.bounded(6) {
            0 => (ApiMode::FullMatch, "full"),
            1 => (ApiMode::AtStart, "sticky"),
            _ => (ApiMode::Search, "search"),
        };
        let re = match compile(&source, &Options::ecmascript(flags).api(api)) {
            Ok(re) => re,
            Err(rejection) => {
                *refused
                    .entry(rejection.diagnostics[0].code.as_str())
                    .or_default() += 1;
                continue;
            }
        };
        accepted += 1;
        let (subjects, _) = texts(&mut g, &re.translation().pattern);
        let _ = write!(input, "{mode}\t{flags}\t{}", hex(&source));
        let mut cells = Vec::new();
        for text in &subjects {
            let _ = write!(input, "\t{}", hex(text));
            let mut cell = match re.find(text).unwrap() {
                None => "none".to_owned(),
                Some(m) => {
                    let mut parts = vec![span(&m.span)];
                    parts.extend(m.groups.iter().map(|g| g.as_ref().map_or("-".into(), span)));
                    parts.join(";")
                }
            };
            if api == ApiMode::Search {
                cell.push('|');
                match re.find_all(text) {
                    Ok(all) => {
                        let all: Vec<String> = all.iter().map(|m| span(&m.span)).collect();
                        cell += &all.join(";");
                    }
                    Err(_) => cell.push('*'),
                }
            }
            cells.push(cell);
        }
        input.push('\n');
        expected.push((source, flags, mode, subjects, cells));
    }
    let mut child = Command::new("node")
        .arg("-e")
        .arg(SCRIPT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("node is installed");
    let mut stdin = child.stdin.take().expect("piped");
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let output = child.wait_with_output().expect("node ran");
    writer.join().unwrap().expect("node read its input");
    assert!(output.status.success());
    let answers = String::from_utf8(output.stdout).unwrap();
    let mut compared = 0;
    let mut matched = 0;
    let mut iterations = 0;
    // V8 reports some zero-width matches between the two halves of a
    // surrogate pair (seen with `\B`). No scalar string has that position.
    let mut split = 0;
    for ((source, flags, mode, subjects, cells), answer) in expected.iter().zip(answers.lines()) {
        assert!(!answer.starts_with("error"), "{source:?} {flags}: {answer}");
        for ((text, ours), theirs) in subjects.iter().zip(cells).zip(answer.split('\t')) {
            if theirs == "split" {
                split += 1;
                continue;
            }
            compared += 1;
            // Where `find_all` is refused, only the first match is compared.
            let (ours, theirs) = match ours.strip_suffix("|*") {
                Some(first) => (first, theirs.split('|').next().unwrap()),
                None => {
                    iterations += usize::from(ours.contains('|'));
                    (ours.as_str(), theirs)
                }
            };
            matched += usize::from(!ours.starts_with("none"));
            assert_eq!(ours, theirs, "{source:?} flags {flags} {mode} on {text:?}");
        }
    }
    assert_eq!(answers.lines().count(), expected.len());
    println!(
        "NODE differential: {accepted} patterns, {compared} texts, {matched} matching, \
         {iterations} with matchAll compared; {split} skipped where V8 splits a \
         surrogate pair; refused first codes {refused:?}"
    );
}
