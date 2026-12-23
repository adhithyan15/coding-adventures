//! H3 of the security review: small source must not expand into large memory
//! or long work (CWE-409, CWE-770).
//!
//! A counting allocator measures the peak while each shape compiles. The file
//! holds **one** `#[test]`: a second would run beside it and its allocations
//! and frees would be counted, or subtracted, here.

#[path = "support/work.rs"]
mod work;

use safex_lang::{compile, explain, Options, Parameters};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// Every byte ever asked for, freed or not: the measure of long work.
static ASKED: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is passed to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), SeqCst) + layout.size();
        PEAK.fetch_max(live, SeqCst);
        ASKED.fetch_add(layout.size(), SeqCst);
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), SeqCst);
        System.dealloc(pointer, layout);
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The stated bound on peak memory for one call with default limits. The
/// largest shape takes 27 MB; with the lowering's charges switched off the
/// copied literals take 63 MB, so the bound sits between them.
const BOUND: usize = 32 << 20;

/// The most bytes one shape may ask for, compiled and explained. The most
/// any takes is about 380 MB. Long work that allocates is caught here, however
/// fast the machine is; a clock would fail on a loaded one.
const WORK: usize = 768 << 20;

fn peak(work: impl FnOnce()) -> usize {
    let base = LIVE.load(SeqCst);
    PEAK.store(base, SeqCst);
    work();
    PEAK.load(SeqCst).saturating_sub(base)
}

#[test]
fn h3_expansion_stays_bounded() {
    work::watched(|| {
        let head = "pattern p:\n    whole text\n    ";
        let join = |n: usize, p: &str, s: &str| vec![p; n].join(s);
        let wrap = |d: usize| "optionally wrapped in \"a\" and \"b\": ".repeat(d);
        let separate = |d: usize, x: String| {
            format!(
                "{}{x}{}",
                "(".repeat(d),
                ", repeated, separated by \",\")".repeat(d)
            )
        };
        let letters = |n: usize| join(n, "letter", " or ");
        let distinct = (0..3000)
            .map(|i| format!("\"\\u{{{:x}}}\"", 0x4e00 + 2 * i))
            .collect::<Vec<_>>()
            .join(" or ");
        let shapes = [
            (
                "wrapped sets",
                format!("{head}{}({})\n", wrap(6), letters(1000)),
            ),
            // Separated repetition copies its item without counting a choice, so
            // only the charge on set ranges stops these three thousand of them.
            (
                "copied wide set",
                format!("{head}{}\n", separate(12, distinct.clone())),
            ),
            // Each copy costs much arithmetic and stores almost nothing, so only
            // the charge on set work stops it.
            (
                "costly set copied",
                format!(
                    "{head}{}\n",
                    separate(
                        12,
                        format!(
                            "\"a\"{} except letter or \"a\"",
                            " except letter or letter".repeat(1_000)
                        )
                    )
                ),
            ),
            (
                "separated sets",
                format!("{head}{}\n", separate(6, letters(1000))),
            ),
            ("one huge set", format!("{head}{}\n", letters(6000))),
            (
                "except chain",
                format!("{head}letter{}\n", " except digit or letter".repeat(1500)),
            ),
            (
                "distinct chars copied",
                format!("{head}{}({distinct})\n", wrap(8)),
            ),
            (
                "separated literal",
                format!(
                    "{head}{}\n",
                    separate(10, format!("\"{}\"", "a".repeat(60_000)))
                ),
            ),
            (
                "separated stops",
                format!(
                    "{head}{}\n",
                    separate(
                        10,
                        format!("text up to and including \"{}\"", "a".repeat(60_000))
                    )
                ),
            ),
            (
                "wrapped marks",
                format!(
                    "{head}{}digit\n",
                    "optionally wrapped in \"".to_owned()
                        + &"a".repeat(30_000)
                        + "\" and \"b\": "
                        + &wrap(7)
                ),
            ),
            (
                "separated steps",
                format!("{head}{}\n", separate(6, join(3000, "letter", ", "))),
            ),
            (
                "many errors",
                format!("{head}one of {}\n", join(6000, "\"ab\"", ", ")),
            ),
            (
                "many comparisons",
                format!(
                    "{head}{}\n",
                    (0..200)
                        .map(|i| format!("capture q{i}: \"a\", the same text as q{i}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ),
            (
                "many letter steps",
                format!("{head}{}\n", join(5000, "letter", ", ")),
            ),
            (
                "nested counts",
                format!(
                    "{head}{}(letter){}\n",
                    "exactly 100 of (".repeat(10),
                    ")".repeat(10)
                ),
            ),
            (
                "comparison over sets",
                format!(
                    "{head}{}capture q: \"a\", the same text as q\n",
                    format!("{}({})", wrap(6), letters(1000)) + ", "
                ),
            ),
        ];
        let mut worst = Vec::new();
        for (what, source) in &shapes {
            let before = ASKED.load(SeqCst);
            let (used, steps) = safex_lang::observe::steps(|| {
                peak(|| {
                    let _ = compile(source, None, &Parameters::new(), &Options::default());
                })
            });
            work::held(what, source.len(), steps);
            let (explained, steps) = safex_lang::observe::steps(|| {
                peak(|| {
                    let _ = explain(source, &Parameters::new(), &Options::default());
                })
            });
            work::held(what, source.len(), steps);
            let asked = ASKED.load(SeqCst) - before;
            println!(
            "{what}: {} B, compile peak {:.1} MB, explain peak {:.1} MB, {asked} bytes allocated",
            source.len(),
            used as f64 / 1e6,
            explained as f64 / 1e6
        );
            if used.max(explained) > BOUND {
                worst.push(format!("{what}: {} bytes", used.max(explained)));
            }
            if asked > WORK {
                worst.push(format!("{what}: {asked} bytes allocated in all"));
            }
        }
        assert!(
            worst.is_empty(),
            "over {BOUND} bytes at once or {WORK} in all: {worst:?}"
        );
        explain_has_a_file_budget();
        a_long_first_line_is_counted_before_it_is_lexed();
    });
}

/// LOW-5: the look for a version line must not lex a whole line first.
fn a_long_first_line_is_counted_before_it_is_lexed() {
    let limits = safex_lang::SourceLimits {
        max_source_bytes: 1 << 20,
        ..Default::default()
    };
    for source in [
        ",".repeat((1 << 20) - 1),
        format!("safex 1 {}", ",".repeat((1 << 20) - 9)),
    ] {
        let used = peak(|| {
            assert!(safex_lang::parse(&source, &limits).is_err());
        });
        println!("first line of commas: peak {:.1} MB", used as f64 / 1e6);
        assert!(used < BOUND, "{used} bytes");
    }
}

/// `explain` has one budget for the whole file, however many patterns.
fn explain_has_a_file_budget() {
    let source: String = (0..400)
        .map(|i| format!("pattern p{i}:\n whole text\n capture aa: letters\n \"-\"\n digits\n"))
        .collect();
    let out = explain(&source, &Parameters::new(), &Options::default()).expect("explains");
    // Every pattern is still listed, and none past the budget reads as clean.
    assert_eq!(out.matches("\npattern ").count() + 1, 400);
    let analysed = out.matches("cost: linear").count();
    let skipped = out.matches("NOT ANALYSED").count();
    assert!(analysed <= 64, "{analysed}");
    assert_eq!(analysed + skipped, 400, "{analysed} + {skipped}");
}
