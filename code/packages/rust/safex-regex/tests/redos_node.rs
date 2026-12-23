//! # Whatever Node is slow on, `explain` must not call clean (local, ignored)
//!
//! Random patterns built from the shapes that blow up (nested and counted
//! repetition, overlapping and empty branches, lookaround, counted runs of
//! empty alternatives) are run by Node's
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
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::Duration;
use support::Seeded;

const CASES: u64 = 8_000;

/// A worker: one hex pattern per input line, one word back: `slow`, `fast`
/// or `bad`.
const SCRIPT: &str = r"
const units = ['a', 'b', ' ', '1', ',', 'ab', 'a ', 'aab', 'a1', ',a', 'x'];
const texts = [];
for (const u of units)
  for (const end of ['', '!', '\n', 'c'])
    texts.push(u.repeat(30).slice(0, 30 - end.length) + end);
const check = (line) => {
  let re;
  try { re = new RegExp(Buffer.from(line, 'hex').toString('utf8'), 'u'); } catch (e) { return 'bad'; }
  const first = Date.now();
  for (const t of texts) {
    const start = Date.now();
    re.test(t);
    if (Date.now() - start > 50 || Date.now() - first > 250) return 'slow';
  }
  return 'fast';
};
console.log('ready');
require('readline').createInterface({ input: process.stdin })
  .on('line', (line) => console.log(check(line)));
";

/// Longer than any answer takes, unless Node is stuck in one match: V8 does
/// not let a script interrupt some blow-ups, so the process is killed.
const PATIENCE: Duration = Duration::from_millis(1_000);

struct Worker {
    child: Child,
    input: ChildStdin,
    answers: Receiver<String>,
}

impl Worker {
    fn start() -> Self {
        let mut child = Command::new("node")
            .args(["-e", SCRIPT])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("node is on the path");
        let input = child.stdin.take().expect("piped");
        let output = child.stdout.take().expect("piped");
        let (send, answers) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let Ok(line) = line else { break };
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let ready = answers.recv_timeout(Duration::from_secs(60));
        assert_eq!(ready.as_deref(), Ok("ready"));
        Worker {
            child,
            input,
            answers,
        }
    }

    fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The patterns Node is slow on, and how many it refuses.
fn ask_node(patterns: &[String]) -> (Vec<usize>, usize) {
    let (mut slow, mut bad) = (Vec::new(), 0);
    let mut worker = Worker::start();
    for (i, pattern) in patterns.iter().enumerate() {
        let hex: String = pattern.bytes().map(|b| format!("{b:02x}")).collect();
        writeln!(worker.input, "{hex}").expect("node reads");
        match worker.answers.recv_timeout(PATIENCE).as_deref() {
            Ok("fast") => {}
            Ok("bad") => bad += 1,
            Ok("slow") => slow.push(i),
            Ok(other) => panic!("unexpected answer {other:?}"),
            Err(RecvTimeoutError::Timeout) => {
                slow.push(i);
                std::mem::replace(&mut worker, Worker::start()).stop();
            }
            Err(RecvTimeoutError::Disconnected) => panic!("node ended"),
        }
    }
    worker.stop();
    (slow, bad)
}

fn atom(g: &mut Seeded, depth: u32) -> String {
    const LEAVES: &[&str] = &[
        "a", "a", "a", "b", "x", ",", " ", ".", r"\w", r"\s", r"\d", "[ab]", "[^a]", "[a ]",
    ];
    if depth >= 3 || g.0.bounded(100) < 55 {
        return g.pick(LEAVES).to_owned();
    }
    if g.0.bounded(100) < 7 {
        return empty_choices(g);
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

/// Alternations that match nothing in several ways, repeated: the ways
/// multiply, though nothing is ever read.
fn empty_choices(g: &mut Seeded) -> String {
    let pipes = "|".repeat(1 + g.0.bounded(9) as usize);
    let body = match g.0.bounded(3) {
        0 => format!("(?:{pipes})"),
        1 => format!("(?:(?:{pipes})|)"),
        _ => format!("(?:a?{pipes})"),
    };
    let count = 6 + g.0.bounded(14);
    if g.0.bounded(2) == 0 {
        body.repeat(count as usize)
    } else {
        format!("(?:{body}{{{count}}})")
    }
}

fn sequence(g: &mut Seeded, depth: u32) -> String {
    let mut out = String::new();
    for _ in 0..=g.0.bounded(3) {
        let item = atom(g, depth);
        // Lookarounds take no quantifier here, and a run of copies has its
        // own count already.
        let looks = item.starts_with("(?=") || item.starts_with("(?!") || item.contains("||");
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
    let (slow, bad) = ask_node(&patterns);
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
