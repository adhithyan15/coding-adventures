//! Peak heap of `Hir::from_json` on the most memory-hungry documents the
//! limits admit, measured with a counting global allocator. This binary holds
//! ONE test so that nothing else allocates while it measures.
//!
//! The reader builds a value tree and then the HIR, and both are alive at
//! once. A node costs far more memory than its text, so the byte limit alone
//! does not bound it; `MAX_JSON_CONTAINERS` and `MAX_JSON_COMMAS` do.

use hdl_ir::{Hir, MAX_JSON_BYTES, MAX_JSON_COMMAS, MAX_JSON_CONTAINERS};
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

/// The same bound the HNL reader is held to. The worst shape here needs ~142 MB.
const BOUND: usize = 256 * 1_000_000;

#[test]
fn hostile_json_documents_stay_within_the_stated_memory_bound() {
    let repeat = |unit: &str, n: usize| vec![unit; n].join(",");
    let stmts = |unit: &str, n: usize| {
        format!(
            r#"{{"top":"m","modules":{{"m":{{"name":"m","processes":[{{"body":[{}],"is_initial":true}}]}}}}}}"#,
            repeat(unit, n)
        )
    };
    let n = MAX_JSON_CONTAINERS - 8;
    let shapes: Vec<(&str, String)> = vec![
        // The largest Rust node per container.
        ("null statements", stmts(r#"{"kind":"null"}"#, n)),
        ("modules", {
            let body: Vec<String> = (0..n)
                .map(|i| format!(r#""{i:x}":{{"name":""}}"#))
                .collect();
            format!(r#"{{"top":"","modules":{{{}}}}}"#, body.join(","))
        }),
        // Containers first, then fill the comma budget with ignored values,
        // one array of 2^k+1 elements so its `Vec` is twice the size needed.
        ("containers and values together", {
            let values = (1usize << 19) + 1;
            let units = MAX_JSON_COMMAS - values - 10;
            stmts(r#"{"kind":"null"}"#, units.min(n - 2)).replacen(
                '{',
                &format!(r#"{{"x":[{}],"#, repeat("0", values)),
                1,
            )
        }),
        // Values in an array the HIR keeps.
        ("bits", {
            format!(
                r#"{{"top":"","modules":{{"m":{{"name":"","parameters":[{{"name":"","type":{{"kind":"bit"}},"default":{{"kind":"lit","type":{{"kind":"bit"}},"value":[{}]}}}}]}}}}}}"#,
                repeat("1", MAX_JSON_COMMAS - 10)
            )
        }),
        // The most members an object can have within the comma budget.
        ("empty-key members", {
            format!(
                r#"{{"top":"","x":{{{}}}}}"#,
                repeat(r#""":0"#, MAX_JSON_COMMAS - 1)
            )
        }),
        // A long string, escaped so it cannot be borrowed.
        ("one huge string", {
            format!(r#"{{"top":"{}"}}"#, "a".repeat(MAX_JSON_BYTES - 16))
        }),
    ];
    for (name, text) in shapes {
        assert!(text.len() <= MAX_JSON_BYTES, "{name}: {}", text.len());
        let base = CUR.load(Relaxed);
        PEAK.store(base, Relaxed);
        let result = Hir::from_json(&text);
        let peak = PEAK.load(Relaxed) - base;
        eprintln!(
            "{name}: {} bytes, peak heap {} MB",
            text.len(),
            peak / 1_000_000
        );
        assert!(result.is_ok(), "{name}: {result:?}");
        assert!(peak < BOUND, "{name}: {peak}");
    }
}
