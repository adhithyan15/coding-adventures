//! # Whatever PCRE2 is slow on, `explain` must not call clean (local, ignored)
//!
//! The counterpart of `redos_node.rs` for the Rust dialect. Rust's `regex`
//! does not backtrack, so the verdict is about the pattern moved to an engine
//! that does, and PCRE2 is one. Its empty-iteration rule is not ECMAScript's:
//! an empty round **leaves** an unbounded loop, but in `{m,n}`, which PCRE2
//! writes out as copies, it **goes on** to the next copy.
//!
//! Random patterns built from those shapes (counted groups over bodies that
//! can match nothing, empty alternatives, lazy `??`) are run on long attack
//! texts by `pcre2test`, by its interpreter and, where it has one, its JIT,
//! with the match limits raised. One that is slow must not be `NoneFound`.
//!
//! ```sh
//! cargo test --release -p safex-regex --test redos_pcre2 -- --ignored --nocapture
//! ```
//!
//! Each pattern gets its own `pcre2test` process, which is how a match that
//! would never end is stopped. The test fails if `pcre2test` is missing,
//! crashes, answers anything unexpected, or does not finish a control pattern.

#![cfg(unix)]

mod support;

use safex_regex::{explain, Exposure, Options};
use std::process::Command;
use std::time::{Duration, Instant};
use support::{run_bounded, Seeded};

const CASES: u64 = 2_000;
const SEEDS: [u64; 3] = [0x05AF_ED05, 0x1CEB_00DA, 0x7A11_5EED];
/// Longer than this over all the texts is slow.
const SLOW: Duration = Duration::from_millis(250);
/// A match still running then is stopped.
const PATIENCE: Duration = Duration::from_millis(600);
/// Patterns a seed must have run to an answer, and found slow.
const COMPARED_FLOOR: usize = 1_900;
const SLOW_FLOOR: usize = 100;

/// (the repeated unit, the end). The end holds `b` and `c`, which PCRE2 looks
/// for before it tries to match.
const ATTACKS: &[(&str, &str)] = &[
    ("a", "!bc"),
    (";", "!bc"),
    (r"\x20", "!bc"),
    ("ab", "!bc"),
    (r"a\x20", "!bc"),
    ("a", ""),
    ("b", "!"),
];
/// Short texts first: an exponential pattern is caught on them.
const LENGTHS: &[usize] = &[10, 26, 2_000];

#[derive(Clone, Copy, PartialEq)]
enum Engine {
    Interpreter,
    Jit,
}

#[derive(Debug, PartialEq)]
enum Speed {
    Fast,
    Slow,
    /// PCRE2 does not compile the pattern.
    Refused,
}

/// The input for one pattern, and how many texts it holds.
fn script(pattern: &str, engine: Engine) -> (String, usize) {
    let jit = match engine {
        Engine::Interpreter => "",
        Engine::Jit => ",jit,jitverify",
    };
    let mut input = format!(
        "#subject match_limit=4294967295,depth_limit=4294967295,heap_limit=1000000\n\
         /{pattern}/utf{jit}\n"
    );
    let mut texts = 0;
    for &length in LENGTHS {
        for &(unit, end) in ATTACKS {
            let times = length / unit.replace(r"\x20", " ").len();
            let stack = if engine == Engine::Jit {
                "\\=jitstack=65536"
            } else {
                ""
            };
            input += &format!("    \\[{unit}]{{{times}}}{end}{stack}\n");
            texts += 1;
        }
    }
    (input + "\n", texts)
}

/// Run one pattern once.
fn run(pattern: &str, engine: Engine) -> Speed {
    let (input, texts) = script(pattern, engine);
    let mut command = Command::new("pcre2test");
    command.arg("-q");
    let started = Instant::now();
    let Some(output) = run_bounded(&mut command, input.into_bytes(), PATIENCE) else {
        return Speed::Slow;
    };
    let took = started.elapsed();
    assert!(
        output.status.success(),
        "pcre2test: {} on {pattern:?}",
        output.status
    );
    let output = String::from_utf8_lossy(&output.stdout);
    let (mut answered, mut gave_up) = (0, false);
    for line in output.lines() {
        if line.starts_with("Failed: error") && line.contains("at offset") {
            return Speed::Refused;
        }
        let matched = line.starts_with(" 0: ");
        let missed = line.starts_with("No match");
        // Match, depth and heap limits, and the JIT's stack.
        let limit = ["error -47:", "error -53:", "error -63:", "error -46:"]
            .iter()
            .any(|code| line.contains(code));
        assert!(
            limit || !(line.starts_with("Failed") || line.starts_with("Error")),
            "pcre2test: {line} on {pattern:?}"
        );
        if engine == Engine::Jit && (matched || missed) && line.starts_with("No match") {
            assert!(line.contains("(JIT)"), "not run by the JIT: {pattern:?}");
        }
        gave_up |= limit;
        answered += usize::from(matched || missed || limit);
    }
    assert_eq!(answered, texts, "an answer per text for {pattern:?}");
    if gave_up || took > SLOW {
        Speed::Slow
    } else {
        Speed::Fast
    }
}

/// The answers of the engines. They stop at the first that is slow. Before
/// a slow answer condemns a pattern called clean it is asked for twice: one
/// slow process start is not the pattern.
fn speeds(pattern: &str, engines: &[Engine], clean: bool) -> Vec<Speed> {
    let mut speeds = Vec::new();
    for &engine in engines {
        let mut speed = run(pattern, engine);
        if clean && speed == Speed::Slow {
            speed = run(pattern, engine);
        }
        let done = speed != Speed::Fast;
        speeds.push(speed);
        if done {
            break;
        }
    }
    speeds
}

/// The engines there are, each shown to tell slow from fast.
fn engines() -> Vec<Engine> {
    // `-C jit` prints 1 or 0.
    let mut command = Command::new("pcre2test");
    command.args(["-C", "jit"]);
    let output = run_bounded(&mut command, Vec::new(), PATIENCE).expect("pcre2test answers");
    let engines = match String::from_utf8_lossy(&output.stdout).trim() {
        "1" => vec![Engine::Interpreter, Engine::Jit],
        "0" => vec![Engine::Interpreter],
        other => panic!("pcre2test -C jit said {other:?}"),
    };
    for &engine in &engines {
        assert_eq!(run("abc", engine), Speed::Fast, "the control pattern");
        assert_eq!(run("^(a|a)*$", engine), Speed::Slow, "the slow control");
    }
    engines
}

const LEAVES: &[&str] = &[
    "a", "a", "a", "b", ";", " ", "x", ".", r"\w", r"\s", "[ab]", "[^a]",
];

/// Bodies that can match nothing, in the orders that differ.
const NULLABLE: &[&str] = &[
    "(?:|a)",
    "(?:a|)",
    "(?:a??)",
    "(?:a?)",
    "(?:;|)",
    r"(?:\s|b?|)",
    "(?:a*?)",
    "(?:a*)",
    "(?:(?:a|)(?:b|))",
    "(?:a?b??)",
    "(?:|;|a)",
    r"(?:\b|a)",
    "(?:a{0,2})",
];

const COUNTS: &[&str] = &[
    "{0,25}", "{0,30}", "{0,40}", "{1,30}", "{0,12}", "{12}", "{2,20}", "{0,6}", "{0,3}", "{3,}",
    "*", "+", "?", "{0,25}?", "*?",
];

fn atom(g: &mut Seeded, depth: u32) -> String {
    if g.chance(4) {
        return format!("{}{}", g.pick(NULLABLE), g.pick(COUNTS));
    }
    if depth >= 3 || g.0.bounded(100) < 55 {
        let leaf = g.pick(LEAVES);
        if g.chance(3) {
            let q = g.pick(&["*", "+", "?", "??", "{2}", "{0,3}", "{9}", "{1,30}", "*?"]);
            return format!("{leaf}{q}");
        }
        return leaf.to_owned();
    }
    let mut body = sequence(g, depth + 1);
    while g.0.bounded(100) < 40 {
        body.push('|');
        if g.0.bounded(100) < 60 {
            body.push_str(&sequence(g, depth + 1));
        }
    }
    if g.chance(2) {
        format!("(?:{body}){}", g.pick(COUNTS))
    } else {
        format!("(?:{body})")
    }
}

fn sequence(g: &mut Seeded, depth: u32) -> String {
    (0..=g.0.bounded(2)).map(|_| atom(g, depth)).collect()
}

fn pattern(g: &mut Seeded) -> String {
    let head = g.pick(&["^", "^", "^", "", ""]);
    let body = sequence(g, 0);
    let tail = g.pick(&["$", "$", "b", "c", ";", "a{9}b", "!", ""]);
    format!("{head}{body}{tail}")
}

#[test]
#[ignore = "needs pcre2test on the PATH; run locally"]
fn whatever_pcre2_is_slow_on_is_not_called_clean() {
    let engines = engines();
    let options = Options::rust();
    for seed in SEEDS {
        let (mut compared, mut refused, mut clean) = (0, 0, 0);
        let (mut slow, mut flagged, mut possible, mut not_analysed) = (0, 0, 0, 0);
        let mut slow_by = [0_usize; 2];
        let mut missed = Vec::new();
        for case in 0..CASES {
            let pattern = pattern(&mut Seeded::new(seed.wrapping_add(case)));
            let verdict = explain(&pattern, &options).backtracking;
            let speeds = speeds(&pattern, &engines, verdict == Exposure::NoneFound);
            if speeds.contains(&Speed::Refused) {
                refused += 1;
                continue;
            }
            compared += 1;
            clean += usize::from(verdict == Exposure::NoneFound);
            // An engine after a slow one is not asked, so these are firsts.
            for (count, speed) in slow_by.iter_mut().zip(&speeds) {
                *count += usize::from(*speed == Speed::Slow);
            }
            if !speeds.contains(&Speed::Slow) {
                continue;
            }
            slow += 1;
            match verdict {
                Exposure::NoneFound => missed.push(pattern),
                Exposure::NotAnalysed => not_analysed += 1,
                Exposure::Possible { .. } => possible += 1,
                _ => flagged += 1,
            }
        }
        println!(
            "REDOS-PCRE2 | seed {seed:#x}: {compared} patterns compared ({refused} PCRE2 refuses), \
             {slow} slow ({} by the interpreter, {} by the JIT alone): {flagged} flagged, {possible} possible, \
             {not_analysed} not analysed, {} called clean; {clean} clean overall",
            slow_by[0],
            slow_by[1],
            missed.len()
        );
        for p in missed.iter().take(20) {
            println!("MISSED | {p}");
        }
        assert!(missed.is_empty());
        assert!(compared >= COMPARED_FLOOR, "only {compared} compared");
        assert!(slow >= SLOW_FLOOR, "too few slow patterns to mean anything");
    }
}
