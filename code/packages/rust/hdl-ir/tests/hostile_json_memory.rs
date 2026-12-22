//! Peak heap of `Hir::from_json` on the most memory-hungry documents the
//! limits admit, measured with a counting global allocator. This binary holds
//! ONE test so that nothing else allocates while it measures.
//!
//! The reader builds a value tree and then the HIR, and both are alive at
//! once. A node costs far more memory than its text, so the byte limit alone
//! does not bound it; `MAX_JSON_CONTAINERS` and `MAX_JSON_COMMAS` do.
//!
//! Refused documents are measured too. The comma limit bounds how many
//! elements a list claims, not that number times the size of the Rust type it
//! is read into, so the reader must not allocate for elements it has not yet
//! read successfully. (It once did: a map of a million zeros under `modules`
//! was refused only after about 564 MB had been reserved.)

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

/// The same bound the HNL reader is held to, for accepted and refused alike.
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
        measure(name, &text, true);
    }

    // Just past a growth step, so that the list or table being grown is held
    // twice over, with the rest of the comma budget spent on ignored values
    // (2^k+1 of them, so that their `Vec` is twice the size needed too).
    let ignored = |text: String| {
        let values = repeat("0", (1 << 19) + 1);
        text.replacen('{', &format!(r#"{{"x":[{values}],"#), 1)
    };
    let modules = |n: usize| {
        let body: Vec<String> = (0..n)
            .map(|i| format!(r#""{i:x}":{{"name":""}}"#))
            .collect();
        format!(r#"{{"top":"","modules":{{{}}}}}"#, body.join(","))
    };
    let grown: Vec<(&str, String)> = vec![
        (
            "statements past a growth step",
            ignored(stmts(r#"{"kind":"null"}"#, (1 << 17) + 1)),
        ),
        // A hash table grows when it is seven eighths full.
        (
            "modules past a growth step",
            ignored(modules((7 << 14) + 1)),
        ),
    ];
    for (name, text) in grown {
        measure(name, &text, true);
    }

    // Documents that pass the pre-scan and are refused by the typed reader.
    let zeros = repeat("0", MAX_JSON_COMMAS - 20);
    let zero_members = repeat(r#""":0"#, MAX_JSON_COMMAS - 20);
    let refused: Vec<(&str, String)> = vec![
        (
            "map of junk: modules",
            format!(r#"{{"top":"m","modules":{{{zero_members}}}}}"#),
        ),
        (
            "map of junk: libraries",
            format!(r#"{{"top":"m","libraries":{{{zero_members}}}}}"#),
        ),
        (
            "map of junk: connections",
            format!(
                r#"{{"top":"m","modules":{{"m":{{"name":"m","instances":[{{"name":"i","module":"m","connections":{{{zero_members}}}}}]}}}}}}"#
            ),
        ),
        ("list of junk: statements", stmts("0", MAX_JSON_COMMAS - 20)),
        (
            "list of junk: processes",
            format!(r#"{{"top":"m","modules":{{"m":{{"name":"m","processes":[{zeros}]}}}}}}"#),
        ),
        // Every level announces a long list and fails only at the bottom.
        ("long lists nested in each other", {
            let open = r#"{"kind":"forever","body":["#.repeat(60);
            let close = format!(",{}]}}", repeat("0", 16_000)).repeat(60);
            stmts(&format!(r#"{open}0{close}"#), 1)
        }),
        // As much as possible is built before the failure.
        (
            "junk after the most statements",
            stmts(r#"{"kind":"null"}"#, n).replace(r#"}],"is_initial""#, r#"},0],"is_initial""#),
        ),
        ("duplicate key after the most modules", {
            let body: Vec<String> = (0..n)
                .map(|i| format!(r#""{i:x}":{{"name":""}}"#))
                .collect();
            format!(
                r#"{{"top":"","modules":{{{},"0":{{"name":""}}}}}}"#,
                body.join(",")
            )
        }),
    ];
    for (name, text) in refused {
        measure(name, &text, false);
    }
}

fn measure(name: &str, text: &str, accepted: bool) {
    assert!(text.len() <= MAX_JSON_BYTES, "{name}: {}", text.len());
    let base = CUR.load(Relaxed);
    PEAK.store(base, Relaxed);
    let result = Hir::from_json(text);
    let peak = PEAK.load(Relaxed) - base;
    eprintln!(
        "{name}: {} bytes, peak heap {} MB, accepted {}",
        text.len(),
        peak / 1_000_000,
        result.is_ok()
    );
    match result {
        Ok(_) => assert!(accepted, "{name}: accepted"),
        Err(e) => {
            let e = e.to_string();
            assert!(!accepted, "{name}: {e}");
            // Refused by the typed reader, not stopped by a limit up front.
            assert!(
                !e.contains("commas") && !e.contains("arrays and objects"),
                "{name}: {e}"
            );
        }
    }
    assert!(peak < BOUND, "{name}: {peak}");
}
