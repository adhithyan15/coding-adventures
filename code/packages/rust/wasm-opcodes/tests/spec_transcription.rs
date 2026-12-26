//! # Opcode tables, transcribed from the specification (LANG110 SM20a)
//!
//! `wasm-opcodes` is linked by the code that **writes** Wasm and by the code
//! that **runs** it. If an entry here is wrong, both sides agree on the same
//! wrong byte and every round-trip test stays green. The one check that can
//! see it is a second copy of the table, written **by hand from the
//! specification** and never generated from the crate:
//!
//! ```text
//!   specification ──(typed by hand)──> the literals in this file ─┐
//!                                                                 ├─ equal?
//!   wasm-opcodes  ──> OPCODES, GC_OPS, MISC_OPS, SIMD_OPS, ATOMIC_OPS ┘
//! ```
//!
//! Do not "fix" a failing row by pasting in what the crate says. Open the
//! specification and find out which of the two is wrong.
//!
//! ## Sources
//!
//! * **Core** — WebAssembly Core Specification, §5.4 (binary format of
//!   instructions; numbered §5.3 in the 3.0 draft) and, for operand counts,
//!   §3.3 (validation of instructions):
//!   <https://webassembly.github.io/spec/core/>
//! * **Exceptions**, **tail calls**, **function references**, **GC** — merged
//!   into the 3.0 draft of the same section.
//! * **GC** (`0xFB`) — `proposals/gc/MVP.md` of `WebAssembly/gc`; also
//!   `document/core/appendix/index-instructions.py` of `WebAssembly/spec`,
//!   which covers `0xFC` too.
//! * **Threads** — `proposals/threads/Overview.md` of `WebAssembly/threads`.
//! * **Relaxed SIMD** — `proposals/relaxed-simd/Overview.md` of
//!   `WebAssembly/relaxed-simd`.
//!
//! ## Both directions
//!
//! Each table lists what the crate has. A companion `LACKS_*` table lists what
//! the specification defines and the crate does not. The tests walk the whole
//! code space, so an extra crate entry, a missing one and a moved one all fail,
//! and so does adding an instruction to the crate without moving its row here.
//!
//! ## The operand-count convention
//!
//! `stack_pop` and `stack_push` count the operands an instruction's type fixes.
//! Where the count depends on an immediate (`call`'s parameters, a block's
//! type, `throw`'s tag) only the fixed part is counted: `call_indirect` pops
//! its table index, `call_ref` its function reference, `throw_ref` its
//! `exnref`. Typed `select` shares plain `select`'s 3 and 1.

use std::collections::HashSet;
use wasm_opcodes::{
    get_atomic_op, get_atomic_op_by_name, get_opcode, get_opcode_by_name, get_simd_op,
    get_simd_op_by_name, AtomicOpKind, GcOp, MiscOp, ATOMIC_OPS, GC_OPS, GC_PREFIX, MISC_OPS,
    MISC_PREFIX, OPCODES, SIMD_OPS,
};
use wasm_types::ValueType;

/// (opcode byte, text-format name, immediates, operands popped, pushed)
type Row = (u8, &'static str, &'static [&'static str], u8, u8);

// ── Single-byte instructions (Core §5.4) ─────────────────────────────────────

/// §5.4.1 control instructions.
const CONTROL: &[Row] = &[
    (0x00, "unreachable", &[], 0, 0),
    (0x01, "nop", &[], 0, 0),
    (0x02, "block", &["blocktype"], 0, 0),
    (0x03, "loop", &["blocktype"], 0, 0),
    (0x04, "if", &["blocktype"], 1, 0),
    (0x05, "else", &[], 0, 0),
    (0x08, "throw", &["tagidx"], 0, 0),
    (0x0A, "throw_ref", &[], 1, 0),
    (0x0B, "end", &[], 0, 0),
    (0x0C, "br", &["labelidx"], 0, 0),
    (0x0D, "br_if", &["labelidx"], 1, 0),
    (0x0E, "br_table", &["vec_labelidx"], 1, 0),
    (0x0F, "return", &[], 0, 0),
    (0x10, "call", &["funcidx"], 0, 0),
    (0x11, "call_indirect", &["typeidx", "tableidx"], 1, 0),
    (0x12, "return_call", &["funcidx"], 0, 0),
    (0x13, "return_call_indirect", &["typeidx", "tableidx"], 1, 0),
    (0x14, "call_ref", &["typeidx"], 1, 0),
    (0x15, "return_call_ref", &["typeidx"], 1, 0),
    // The specification's immediates are a blocktype and a vector of catch
    // clauses. The crate lists none: its users decode both by hand. See
    // `CUSTOM_DECODED`.
    (0x1F, "try_table", &["blocktype", "vec_catch"], 0, 0),
];

/// Instructions whose immediates the specification defines but the crate
/// deliberately leaves to hand-written decoders, so lists as `&[]`.
const CUSTOM_DECODED: &[&str] = &["try_table"];

/// §5.4 parametric instructions. The specification writes both `0x1B` and
/// `0x1C` as `select`; the crate calls the typed one `select_t`, after its
/// abstract syntax `select t*`, so that names stay unique.
const PARAMETRIC: &[Row] = &[
    (0x1A, "drop", &[], 1, 0),
    (0x1B, "select", &[], 3, 1),
    (0x1C, "select_t", &["vec_valtype"], 3, 1),
];

/// §5.4 variable instructions.
const VARIABLE: &[Row] = &[
    (0x20, "local.get", &["localidx"], 0, 1),
    (0x21, "local.set", &["localidx"], 1, 0),
    (0x22, "local.tee", &["localidx"], 1, 1),
    (0x23, "global.get", &["globalidx"], 0, 1),
    (0x24, "global.set", &["globalidx"], 1, 0),
];

/// §5.4 table instructions (the single-byte ones).
const TABLE: &[Row] = &[
    (0x25, "table.get", &["tableidx"], 1, 1),
    (0x26, "table.set", &["tableidx"], 2, 0),
];

/// §5.4 memory instructions. `memory.size` and `memory.grow` take a memory
/// index (a lone `0x00` byte in 2.0).
const MEMORY: &[Row] = &[
    (0x28, "i32.load", &["memarg"], 1, 1),
    (0x29, "i64.load", &["memarg"], 1, 1),
    (0x2A, "f32.load", &["memarg"], 1, 1),
    (0x2B, "f64.load", &["memarg"], 1, 1),
    (0x2C, "i32.load8_s", &["memarg"], 1, 1),
    (0x2D, "i32.load8_u", &["memarg"], 1, 1),
    (0x2E, "i32.load16_s", &["memarg"], 1, 1),
    (0x2F, "i32.load16_u", &["memarg"], 1, 1),
    (0x30, "i64.load8_s", &["memarg"], 1, 1),
    (0x31, "i64.load8_u", &["memarg"], 1, 1),
    (0x32, "i64.load16_s", &["memarg"], 1, 1),
    (0x33, "i64.load16_u", &["memarg"], 1, 1),
    (0x34, "i64.load32_s", &["memarg"], 1, 1),
    (0x35, "i64.load32_u", &["memarg"], 1, 1),
    (0x36, "i32.store", &["memarg"], 2, 0),
    (0x37, "i64.store", &["memarg"], 2, 0),
    (0x38, "f32.store", &["memarg"], 2, 0),
    (0x39, "f64.store", &["memarg"], 2, 0),
    (0x3A, "i32.store8", &["memarg"], 2, 0),
    (0x3B, "i32.store16", &["memarg"], 2, 0),
    (0x3C, "i64.store8", &["memarg"], 2, 0),
    (0x3D, "i64.store16", &["memarg"], 2, 0),
    (0x3E, "i64.store32", &["memarg"], 2, 0),
    (0x3F, "memory.size", &["memidx"], 0, 1),
    (0x40, "memory.grow", &["memidx"], 1, 1),
];

/// §5.4 numeric instructions producing or testing `i32`.
const NUMERIC_I32: &[Row] = &[
    (0x41, "i32.const", &["i32"], 0, 1),
    (0x45, "i32.eqz", &[], 1, 1),
    (0x46, "i32.eq", &[], 2, 1),
    (0x47, "i32.ne", &[], 2, 1),
    (0x48, "i32.lt_s", &[], 2, 1),
    (0x49, "i32.lt_u", &[], 2, 1),
    (0x4A, "i32.gt_s", &[], 2, 1),
    (0x4B, "i32.gt_u", &[], 2, 1),
    (0x4C, "i32.le_s", &[], 2, 1),
    (0x4D, "i32.le_u", &[], 2, 1),
    (0x4E, "i32.ge_s", &[], 2, 1),
    (0x4F, "i32.ge_u", &[], 2, 1),
    (0x67, "i32.clz", &[], 1, 1),
    (0x68, "i32.ctz", &[], 1, 1),
    (0x69, "i32.popcnt", &[], 1, 1),
    (0x6A, "i32.add", &[], 2, 1),
    (0x6B, "i32.sub", &[], 2, 1),
    (0x6C, "i32.mul", &[], 2, 1),
    (0x6D, "i32.div_s", &[], 2, 1),
    (0x6E, "i32.div_u", &[], 2, 1),
    (0x6F, "i32.rem_s", &[], 2, 1),
    (0x70, "i32.rem_u", &[], 2, 1),
    (0x71, "i32.and", &[], 2, 1),
    (0x72, "i32.or", &[], 2, 1),
    (0x73, "i32.xor", &[], 2, 1),
    (0x74, "i32.shl", &[], 2, 1),
    (0x75, "i32.shr_s", &[], 2, 1),
    (0x76, "i32.shr_u", &[], 2, 1),
    (0x77, "i32.rotl", &[], 2, 1),
    (0x78, "i32.rotr", &[], 2, 1),
];

/// §5.4 numeric instructions on `i64`.
const NUMERIC_I64: &[Row] = &[
    (0x42, "i64.const", &["i64"], 0, 1),
    (0x50, "i64.eqz", &[], 1, 1),
    (0x51, "i64.eq", &[], 2, 1),
    (0x52, "i64.ne", &[], 2, 1),
    (0x53, "i64.lt_s", &[], 2, 1),
    (0x54, "i64.lt_u", &[], 2, 1),
    (0x55, "i64.gt_s", &[], 2, 1),
    (0x56, "i64.gt_u", &[], 2, 1),
    (0x57, "i64.le_s", &[], 2, 1),
    (0x58, "i64.le_u", &[], 2, 1),
    (0x59, "i64.ge_s", &[], 2, 1),
    (0x5A, "i64.ge_u", &[], 2, 1),
    (0x79, "i64.clz", &[], 1, 1),
    (0x7A, "i64.ctz", &[], 1, 1),
    (0x7B, "i64.popcnt", &[], 1, 1),
    (0x7C, "i64.add", &[], 2, 1),
    (0x7D, "i64.sub", &[], 2, 1),
    (0x7E, "i64.mul", &[], 2, 1),
    (0x7F, "i64.div_s", &[], 2, 1),
    (0x80, "i64.div_u", &[], 2, 1),
    (0x81, "i64.rem_s", &[], 2, 1),
    (0x82, "i64.rem_u", &[], 2, 1),
    (0x83, "i64.and", &[], 2, 1),
    (0x84, "i64.or", &[], 2, 1),
    (0x85, "i64.xor", &[], 2, 1),
    (0x86, "i64.shl", &[], 2, 1),
    (0x87, "i64.shr_s", &[], 2, 1),
    (0x88, "i64.shr_u", &[], 2, 1),
    (0x89, "i64.rotl", &[], 2, 1),
    (0x8A, "i64.rotr", &[], 2, 1),
];

/// §5.4 numeric instructions on `f32`.
const NUMERIC_F32: &[Row] = &[
    (0x43, "f32.const", &["f32"], 0, 1),
    (0x5B, "f32.eq", &[], 2, 1),
    (0x5C, "f32.ne", &[], 2, 1),
    (0x5D, "f32.lt", &[], 2, 1),
    (0x5E, "f32.gt", &[], 2, 1),
    (0x5F, "f32.le", &[], 2, 1),
    (0x60, "f32.ge", &[], 2, 1),
    (0x8B, "f32.abs", &[], 1, 1),
    (0x8C, "f32.neg", &[], 1, 1),
    (0x8D, "f32.ceil", &[], 1, 1),
    (0x8E, "f32.floor", &[], 1, 1),
    (0x8F, "f32.trunc", &[], 1, 1),
    (0x90, "f32.nearest", &[], 1, 1),
    (0x91, "f32.sqrt", &[], 1, 1),
    (0x92, "f32.add", &[], 2, 1),
    (0x93, "f32.sub", &[], 2, 1),
    (0x94, "f32.mul", &[], 2, 1),
    (0x95, "f32.div", &[], 2, 1),
    (0x96, "f32.min", &[], 2, 1),
    (0x97, "f32.max", &[], 2, 1),
    (0x98, "f32.copysign", &[], 2, 1),
];

/// §5.4 numeric instructions on `f64`.
const NUMERIC_F64: &[Row] = &[
    (0x44, "f64.const", &["f64"], 0, 1),
    (0x61, "f64.eq", &[], 2, 1),
    (0x62, "f64.ne", &[], 2, 1),
    (0x63, "f64.lt", &[], 2, 1),
    (0x64, "f64.gt", &[], 2, 1),
    (0x65, "f64.le", &[], 2, 1),
    (0x66, "f64.ge", &[], 2, 1),
    (0x99, "f64.abs", &[], 1, 1),
    (0x9A, "f64.neg", &[], 1, 1),
    (0x9B, "f64.ceil", &[], 1, 1),
    (0x9C, "f64.floor", &[], 1, 1),
    (0x9D, "f64.trunc", &[], 1, 1),
    (0x9E, "f64.nearest", &[], 1, 1),
    (0x9F, "f64.sqrt", &[], 1, 1),
    (0xA0, "f64.add", &[], 2, 1),
    (0xA1, "f64.sub", &[], 2, 1),
    (0xA2, "f64.mul", &[], 2, 1),
    (0xA3, "f64.div", &[], 2, 1),
    (0xA4, "f64.min", &[], 2, 1),
    (0xA5, "f64.max", &[], 2, 1),
    (0xA6, "f64.copysign", &[], 2, 1),
];

/// §5.4 numeric conversions, including sign extension (`0xC0`-`0xC4`).
const CONVERSION: &[Row] = &[
    (0xA7, "i32.wrap_i64", &[], 1, 1),
    (0xA8, "i32.trunc_f32_s", &[], 1, 1),
    (0xA9, "i32.trunc_f32_u", &[], 1, 1),
    (0xAA, "i32.trunc_f64_s", &[], 1, 1),
    (0xAB, "i32.trunc_f64_u", &[], 1, 1),
    (0xAC, "i64.extend_i32_s", &[], 1, 1),
    (0xAD, "i64.extend_i32_u", &[], 1, 1),
    (0xAE, "i64.trunc_f32_s", &[], 1, 1),
    (0xAF, "i64.trunc_f32_u", &[], 1, 1),
    (0xB0, "i64.trunc_f64_s", &[], 1, 1),
    (0xB1, "i64.trunc_f64_u", &[], 1, 1),
    (0xB2, "f32.convert_i32_s", &[], 1, 1),
    (0xB3, "f32.convert_i32_u", &[], 1, 1),
    (0xB4, "f32.convert_i64_s", &[], 1, 1),
    (0xB5, "f32.convert_i64_u", &[], 1, 1),
    (0xB6, "f32.demote_f64", &[], 1, 1),
    (0xB7, "f64.convert_i32_s", &[], 1, 1),
    (0xB8, "f64.convert_i32_u", &[], 1, 1),
    (0xB9, "f64.convert_i64_s", &[], 1, 1),
    (0xBA, "f64.convert_i64_u", &[], 1, 1),
    (0xBB, "f64.promote_f32", &[], 1, 1),
    (0xBC, "i32.reinterpret_f32", &[], 1, 1),
    (0xBD, "i64.reinterpret_f64", &[], 1, 1),
    (0xBE, "f32.reinterpret_i32", &[], 1, 1),
    (0xBF, "f64.reinterpret_i64", &[], 1, 1),
    (0xC0, "i32.extend8_s", &[], 1, 1),
    (0xC1, "i32.extend16_s", &[], 1, 1),
    (0xC2, "i64.extend8_s", &[], 1, 1),
    (0xC3, "i64.extend16_s", &[], 1, 1),
    (0xC4, "i64.extend32_s", &[], 1, 1),
];

/// §5.4 reference instructions that the crate lists.
const REFERENCE: &[Row] = &[(0xD2, "ref.func", &["funcidx"], 0, 1)];

/// Each group with the `category` string the crate gives it.
const SINGLE_BYTE: &[(&str, &[Row])] = &[
    ("control", CONTROL),
    ("parametric", PARAMETRIC),
    ("variable", VARIABLE),
    ("table", TABLE),
    ("memory", MEMORY),
    ("numeric_i32", NUMERIC_I32),
    ("numeric_i64", NUMERIC_I64),
    ("numeric_f32", NUMERIC_F32),
    ("numeric_f64", NUMERIC_F64),
    ("conversion", CONVERSION),
    ("reference", REFERENCE),
];

/// Single-byte instructions the specification defines and the crate lacks.
/// `ref.null` and `ref.is_null` are decoded by hand by the crates that use
/// them.
const LACKS_SINGLE_BYTE: &[(u8, &str)] = &[
    (0xD0, "ref.null"),
    (0xD1, "ref.is_null"),
    (0xD3, "ref.eq"),
    (0xD4, "ref.as_non_null"),
    (0xD5, "br_on_null"),
    (0xD6, "br_on_non_null"),
];

#[test]
fn every_single_byte_opcode_matches_the_specification() {
    let mut transcribed = 0;
    for byte in 0..=u8::MAX {
        let row = SINGLE_BYTE.iter().find_map(|(category, rows)| {
            rows.iter().find(|r| r.0 == byte).map(|r| (*category, *r))
        });
        let actual = get_opcode(byte);
        match row {
            None => assert!(
                actual.is_none(),
                "0x{byte:02X} is in the crate ({actual:?}) but not transcribed"
            ),
            Some((category, (_, name, immediates, pop, push))) => {
                let info = actual.unwrap_or_else(|| panic!("0x{byte:02X} {name} is missing"));
                let immediates: &[&str] =
                    if CUSTOM_DECODED.contains(&name) { &[] } else { immediates };
                assert_eq!(
                    (info.name, info.opcode, info.category, info.immediates),
                    (name, byte, category, immediates),
                    "0x{byte:02X}"
                );
                assert_eq!((info.stack_pop, info.stack_push), (pop, push), "{name} operands");
                assert_eq!(get_opcode_by_name(name).map(|i| i.opcode), Some(byte), "{name}");
                transcribed += 1;
            }
        }
    }
    let rows: usize = SINGLE_BYTE.iter().map(|(_, rows)| rows.len()).sum();
    assert_eq!(transcribed, rows, "a byte is transcribed twice");
    assert_eq!(OPCODES.len(), rows, "the crate lists a byte twice");
}

#[test]
fn what_the_crate_lacks_is_really_absent() {
    for &(byte, name) in LACKS_SINGLE_BYTE {
        assert!(get_opcode(byte).is_none(), "0x{byte:02X} {name} is now in the crate");
        assert!(get_opcode_by_name(name).is_none(), "{name} is now in the crate");
    }
    // A prefix byte is not an instruction on its own.
    for prefix in [0xFB, 0xFC, 0xFD, 0xFE] {
        assert!(get_opcode(prefix).is_none(), "0x{prefix:02X} is a prefix");
    }
}

// ── The 0xFB (GC) and 0xFC (miscellaneous) prefixes ─────────────────────────
//
// Each instruction is the prefix byte, a `u32` sub-opcode, then immediates.
// The immediates are listed in the order they appear in the binary.

/// (sub-opcode, text-format name, immediates)
type Prefixed = (u32, &'static str, &'static [&'static str]);

/// GC proposal, `MVP.md`, "Binary Format / Instructions". `ref.test` and
/// `ref.cast` have a second opcode each for a nullable target.
const GC: &[Prefixed] = &[
    (0x00, "struct.new", &["typeidx"]),
    (0x01, "struct.new_default", &["typeidx"]),
    (0x02, "struct.get", &["typeidx", "fieldidx"]),
    (0x03, "struct.get_s", &["typeidx", "fieldidx"]),
    (0x04, "struct.get_u", &["typeidx", "fieldidx"]),
    (0x05, "struct.set", &["typeidx", "fieldidx"]),
    (0x06, "array.new", &["typeidx"]),
    (0x07, "array.new_default", &["typeidx"]),
    (0x08, "array.new_fixed", &["typeidx", "u32"]),
    (0x09, "array.new_data", &["typeidx", "dataidx"]),
    (0x0A, "array.new_elem", &["typeidx", "elemidx"]),
    (0x0B, "array.get", &["typeidx"]),
    (0x0C, "array.get_s", &["typeidx"]),
    (0x0D, "array.get_u", &["typeidx"]),
    (0x0E, "array.set", &["typeidx"]),
    (0x0F, "array.len", &[]),
    (0x10, "array.fill", &["typeidx"]),
    (0x11, "array.copy", &["typeidx", "typeidx"]),
    (0x12, "array.init_data", &["typeidx", "dataidx"]),
    (0x13, "array.init_elem", &["typeidx", "elemidx"]),
    (0x14, "ref.test", &["heaptype"]),
    (0x15, "ref.test", &["heaptype"]),
    (0x16, "ref.cast", &["heaptype"]),
    (0x17, "ref.cast", &["heaptype"]),
    (0x18, "br_on_cast", &["castflags", "labelidx", "heaptype", "heaptype"]),
    (0x19, "br_on_cast_fail", &["castflags", "labelidx", "heaptype", "heaptype"]),
    (0x1A, "any.convert_extern", &[]),
    (0x1B, "extern.convert_any", &[]),
    (0x1C, "ref.i31", &[]),
    (0x1D, "i31.get_s", &[]),
    (0x1E, "i31.get_u", &[]),
];

/// Core §5.4: the saturating truncations, bulk memory and table instructions.
const MISC: &[Prefixed] = &[
    (0x00, "i32.trunc_sat_f32_s", &[]),
    (0x01, "i32.trunc_sat_f32_u", &[]),
    (0x02, "i32.trunc_sat_f64_s", &[]),
    (0x03, "i32.trunc_sat_f64_u", &[]),
    (0x04, "i64.trunc_sat_f32_s", &[]),
    (0x05, "i64.trunc_sat_f32_u", &[]),
    (0x06, "i64.trunc_sat_f64_s", &[]),
    (0x07, "i64.trunc_sat_f64_u", &[]),
    (0x08, "memory.init", &["dataidx", "memidx"]),
    (0x09, "data.drop", &["dataidx"]),
    (0x0A, "memory.copy", &["memidx", "memidx"]),
    (0x0B, "memory.fill", &["memidx"]),
    (0x0C, "table.init", &["elemidx", "tableidx"]),
    (0x0D, "elem.drop", &["elemidx"]),
    (0x0E, "table.copy", &["tableidx", "tableidx"]),
    (0x0F, "table.grow", &["tableidx"]),
    (0x10, "table.size", &["tableidx"]),
    (0x11, "table.fill", &["tableidx"]),
];

/// Compare one prefixed family with its transcription, in both directions:
/// every number the transcription lists must name that instruction, every
/// number it does not list must name nothing, and the crate's table must hold
/// exactly as many entries as there are rows.
fn assert_family<Op: Copy + PartialEq + std::fmt::Debug>(
    rows: &[Prefixed],
    table: &[Op],
    from_sub: fn(u32) -> Option<Op>,
    describe: fn(Op) -> Prefixed,
) {
    // Past the one-byte LEB128 range, so nothing hides above it.
    for sub in 0..0x200 {
        let row = rows.iter().find(|r| r.0 == sub);
        match (row, from_sub(sub)) {
            (None, None) => {}
            (None, Some(op)) => panic!("0x{sub:02X} is in the crate ({op:?}) but not transcribed"),
            (Some(row), None) => panic!("0x{sub:02X} {} is missing from the crate", row.1),
            (Some(row), Some(op)) => {
                assert_eq!(describe(op), *row, "sub-opcode 0x{sub:02X}");
                assert!(table.contains(&op), "{op:?} is not listed in the family's table");
            }
        }
    }
    assert_eq!(table.len(), rows.len(), "the table and the transcription differ in length");
}

#[test]
fn every_gc_opcode_matches_the_gc_proposal() {
    assert_eq!(GC_PREFIX, 0xFB);
    assert_family(GC, GC_OPS, GcOp::from_sub_opcode, |op| {
        assert_eq!(op.bytes(), [0xFB, op.sub_opcode()]);
        (u32::from(op.sub_opcode()), op.name(), op.immediates())
    });
    // The two mnemonics that have a nullable twin.
    for (name, plain, null) in [("ref.test", 0x14, 0x15), ("ref.cast", 0x16, 0x17)] {
        let op = GcOp::from_name(name).expect(name);
        assert_eq!((op.sub_opcode(), op.nullable().sub_opcode()), (plain, null), "{name}");
    }
}

#[test]
fn every_miscellaneous_opcode_matches_the_specification() {
    assert_eq!(MISC_PREFIX, 0xFC);
    assert_family(MISC, MISC_OPS, MiscOp::from_sub_opcode, |op| {
        assert_eq!(op.bytes(), [0xFC, op.sub_opcode()]);
        assert_eq!(MiscOp::from_name(op.name()), Some(op));
        (u32::from(op.sub_opcode()), op.name(), op.immediates())
    });
}

// ── Atomics: the 0xFE prefix (threads proposal) ──────────────────────────────

use AtomicOpKind::{Cmpxchg, Fence, Load, Notify, Rmw, Store, Wait};

const I32: Option<ValueType> = Some(ValueType::I32);
const I64: Option<ValueType> = Some(ValueType::I64);

/// (sub-opcode, name, kind, value type, access width in bytes)
///
/// The width is the only alignment validation accepts for an atomic access.
/// `atomic.fence` accesses nothing, hence 0.
#[rustfmt::skip]
const ATOMIC: &[(u8, &str, AtomicOpKind, Option<ValueType>, u32)] = &[
    (0x00, "memory.atomic.notify", Notify, None, 4),
    (0x01, "memory.atomic.wait32", Wait, I32, 4),
    (0x02, "memory.atomic.wait64", Wait, I64, 8),
    (0x03, "atomic.fence", Fence, None, 0),
    (0x10, "i32.atomic.load", Load, I32, 4),
    (0x11, "i64.atomic.load", Load, I64, 8),
    (0x12, "i32.atomic.load8_u", Load, I32, 1),
    (0x13, "i32.atomic.load16_u", Load, I32, 2),
    (0x14, "i64.atomic.load8_u", Load, I64, 1),
    (0x15, "i64.atomic.load16_u", Load, I64, 2),
    (0x16, "i64.atomic.load32_u", Load, I64, 4),
    (0x17, "i32.atomic.store", Store, I32, 4),
    (0x18, "i64.atomic.store", Store, I64, 8),
    (0x19, "i32.atomic.store8", Store, I32, 1),
    (0x1A, "i32.atomic.store16", Store, I32, 2),
    (0x1B, "i64.atomic.store8", Store, I64, 1),
    (0x1C, "i64.atomic.store16", Store, I64, 2),
    (0x1D, "i64.atomic.store32", Store, I64, 4),
    (0x1E, "i32.atomic.rmw.add", Rmw, I32, 4),
    (0x1F, "i64.atomic.rmw.add", Rmw, I64, 8),
    (0x20, "i32.atomic.rmw8.add_u", Rmw, I32, 1),
    (0x21, "i32.atomic.rmw16.add_u", Rmw, I32, 2),
    (0x22, "i64.atomic.rmw8.add_u", Rmw, I64, 1),
    (0x23, "i64.atomic.rmw16.add_u", Rmw, I64, 2),
    (0x24, "i64.atomic.rmw32.add_u", Rmw, I64, 4),
    (0x25, "i32.atomic.rmw.sub", Rmw, I32, 4),
    (0x26, "i64.atomic.rmw.sub", Rmw, I64, 8),
    (0x27, "i32.atomic.rmw8.sub_u", Rmw, I32, 1),
    (0x28, "i32.atomic.rmw16.sub_u", Rmw, I32, 2),
    (0x29, "i64.atomic.rmw8.sub_u", Rmw, I64, 1),
    (0x2A, "i64.atomic.rmw16.sub_u", Rmw, I64, 2),
    (0x2B, "i64.atomic.rmw32.sub_u", Rmw, I64, 4),
    (0x2C, "i32.atomic.rmw.and", Rmw, I32, 4),
    (0x2D, "i64.atomic.rmw.and", Rmw, I64, 8),
    (0x2E, "i32.atomic.rmw8.and_u", Rmw, I32, 1),
    (0x2F, "i32.atomic.rmw16.and_u", Rmw, I32, 2),
    (0x30, "i64.atomic.rmw8.and_u", Rmw, I64, 1),
    (0x31, "i64.atomic.rmw16.and_u", Rmw, I64, 2),
    (0x32, "i64.atomic.rmw32.and_u", Rmw, I64, 4),
    (0x33, "i32.atomic.rmw.or", Rmw, I32, 4),
    (0x34, "i64.atomic.rmw.or", Rmw, I64, 8),
    (0x35, "i32.atomic.rmw8.or_u", Rmw, I32, 1),
    (0x36, "i32.atomic.rmw16.or_u", Rmw, I32, 2),
    (0x37, "i64.atomic.rmw8.or_u", Rmw, I64, 1),
    (0x38, "i64.atomic.rmw16.or_u", Rmw, I64, 2),
    (0x39, "i64.atomic.rmw32.or_u", Rmw, I64, 4),
    (0x3A, "i32.atomic.rmw.xor", Rmw, I32, 4),
    (0x3B, "i64.atomic.rmw.xor", Rmw, I64, 8),
    (0x3C, "i32.atomic.rmw8.xor_u", Rmw, I32, 1),
    (0x3D, "i32.atomic.rmw16.xor_u", Rmw, I32, 2),
    (0x3E, "i64.atomic.rmw8.xor_u", Rmw, I64, 1),
    (0x3F, "i64.atomic.rmw16.xor_u", Rmw, I64, 2),
    (0x40, "i64.atomic.rmw32.xor_u", Rmw, I64, 4),
    (0x41, "i32.atomic.rmw.xchg", Rmw, I32, 4),
    (0x42, "i64.atomic.rmw.xchg", Rmw, I64, 8),
    (0x43, "i32.atomic.rmw8.xchg_u", Rmw, I32, 1),
    (0x44, "i32.atomic.rmw16.xchg_u", Rmw, I32, 2),
    (0x45, "i64.atomic.rmw8.xchg_u", Rmw, I64, 1),
    (0x46, "i64.atomic.rmw16.xchg_u", Rmw, I64, 2),
    (0x47, "i64.atomic.rmw32.xchg_u", Rmw, I64, 4),
    (0x48, "i32.atomic.rmw.cmpxchg", Cmpxchg, I32, 4),
    (0x49, "i64.atomic.rmw.cmpxchg", Cmpxchg, I64, 8),
    (0x4A, "i32.atomic.rmw8.cmpxchg_u", Cmpxchg, I32, 1),
    (0x4B, "i32.atomic.rmw16.cmpxchg_u", Cmpxchg, I32, 2),
    (0x4C, "i64.atomic.rmw8.cmpxchg_u", Cmpxchg, I64, 1),
    (0x4D, "i64.atomic.rmw16.cmpxchg_u", Cmpxchg, I64, 2),
    (0x4E, "i64.atomic.rmw32.cmpxchg_u", Cmpxchg, I64, 4),
];

#[test]
fn every_atomic_opcode_matches_the_threads_proposal() {
    for sub in 0..=u8::MAX {
        match ATOMIC.iter().find(|r| r.0 == sub) {
            None => assert!(get_atomic_op(sub).is_none(), "0xFE 0x{sub:02X} is not transcribed"),
            Some(&(_, name, kind, value_type, width)) => {
                let op = get_atomic_op(sub).unwrap_or_else(|| panic!("{name} is missing"));
                assert_eq!(
                    (op.name, op.kind, op.value_type, op.natural_align),
                    (name, kind, value_type, width),
                    "0xFE 0x{sub:02X}"
                );
                assert_eq!(get_atomic_op_by_name(name).map(|o| o.sub_opcode), Some(sub));
            }
        }
    }
    assert_eq!(ATOMIC_OPS.len(), ATOMIC.len(), "a sub-opcode is listed twice");
}

// ── Vector instructions: the 0xFD prefix (Core §5.4, relaxed SIMD) ───────────
//
// Listed in the specification's order, which is not numeric order.

#[rustfmt::skip]
const SIMD: &[(u32, &str)] = &[
    // Loads and stores.
    (0, "v128.load"), (1, "v128.load8x8_s"), (2, "v128.load8x8_u"),
    (3, "v128.load16x4_s"), (4, "v128.load16x4_u"), (5, "v128.load32x2_s"),
    (6, "v128.load32x2_u"), (7, "v128.load8_splat"), (8, "v128.load16_splat"),
    (9, "v128.load32_splat"), (10, "v128.load64_splat"), (92, "v128.load32_zero"),
    (93, "v128.load64_zero"), (11, "v128.store"), (84, "v128.load8_lane"),
    (85, "v128.load16_lane"), (86, "v128.load32_lane"), (87, "v128.load64_lane"),
    (88, "v128.store8_lane"), (89, "v128.store16_lane"), (90, "v128.store32_lane"),
    (91, "v128.store64_lane"),
    // Constant, shuffle, lanes, swizzle and splats.
    (12, "v128.const"), (13, "i8x16.shuffle"), (21, "i8x16.extract_lane_s"),
    (22, "i8x16.extract_lane_u"), (23, "i8x16.replace_lane"), (24, "i16x8.extract_lane_s"),
    (25, "i16x8.extract_lane_u"), (26, "i16x8.replace_lane"), (27, "i32x4.extract_lane"),
    (28, "i32x4.replace_lane"), (29, "i64x2.extract_lane"), (30, "i64x2.replace_lane"),
    (31, "f32x4.extract_lane"), (32, "f32x4.replace_lane"), (33, "f64x2.extract_lane"),
    (34, "f64x2.replace_lane"), (14, "i8x16.swizzle"), (15, "i8x16.splat"),
    (16, "i16x8.splat"), (17, "i32x4.splat"), (18, "i64x2.splat"), (19, "f32x4.splat"),
    (20, "f64x2.splat"),
    // Integer comparisons.
    (35, "i8x16.eq"), (36, "i8x16.ne"), (37, "i8x16.lt_s"), (38, "i8x16.lt_u"),
    (39, "i8x16.gt_s"), (40, "i8x16.gt_u"), (41, "i8x16.le_s"), (42, "i8x16.le_u"),
    (43, "i8x16.ge_s"), (44, "i8x16.ge_u"), (45, "i16x8.eq"), (46, "i16x8.ne"),
    (47, "i16x8.lt_s"), (48, "i16x8.lt_u"), (49, "i16x8.gt_s"), (50, "i16x8.gt_u"),
    (51, "i16x8.le_s"), (52, "i16x8.le_u"), (53, "i16x8.ge_s"), (54, "i16x8.ge_u"),
    (55, "i32x4.eq"), (56, "i32x4.ne"), (57, "i32x4.lt_s"), (58, "i32x4.lt_u"),
    (59, "i32x4.gt_s"), (60, "i32x4.gt_u"), (61, "i32x4.le_s"), (62, "i32x4.le_u"),
    (63, "i32x4.ge_s"), (64, "i32x4.ge_u"), (214, "i64x2.eq"), (215, "i64x2.ne"),
    (216, "i64x2.lt_s"), (217, "i64x2.gt_s"), (218, "i64x2.le_s"), (219, "i64x2.ge_s"),
    // Float comparisons.
    (65, "f32x4.eq"), (66, "f32x4.ne"), (67, "f32x4.lt"), (68, "f32x4.gt"),
    (69, "f32x4.le"), (70, "f32x4.ge"), (71, "f64x2.eq"), (72, "f64x2.ne"),
    (73, "f64x2.lt"), (74, "f64x2.gt"), (75, "f64x2.le"), (76, "f64x2.ge"),
    // Bitwise.
    (77, "v128.not"), (78, "v128.and"), (79, "v128.andnot"), (80, "v128.or"),
    (81, "v128.xor"), (82, "v128.bitselect"), (83, "v128.any_true"),
    // i8x16.
    (96, "i8x16.abs"), (97, "i8x16.neg"), (98, "i8x16.popcnt"), (99, "i8x16.all_true"),
    (100, "i8x16.bitmask"), (101, "i8x16.narrow_i16x8_s"), (102, "i8x16.narrow_i16x8_u"),
    (107, "i8x16.shl"), (108, "i8x16.shr_s"), (109, "i8x16.shr_u"), (110, "i8x16.add"),
    (111, "i8x16.add_sat_s"), (112, "i8x16.add_sat_u"), (113, "i8x16.sub"),
    (114, "i8x16.sub_sat_s"), (115, "i8x16.sub_sat_u"), (118, "i8x16.min_s"),
    (119, "i8x16.min_u"), (120, "i8x16.max_s"), (121, "i8x16.max_u"), (123, "i8x16.avgr_u"),
    // i16x8.
    (124, "i16x8.extadd_pairwise_i8x16_s"), (125, "i16x8.extadd_pairwise_i8x16_u"),
    (128, "i16x8.abs"), (129, "i16x8.neg"), (130, "i16x8.q15mulr_sat_s"),
    (131, "i16x8.all_true"), (132, "i16x8.bitmask"), (133, "i16x8.narrow_i32x4_s"),
    (134, "i16x8.narrow_i32x4_u"), (135, "i16x8.extend_low_i8x16_s"),
    (136, "i16x8.extend_high_i8x16_s"), (137, "i16x8.extend_low_i8x16_u"),
    (138, "i16x8.extend_high_i8x16_u"), (139, "i16x8.shl"), (140, "i16x8.shr_s"),
    (141, "i16x8.shr_u"), (142, "i16x8.add"), (143, "i16x8.add_sat_s"),
    (144, "i16x8.add_sat_u"), (145, "i16x8.sub"), (146, "i16x8.sub_sat_s"),
    (147, "i16x8.sub_sat_u"), (149, "i16x8.mul"), (150, "i16x8.min_s"),
    (151, "i16x8.min_u"), (152, "i16x8.max_s"), (153, "i16x8.max_u"), (155, "i16x8.avgr_u"),
    (156, "i16x8.extmul_low_i8x16_s"), (157, "i16x8.extmul_high_i8x16_s"),
    (158, "i16x8.extmul_low_i8x16_u"), (159, "i16x8.extmul_high_i8x16_u"),
    // i32x4.
    (126, "i32x4.extadd_pairwise_i16x8_s"), (127, "i32x4.extadd_pairwise_i16x8_u"),
    (160, "i32x4.abs"), (161, "i32x4.neg"), (163, "i32x4.all_true"), (164, "i32x4.bitmask"),
    (167, "i32x4.extend_low_i16x8_s"), (168, "i32x4.extend_high_i16x8_s"),
    (169, "i32x4.extend_low_i16x8_u"), (170, "i32x4.extend_high_i16x8_u"),
    (171, "i32x4.shl"), (172, "i32x4.shr_s"), (173, "i32x4.shr_u"), (174, "i32x4.add"),
    (177, "i32x4.sub"), (181, "i32x4.mul"), (182, "i32x4.min_s"), (183, "i32x4.min_u"),
    (184, "i32x4.max_s"), (185, "i32x4.max_u"), (186, "i32x4.dot_i16x8_s"),
    (188, "i32x4.extmul_low_i16x8_s"), (189, "i32x4.extmul_high_i16x8_s"),
    (190, "i32x4.extmul_low_i16x8_u"), (191, "i32x4.extmul_high_i16x8_u"),
    // i64x2.
    (192, "i64x2.abs"), (193, "i64x2.neg"), (195, "i64x2.all_true"), (196, "i64x2.bitmask"),
    (199, "i64x2.extend_low_i32x4_s"), (200, "i64x2.extend_high_i32x4_s"),
    (201, "i64x2.extend_low_i32x4_u"), (202, "i64x2.extend_high_i32x4_u"),
    (203, "i64x2.shl"), (204, "i64x2.shr_s"), (205, "i64x2.shr_u"), (206, "i64x2.add"),
    (209, "i64x2.sub"), (213, "i64x2.mul"),
    (220, "i64x2.extmul_low_i32x4_s"), (221, "i64x2.extmul_high_i32x4_s"),
    (222, "i64x2.extmul_low_i32x4_u"), (223, "i64x2.extmul_high_i32x4_u"),
    // f32x4.
    (103, "f32x4.ceil"), (104, "f32x4.floor"), (105, "f32x4.trunc"), (106, "f32x4.nearest"),
    (224, "f32x4.abs"), (225, "f32x4.neg"), (227, "f32x4.sqrt"), (228, "f32x4.add"),
    (229, "f32x4.sub"), (230, "f32x4.mul"), (231, "f32x4.div"), (232, "f32x4.min"),
    (233, "f32x4.max"), (234, "f32x4.pmin"), (235, "f32x4.pmax"),
    // f64x2.
    (116, "f64x2.ceil"), (117, "f64x2.floor"), (122, "f64x2.trunc"), (148, "f64x2.nearest"),
    (236, "f64x2.abs"), (237, "f64x2.neg"), (239, "f64x2.sqrt"), (240, "f64x2.add"),
    (241, "f64x2.sub"), (242, "f64x2.mul"), (243, "f64x2.div"), (244, "f64x2.min"),
    (245, "f64x2.max"), (246, "f64x2.pmin"), (247, "f64x2.pmax"),
    // Conversions.
    (248, "i32x4.trunc_sat_f32x4_s"), (249, "i32x4.trunc_sat_f32x4_u"),
    (250, "f32x4.convert_i32x4_s"), (251, "f32x4.convert_i32x4_u"),
    (252, "i32x4.trunc_sat_f64x2_s_zero"), (253, "i32x4.trunc_sat_f64x2_u_zero"),
    (254, "f64x2.convert_low_i32x4_s"), (255, "f64x2.convert_low_i32x4_u"),
    (94, "f32x4.demote_f64x2_zero"), (95, "f64x2.promote_low_f32x4"),
    // Relaxed SIMD proposal.
    (0x100, "i8x16.relaxed_swizzle"),
    (0x105, "f32x4.relaxed_madd"), (0x106, "f32x4.relaxed_nmadd"),
    (0x107, "f64x2.relaxed_madd"), (0x108, "f64x2.relaxed_nmadd"),
    (0x109, "i8x16.relaxed_laneselect"), (0x10A, "i16x8.relaxed_laneselect"),
    (0x10B, "i32x4.relaxed_laneselect"), (0x10C, "i64x2.relaxed_laneselect"),
    (0x10D, "f32x4.relaxed_min"), (0x10E, "f32x4.relaxed_max"),
    (0x10F, "f64x2.relaxed_min"), (0x110, "f64x2.relaxed_max"),
    (0x111, "i16x8.relaxed_q15mulr_s"),
    (0x112, "i16x8.relaxed_dot_i8x16_i7x16_s"),
    (0x113, "i32x4.relaxed_dot_i8x16_i7x16_add_s"),
];

/// Relaxed SIMD instructions the crate lacks.
const LACKS_SIMD: &[(u32, &str)] = &[
    (0x101, "i32x4.relaxed_trunc_f32x4_s"),
    (0x102, "i32x4.relaxed_trunc_f32x4_u"),
    (0x103, "i32x4.relaxed_trunc_f64x2_s_zero"),
    (0x104, "i32x4.relaxed_trunc_f64x2_u_zero"),
];

#[test]
fn every_vector_opcode_matches_the_specification() {
    // The whole assigned range, with room beyond it.
    for sub in 0..0x400u32 {
        match SIMD.iter().find(|r| r.0 == sub) {
            None => assert!(get_simd_op(sub).is_none(), "0xFD {sub} is not transcribed"),
            Some(&(_, name)) => {
                let op = get_simd_op(sub).unwrap_or_else(|| panic!("{name} is missing"));
                assert_eq!(op.name, name, "0xFD {sub}");
                assert_eq!(get_simd_op_by_name(name).map(|o| o.sub_opcode), Some(sub), "{name}");
            }
        }
    }
    assert_eq!(SIMD_OPS.len(), SIMD.len(), "a sub-opcode is listed twice");
    for &(sub, name) in LACKS_SIMD {
        assert!(get_simd_op(sub).is_none(), "{name} is now in the crate");
        assert!(get_simd_op_by_name(name).is_none(), "{name} is now in the crate");
    }
}

/// The executor dispatches on `SimdOpInfo::kind`, so a row whose name and byte
/// are right but whose `kind` belongs to another instruction is still wrong.
/// `kind` is this repository's own enum, so there is nothing to transcribe.
/// Instead, each variant must **spell its instruction**: the operation after
/// the dot, plus, where one operation exists for several lane shapes, a shape
/// written after it or before its `_s`/`_u` suffix. And no two instructions
/// may share a variant.
///
/// ```text
///   i32x4.lt_s             LtS            operation
///   i8x16.lt_s             LtSI8x16       operation, shape
///   i8x16.add_sat_s        AddSatI8x16S   operation, shape, sign
///   i64x2.extmul_low_i32x4_s
///                          ExtmulLowI64x2S   own shape replaces the source's
/// ```
#[test]
fn every_vector_kind_spells_its_instruction() {
    let squash = |s: &str| s.replace(['_', '.'], "").to_lowercase();
    let mut seen = HashSet::new();
    for op in SIMD_OPS {
        let (shape, operation) = op.name.split_once('.').expect("shape.operation");
        let kind = format!("{:?}", op.kind).to_lowercase();
        let mut spellings = vec![squash(operation), squash(&format!("{operation}{shape}"))];
        if let Some((stem, sign)) = operation.rsplit_once('_') {
            if sign == "s" || sign == "u" {
                spellings.push(squash(&format!("{stem}{shape}{sign}")));
                if let Some((stem, _source_shape)) = stem.rsplit_once('_') {
                    spellings.push(squash(&format!("{stem}{shape}{sign}")));
                }
            }
        }
        assert!(spellings.contains(&kind), "{}: kind {:?}", op.name, op.kind);
        assert!(seen.insert(kind), "{}: kind {:?} is used twice", op.name, op.kind);
    }
}
