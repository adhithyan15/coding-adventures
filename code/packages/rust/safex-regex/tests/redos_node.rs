//! # Whatever Node is slow on, `explain` must not call clean (local, ignored)
//!
//! Random patterns built from the shapes that blow up (nested and counted
//! repetition, overlapping and empty branches, lookaround, counted runs of
//! empty alternatives, `+` and `{1,}` over parts that can match nothing, a
//! count against a single character inside a loop) are run by Node's
//! backtracking engine on attack texts of at most 30 characters. Each one
//! that takes more than 50 ms must not be `NoneFound`. Three seeds.
//!
//! A second, separate set is shaped like the validators and tokenisers found
//! in published JavaScript packages (written here from pieces; no corpus is
//! read or stored). It measures the other failure: how often the analysis
//! gives up on an ordinary pattern.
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
const SEEDS: [u64; 3] = [0x05AF_ED05, 0x1CEB_00DA, 0x7A11_5EED];
const ORDINARY: u64 = 4_000;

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
    if g.0.bounded(100) < 6 {
        return plus_over_nothing(g);
    }
    if g.0.bounded(100) < 6 {
        return count_against_one(g);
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

/// `+` and `{1,}` over a body that can match nothing: the second round is a
/// second way to read what the first could have.
fn plus_over_nothing(g: &mut Seeded) -> String {
    let y = g.pick(&["a", "a", "b", " ", r"\w", "[ab]", ";? ?"]);
    let body = match g.0.bounded(4) {
        0 => format!("(?:(?:{y})?)"),
        1 => format!("(?:(?:{y})|)"),
        2 => format!("(?:(?:{y})?(?:b)?)"),
        _ => format!("(?:(?:(?:{y})?)?)"),
    };
    let plus = g.pick(&["+", "+", "{1,}", "{2,}"]);
    let after = g.pick(&["", "b", "x", ","]);
    let around = g.pick(&["*", "*", "+", "{24}", "{1,30}", ""]);
    format!("(?:{body}{plus}{after}){around}")
}

/// An alternation of a count and a single character, or of two counts, inside
/// a loop: the branches can agree for a while and then part.
fn count_against_one(g: &mut Seeded) -> String {
    let x = g.pick(&["a", "a", r"\w", "[ab]"]);
    let y = g.pick(&["a", "b", "x", "-"]);
    let (m, n) = (1 + g.0.bounded(6), 1 + g.0.bounded(6));
    let end = g.pick(&["", "c", r"\.", "b"]);
    let body = match g.0.bounded(3) {
        0 => format!("(?:(?:{x}|{y}){{{m}}}{end}|{x}{{{n}}}{end})"),
        1 => format!("(?:{x}{{{m}}}|{x}){end}"),
        _ => format!("(?:{x}{{1,{m}}}{end}|{y}{end})"),
    };
    let around = g.pick(&["*", "*", "+", "{1,}", "{12}"]);
    format!("{body}{around}")
}

fn sequence(g: &mut Seeded, depth: u32) -> String {
    let mut out = String::new();
    for _ in 0..=g.0.bounded(3) {
        let item = atom(g, depth);
        // Lookarounds take no quantifier here, and a run of copies has its
        // own count already.
        let looks = item.starts_with("(?=")
            || item.starts_with("(?!")
            || item.contains("||")
            || item.ends_with(['*', '+', '}']);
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
    let options = Options::ecmascript("u");
    for seed in SEEDS {
        let patterns: Vec<String> = (0..CASES)
            .map(|case| pattern(&mut Seeded::new(seed.wrapping_add(case))))
            .collect();
        let (slow, bad) = ask_node(&patterns);
        let verdicts: Vec<Exposure> = patterns
            .iter()
            .map(|p| explain(p, &options).backtracking)
            .collect();
        let (mut flagged, mut possible, mut not_analysed, mut missed) = (0, 0, 0, Vec::new());
        for &i in &slow {
            match verdicts[i] {
                Exposure::NoneFound => missed.push(&patterns[i]),
                Exposure::NotAnalysed => not_analysed += 1,
                Exposure::Possible { .. } => possible += 1,
                _ => flagged += 1,
            }
        }
        let clean = verdicts
            .iter()
            .filter(|&v| *v == Exposure::NoneFound)
            .count();
        println!(
            "REDOS-NODE | seed {seed:#x}: {CASES} patterns ({bad} Node refuses), {} slow in Node: \
             {flagged} flagged, {possible} possible, {not_analysed} not analysed, \
             {} called clean; {clean} clean overall",
            slow.len(),
            missed.len()
        );
        for p in missed.iter().take(20) {
            println!("MISSED | {p}");
        }
        assert!(missed.is_empty());
        assert!(slow.len() > 100, "too few slow patterns to mean anything");
    }
}

/// A character set as validators write them.
fn word(g: &mut Seeded) -> &'static str {
    const SETS: &[&str] = &[
        "[a-z]",
        "[a-zA-Z0-9]",
        "[a-zA-Z0-9_-]",
        r"\d",
        r"\w",
        r"[\w-]",
        r"[\w.+-]",
        "[0-9a-fA-F]",
        "[^/]",
        "[^\\s\"'<>]",
        r"\s",
        "[^,]",
        ".",
    ];
    SETS[g.0.bounded(SETS.len() as u64) as usize]
}

/// One piece of a validator or tokeniser.
fn piece(g: &mut Seeded) -> String {
    let set = word(g);
    let literal = g.pick(&["-", r"\.", "@", ":", "/", "_", " ", "#", "=", "v", "://"]);
    match g.0.bounded(14) {
        0 => literal.to_owned(),
        1 => format!("{set}+"),
        2 => format!("{set}*"),
        3 => format!("{set}{{{}}}", 1 + g.0.bounded(8)),
        4 => format!("{set}{{{},{}}}", 1 + g.0.bounded(3), 4 + g.0.bounded(60)),
        5 => format!("(?:{literal}{set}+)*"),
        6 => format!("(?:{literal}{set}+)?"),
        7 => format!("({set}+)"),
        8 => g
            .pick(&[
                "(?:https?|ftp)",
                "(?:jpg|jpeg|png|gif)",
                "(?:true|false|null)",
            ])
            .to_owned(),
        9 => r"\s*".to_owned(),
        10 => format!("{literal}?"),
        11 => r"(?:\d{1,3}\.){3}\d{1,3}".to_owned(),
        12 => format!(r"\b{set}+\b"),
        _ => format!("(?:{set}|{literal})*"),
    }
}

#[test]
#[ignore = "a measurement; run with --nocapture"]
fn how_often_an_ordinary_pattern_is_decided() {
    for seed in SEEDS {
        let mut shares = std::collections::BTreeMap::new();
        for case in 0..ORDINARY {
            let g = &mut Seeded::new(seed.wrapping_add(case));
            let head = g.pick(&["^", "^", "^", ""]);
            let body: String = (0..1 + g.0.bounded(5)).map(|_| piece(g)).collect();
            let tail = g.pick(&["$", "$", "$", ""]);
            let pattern = format!("{head}{body}{tail}");
            let kind = match explain(&pattern, &Options::ecmascript("u")).backtracking {
                Exposure::NoneFound => "none found",
                Exposure::NotAnalysed => "not analysed",
                Exposure::Possible { .. } => "possible",
                Exposure::Rescan { .. } => "rescan",
                Exposure::Polynomial { .. } => "polynomial",
                Exposure::Exponential { .. } => "exponential",
            };
            *shares.entry(kind).or_insert(0_u32) += 1;
        }
        println!("ORDINARY | seed {seed:#x}: {ORDINARY} patterns: {shares:?}");
    }
}
