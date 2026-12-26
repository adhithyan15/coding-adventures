//! # The GC struct opcodes this crate emits agree with V8
//!
//! The WebAssembly GC proposal's binary grammar numbers the `0xFB`-prefixed
//! struct accessors like this:
//!
//! ```text
//!   0xFB 0x00  struct.new          0xFB 0x03  struct.get_s
//!   0xFB 0x01  struct.new_default  0xFB 0x04  struct.get_u
//!   0xFB 0x02  struct.get          0xFB 0x05  struct.set
//! ```
//!
//! This crate used to emit `struct.set` as `0xFB 0x04`. Every in-repo decoder
//! (`wasm-execution`, `wasm-validator`, `wasm-wast-parser`) used the same
//! wrong number, so every round trip inside the repository passed. V8 read
//! each of those `struct.set`s as `struct.get_u` and rejected the module:
//!
//! ```text
//! struct.get_u: Immediate field 0 of type 1 has non-packed type anyref.
//! Use struct.get instead.
//! ```
//!
//! An encoder and decoder written together can share a bug that every round
//! trip hides. So the expected bytes below do NOT come from this crate or
//! any other in-repo decoder. They are a complete module that Node
//! v22.24.0 (V8 12.4.254.21-node.57) accepts. They were checked like this:
//!
//! ```text
//! const m = new Uint8Array([<V8_ACCEPTED>]);
//! WebAssembly.validate(m)                                  // true
//! new WebAssembly.Instance(new WebAssembly.Module(m))
//!   .exports.main()                                        // 1
//! ```
//!
//! As a negative control, the same bytes with the `struct.set` sub-opcode
//! changed back to `0x04` give `false`, and `new WebAssembly.Module(...)`
//! reports the `struct.get_u ... non-packed type anyref` error above. If
//! this test ever has to change, check the new bytes against an engine
//! outside this repository the same way, and record how.
//!
//! The module is the shape `iir-to-wasm` produces for a cons cell: one
//! `$LispyPair` struct with two mutable `anyref` fields, built with
//! `struct.new`, mutated with `struct.set` and read back with `struct.get`.

use wasm_module_encoder::{encode_gc_instruction, encode_module, GcInstruction};
use wasm_types::{
    Export, ExternalKind, FieldType, FuncType, FunctionBody, StructType, ValueType, WasmModule,
};

/// Builds `(func (export "main") (result i32) ...)` over
/// `(type $LispyPair (struct (field (mut anyref)) (field (mut anyref))))`:
///
/// ```text
/// (local $p (ref null $LispyPair))
/// (local.set $p (struct.new $LispyPair (ref.i31 (i32.const 7))
///                                      (ref.i31 (i32.const 9))))
/// (struct.set $LispyPair 0 (local.get $p) (ref.i31 (i32.const 42)))
/// (ref.test (ref i31) (struct.get $LispyPair 0 (local.get $p)))
/// ```
///
/// Type 0 is the function type and type 1 the struct, because this crate's
/// type section lists function types before struct types.
fn cons_cell_module() -> WasmModule {
    const PAIR: u32 = 1;
    let mut code = Vec::new();
    let gc = |code: &mut Vec<u8>, instr: GcInstruction| encode_gc_instruction(code, &instr);

    code.extend([0x41, 0x07]); // i32.const 7
    gc(&mut code, GcInstruction::I31New);
    code.extend([0x41, 0x09]); // i32.const 9
    gc(&mut code, GcInstruction::I31New);
    gc(&mut code, GcInstruction::StructNew(PAIR));
    code.extend([0x21, 0x00]); // local.set 0

    code.extend([0x20, 0x00]); // local.get 0
    code.extend([0x41, 0x2A]); // i32.const 42
    gc(&mut code, GcInstruction::I31New);
    gc(&mut code, GcInstruction::StructSet(PAIR, 0));

    code.extend([0x20, 0x00]); // local.get 0
    gc(&mut code, GcInstruction::StructGet(PAIR, 0));
    // ref.test with the abstract heap type `i31` (0x6C), written by hand:
    // `GcInstruction::RefTest` takes a type index, which is encoded as s33
    // (index 0x6C would be the two bytes `EC 00`, not the type `i31`).
    code.extend([0xFB, 0x14, 0x6C]);
    code.push(0x0B); // end

    WasmModule {
        types: vec![FuncType {
            params: vec![],
            results: vec![ValueType::I32],
        }],
        struct_types: vec![StructType {
            fields: vec![
                FieldType::plain(ValueType::Anyref, true),
                FieldType::plain(ValueType::Anyref, true),
            ],
        }],
        functions: vec![0],
        exports: vec![Export {
            name: "main".to_string(),
            kind: ExternalKind::Function,
            index: 0,
        }],
        code: vec![FunctionBody {
            locals: vec![ValueType::StructRef(PAIR)],
            code,
        }],
        ..Default::default()
    }
}

/// The module above, as V8 accepts it. See the file's doc comment for how
/// these bytes were checked.
#[rustfmt::skip]
const V8_ACCEPTED: &[u8] = &[
    0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00,       // magic, version 1
    0x01, 0x0D, 0x02,                                     // type section, 2 types
    0x60, 0x00, 0x01, 0x7F,                               //   0: func [] -> [i32]
    0x50, 0x00, 0x5F, 0x02, 0x6E, 0x01, 0x6E, 0x01,       //   1: sub struct (mut anyref) (mut anyref)
    0x03, 0x02, 0x01, 0x00,                               // function section: func 0 has type 0
    0x07, 0x08, 0x01, 0x04, 0x6D, 0x61, 0x69, 0x6E, 0x00, 0x00, // export "main" = func 0
    0x0A, 0x27, 0x01, 0x25,                               // code section, 1 body of 37 bytes
    0x01, 0x01, 0x63, 0x01,                               //   1 local of (ref null 1)
    0x41, 0x07, 0xFB, 0x1C,                               //   i32.const 7, ref.i31
    0x41, 0x09, 0xFB, 0x1C,                               //   i32.const 9, ref.i31
    0xFB, 0x00, 0x01,                                     //   struct.new 1
    0x21, 0x00,                                           //   local.set 0
    0x20, 0x00,                                           //   local.get 0
    0x41, 0x2A, 0xFB, 0x1C,                               //   i32.const 42, ref.i31
    0xFB, 0x05, 0x01, 0x00,                               //   struct.set 1 0
    0x20, 0x00,                                           //   local.get 0
    0xFB, 0x02, 0x01, 0x00,                               //   struct.get 1 0
    0xFB, 0x14, 0x6C,                                     //   ref.test (ref i31)
    0x0B,                                                 //   end
];

#[test]
fn gc_struct_opcodes_match_v8() {
    let bytes = encode_module(&cons_cell_module()).expect("module encodes");
    assert_eq!(
        bytes, V8_ACCEPTED,
        "encoder output differs from the module V8 accepts"
    );
}

/// Each struct accessor on its own, against the spec's numbers. Only the
/// three this crate can emit are checked: `struct.get_s`/`struct.get_u`/
/// `struct.new_default` have no `GcInstruction` variant.
#[test]
fn each_struct_accessor_uses_the_spec_sub_opcode() {
    let cases = [
        (GcInstruction::StructNew(1), vec![0xFB, 0x00, 0x01]),
        (GcInstruction::StructGet(1, 0), vec![0xFB, 0x02, 0x01, 0x00]),
        (GcInstruction::StructSet(1, 0), vec![0xFB, 0x05, 0x01, 0x00]),
    ];
    for (instr, expected) in cases {
        let mut code = Vec::new();
        encode_gc_instruction(&mut code, &instr);
        assert_eq!(code, expected, "{instr:?}");
    }
}
