//! # Hostile patterns
//!
//! Every case must end in a typed error or a bounded success, and runs under
//! three watches: a counting allocator (peak ≤ 32 MiB above the pattern the
//! case itself built), a 64 KiB stack, so any recursion over the pattern would
//! abort, and a generous wall-clock ceiling.
//!
//! Each case compiles the pattern, asks `explain` about it, and, if it
//! compiled, runs it on a long text.

use safex_regex::{compile, compile_bytes, explain, Options, RegexError};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::{Duration, Instant};

const BOUND: isize = 32 << 20;
const CEILING: Duration = Duration::from_secs(20);

thread_local! {
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}

fn record(grow: isize, transient: isize) {
    let _ = LIVE.try_with(|live| {
        let high = live.get() + transient;
        live.set(live.get() + grow);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(high).max(live.get())));
    });
}

struct Counting;

// SAFETY: every call is passed on to `System`; only counters are added.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size() as isize, 0);
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        record(-(layout.size() as isize), 0);
        System.dealloc(pointer, layout);
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // While it moves, both blocks exist.
        record(size as isize - layout.size() as isize, size as isize);
        System.realloc(pointer, layout, size)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn options(dialect: char) -> Options<'static> {
    let mut o = match dialect {
        'e' => Options::ecmascript("u"),
        _ => Options::rust(),
    };
    o.limits.max_vm_workspace_bytes = 8 << 20;
    o.limits.max_match_steps = 5_000_000;
    o
}

/// Run one pattern and say how it ended.
fn attack(pattern: &[u8], dialect: char) -> String {
    let o = options(dialect);
    let outcome = match compile_bytes(pattern, &o) {
        Err(rejection) => format!(
            "refused {} ({} diagnostics)",
            rejection.diagnostics[0].code.as_str(),
            rejection.diagnostics.len()
        ),
        Ok(re) => {
            let text = "ab0 _".repeat(4_000);
            match re.find(&text) {
                Ok(found) => format!("ran, found {}", found.is_some()),
                Err(RegexError::Match(e)) => format!("stopped: {e}"),
                Err(e) => panic!("{e}"),
            }
        }
    };
    if let Ok(text) = std::str::from_utf8(pattern) {
        let report = explain(text, &o);
        assert!(report.findings.len() <= 64);
    }
    outcome
}

fn watched(name: &str, pattern: Vec<u8>, dialect: char) -> String {
    let name = name.to_owned();
    let case = name.clone();
    let worker = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(move || {
            let before = LIVE.with(Cell::get);
            PEAK.with(|peak| peak.set(before));
            let started = Instant::now();
            let outcome = attack(&pattern, dialect);
            let peak = PEAK.with(Cell::get) - before;
            let taken = started.elapsed();
            println!(
                "HOSTILE | {case} | {outcome} | {} KiB | {taken:?}",
                peak >> 10
            );
            assert!(peak <= BOUND, "{case}: {peak} bytes");
            assert!(taken < CEILING, "{case}: {taken:?}");
            outcome
        })
        .expect("thread");
    worker.join().unwrap_or_else(|_| panic!("{name} failed"))
}

#[test]
fn hostile_patterns_end_in_a_typed_error_or_a_bounded_result() {
    let s = |text: &str| text.as_bytes().to_vec();
    let r = |unit: &str, n: usize| unit.repeat(n).into_bytes();
    let wrap = |open: &str, body: &str, close: &str, n: usize| {
        format!("{}{body}{}", open.repeat(n), close.repeat(n)).into_bytes()
    };
    // 65,536 bytes of distinct characters in one class.
    let distinct: String = ('\u{4E00}'..).take(21_000).collect();
    let apart: String = ('\u{4E00}'..).step_by(2).take(4_000).collect();
    let keywords: Vec<String> = (0..9_000).map(|i| format!("k{i}")).collect();
    let cases: Vec<(&str, Vec<u8>, char)> = vec![
        ("a million groups", r("(", 1_000_000), 'r'),
        ("64k open groups", r("(", 65_536), 'r'),
        ("64k closed parens", r(")", 65_536), 'r'),
        ("nesting at the limit", wrap("(?:a", "b", ")*", 64), 'r'),
        ("nesting one past it", wrap("(?:", "b", ")", 65), 'r'),
        ("captures at the limit", wrap("(", "a", ")", 64), 'e'),
        ("nested counts in captures", s("(a{1000}){1000}"), 'r'),
        ("nested counts", s("(?:a{1000}){1000}"), 'r'),
        ("triple counts", s("(?:(?:a{1000}){1000}){1000}"), 'e'),
        ("huge count", s("a{1000000000000000000000}"), 'r'),
        ("count of a big class", s(r"\w{10000}"), 'r'),
        (
            "64k class of one letter",
            [&b"["[..], &r("a", 65_000), b"]"].concat(),
            'r',
        ),
        (
            "64k class of distinct",
            format!("[{distinct}]").into_bytes(),
            'r',
        ),
        (
            "4k apart characters",
            format!("[{apart}]").into_bytes(),
            'r',
        ),
        (
            "64k class of ranges",
            [&b"["[..], &r("a-z", 21_000), b"]"].concat(),
            'e',
        ),
        (
            "64k class of shorthands",
            [&b"["[..], &r(r"\w\d\s", 10_000), b"]"].concat(),
            'r',
        ),
        (
            "class of all tables",
            s(r"[\w\W\d\D\s\S\p{L}\P{L}\p{Lu}\P{Lu}\p{Ll}\P{Ll}]"),
            'r',
        ),
        ("10k shorthand atoms", r(r"\w", 10_000), 'r'),
        ("10k negated atoms", r(r"[^a]", 10_000), 'e'),
        ("10k word boundaries", r(r"\b", 10_000), 'r'),
        (
            "10k line anchors",
            [&b"(?m)"[..], &r("^$", 10_000)].concat(),
            'r',
        ),
        ("9k keywords", keywords.join("|").into_bytes(), 'r'),
        (
            "10k alternation",
            vec!["ab"; 10_000].join("|").into_bytes(),
            'r',
        ),
        ("64k empty branches", r("|", 65_536), 'r'),
        ("16k optional letters", r("a?", 16_000), 'r'),
        ("32k literal", r("ab", 32_000), 'r'),
        ("64k backslashes", r("\\", 65_536), 'r'),
        ("64k open classes", r("[", 65_536), 'r'),
        ("64k nested class opens", r("[a", 32_000), 'e'),
        (
            "long hex escape",
            [&b"\\x{"[..], &r("F", 65_000), b"}"].concat(),
            'r',
        ),
        (
            "long count",
            [&b"a{"[..], &r("9", 65_000), b"}"].concat(),
            'r',
        ),
        (
            "unclosed property",
            [&b"\\p{"[..], &r("L", 65_000)].concat(),
            'r',
        ),
        (
            "unclosed group name",
            [&b"(?<"[..], &r("n", 65_000)].concat(),
            'e',
        ),
        (
            "endless flags",
            [&b"(?"[..], &r("i", 65_000), b")"].concat(),
            'r',
        ),
        ("32k backreferences", r("\\1", 32_000), 'e'),
        ("32k quantifiers", r("*", 65_536), 'r'),
        ("NUL everywhere", r("\0", 30_000), 'e'),
        ("NUL class", s("[\0-\0]+\0"), 'r'),
        ("invalid byte first", vec![0xFF; 1_000], 'r'),
        ("truncated scalar", b"a\xF0\x9F".to_vec(), 'r'),
        ("encoded surrogate", b"\xED\xA0\x80".to_vec(), 'e'),
        ("overlong NUL", vec![0xC0, 0x80], 'r'),
        ("100 MB of source", vec![b'a'; 100 << 20], 'r'),
        ("exponential shape", s(r"^(\w+\s?)*$"), 'r'),
        ("many stars in a row", r("a*", 200), 'r'),
        ("many dots in a row", r(".*", 5_000), 'r'),
        (
            "wide loop",
            [&b"(?:"[..], &r("a|", 200), b"a)*"].concat(),
            'r',
        ),
        (
            "loop of classes",
            [&b"(?:"[..], &r(r"\w?", 250), b")*x"].concat(),
            'r',
        ),
        ("dense loops", r(r"(?:\w|\d)*", 120), 'r'),
        (
            "case folded run",
            [&b"(?i)"[..], &r("ks", 30_000)].concat(),
            'r',
        ),
    ];
    let count = cases.len();
    let mut ran = 0;
    for (name, pattern, dialect) in cases {
        let outcome = watched(name, pattern, dialect);
        ran += usize::from(outcome.starts_with("ran"));
    }
    println!("HOSTILE | {count} cases, {ran} compiled and ran");
}

/// The same attack must not depend on where the input is: a compiled
/// pattern given a huge text is stopped by a budget, not by memory.
#[test]
fn a_long_input_is_refused_before_it_is_read() {
    let re = compile("a+b", &Options::rust()).unwrap();
    let text = "a".repeat(2 << 20);
    assert!(matches!(re.find(&text), Err(RegexError::Match(_))));
}
