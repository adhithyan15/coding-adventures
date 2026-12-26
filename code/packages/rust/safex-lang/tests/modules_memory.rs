//! MH3 resources: snippets and modules cannot turn a small source into large
//! memory or long work (CWE-400, CWE-770, CWE-409).
//!
//! A counting allocator measures the peak of each case. The file holds **one**
//! `#[test]`: a second would run beside it and be counted here.

#[path = "support/work.rs"]
mod work;

use safex_lang::{compile_with, explain_with, MemoryLoader, Modules, Options, Parameters};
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

/// The same bound as `tests/memory.rs`.
const BOUND: usize = 32 << 20;
/// What a refusal by size may use: nothing near the gigabytes it refused.
const REFUSAL: usize = 8 << 20;

/// The most bytes one case may ask for, compiled and explained. The most any
/// takes is about 550 MB. Long work that allocates is caught here, however
/// fast the machine is; a clock would fail on a loaded one.
const WORK: usize = 1 << 30;

fn peak(work: impl FnOnce()) -> usize {
    let base = LIVE.load(SeqCst);
    PEAK.store(base, SeqCst);
    work();
    PEAK.load(SeqCst).saturating_sub(base)
}

const P: &str = "pattern p:\n    whole text\n    ";

fn doubling(levels: usize, leaf: &str) -> String {
    let mut out = String::new();
    for i in 0..levels {
        out.push_str(&format!("snippet s{i}:\n    s{n}, s{n}\n", n = i + 1));
    }
    format!("{out}snippet s{levels}:\n    {leaf}\n")
}

struct Case {
    what: &'static str,
    source: String,
    modules: MemoryLoader,
    /// Refused for its size, so it must cost almost nothing.
    oversize: bool,
}

fn case(what: &'static str, source: String) -> Case {
    Case {
        what,
        source,
        modules: MemoryLoader::new(),
        oversize: false,
    }
}

fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    let mut add = |c: Case| out.push(c);
    add(Case {
        oversize: true,
        ..case("body doubling", format!("{}{P}s0\n", doubling(30, "\"a\"")))
    });
    let mut arguments = String::new();
    for i in 0..30 {
        arguments.push_str(&format!("snippet s{i} (x):\n    s{} ((x, x))\n", i + 1));
    }
    add(Case {
        oversize: true,
        ..case(
            "argument doubling",
            format!("{arguments}snippet s30 (x):\n    x\n{P}s0 (\"a\")\n"),
        )
    });
    add(Case {
        oversize: true,
        ..case(
            "long literal doubled",
            format!(
                "{}{P}s0\n",
                doubling(12, &format!("\"{}\"", "a".repeat(30_000)))
            ),
        )
    });
    add(Case {
        oversize: true,
        ..case(
            "long capture name doubled",
            format!(
                "{}{P}capture d: s0\n",
                doubling(12, &format!("capture {}: digit", "n".repeat(30_000)))
            ),
        )
    });
    // Just inside the size budget: it is built, and the VM's budgets refuse.
    // LOW-3: every linked name was listed.
    let n = "n".repeat(200);
    let mut names = format!("snippet c0:\n    capture {n}: \"a\"\n");
    for i in 1..6 {
        names.push_str(&format!("snippet c{i}:\n    capture {n}: c{}\n", i - 1));
    }
    names.push_str("snippet dd:\n");
    for i in 0..20 {
        names.push_str(&format!("    capture g{i}: c5\n"));
    }
    for p in 0..64 {
        names.push_str(&format!("pattern p{p}:\n    whole text\n"));
        for i in 0..3 {
            names.push_str(&format!("    capture h{i}: dd\n"));
        }
    }
    add(case("long qualified names, 64 patterns", names));
    add(case(
        "expansion near the budget",
        format!("{}{P}s0\n", doubling(12, "\"a\"")),
    ));
    add(case(
        "wide set instantiated",
        format!(
            "{}{P}s0\n",
            doubling(11, &vec!["letter"; 2000].join(" or "))
        ),
    ));
    add(case(
        "long argument instantiated",
        format!(
            "{}snippet w (x):\n    s0, x\n{P}w (one of {})\n",
            doubling(6, "\"a\""),
            vec!["\"bc\""; 3000].join(", ")
        ),
    ));
    let mut snippet_name = String::from("m");
    snippet_name.push_str(&"m".repeat(20_000));
    add(case(
        "long snippet name instantiated",
        format!(
            "snippet {snippet_name}:\n    \"a\"\nsnippet w:\n    {snippet_name}, {snippet_name}\n{}{P}s0\n",
            doubling(9, "w")
        ),
    ));
    // Sixty-four modules, each importing the next two.
    let mut many = MemoryLoader::new();
    for i in 0..64 {
        let mut source = String::new();
        for (j, alias) in [(i + 1, "one"), (i + 2, "two")] {
            if j < 64 && i % 4 == 0 {
                source.push_str(&format!("use \"m{j}\" as {alias}_m\n"));
            }
        }
        source.push_str(&format!("snippet s{i}:\n    \"a\"\n"));
        source.push_str(&"# pad\n".repeat(500));
        many.insert(&format!("m{i}"), source.into_bytes())
            .expect("name");
    }
    let imports: String = (0..64)
        .map(|i| format!("use s{i} from \"m{i}\"\n"))
        .collect();
    add(Case {
        modules: many,
        ..case("sixty-four modules", format!("{imports}{P}s0, s63\n"))
    });
    add(Case {
        oversize: true,
        ..case(
            "many patterns over one big snippet",
            // `explain` links each analysed pattern, one at a time.
            format!(
                "{}{}",
                doubling(30, "\"a\""),
                (0..300)
                    .map(|i| format!("pattern p{i}:\n    whole text\n    s0\n"))
                    .collect::<String>()
            ),
        )
    });
    add(case(
        "many patterns over one built snippet",
        format!(
            "{}{}",
            doubling(10, "\"a\""),
            (0..300)
                .map(|i| format!("pattern p{i}:\n    whole text\n    s0\n"))
                .collect::<String>()
        ),
    ));
    out
}

#[test]
fn linking_stays_bounded() {
    work::watched(|| {
        let mut worst = Vec::new();
        for c in cases() {
            let modules = Modules::from_loader(&c.modules);
            let options = Options::default();
            let name = c.source.contains("pattern p0:").then_some("p0");
            let before = ASKED.load(SeqCst);
            let mut accepted = false;
            let compiled = work::counted_modules(c.what, &c.source, &modules, |modules| {
                peak(|| {
                    accepted = compile_with(&c.source, name, &Parameters::new(), &options, modules)
                        .is_ok();
                })
            });
            let explained = work::counted_modules(c.what, &c.source, &modules, |modules| {
                peak(|| {
                    let _ = explain_with(&c.source, &Parameters::new(), &options, modules);
                })
            });
            let asked = ASKED.load(SeqCst) - before;
            println!(
            "{}: {} B, compile peak {:.1} MB ({}), explain peak {:.1} MB, {asked} bytes allocated",
            c.what,
            c.source.len(),
            compiled as f64 / 1e6,
            if accepted { "accepted" } else { "refused" },
            explained as f64 / 1e6
        );
            let bound = if c.oversize { REFUSAL } else { BOUND };
            if compiled.max(explained) > bound {
                worst.push(format!("{}: {} bytes", c.what, compiled.max(explained)));
            }
            if asked > WORK {
                worst.push(format!("{}: {asked} bytes allocated in all", c.what));
            }
            assert!(!(c.oversize && accepted), "{}", c.what);
        }
        assert!(worst.is_empty(), "over the bound: {worst:?}");
    });
}
