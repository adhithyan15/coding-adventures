//! Allocation bounds for `deserialise` on hostile input (#22856).
//!
//! A count on the wire is four bytes the attacker chose. If the reader turns
//! it into a `Vec::with_capacity` before looking at how much input is left, a
//! file of a few dozen bytes can reserve megabytes per nesting level. The rule
//! is: **what the reader reserves is bounded by what the input can hold.**
//!
//! To check that, this test binary installs an allocator that records the
//! largest single request made by the current thread. It only observes; every
//! request is forwarded unchanged to the system allocator. It lives in its own
//! test binary so it affects nothing else.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use interpreter_ir::serialise::deserialise;

struct Recorder;

thread_local! {
    // Per thread, so tests running in parallel do not see each other.
    static LARGEST: Cell<usize> = const { Cell::new(0) };
}

fn record(size: usize) {
    // `try_with`: the allocator can be called while a thread is tearing down.
    let _ = LARGEST.try_with(|l| l.set(l.get().max(size)));
}

// SAFETY: every method forwards its arguments untouched to `System`, which
// upholds the `GlobalAlloc` contract; `record` does not allocate.
unsafe impl GlobalAlloc for Recorder {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record(new_size);
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static ALLOCATOR: Recorder = Recorder;

/// The largest single allocation a refused stream may cause. Every input
/// below is under 128 bytes, so 4 KiB is already generous.
const BOUND: usize = 4096;

fn u32le(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// `"IIR\0"`, version 1.1, `fn_count`, then empty name, language, entry point.
fn header(fn_count: u32) -> Vec<u8> {
    let mut b = b"IIR\0\x01\x01".to_vec();
    u32le(&mut b, fn_count);
    for _ in 0..3 {
        u32le(&mut b, 0);
    }
    b
}

/// One function up to and including `param_count`.
fn function_start(param_count: u32) -> Vec<u8> {
    let mut b = header(1);
    u32le(&mut b, 0); // name
    u32le(&mut b, 0); // return type
    u32le(&mut b, param_count);
    b
}

/// One function, no params, up to the first instruction.
fn instructions_start(instr_count: u32) -> Vec<u8> {
    let mut b = function_start(0);
    u32le(&mut b, instr_count);
    u32le(&mut b, 8); // register_count
    b.push(0); // type_status
    b
}

fn assert_refused_cheaply(what: &str, mut bytes: Vec<u8>) {
    // Some slack after the hostile count, so the reader gets past the header.
    bytes.extend_from_slice(&[0; 32]);
    LARGEST.with(|l| l.set(0));
    let refused = deserialise(&bytes).is_err();
    let largest = LARGEST.with(Cell::get);
    assert!(refused, "{what}: must be refused");
    assert!(largest <= BOUND, "{what}: a {}-byte input caused a {largest}-byte allocation", bytes.len());
}

#[test]
fn a_huge_count_does_not_size_an_allocation() {
    let huge = u32::MAX;

    assert_refused_cheaply("function count", header(huge));
    assert_refused_cheaply("parameter count", function_start(huge));
    assert_refused_cheaply("instruction count", instructions_start(huge));

    let mut operands = instructions_start(1);
    u32le(&mut operands, 0); // op
    operands.push(0); // no dest
    u32le(&mut operands, 0); // type hint
    u32le(&mut operands, huge);
    operands.extend_from_slice(&[9; 4]); // an unknown operand kind
    assert_refused_cheaply("operand count", operands);

    let mut exports = header(0);
    exports.push(0x10);
    u32le(&mut exports, huge);
    assert_refused_cheaply("export count", exports);

    let mut imports = header(0);
    imports.push(0x10);
    u32le(&mut imports, 0);
    imports.push(0x11);
    u32le(&mut imports, huge);
    assert_refused_cheaply("import count", imports);

    let mut param_types = header(0);
    param_types.push(0x10);
    u32le(&mut param_types, 0);
    param_types.push(0x11);
    u32le(&mut param_types, 1);
    for _ in 0..3 {
        u32le(&mut param_types, 0);
    }
    u32le(&mut param_types, huge);
    assert_refused_cheaply("import parameter count", param_types);
}

#[test]
fn a_huge_length_prefix_does_not_size_an_allocation() {
    // The module name claims 4 GiB.
    let mut bytes = b"IIR\0\x01\x01".to_vec();
    u32le(&mut bytes, 0);
    u32le(&mut bytes, u32::MAX);
    assert_refused_cheaply("string length", bytes);
}
