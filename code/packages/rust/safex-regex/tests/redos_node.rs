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

use safex_regex::{compile, explain, Exposure, Options};
use safex_vm::NodeKind;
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
/// This many patterns in a row without an answer: the oracle is hung, or the
/// machine cannot measure, and going on would take hours to say nothing.
const MOST_TIMEOUTS: u32 = 20;

/// A running oracle. Dropping it stops the process, on every way out: the
/// give-up below is a panic, and an oracle left behind keeps the test run's
/// output open, which the build tool reports as a failed command.
struct Worker {
    child: Child,
    input: ChildStdin,
    answers: Receiver<String>,
}

impl Worker {
    fn start(mut oracle: Command) -> Self {
        let mut child = oracle
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the oracle is on the path");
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
        // Owned before the first thing that can panic.
        let worker = Worker {
            child,
            input,
            answers,
        };
        let ready = worker.answers.recv_timeout(Duration::from_secs(60));
        assert_eq!(ready.as_deref(), Ok("ready"));
        worker
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn node() -> Command {
    let mut node = Command::new("node");
    node.args(["-e", SCRIPT]);
    node
}

/// The patterns the oracle is slow on, and how many it refuses.
fn ask(
    oracle: impl Fn() -> Command,
    patience: Duration,
    patterns: &[String],
) -> (Vec<usize>, usize) {
    let (mut slow, mut bad, mut unanswered) = (Vec::new(), 0, 0);
    let mut worker = Worker::start(oracle());
    for (i, pattern) in patterns.iter().enumerate() {
        let hex: String = pattern.bytes().map(|b| format!("{b:02x}")).collect();
        writeln!(worker.input, "{hex}").expect("node reads");
        let answer = worker.answers.recv_timeout(patience);
        if answer.is_ok() {
            unanswered = 0;
        }
        match answer.as_deref() {
            Ok("fast") => {}
            Ok("bad") => bad += 1,
            Ok("slow") => slow.push(i),
            Ok(other) => panic!("unexpected answer {other:?}"),
            Err(RecvTimeoutError::Timeout) => {
                slow.push(i);
                unanswered += 1;
                // The stuck one is dropped, and so stopped.
                worker = Worker::start(oracle());
                assert!(
                    unanswered < MOST_TIMEOUTS,
                    "{MOST_TIMEOUTS} oracle timeouts in a row"
                );
            }
            Err(RecvTimeoutError::Disconnected) => panic!("node ended"),
        }
    }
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
        let (slow, bad) = ask(node, PATIENCE, &patterns);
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

/// Says it is ready, then nothing.
#[cfg(unix)]
fn hung() -> Command {
    let mut shell = Command::new("sh");
    shell.args(["-c", "echo ready; exec sleep 30"]);
    shell
}

/// An oracle that says it is ready and then nothing is not waited on for
/// every pattern of the run.
#[test]
#[cfg(unix)]
#[should_panic(expected = "oracle timeouts in a row")]
fn a_hung_oracle_is_given_up_on() {
    let patterns = vec!["a".to_owned(); 1_000];
    ask(hung, Duration::from_millis(20), &patterns);
}

/// Giving up stops every oracle it started. Each is handed one pipe as its
/// standard error, which therefore ends only once they are all gone.
#[test]
#[cfg(unix)]
fn giving_up_leaves_no_oracle_running() {
    use std::io::Read;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    let (mut output, input) = std::io::pipe().expect("a pipe");
    let piped = move || {
        let mut oracle = hung();
        oracle.stderr(input.try_clone().expect("the pipe can be shared"));
        oracle
    };
    let patterns = vec!["a".to_owned(); 1_000];
    let gave_up = catch_unwind(AssertUnwindSafe(|| {
        ask(&piped, Duration::from_millis(20), &patterns)
    }));
    let why = gave_up.expect_err("a hung oracle is given up on");
    let why = why.downcast_ref::<String>().expect("a formatted message");
    assert!(why.contains("oracle timeouts in a row"), "{why}");
    // Our own end of the pipe.
    drop(piped);
    let (send, ended) = channel();
    std::thread::spawn(move || send.send(output.read_to_end(&mut Vec::new())));
    // Stopped oracles end it at once; one left running holds it for the 30 s
    // it sleeps.
    ended
        .recv_timeout(Duration::from_secs(10))
        .expect("an oracle was left running")
        .expect("the pipe can be read");
}

/// ECMAScript's shorthands are not widened: the analysis of an ECMAScript
/// pattern is about ECMAScript engines, and the sets are theirs exactly. This
/// is checked against Node on every scalar value, under `u` and `iu`.
#[test]
#[ignore = "needs node; run locally"]
fn the_ecmascript_shorthands_are_node_s_scalar_for_scalar() {
    const PATTERNS: &[&str] = &[r"\d", r"\D", r"\w", r"\W", r"\s", r"\S", r"\v", "."];
    // Each argument pair is a pattern and its flags; a line of ranges each.
    const RANGES: &str = r"
const args = process.argv.slice(1);
for (let a = 0; a < args.length; a += 2) {
  const re = new RegExp('^(?:' + args[a] + ')$', args[a + 1]);
  const out = [];
  let from = -1;
  for (let c = 0; c <= 0x110000; c++) {
    const inside = c <= 0x10FFFF && !(c >= 0xD800 && c <= 0xDFFF)
      && re.test(String.fromCodePoint(c));
    if (inside && from < 0) from = c;
    if (!inside && from >= 0) { out.push(from + '-' + (c - 1)); from = -1; }
  }
  console.log(out.join(' '));
}
";
    let mut oracle = Command::new("node");
    oracle.args(["-e", RANGES]);
    let mut cases = Vec::new();
    for flags in ["u", "iu"] {
        for &pattern in PATTERNS {
            oracle.args([pattern, flags]);
            cases.push((pattern, flags));
        }
    }
    let output = oracle.output().expect("node runs");
    assert!(output.status.success());
    let output = String::from_utf8(output.stdout).expect("ascii");
    assert_eq!(output.lines().count(), cases.len());
    for ((pattern, flags), line) in cases.iter().zip(output.lines()) {
        let ours = compile(pattern, &Options::ecmascript(flags)).expect("accepted");
        let set = ours
            .translation()
            .pattern
            .nodes
            .iter()
            .find_map(|n| match &n.kind {
                NodeKind::Set { ranges } => Some(ranges.clone()),
                _ => None,
            });
        // `\v` is one character, not a set.
        let set = set.unwrap_or_else(|| vec![(0x0B, 0x0B)]);
        let theirs: Vec<(u32, u32)> = line
            .split(' ')
            .map(|range| {
                let (low, high) = range.split_once('-').expect("a range");
                (
                    low.parse().expect("a number"),
                    high.parse().expect("a number"),
                )
            })
            .collect();
        assert_eq!(set, theirs, "{pattern} under {flags}");
    }
}
