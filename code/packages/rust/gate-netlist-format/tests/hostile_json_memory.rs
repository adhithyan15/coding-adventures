//! Peak memory of `Netlist::from_json` on hostile 4 MiB documents, measured
//! with a counting global allocator and (on Linux) peak RSS. This binary holds
//! ONE test so that nothing else allocates, or leaves freed-but-resident
//! memory behind, and both numbers are the reader's own.
//!
//! The reader builds a value tree before the strict reader runs. Each
//! non-empty container is a heap allocation (128 B for an array, 224 B for an
//! object) however few input bytes it takes, so a 4 MiB document of
//! `[[[...0...]]]` members once peaked at ~281 MB RSS (the old serde reader:
//! 7 MB). The pre-scan now refuses a document with more than
//! `MAX_JSON_CONTAINERS` arrays and objects before any tree is built.

use gate_netlist_format::{
    Instance, Module, NetSlice, Netlist, MAX_JSON_BYTES, MAX_JSON_CONTAINERS,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Counting;
static CUR: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = System.alloc(l);
        if !p.is_null() {
            let now = CUR.fetch_add(l.size(), Relaxed) + l.size();
            PEAK.fetch_max(now, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l);
        CUR.fetch_sub(l.size(), Relaxed);
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        let q = System.realloc(p, l, new);
        if !q.is_null() {
            if new >= l.size() {
                let now = CUR.fetch_add(new - l.size(), Relaxed) + (new - l.size());
                PEAK.fetch_max(now, Relaxed);
            } else {
                CUR.fetch_sub(l.size() - new, Relaxed);
            }
        }
        q
    }
}
#[global_allocator]
static A: Counting = Counting;

fn peak_of<T>(f: impl FnOnce() -> T) -> (usize, T) {
    let base = CUR.load(Relaxed);
    PEAK.store(base, Relaxed);
    let r = f();
    (PEAK.load(Relaxed).saturating_sub(base), r)
}

/// The spec's bound for any operation at the default limits.
const BOUND: usize = 256 * 1_000_000;

#[test]
fn hostile_json_documents_stay_within_the_stated_memory_bound() {
    // Each shape is padded to just under MAX_JSON_BYTES.
    {
        let nest = |n: usize| format!("{}0{}", "[".repeat(n), "]".repeat(n));
        let fill = |head: &str, unit: &str, sep: &str, tail: &str| {
            let room = MAX_JSON_BYTES - 16 - head.len() - tail.len();
            let n = room / (unit.len() + sep.len());
            let body = vec![unit; n].join(sep);
            format!("{head}{body}{tail}")
        };
        let shapes: Vec<(&str, String, bool)> = vec![
            (
                "flat ints",
                fill(r#"{"top":"t","modules":{},"x":["#, "0", ",", "]}"),
                true,
            ),
            (
                "nested arrays depth 12 as members",
                fill(
                    r#"{"top":"t","modules":{},"#,
                    &format!(r#""x":{}"#, nest(10)),
                    ",",
                    "}",
                ),
                false,
            ),
            (
                "empty arrays",
                fill(r#"{"top":"t","modules":{},"x":["#, "[]", ",", "]}"),
                false,
            ),
            (
                "empty objects",
                fill(r#"{"top":"t","modules":{},"x":["#, "{}", ",", "]}"),
                false,
            ),
            (
                "one-member objects",
                fill(r#"{"top":"t","modules":{},"x":["#, r#"{"a":0}"#, ",", "]}"),
                false,
            ),
            (
                "empty strings",
                fill(r#"{"top":"t","modules":{},"x":["#, r#""""#, ",", "]}"),
                true,
            ),
            (
                "empty-key members",
                fill(r#"{"top":"t","modules":{},"x":{"#, r#""":0"#, ",", "}}"),
                true,
            ),
            // Exactly at the container cap (the top-level object, `x` and
            // `modules` are 3 of them): the worst tree the pre-scan lets
            // through. An object costs more than an array, so test both.
            (
                "at the cap: one-member objects",
                format!(
                    r#"{{"top":"t","modules":{{}},"x":[{}]}}"#,
                    vec![r#"{"a":0}"#; MAX_JSON_CONTAINERS - 3].join(",")
                ),
                true,
            ),
            (
                "at the cap: one-element arrays",
                format!(
                    r#"{{"top":"t","modules":{{}},"x":[{}]}}"#,
                    vec!["[0]"; MAX_JSON_CONTAINERS - 3].join(",")
                ),
                true,
            ),
            (
                "junk under modules",
                fill(
                    r#"{"top":"t","modules":{"a":{"junk":["#,
                    &nest(7),
                    ",",
                    "]}}}",
                ),
                false,
            ),
        ];
        for (n, (name, text, accepted)) in shapes.into_iter().enumerate() {
            assert!(text.len() <= MAX_JSON_BYTES, "{name}");
            let (peak, rss, r) = peak_with_rss(|| Netlist::from_json(&text));
            eprintln!(
                "json shape {name:?}: {} bytes, heap {} MB, rss {} MB, accepted {}",
                text.len(),
                peak / 1_000_000,
                rss / 1_000_000,
                r.is_ok()
            );
            assert_eq!(r.is_ok(), accepted, "{name}: {r:?}");
            // Counted heap is exact and independent of what ran before. Peak
            // RSS is only meaningful for the FIRST measurement in a process
            // (freed tree memory stays resident, so later baselines are
            // inflated), hence it is asserted for shape 0 alone.
            assert!(peak < BOUND, "{name}: {peak}");
            if n == 0 {
                assert!(rss < BOUND, "{name}: rss {rss}");
            }
            // a tighter bound for the shapes in this table: the densest of
            // them sits exactly at the container cap (499,997 one-member
            // objects: 132 MB for 4.0 MB of text). It is NOT the worst the
            // cap admits: arrays sized 2^k+1, so that every `Vec` is about
            // twice over-allocated, reach about 166 MB, still under `BOUND`.
            // A refused document is never built at all
            assert!(peak < 140_000_000, "{name}: {peak}");
            if !accepted {
                assert!(peak < 3 * text.len(), "{name}: refused but built a tree");
            }
        }

        // The densest real document: `to_json` output for many 3-pin
        // instances, grown to just under the byte limit. It must be accepted.
        let mut m = Module::new("t");
        let mut nl = Netlist::new("t");
        let mut i = 0usize;
        loop {
            m.instances.push(
                Instance::new(format!("i{i:x}"), "AND2")
                    .connect("A", NetSlice::single("a", 0))
                    .connect("B", NetSlice::single("a", 0))
                    .connect("Y", NetSlice::single("a", 0)),
            );
            i += 1;
            if i.is_multiple_of(1_000) {
                nl.modules.insert("t".into(), m.clone());
                if nl.to_json().unwrap().len() > MAX_JSON_BYTES - 6_000 {
                    break;
                }
            }
        }
        m.instances.truncate(i - 1_000);
        nl.modules.insert("t".into(), m);
        let text = nl.to_json().unwrap();
        assert!(text.len() <= MAX_JSON_BYTES);
        let containers = text.bytes().filter(|b| matches!(b, b'{' | b'[')).count();
        let (peak, _rss, r) = peak_with_rss(|| Netlist::from_json(&text));
        eprintln!(
            "densest real document: {} bytes, {containers} containers, heap {} MB",
            text.len(),
            peak / 1_000_000,
        );
        assert!(r.is_ok(), "{r:?}");
        assert!(
            text.len() > 3_900_000,
            "the document must be near the limit"
        );
        assert!(containers < MAX_JSON_CONTAINERS);
        assert!(peak < BOUND && peak < 20 * text.len());
    }
}

/// Like `peak_of`, plus the peak resident set in bytes (Linux VmHWM after a
/// reset; 0 where /proc is unavailable, which then skips the RSS assertion).
fn peak_with_rss<T>(f: impl FnOnce() -> T) -> (usize, usize, T) {
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let (peak, r) = peak_of(f);
    let kb: usize = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        })
        .unwrap_or(0);
    (peak, kb * 1024, r)
}
