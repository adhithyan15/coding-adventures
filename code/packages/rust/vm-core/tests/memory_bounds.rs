//! Every IIR memory access outside its memory is the typed trap `Trap.Bounds`.
//!
//! Each op that addresses memory is tried below, at, and past its bounds, for
//! reads and for writes (#22978, #23055).  A read must never answer `0` for an
//! address that does not exist, and a write must never land somewhere else.
//!
//! | op pair                    | memory                 | first bad index |
//! |----------------------------|------------------------|-----------------|
//! | `load_mem` / `store_mem`   | flat memory            | 65,536          |
//! | `load_byte` / `store_byte` | one `alloc_bytes(8)`   | 8               |
//! | `array_get` / `array_set`  | one `alloc_array(8)`   | 8               |
//! | `field_load` / `field_store` | one 16-byte object   | 2               |

use interpreter_ir::exception_kind::{TRAP_BOUNDS, TRAP_NULL};
use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use vm_core::core::VMCore;
use vm_core::dispatch::FLAT_MEMORY_BYTES;
use vm_core::errors::VMError;
use vm_core::value::Value;

fn ins(op: &str, dest: Option<&str>, srcs: &[Operand], ty: &str) -> IIRInstr {
    IIRInstr::new(op, dest.map(str::to_string), srcs.to_vec(), ty)
}

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}

fn konst(name: &str, v: i64) -> IIRInstr {
    ins("const", Some(name), &[Operand::Int(v)], "i64")
}

/// Run `body` as `main` on a fresh VM.
fn run(body: Vec<IIRInstr>) -> Result<Option<Value>, VMError> {
    let mut module = IIRModule::new("bounds", "test");
    module.add_or_replace(IIRFunction::new("main", vec![], "i64", body));
    VMCore::new().execute(&mut module, "main", &[])
}

/// One memory kind: how to make it, and how to read and write it at `i`.
struct Memory {
    name: &'static str,
    len: i64,
    setup: fn() -> Vec<IIRInstr>,
    read: fn() -> IIRInstr,
    write: fn() -> IIRInstr,
}

fn memories() -> Vec<Memory> {
    vec![
        Memory {
            name: "flat",
            len: FLAT_MEMORY_BYTES,
            setup: Vec::new,
            read: || ins("load_mem", Some("got"), &[var("i")], "i64"),
            write: || ins("store_mem", None, &[var("i"), var("v")], "i64"),
        },
        Memory {
            name: "byte buffer",
            len: 8,
            setup: || vec![konst("n", 8), ins("alloc_bytes", Some("m"), &[var("n")], "i64")],
            read: || ins("load_byte", Some("got"), &[var("m"), var("i")], "i64"),
            write: || ins("store_byte", None, &[var("m"), var("i"), var("v")], "i64"),
        },
        Memory {
            name: "array",
            len: 8,
            setup: || vec![konst("n", 8), ins("alloc_array", Some("m"), &[var("n")], "array<i64>")],
            read: || ins("array_get", Some("got"), &[var("m"), var("i")], "i64"),
            write: || ins("array_set", None, &[var("m"), var("i"), var("v")], "i64"),
        },
        Memory {
            name: "object fields",
            len: 2,
            setup: || vec![ins("alloc", Some("m"), &[], "ref<any>")],
            read: || ins("field_load", Some("got"), &[var("m"), var("i")], "i64"),
            write: || ins("field_store", None, &[var("m"), var("i"), var("v")], "i64"),
        },
    ]
}

/// Store 7 at `i` (when `write`), then read `i` back and return it.
fn access(memory: &Memory, i: i64, write: bool) -> Result<Option<Value>, VMError> {
    let mut body = (memory.setup)();
    body.extend([konst("i", i), konst("v", 7)]);
    if write {
        body.push((memory.write)());
        body.push(konst("got", 7));
    } else {
        body.push((memory.read)());
    }
    body.push(ins("ret", None, &[var("got")], "i64"));
    run(body)
}

fn assert_trap(result: Result<Option<Value>, VMError>, kind: &str, what: &str) {
    match result {
        Err(VMError::Trap { kind: k }) => assert_eq!(k, kind, "{what}"),
        other => panic!("{what}: expected {kind}, got {other:?}"),
    }
}

#[test]
fn every_access_outside_its_memory_traps_bounds() {
    for memory in memories() {
        let bad = [
            ("negative", -1),
            ("most negative", i64::MIN),
            ("at the limit", memory.len),
            ("past the limit", memory.len + 1),
            // `as usize` would turn this into index 0 on a 32-bit target.
            ("2^32", 1 << 32),
            ("largest", i64::MAX),
        ];
        for (which, i) in bad {
            for write in [false, true] {
                let verb = if write { "write" } else { "read" };
                let what = format!("{} {verb} {which} ({i})", memory.name);
                assert_trap(access(&memory, i, write), TRAP_BOUNDS, &what);
            }
        }
    }
}

/// The control for the test above: the first and last cells are in range.
#[test]
fn first_and_last_cells_are_accessible() {
    for memory in memories() {
        for i in [0, memory.len - 1] {
            let name = memory.name;
            assert_eq!(access(&memory, i, false).unwrap(), Some(Value::Int(0)), "{name} read {i}");
            let mut body = (memory.setup)();
            body.extend([konst("i", i), konst("v", 7), (memory.write)(), (memory.read)()]);
            body.push(ins("ret", None, &[var("got")], "i64"));
            assert_eq!(run(body).unwrap(), Some(Value::Int(7)), "{name} write {i}");
        }
    }
}

#[test]
fn negative_allocation_lengths_trap_bounds() {
    for (op, ty) in [("alloc_bytes", "i64"), ("alloc_array", "array<i64>")] {
        let body = vec![konst("n", -1), ins(op, Some("m"), &[var("n")], ty), ins("ret", None, &[var("m")], "i64")];
        assert_trap(run(body), TRAP_BOUNDS, op);
    }
}

/// The bound of a byte buffer is the length the module asked for, and two
/// buffers never share a cell.
#[test]
fn byte_buffers_are_distinct_and_keep_their_own_length() {
    let mut body = vec![
        konst("small", 4),
        konst("large", 8),
        ins("alloc_bytes", Some("a"), &[var("small")], "i64"),
        ins("alloc_bytes", Some("b"), &[var("large")], "i64"),
        konst("i", 1),
        konst("v", 9),
        ins("store_byte", None, &[var("a"), var("i"), var("v")], "i64"),
        ins("load_byte", Some("got"), &[var("b"), var("i")], "i64"),
    ];
    let mut read_b = body.clone();
    read_b.push(ins("ret", None, &[var("got")], "i64"));
    assert_eq!(run(read_b).unwrap(), Some(Value::Int(0)), "buffers alias");
    // Index 4 is inside `b` but outside `a`.
    body.extend([konst("i", 4), ins("load_byte", Some("got"), &[var("a"), var("i")], "i64")]);
    assert_trap(run(body), TRAP_BOUNDS, "read past the smaller buffer");
}

#[test]
fn a_byte_buffer_is_not_flat_memory() {
    let body = vec![
        konst("n", 8),
        ins("alloc_bytes", Some("m"), &[var("n")], "i64"),
        konst("i", 0),
        konst("v", 9),
        ins("store_byte", None, &[var("m"), var("i"), var("v")], "i64"),
        ins("load_mem", Some("got"), &[var("i")], "i64"),
        ins("ret", None, &[var("got")], "i64"),
    ];
    assert_eq!(run(body).unwrap(), Some(Value::Int(0)));
}

#[test]
fn a_null_buffer_traps_null_and_an_unknown_one_is_a_type_error() {
    for (handle, null) in [(0, true), (99, false), (-1, false)] {
        for op in ["load_byte", "store_byte"] {
            let mut srcs = vec![var("m"), var("i")];
            if op == "store_byte" {
                srcs.push(var("i"));
            }
            let result = run(vec![konst("m", handle), konst("i", 0), ins(op, None, &srcs, "i64")]);
            if null {
                assert_trap(result, TRAP_NULL, op);
            } else {
                assert!(matches!(result, Err(VMError::TypeError { .. })), "{op} {handle}: {result:?}");
            }
        }
    }
}

/// A non-integer address used to be read as `0`.
#[test]
fn a_non_integer_address_is_not_cell_zero() {
    let float = |name: &str| ins("const", Some(name), &[Operand::Float(1.5)], "f64");
    let bodies = [
        vec![float("i"), ins("load_mem", Some("got"), &[var("i")], "i64")],
        vec![float("i"), konst("v", 1), ins("store_mem", None, &[var("i"), var("v")], "i64")],
        vec![
            konst("n", 4),
            ins("alloc_bytes", Some("m"), &[var("n")], "i64"),
            float("i"),
            ins("load_byte", Some("got"), &[var("m"), var("i")], "i64"),
        ],
    ];
    for body in bodies {
        let result = run(body);
        assert!(matches!(result, Err(VMError::TypeError { .. })), "{result:?}");
    }
}

/// `max_gc_heap_bytes` bounds the total size of all byte buffers.
#[test]
fn byte_buffers_are_capped() {
    let body = vec![konst("n", i64::MAX), ins("alloc_bytes", Some("m"), &[var("n")], "i64")];
    let result = run(body);
    assert!(
        matches!(
            result,
            Err(VMError::HeapLimitExceeded { resource: "byte-buffer bytes", live: 0, .. })
        ),
        "{result:?}"
    );
}

/// `max_memory_entries` bounds the number of byte buffers.
#[test]
fn the_number_of_byte_buffers_is_capped() {
    let body = vec![
        konst("n", 1),
        ins("alloc_bytes", Some("a"), &[var("n")], "i64"),
        ins("alloc_bytes", Some("b"), &[var("n")], "i64"),
    ];
    let mut module = IIRModule::new("cap", "test");
    module.add_or_replace(IIRFunction::new("main", vec![], "i64", body));
    let mut vm = VMCore::new();
    vm.max_memory_entries = 1;
    let result = vm.execute(&mut module, "main", &[]);
    assert!(
        matches!(
            result,
            Err(VMError::HeapLimitExceeded { resource: "byte buffers", live: 1, limit: 1, .. })
        ),
        "{result:?}"
    );
}

/// A `Bool` is neither an index nor a handle: every op that takes one refuses
/// it as a type error rather than reading `true` as `1`.
#[test]
fn a_bool_is_not_an_address_index_or_handle() {
    let flag = |name: &str| ins("const", Some(name), &[Operand::Bool(true)], "bool");
    let buffer = || vec![konst("n", 4), ins("alloc_bytes", Some("m"), &[var("n")], "i64")];
    let bodies = [
        vec![flag("i"), ins("load_mem", Some("got"), &[var("i")], "i64")],
        vec![flag("i"), konst("v", 1), ins("store_mem", None, &[var("i"), var("v")], "i64")],
        vec![flag("n"), ins("alloc_bytes", Some("m"), &[var("n")], "i64")],
        [buffer(), vec![flag("i"), ins("load_byte", Some("got"), &[var("m"), var("i")], "i64")]].concat(),
        vec![flag("m"), konst("i", 0), ins("load_byte", Some("got"), &[var("m"), var("i")], "i64")],
        vec![flag("i"), ins("load_reg", Some("got"), &[var("i")], "i64")],
        vec![flag("i"), konst("v", 1), ins("store_reg", None, &[var("i"), var("v")], "i64")],
    ];
    for body in bodies {
        let result = run(body);
        assert!(matches!(result, Err(VMError::TypeError { .. })), "{result:?}");
    }
}

/// A non-integer register index used to be read as `0`.
#[test]
fn a_non_integer_register_index_is_not_register_zero() {
    let float = || ins("const", Some("i"), &[Operand::Float(1.5)], "f64");
    let bodies = [
        vec![float(), ins("load_reg", Some("got"), &[var("i")], "i64")],
        vec![float(), konst("v", 1), ins("store_reg", None, &[var("i"), var("v")], "i64")],
    ];
    for body in bodies {
        let result = run(body);
        assert!(matches!(result, Err(VMError::TypeError { .. })), "{result:?}");
    }
}
