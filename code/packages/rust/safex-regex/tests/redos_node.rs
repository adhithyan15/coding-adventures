//! # Whatever Node is slow on, `explain` must not call clean (local, ignored)
//!
//! Random patterns built from the shapes that blow up (nested and counted
//! repetition, overlapping and empty branches, lookaround) are run by Node's
//! backtracking engine on attack texts of at most 30 characters. Each one
//! that takes more than 50 ms must not be `NoneFound`.
//!
//! ```sh
//! cargo test --release -p safex-regex --test redos_node -- --ignored --nocapture
//! ```
//!
//! It needs `node` on the path. The script is fixed text; the patterns reach it
//! as hex on its standard input and are only ever compiled as regexes, under a
//! time limit.

mod support;

use safex_regex::{explain, Exposure, Options};
use std::io::Write;
use std::process::{Command, Stdio};
use support::Seeded;

const CASES: u64 = 8_000;

/// Prints the line number of every pattern that is slow on some attack.
const SCRIPT: &str = r"
const vm = require('vm');
const lines = require('fs').readFileSync(0, 'utf8').split('\n').filter(l => l);
const units = ['a', 'b', ' ', '1', ',', 'ab', 'a ', 'aab', 'a1', ',a', 'x'];
const texts = [];
for (const u of units)
  for (const end of ['', '!', '\n', 'c'])
    texts.push(u.repeat(30).slice(0, 30 - end.length) + end);
const script = new vm.Script('for (const t of texts) { const s = now(); re.test(t); if (now() - s > 50n * 1000000n) { slow = true; break; } }');
lines.forEach((line, i) => {
  let re;
  try { re = new RegExp(Buffer.from(line, 'hex').toString('utf8'), 'u'); } catch (e) { console.log('bad ' + i); return; }
  const context = { re, texts, slow: false, now: process.hrtime.bigint };
  try { script.runInNewContext(context, { timeout: 250 }); } catch (e) { context.slow = true; }
  if (context.slow) console.log('slow ' + i);
});
";

fn atom(g: &mut Seeded, depth: u32) -> String {
    const LEAVES: &[&str] = &[
        "a", "a", "a", "b", "x", ",", " ", ".", r"\w", r"\s", r"\d", "[ab]", "[^a]", "[a ]",
    ];
    if depth >= 3 || g.0.bounded(100) < 55 {
        return g.pick(LEAVES).to_owned();
    }
    let open = g.pick(&["(?:", "(?:", "(?:", "(", "(?=", "(?!"]);
    let mut body = sequence(g, depth + 1);
    while g.0.bounded(100) < 35 {
        body.push('|');
        if g.0.bounded(100) < 85 {
            body.push_str(&sequence(g, depth + 1));
        }
    }
    format!("{open}{body})")
}

fn sequence(g: &mut Seeded, depth: u32) -> String {
    let mut out = String::new();
    for _ in 0..=g.0.bounded(3) {
        let item = atom(g, depth);
        let looks = item.starts_with("(?=") || item.starts_with("(?!");
        out.push_str(&item);
        if !looks && g.0.bounded(100) < 45 {
            out.push_str(g.pick(&[
                "*", "+", "?", "*", "+", "{2}", "{0,3}", "{1,30}", "{25}", "{4,}", "{1,100}",
                "{12}", "*?",
            ]));
        }
    }
    out
}

fn pattern(g: &mut Seeded) -> String {
    let head = g.pick(&["^", "^", "^", "", ""]);
    let body = sequence(g, 0);
    let tail = g.pick(&["$", "$", "b", "!", "", r"\b"]);
    format!("{head}{body}{tail}")
}

#[test]
#[ignore = "needs node; run locally"]
fn whatever_node_is_slow_on_is_not_called_clean() {
    let patterns: Vec<String> = (0..CASES)
        .map(|case| pattern(&mut Seeded::new(0x05AF_ED05 + case)))
        .collect();
    let mut node = Command::new("node")
        .args(["-e", SCRIPT])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("node is on the path");
    let rows: String = patterns
        .iter()
        .map(|p| p.bytes().map(|b| format!("{b:02x}")).collect::<String>() + "\n")
        .collect();
    let mut input = node.stdin.take().expect("piped");
    input.write_all(rows.as_bytes()).expect("node reads");
    drop(input);
    let output = node.wait_with_output().expect("node ends");
    assert!(output.status.success());

    let (mut slow, mut bad) = (Vec::new(), 0);
    for line in String::from_utf8(output.stdout).expect("ascii").lines() {
        let (what, index) = line.split_once(' ').expect("two words");
        match what {
            "slow" => slow.push(index.parse::<usize>().expect("index")),
            _ => bad += 1,
        }
    }
    let (mut flagged, mut not_analysed, mut missed) = (0, 0, Vec::new());
    for &i in &slow {
        match explain(&patterns[i], &Options::ecmascript("u")).backtracking {
            Exposure::NoneFound => missed.push(&patterns[i]),
            Exposure::NotAnalysed => not_analysed += 1,
            _ => flagged += 1,
        }
    }
    let clean = patterns
        .iter()
        .filter(|p| explain(p, &Options::ecmascript("u")).backtracking == Exposure::NoneFound)
        .count();
    println!(
        "REDOS-NODE | {CASES} patterns ({bad} Node refuses), {} slow in Node: \
         {flagged} flagged, {not_analysed} not analysed, {} called clean; {clean} clean overall",
        slow.len(),
        missed.len()
    );
    for p in missed.iter().take(20) {
        println!("MISSED | {p}");
    }
    assert!(missed.is_empty());
    assert!(slow.len() > 100, "too few slow patterns to mean anything");
}
