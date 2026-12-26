//! `alloc_bytes` on WASM gives every byte buffer its own memory (#23049).
//!
//! ## What is at stake
//!
//! `alloc_bytes` used to ignore its size and return address 0, without growing
//! memory:
//!
//! ```text
//!   a = alloc_bytes(8)     address 0
//!   b = alloc_bytes(8)     address 0        ← the same eight bytes
//!   x = alloc_array(4)     address 0        ← and the array's length header
//! ```
//!
//! So two buffers shared their contents, and a byte store could rewrite an
//! array's length — the very number `array_get`/`array_set` check against.
//!
//! A buffer is now an `[i64 len][byte 0]…` block from the same bump pointer as
//! arrays and strings, and its size is checked like an array count:
//!
//! | size | outcome | what the host reports |
//! |------|---------|-----------------------|
//! | negative | `Trap.Bounds` | `trap: Trap.Bounds` |
//! | too large to allocate | heap limit (not a trap) | `ending: HeapLimitExceeded` |
//!
//! `load_byte`/`store_byte` check the index against that length:
//!
//! | index | outcome |
//! |-------|---------|
//! | `0 <= idx < len` | the byte |
//! | anything else, including `2^32 + k` | `trap: Trap.Bounds` |

mod common;

use common::runtime_with_reports;
use iir_to_wasm::{lower_iir_to_wasm, IIRWasmConfig};
use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;

const HEAP: &str = "ending: HeapLimitExceeded";
const BOUNDS: &str = "trap: Trap.Bounds";
/// The largest size whose block (`8 + size`) still fits in a non-negative `i64`.
const THRESHOLD: i64 = i64::MAX - 8;

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}

fn int(dest: &str, n: i64) -> IIRInstr {
    IIRInstr::new("const", Some(dest.into()), vec![Operand::Int(n)], "i64")
}

fn bytes(dest: &str, size: &str) -> IIRInstr {
    IIRInstr::new("alloc_bytes", Some(dest.into()), vec![var(size)], "i64")
}

fn store(buf: &str, idx: &str, val: &str) -> IIRInstr {
    IIRInstr::new("store_byte", None, vec![var(buf), var(idx), var(val)], "i64")
}

fn load(dest: &str, buf: &str, idx: &str) -> IIRInstr {
    IIRInstr::new("load_byte", Some(dest.into()), vec![var(buf), var(idx)], "i64")
}

fn op(name: &str, dest: &str, lhs: &str, rhs: &str) -> IIRInstr {
    IIRInstr::new(name, Some(dest.into()), vec![var(lhs), var(rhs)], "i64")
}

fn ret(v: &str) -> IIRInstr {
    IIRInstr::new("ret", None, vec![var(v)], "i64")
}

fn lower(body: Vec<IIRInstr>) -> wasm_types::WasmModule {
    let mut module = IIRModule::new("byte_buffers", "iir");
    module.entry_point = Some("main".into());
    module.add_or_replace(IIRFunction::new("main", vec![], "i64", body));
    lower_iir_to_wasm(&module, &IIRWasmConfig::default()).expect("lower")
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

#[test]
fn two_buffers_keep_independent_contents() {
    // a[0] = 11, a[7] = 12, b[0] = 21, b[7] = 22  →  read all four back as one
    // number, two decimal digits each.
    let mut body = vec![
        int("n", 8),
        bytes("a", "n"),
        bytes("b", "n"),
        int("i0", 0),
        int("i7", 7),
        int("v11", 11),
        int("v12", 12),
        int("v21", 21),
        int("v22", 22),
        int("hundred", 100),
        store("a", "i0", "v11"),
        store("a", "i7", "v12"),
        store("b", "i0", "v21"),
        store("b", "i7", "v22"),
        load("r", "a", "i0"),
    ];
    for (buf, idx) in [("a", "i7"), ("b", "i0"), ("b", "i7")] {
        body.push(load("x", buf, idx));
        body.push(op("mul", "r", "r", "hundred"));
        body.push(op("add", "r", "r", "x"));
    }
    body.push(ret("r"));
    assert_eq!(run(body), (Some(vec![11_12_21_22]), vec![]));
}

/// The buffer is allocated after the array and filled; the array's length and
/// elements stay. Then the array is written and the buffer stays.
#[test]
fn a_buffer_and_an_array_do_not_overlap() {
    let get = |dest: &str| {
        IIRInstr::new("array_get", Some(dest.into()), vec![var("x"), var("i0")], "i64")
    };
    let set = |val: &str| {
        IIRInstr::new("array_set", None, vec![var("x"), var("i0"), var(val)], "i64")
    };
    let (result, lines) = run(vec![
        int("two", 2),
        int("n", 16),
        int("i0", 0),
        int("i8", 8),
        int("v5", 5),
        int("v9", 9),
        int("v200", 200),
        int("thousand", 1000),
        IIRInstr::new("alloc_array", Some("x".into()), vec![var("two")], "array<i64>"),
        set("v5"),
        bytes("b", "n"),
        store("b", "i0", "v200"),
        store("b", "i8", "v200"),
        get("elem"),
        IIRInstr::new("array_len", Some("len".into()), vec![var("x")], "i64"),
        set("v9"),
        load("byte", "b", "i0"),
        // len, elem, byte  →  2_005_200
        op("mul", "r", "len", "thousand"),
        op("add", "r", "r", "elem"),
        op("mul", "r", "r", "thousand"),
        op("add", "r", "r", "byte"),
        ret("r"),
    ]);
    assert_eq!((result, lines), (Some(vec![2_005_200]), vec![]));
}

/// Static string data sits at the bottom of memory; buffers come after it.
#[test]
fn a_buffer_does_not_overlap_static_string_data() {
    let body = vec![
        IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("hello".into())], "str"),
        IIRInstr::new("print_str", None, vec![var("s")], "void"),
        int("n", 8),
        bytes("b", "n"),
        ret("b"),
    ];
    let data_len = lower(body.clone()).data[0].data.len() as i64;
    assert!(data_len >= 5, "the literal is static data");
    assert_eq!(run(body), (Some(vec![data_len]), vec![]));
}

/// The bump pointer advances by the header plus the requested size, and the
/// memory grows to hold a buffer larger than its first 64 KiB page.
#[test]
fn a_buffer_takes_its_size_and_grows_memory() {
    let second_handle = run(vec![int("n", 200_000), bytes("a", "n"), bytes("b", "n"), ret("b")]);
    assert_eq!(second_handle, (Some(vec![200_008]), vec![]));

    let last_byte = run(vec![
        int("n", 200_000),
        bytes("a", "n"),
        bytes("b", "n"),
        int("i", 199_999),
        int("v", 42),
        store("b", "i", "v"),
        load("r", "b", "i"),
        ret("r"),
    ]);
    assert_eq!(last_byte, (Some(vec![42]), vec![]));

    let empty = run(vec![int("n", 0), bytes("a", "n"), bytes("b", "n"), ret("b")]);
    assert_eq!(empty, (Some(vec![8]), vec![]));
}

/// The handle may be written to the variable that held the size.
#[test]
fn the_destination_may_be_the_size_variable() {
    let body = vec![int("n", 100), bytes("n", "n"), bytes("b", "n"), ret("b")];
    // `n` is now the handle 0, so `b` is an empty buffer after 108 bytes.
    assert_eq!(run(body), (Some(vec![108]), vec![]));
}

fn assert_all_stop(sizes: &[i64], report: &str) {
    let failures: Vec<String> = sizes
        .iter()
        // With and without an earlier block: the second moves the bump pointer
        // off 0, so `bump + size` for a near-i64::MAX size passes the sign bit.
        .flat_map(|&size| [(size, false), (size, true)])
        .filter_map(|(size, preceded)| {
            let mut body = vec![int("eight", 8)];
            if preceded {
                body.push(bytes("first", "eight"));
            }
            body.extend([int("n", size), bytes("a", "n"), int("r", 7), ret("r")]);
            let (result, lines) = run(body);
            (result.is_some() || lines != [report]).then(|| {
                format!("size {size} (preceded: {preceded}): result {result:?}, reports {lines:?}")
            })
        })
        .collect();
    assert!(failures.is_empty(), "expected `{report}`:\n{}", failures.join("\n"));
}

#[test]
fn a_negative_size_traps_bounds() {
    assert_all_stop(&[-1, -8, -9, i64::MIN], BOUNDS);
}

/// `2^24` is past the default 64 MiB maximum, `2^32` past a 32-bit memory,
/// `2^48` is 2^32 pages (which wraps `memory.grow`'s i32 to 0), and the last
/// three sit at the count check's edge.
#[test]
fn a_size_too_large_to_allocate_is_heap_limit_exceeded() {
    assert_all_stop(
        &[1 << 26, 1 << 32, (1 << 32) + 8, 1 << 48, THRESHOLD, THRESHOLD + 1, i64::MAX],
        HEAP,
    );
}

/// Both sides of the threshold end the same way at run time, so the boundary is
/// pinned in the emitted code: `i64.const (i64::MAX - 8); i64.gt_u`.
#[test]
fn the_emitted_size_check_uses_the_exact_threshold() {
    let code = lower(vec![int("n", 1), bytes("a", "n"), ret("n")]).code[0].code.clone();
    // SLEB128 of 2^63 - 9.
    let expected = [0x42, 0xF7, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x56];
    assert!(code.windows(expected.len()).any(|w| w == expected), "{code:02x?}");
}

/// Indices outside a buffer of 4 bytes. `2^32 + k` is in range once narrowed to
/// an `i32` address, so the check must see all 64 bits.
const OUT_OF_RANGE: [i64; 8] =
    [4, 5, -1, i64::MIN, 1 << 32, (1 << 32) + 3, -(1 << 32), i64::MAX];

/// Run one byte access at each bad index; each must trap and do nothing more.
/// A second buffer follows the first, so an unchecked access has somewhere
/// to land without leaving memory.
fn assert_every_index_traps(access: impl Fn() -> IIRInstr) {
    let failures: Vec<String> = OUT_OF_RANGE
        .iter()
        .filter_map(|&idx| {
            let (result, lines) = run(vec![
                int("n", 4),
                bytes("a", "n"),
                bytes("b", "n"),
                int("i", idx),
                int("v", 9),
                access(),
                int("r", 7),
                ret("r"),
            ]);
            (result.is_some() || lines != [BOUNDS])
                .then(|| format!("index {idx}: result {result:?}, reports {lines:?}"))
        })
        .collect();
    assert!(failures.is_empty(), "expected `{BOUNDS}`:\n{}", failures.join("\n"));
}

#[test]
fn an_out_of_range_load_traps_bounds() {
    assert_every_index_traps(|| load("x", "a", "i"));
}

#[test]
fn an_out_of_range_store_traps_bounds() {
    assert_every_index_traps(|| store("a", "i", "v"));
}

#[test]
fn an_empty_buffer_has_no_byte_zero() {
    let (result, lines) =
        run(vec![int("n", 0), bytes("a", "n"), int("i", 0), load("r", "a", "i"), ret("r")]);
    assert_eq!((result, lines), (None, vec![BOUNDS.to_string()]));
}

/// An `i32` index local is sign-extended before the check.
#[test]
fn a_negative_i32_index_traps_bounds() {
    let (result, lines) = run(vec![
        int("n", 4),
        bytes("a", "n"),
        IIRInstr::new("const", Some("i".into()), vec![Operand::Int(-1)], "i32"),
        load("r", "a", "i"),
        ret("r"),
    ]);
    assert_eq!((result, lines), (None, vec![BOUNDS.to_string()]));
}
