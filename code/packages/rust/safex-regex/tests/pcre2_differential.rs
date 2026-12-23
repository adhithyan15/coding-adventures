//! # The ECMAScript front end against PCRE2
//!
//! Local only, ignored by default: it needs `pcre2test`.
//!
//! ```text
//! cargo test -p safex-regex --test pcre2_differential -- --ignored --nocapture
//! ```
//!
//! PCRE2 shares nothing with SafeX, Rust or V8, but it is not an ECMAScript
//! engine. So each pattern is generated twice, piece by piece: once as
//! ECMAScript and once as the PCRE2 spelling of the same meaning (PCRE2's `.`
//! and `\s` cover other sets, and it has no ECMAScript line family). The
//! first match and its groups are compared under search.

mod support;

use safex_regex::{compile, Options};
use std::fmt::Write as _;
use std::io::Write as _;
use std::ops::Range;
use std::process::{Command, Stdio};
use support::{texts, Seeded};

const SEED: u64 = 0x5AFE_2700_0003;
const PATTERNS: u64 = 4_000;
/// Texts that must actually be compared; a full run compares far more.
const FLOOR: usize = 30_000;

/// (ECMAScript, PCRE2) spellings of one atom.
const ATOMS: &[(&str, &str)] = &[
    ("a", "a"),
    ("b", "b"),
    ("a", "a"),
    ("b", "b"),
    ("k", "k"),
    ("s", "s"),
    (" ", " "),
    ("é", r"\x{E9}"),
    ("😀", r"\x{1F600}"),
    (r"\.", r"\."),
    (r"\n", r"\n"),
    ("[ab]", "[ab]"),
    ("[^ab]", "[^ab]"),
    ("[a-c0-9]", "[a-c0-9]"),
    (r"\d", "[0-9]"),
    (r"\D", "[^0-9]"),
    (r"\w", "[0-9A-Za-z_]"),
    (r"\W", "[^0-9A-Za-z_]"),
    (r"\s", ES_SPACE),
    (r"\S", ES_NOT_SPACE),
    (".", r"[^\n\r\x{2028}\x{2029}]"),
    ("[^]", r"[\x{0}-\x{D7FF}\x{E000}-\x{10FFFF}]"),
    (r"\p{L}", r"\p{L}"),
];
const ES_SPACE: &str = r"[\t\n\x0B\f\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";
const ES_NOT_SPACE: &str = r"[^\t\n\x0B\f\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";
const ASSERTIONS: &[(&str, &str)] = &[("^", "^"), ("$", "$"), (r"\b", r"\b"), (r"\B", r"\B")];
const MULTILINE: &[(&str, &str)] = &[
    ("^", r"(?<![^\n\r\x{2028}\x{2029}])"),
    ("$", r"(?![^\n\r\x{2028}\x{2029}])"),
    (r"\b", r"\b"),
    (r"\B", r"\B"),
];
const QUANTIFIERS: &[&str] = &["*", "+", "?", "{2}", "{1,}", "{0,2}", "{1,3}"];

fn alternation(g: &mut Seeded, multiline: bool, depth: u32) -> (String, String) {
    let (mut es, mut pcre) = (String::new(), String::new());
    loop {
        for _ in 0..g.0.bounded(4) {
            if g.chance(8) {
                let set = if multiline { MULTILINE } else { ASSERTIONS };
                let (a, b) = set[g.0.bounded(set.len() as u64) as usize];
                es += a;
                pcre += b;
                continue;
            }
            if depth > 0 && g.chance(4) {
                let open = if g.chance(2) { "(" } else { "(?:" };
                let (a, b) = alternation(g, multiline, depth - 1);
                let _ = write!(es, "{open}{a})");
                let _ = write!(pcre, "{open}{b})");
            } else {
                let (a, b) = ATOMS[g.0.bounded(ATOMS.len() as u64) as usize];
                es += a;
                pcre += b;
            }
            if g.chance(3) {
                let q = g.pick(QUANTIFIERS);
                es += q;
                pcre += q;
            }
        }
        if !g.chance(4) {
            return (es, pcre);
        }
        es.push('|');
        pcre.push('|');
    }
}

fn subject(text: &str) -> String {
    if text.is_empty() {
        // A lone backslash is pcre2test's empty subject.
        return "\\".into();
    }
    text.chars().fold(String::new(), |mut out, c| {
        let _ = write!(out, "\\x{{{:X}}}", u32::from(c));
        out
    })
}

/// Undo pcre2test's `\x{..}` and `\xhh` escapes.
fn unescape(shown: &str) -> String {
    let mut out = String::new();
    let mut rest = shown;
    while let Some(at) = rest.find("\\x") {
        out += &rest[..at];
        rest = &rest[at + 2..];
        let (digits, used) = match rest.strip_prefix('{') {
            Some(braced) => {
                let end = braced.find('}').expect("closed escape");
                (&braced[..end], end + 2)
            }
            None => (&rest[..2], 2),
        };
        out.push(
            u32::from_str_radix(digits, 16)
                .ok()
                .and_then(char::from_u32)
                .expect("an escaped scalar"),
        );
        rest = &rest[used..];
    }
    out + rest
}

#[test]
#[ignore = "needs pcre2test on the PATH; run locally"]
fn accepted_ecmascript_patterns_agree_with_pcre2() {
    let mut input = String::new();
    let mut cases = Vec::new();
    let mut case = 0_u64;
    while (cases.len() as u64) < PATTERNS {
        case += 1;
        let mut g = Seeded::new(SEED + case);
        let multiline = g.chance(4);
        let flags = if multiline { "um" } else { "u" };
        let (es, pcre) = alternation(&mut g, multiline, 3);
        let Ok(re) = compile(&es, &Options::ecmascript(flags)) else {
            continue;
        };
        let (subjects, _) = texts(&mut g, &re.translation().pattern);
        // `dollar_endonly`: `$` is the end of the text, as in ECMAScript.
        let _ = writeln!(input, "/{pcre}/utf,dollar_endonly,no_auto_possess");
        let mut wanted: Vec<Option<Vec<Option<Range<usize>>>>> = Vec::new();
        for text in &subjects {
            let _ = writeln!(input, "    {}", subject(text));
            wanted.push(re.find(text).unwrap().map(|m| {
                let mut all = vec![Some(m.span)];
                all.extend(m.groups);
                all
            }));
        }
        input.push('\n');
        cases.push((es, flags, subjects, wanted));
    }
    let mut child = Command::new("pcre2test")
        .arg("-q")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("pcre2test is installed");
    let mut stdin = child.stdin.take().expect("piped");
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let output = child.wait_with_output().expect("pcre2test ran");
    writer.join().unwrap().expect("pcre2test read its input");
    assert!(output.status.success(), "pcre2test: {}", output.status);
    let output = String::from_utf8_lossy(&output.stdout);
    // One answer per subject: the groups shown, or no match.
    let mut answers: Vec<Option<Vec<Option<String>>>> = Vec::new();
    let mut gave_up = Vec::new();
    for line in output.lines() {
        let group = line
            .get(..4)
            .filter(|p| p.ends_with(": "))
            .and_then(|p| p[..2].trim().parse::<usize>().ok());
        if let Some(number) = group {
            if number == 0 {
                answers.push(Some(Vec::new()));
            }
            let shown = &line[4..];
            let value = (shown != "<unset>").then(|| unescape(shown));
            answers
                .last_mut()
                .and_then(Option::as_mut)
                .expect("group 0 comes first")
                .push(value);
        } else if line.starts_with("No match") {
            answers.push(None);
        } else if line.starts_with("Failed:") || line.starts_with("Error ") {
            gave_up.push(line.to_owned());
        }
    }
    assert!(gave_up.is_empty(), "{:?}", &gave_up[..gave_up.len().min(5)]);
    let mut answers = answers.into_iter();
    let (mut compared, mut matched) = (0, 0);
    for (es, flags, subjects, wanted) in &cases {
        for (text, ours) in subjects.iter().zip(wanted) {
            let mut theirs = answers.next().expect("an answer per subject");
            compared += 1;
            let ours = ours.as_ref().map(|groups| {
                groups
                    .iter()
                    .map(|g| g.clone().map(|r| text[r].to_owned()))
                    .collect::<Vec<_>>()
            });
            // Trailing unset groups are not printed.
            if let (Some(ours), Some(theirs)) = (&ours, &mut theirs) {
                matched += 1;
                theirs.resize(ours.len(), None);
            }
            assert_eq!(ours, theirs, "{es:?} {flags} on {text:?}");
        }
    }
    assert!(answers.next().is_none());
    println!(
        "PCRE2 differential: {} patterns, {compared} texts, {matched} matching",
        cases.len()
    );
    // A run that compared next to nothing proves nothing.
    assert!(compared >= FLOOR, "only {compared} texts compared");
}
