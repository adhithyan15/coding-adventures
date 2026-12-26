//! `alloc_array` on WASM never turns a bad element count into a small block
//! (#23007, the WASM twin of #22993).
//!
//! ## What is at stake
//!
//! An array is one block, `[i64 len][elem 0]…`, carved off a bump pointer, and
//! `array_get`/`array_set` trust `len`. The block's size is
//! `8 + count * elem_size`, in wrapping 64-bit arithmetic:
//!
//! ```text
//!   count = 2^61, elem_size = 8   →   count * 8 + 8 = 8   (mod 2^64)
//!
//!     a = alloc_array(2^61)   [len=2^61]                  8 bytes
//!     b = alloc_array(2)                 [len=2][b0][b1]
//!     a[1] = 99                                  ^^ lands on b[0]
//! ```
//!
//! There is a second wrap further down: memory is grown in 64 KiB pages, and
//! `memory.grow` takes an **i32** page count. A size of 2^48 bytes is 2^32
//! pages, which wraps to "grow by 0" and succeeds.
//!
//! | count | outcome | what the host reports |
//! |-------|---------|-----------------------|
//! | negative | `Trap.Bounds` | `trap: Trap.Bounds` |
//! | too large to allocate | heap limit (not a trap) | `ending: HeapLimitExceeded` |
//!
//! A WASM module has no stderr. It tells its host which of the two happened
//! through an import — `env.__trap(kind)` or `env.__heap_limit_exceeded()` —
//! and then executes `unreachable`. The host here records the line it would
//! print, so a test can require the report to be exactly that one line.

mod common;

use common::runtime_with_reports;
use iir_to_wasm::{lower_iir_to_wasm, IIRWasmConfig};
use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;

const HEAP: &str = "ending: HeapLimitExceeded";
const BOUNDS: &str = "trap: Trap.Bounds";

/// Every WASM element type, with the byte width the backend gives it.
const ELEMS: [(&str, i64); 4] = [("i64", 8), ("f64", 8), ("bool", 4), ("str", 4)];

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}

fn int(dest: &str, n: i64) -> IIRInstr {
    IIRInstr::new("const", Some(dest.into()), vec![Operand::Int(n)], "i64")
}

fn alloc(dest: &str, count: &str, elem: &str) -> IIRInstr {
    IIRInstr::new("alloc_array", Some(dest.into()), vec![var(count)], format!("array<{elem}>"))
}

fn ret(v: &str) -> IIRInstr {
    IIRInstr::new("ret", None, vec![var(v)], "i64")
}

fn module(body: Vec<IIRInstr>) -> IIRModule {
    let mut module = IIRModule::new("alloc_bounds", "iir");
    module.entry_point = Some("main".into());
    module.add_or_replace(IIRFunction::new("main", vec![], "i64", body));
    module
}

fn lower(body: Vec<IIRInstr>) -> wasm_types::WasmModule {
    lower_iir_to_wasm(&module(body), &IIRWasmConfig::default()).expect("lower")
}

/// Run `main`. Returns its result (or `None` if the run stopped) and every
/// line the module reported to its host.
fn run(body: Vec<IIRInstr>) -> (Option<Vec<i64>>, Vec<String>) {
    let bytes = wasm_module_encoder::encode_module(&lower(body)).expect("encode");
    let (runtime, reports) = runtime_with_reports();
    let result = runtime.load_and_run(&bytes, "main", &[]).ok();
    let lines = reports.borrow().clone();
    (result, lines)
}

/// Allocate `count` elements and return 7. The array is never used, so the
/// failure has to come from the allocation itself.
fn alloc_only(elem: &str, count: i64) -> Vec<IIRInstr> {
    vec![int("n", count), alloc("a", "n", elem), int("r", 7), ret("r")]
}

/// Require every `(elem, count)` to stop the run having reported exactly
/// `report`. All failures are collected, so one run shows the whole picture.
fn assert_all_stop(cases: &[(&str, i64)], report: &str) {
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|&(elem, count)| {
            let (result, lines) = run(alloc_only(elem, count));
            (result.is_some() || lines != [report])
                .then(|| format!("array<{elem}> count {count}: result {result:?}, reports {lines:?}"))
        })
        .collect();
    assert!(failures.is_empty(), "expected `{report}`:\n{}", failures.join("\n"));
}

fn cross(counts: &[i64]) -> Vec<(&'static str, i64)> {
    ELEMS.iter().flat_map(|&(e, _)| counts.iter().map(move |&c| (e, c))).collect()
}

/// The largest count whose block size still fits in a non-negative `i64`.
fn threshold(elem_size: i64) -> i64 {
    (i64::MAX - 8) / elem_size
}

#[test]
fn a_negative_count_traps_bounds() {
    assert_all_stop(&cross(&[-1, -2, i64::MIN]), BOUNDS);
}

/// `2^61` wraps `count * 8` to 0; `2^62` does the same to `count * 4`.
/// `2^23` does not wrap at all: the memory's declared maximum refuses it.
#[test]
fn a_count_too_large_to_allocate_is_heap_limit_exceeded() {
    assert_all_stop(&cross(&[1 << 24, 1 << 50, 1 << 60, 1 << 61, 1 << 62, i64::MAX]), HEAP);
}

/// These pass the count check but need 2^32 or more pages, so the page delta
/// must not be narrowed to `memory.grow`'s i32 before it is checked.
#[test]
fn a_page_delta_past_i32_is_heap_limit_exceeded() {
    assert_all_stop(&[("i64", 1 << 45), ("f64", 1 << 46), ("bool", 1 << 46), ("str", 1 << 46)], HEAP);
}

#[test]
fn the_threshold_and_one_above_it_are_heap_limit_exceeded() {
    let cases: Vec<(&str, i64)> = ELEMS
        .iter()
        .flat_map(|&(e, size)| [(e, threshold(size)), (e, threshold(size) + 1)])
        .collect();
    assert_all_stop(&cases, HEAP);
}

fn sleb(mut v: i64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if (v == 0 && byte & 0x40 == 0) || (v == -1 && byte & 0x40 != 0) {
            out.push(byte);
            return out;
        }
        out.push(byte | 0x80);
    }
}

/// At run time both sides of the threshold end the same way (no memory holds
/// either), so the exact boundary is pinned in the emitted code: the count is
/// compared `count >u (i64::MAX - 8) / elem_size` (`i64.const T; i64.gt_u`).
#[test]
fn the_emitted_count_check_uses_the_exact_threshold() {
    for (elem, size) in ELEMS {
        let code = lower(alloc_only(elem, 1)).code[0].code.clone();
        let mut expected = vec![0x42];
        expected.extend(sleb(threshold(size)));
        expected.push(0x56);
        assert!(code.windows(expected.len()).any(|w| w == expected), "{elem}: {code:02x?}");
    }
}

/// The bug itself: with a wrapped size, `a` and `b` share memory and a write
/// through `a` changes `b[0]`. The run must stop at `a` instead.
#[test]
fn a_huge_array_never_overlaps_the_next_one() {
    for count in [1 << 61, 1 << 45] {
        let (result, lines) = run(vec![
            int("n", count),
            alloc("a", "n", "i64"),
            int("two", 2),
            alloc("b", "two", "i64"),
            int("zero", 0),
            int("five", 5),
            IIRInstr::new("array_set", None, vec![var("b"), var("zero"), var("five")], "i64"),
            int("one", 1),
            int("big", 99),
            IIRInstr::new("array_set", None, vec![var("a"), var("one"), var("big")], "i64"),
            IIRInstr::new("array_get", Some("r".into()), vec![var("b"), var("zero")], "i64"),
            ret("r"),
        ]);
        assert_eq!(result, None, "count {count}: the program ran on, b[0] = {result:?}");
        assert_eq!(lines, [HEAP], "count {count}");
    }
}

#[test]
fn ordinary_counts_still_allocate_distinct_blocks() {
    for count in [1, 100, 20_000] {
        let (result, lines) = run(vec![
            int("n", count),
            int("zero", 0),
            alloc("a", "n", "i64"),
            alloc("b", "n", "i64"),
            int("five", 5),
            IIRInstr::new("array_set", None, vec![var("b"), var("zero"), var("five")], "i64"),
            int("big", 99),
            IIRInstr::new("array_set", None, vec![var("a"), var("zero"), var("big")], "i64"),
            IIRInstr::new("array_get", Some("r".into()), vec![var("b"), var("zero")], "i64"),
            ret("r"),
        ]);
        assert_eq!((result, lines), (Some(vec![5]), vec![]), "count {count}");
    }
    let (result, lines) = run(alloc_only("i64", 0));
    assert_eq!((result, lines), (Some(vec![7]), vec![]));
}

/// The handle may be written to the same variable that held the count; the
/// size must be computed from the count, not from the fresh handle.
#[test]
fn the_destination_may_be_the_count_variable() {
    let (result, lines) = run(vec![
        int("x", 3),
        alloc("pad", "x", "i64"),
        int("n", 5),
        alloc("n", "n", "i64"),
        IIRInstr::new("array_len", Some("r".into()), vec![var("n")], "i64"),
        ret("r"),
    ]);
    assert_eq!((result, lines), (Some(vec![5]), vec![]));
}
