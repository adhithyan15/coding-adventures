//! Work must grow with the input, not with its square (CWE-400, CWE-1050).
//!
//! A stopwatch cannot show this reliably: on a shared machine one scheduler
//! slice moves a millisecond sample a long way (issue #22493). So these tests
//! count work instead. Lex an input of size N and one of size 4N:
//!
//! | cost      | count(4N) / count(N) |
//! |-----------|----------------------|
//! | linear    | about 4              |
//! | quadratic | about 16             |
//! | not wired | 0, or about 1        |
//!
//! Both bounds are checked, so a meter that nobody calls fails too. The same
//! input always gives the same counts. Seconds are printed, never compared.
//!
//! Two independent counts are taken:
//!
//! - the tokenizer's own, through its injected [`WorkMeter`]: input bytes
//!   scanned, buffer bytes appended and attribute names compared;
//! - the bytes this thread asked the allocator for, which also sees a copy
//!   that no metering point reports, such as cloning a buffer per character.
//!
//! **What neither sees:** a loop that reads without allocating and reports
//! nothing, such as a new linear search over the attributes written beside the
//! metered duplicate check.
//!
//! The negative controls at the end plant quadratic work and require the same
//! assertion to reject it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use coding_adventures_html_lexer::create_html_lexer;
use state_machine_tokenizer::{Work, WorkMeter};

/// Counts the bytes each thread requests. A test binary has one allocator, so
/// this cannot be passed in; counting per thread keeps the tests independent.
struct CountingAllocator;

thread_local! {
    static REQUESTED: Cell<u64> = const { Cell::new(0) };
}

fn count(bytes: usize) {
    let _ = REQUESTED.try_with(|total| total.set(total.get().wrapping_add(bytes as u64)));
}

// SAFETY: every call is forwarded unchanged to `System`; the only addition is
// a thread-local counter that does not allocate.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        System.dealloc(pointer, layout)
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count(new_size);
        System.realloc(pointer, layout, new_size)
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const MIN_RATIO: f64 = 3.5;
const MAX_RATIO: f64 = 4.5;
/// A slowness bound, far above what any machine needs. It is checked only
/// after `finish()` returns, so it cannot interrupt a real hang: a lexer that
/// never returns hangs the test until the test runner is stopped.
const BUDGET: Duration = Duration::from_secs(60);

const METRICS: [&str; 4] = ["scanned", "appended", "name comparisons", "allocated"];
const NAME_COMPARISONS: usize = 2;

type Counts = [u64; 4];

/// Adds the tokenizer's reports into shared totals.
#[derive(Clone, Default)]
struct Totals(Arc<Mutex<Counts>>);

impl WorkMeter for Totals {
    fn record(&mut self, work: Work, units: usize) {
        let slot = match work {
            Work::Scanned => 0,
            Work::Appended => 1,
            Work::NameComparisons => NAME_COMPARISONS,
        };
        self.0.lock().unwrap()[slot] += units as u64;
    }
}

/// Wraps the honest totals in whatever a test wants to plant.
type Plant = fn(Totals) -> Box<dyn WorkMeter>;

fn honest(totals: Totals) -> Box<dyn WorkMeter> {
    Box::new(totals)
}

/// Lex `source` with a fresh lexer, so that no buffer capacity carries over.
fn counts(source: &str, plant: Plant) -> Counts {
    let totals = Totals::default();
    let mut lexer = create_html_lexer()
        .unwrap()
        .with_work_meter(plant(totals.clone()));
    let started = Instant::now();
    let before = REQUESTED.get();
    lexer.push(source).unwrap();
    lexer.finish().unwrap();
    let allocated = REQUESTED.get().wrapping_sub(before);
    let elapsed = started.elapsed();
    assert!(elapsed < BUDGET, "{elapsed:?}");
    println!("  {} bytes in {elapsed:?}", source.len());
    let mut counts = *totals.0.lock().unwrap();
    counts[3] = allocated;
    counts
}

/// Accept counts only if each one in use grew about fourfold.
///
/// Name comparisons may be absent (most inputs have no attributes); the other
/// three counts must always be there.
fn check_linear(label: &str, small: Counts, large: Counts) -> Result<String, String> {
    let mut report = Vec::new();
    let mut failures = Vec::new();
    for (slot, metric) in METRICS.iter().enumerate() {
        let (a, b) = (small[slot], large[slot]);
        if slot == NAME_COMPARISONS && a == 0 && b == 0 {
            continue;
        }
        let ratio = b as f64 / (a.max(1)) as f64;
        let line = format!("{metric} {a} -> {b} ({ratio:.2})");
        if !(MIN_RATIO..=MAX_RATIO).contains(&ratio) {
            failures.push(line.clone());
        }
        report.push(line);
    }
    if failures.is_empty() {
        Ok(format!("{label}: {}", report.join(", ")))
    } else {
        Err(format!("{label}: not linear: {}", failures.join(", ")))
    }
}

fn measure(
    label: &str,
    n: usize,
    plant: Plant,
    build: impl Fn(usize) -> String,
) -> Result<String, String> {
    check_linear(
        label,
        counts(&build(n), plant),
        counts(&build(4 * n), plant),
    )
}

fn assert_linear(label: &str, n: usize, build: impl Fn(usize) -> String) {
    match measure(label, n, honest, build) {
        Ok(report) => println!("{report}"),
        Err(why) => panic!("{why}"),
    }
}

/// One tag with `n` different one-character attribute names.
fn many_attributes(n: usize) -> String {
    let mut source = String::from("<div");
    for name in ('\u{4e00}'..).take(n) {
        source.push(' ');
        source.push(name);
    }
    source.push('>');
    source
}

#[test]
fn cwe_400_many_small_tokens_and_errors_cost_linear_work() {
    assert_linear("tokens and errors", 1_024, |n| "<a></a>\\0&".repeat(n));
}

#[test]
fn cwe_400_many_attributes_on_one_tag_cost_linear_work() {
    assert_linear("attributes", 4_096, many_attributes);
    let (small, large) = (
        counts(&many_attributes(4_096), honest),
        counts(&many_attributes(16_384), honest),
    );
    // One lookup per distinct name, exactly.
    assert_eq!(small[NAME_COMPARISONS], 4_096);
    assert_eq!(large[NAME_COMPARISONS], 16_384);
}

#[test]
fn cwe_1050_repeated_openers_cost_linear_work() {
    for unit in ["&", "<", "</", "<!", "<!--", "&#", "&amp", "--!", "]]"] {
        assert_linear(unit, 1_024, |n| unit.repeat(n));
    }
}

// Each of these grows a single buffer.

#[test]
fn cwe_1050_long_text_names_comments_and_references_cost_linear_work() {
    assert_linear("text", 4_096, |n| "a".repeat(n));
    assert_linear("name", 4_096, |n| format!("<{}", "a".repeat(n)));
    assert_linear("comment", 4_096, |n| format!("<!--{}", "a".repeat(n)));
    assert_linear("reference", 4_096, |n| format!("&{}", "a".repeat(n)));
}

// -- negative controls -------------------------------------------------------

/// Reports what a duplicate check that scans the earlier names would.
struct ScansEarlierNames(Totals, usize);

impl WorkMeter for ScansEarlierNames {
    fn record(&mut self, work: Work, units: usize) {
        if work == Work::NameComparisons {
            self.0.record(work, self.1);
            self.1 += 1;
        }
        self.0.record(work, units);
    }
}

/// Copies everything appended so far on every append, and does not say so.
struct CopiesBuffer(Totals, String);

impl WorkMeter for CopiesBuffer {
    fn record(&mut self, work: Work, units: usize) {
        if work == Work::Appended && units > 0 {
            self.1.extend(std::iter::repeat_n('a', units));
            std::hint::black_box(self.1.clone());
        }
        self.0.record(work, units);
    }
}

/// Loses every report, as a disconnected meter would.
struct Disconnected;

impl WorkMeter for Disconnected {
    fn record(&mut self, _: Work, _: usize) {}
}

fn rejection(label: &str, plant: Plant, build: impl Fn(usize) -> String) -> String {
    let why = measure(label, 1_024, plant, build).expect_err(label);
    println!("control {why}");
    why
}

#[test]
fn the_gate_rejects_a_scan_of_all_earlier_names() {
    let plant: Plant = |totals| Box::new(ScansEarlierNames(totals, 0));
    let why = rejection("linear-scan duplicate check", plant, many_attributes);
    assert!(why.contains("name comparisons"), "{why}");
}

#[test]
fn the_gate_rejects_an_unreported_buffer_copy_per_append() {
    let plant: Plant = |totals| Box::new(CopiesBuffer(totals, String::new()));
    let why = rejection("copy per character", plant, |n| "a".repeat(n));
    assert!(why.contains("allocated"), "{why}");
}

#[test]
fn the_gate_rejects_a_disconnected_meter() {
    let plant: Plant = |_| Box::new(Disconnected);
    let why = rejection("disconnected", plant, |n| "a".repeat(n));
    assert!(why.contains("scanned 0 -> 0"), "{why}");
}
