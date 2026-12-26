//! A reader test on hand-written bytes (#23661).
//!
//! Every byte below is written out from the specification's grammar
//! (`specification/wasm-3.0/5.2-binary.types.spectec` `Bheaptype`,
//! `Breftype`; `5.3-binary.instructions.spectec` `ref.null`, `ref.test`,
//! `Bblocktype`), not produced by any encoder in this repository, and the
//! module is accepted by V8 (Node 22 `WebAssembly.validate`), where it
//! returns 4. A writer and reader that agree on a wrong format cannot make
//! this pass.
//!
//! The type index used is 110, on purpose: 110 is `0x6E`, the byte that
//! means `any`. As an `s33`, index 110 is `EE 00` and the lone byte `6E` is
//! `any`; a reader using unsigned LEB128 cannot tell them apart.

use wasm_opcodes::GcOp;
use std::rc::Rc;
use wasm_execution::{HostFunction, WasmEngineConfig, WasmExecutionEngine, WasmValue};
use wasm_module_parser::WasmModuleParser;
use wasm_types::{FuncType, FunctionBody, ValueType};

/// Function body; see the running total in the comments.
const BODY: &[u8] = &[
    0x00, // no locals
    0xFB, GcOp::StructNewDefault as u8, 0x01, //       struct.new_default 1
    0xFB, GcOp::RefTest as u8, 0x6E, //       ref.test (ref any)              -> 1
    0xFB, GcOp::StructNewDefault as u8, 0x6E, //       struct.new_default 110 (u32 index)
    0xFB, GcOp::RefTest as u8, 0xEE, 0x00, // ref.test (ref 110)              -> 1
    0x6A, //                   i32.add                            2
    0x41, 0x07, 0xFB, GcOp::RefI31 as u8, // ref.i31 (i32.const 7)
    0xFB, GcOp::RefTest as u8, 0xEE, 0x00, // ref.test (ref 110)              -> 0
    0x6A, //                   i32.add                            2
    0xD0, 0xEE, 0x00, //       ref.null 110
    0xD1, //                   ref.is_null                     -> 1
    0x6A, //                   i32.add                            3
    0x02, 0x63, 0xEE, 0x00, // block (result (ref null 110))
    0xD0, 0xEE, 0x00, //         ref.null 110
    0x0B, //                   end
    0xD1, //                   ref.is_null                     -> 1
    0x6A, //                   i32.add                            4
    0x0B, // end
];

fn section(id: u8, payload: &[u8]) -> Vec<u8> {
    // Every payload here is below 16384 bytes: at most two LEB128 bytes.
    let len = payload.len();
    let mut out = vec![id];
    if len < 128 {
        out.push(len as u8);
    } else {
        out.extend([(len & 0x7F) as u8 | 0x80, (len >> 7) as u8]);
    }
    out.extend_from_slice(payload);
    out
}

/// 111 types: the function type `() -> i32` (index 0), 108 empty structs
/// (1..=108), struct 109 `{ (ref any) }` and struct 110 `{ (ref null 110) }`.
/// Each struct is written `0x50 0x00 0x5F fields` (a `sub` with no
/// supertype). The function type comes first because the binary parser here
/// assumes that order.
fn module_bytes() -> Vec<u8> {
    let mut types = vec![111, 0x60, 0x00, 0x01, 0x7F];
    for _ in 0..108 {
        types.extend([0x50, 0x00, 0x5F, 0x00]);
    }
    types.extend([0x50, 0x00, 0x5F, 0x01, 0x64, 0x6E, 0x00]);
    types.extend([0x50, 0x00, 0x5F, 0x01, 0x63, 0xEE, 0x00, 0x00]);
    let mut code = vec![1, BODY.len() as u8];
    code.extend_from_slice(BODY);

    let mut module = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
    module.extend(section(1, &types));
    module.extend(section(3, &[1, 0]));
    module.extend(section(10, &code));
    module
}

#[test]
fn hand_written_heap_types_are_read_as_the_specification_writes_them() {
    let module = WasmModuleParser::parse(&module_bytes()).expect("spec-conforming module parses");

    let field_types: Vec<ValueType> = module
        .struct_types
        .iter()
        .flat_map(|st| st.fields.iter().map(|f| f.storage.widened_type()))
        .collect();
    assert_eq!(field_types, vec![ValueType::NonNullAnyref, ValueType::StructRef(110)]);

    let func_types: Vec<FuncType> = vec![module.types[0].clone()];
    let func_bodies: Vec<Option<FunctionBody>> = module.code.iter().cloned().map(Some).collect();
    let host_functions: Vec<Option<Rc<dyn HostFunction>>> = vec![None];
    let mut engine = WasmExecutionEngine::new(WasmEngineConfig {
        memories: Vec::new(),
        tables: Vec::new(),
        globals: vec![],
        global_types: vec![],
        func_types,
        func_bodies,
        host_functions,
    });
    engine.set_type_section(module.types.clone());
    engine.set_type_subtyping(module.type_subtyping.clone());
    // Flat type-index tables, as `wasm-runtime` builds them for `struct.new`.
    let fields: Vec<_> = (0..111u32)
        .map(|i| {
            module
                .struct_type_at(i)
                .map(|st| st.fields.iter().map(|f| f.storage).collect::<Vec<_>>())
                .unwrap_or_default()
        })
        .collect();
    engine.set_struct_field_counts(fields.iter().map(|f| f.len() as u32).collect());
    engine.set_struct_field_storage(fields);

    let result = engine.call_function(0, &[]).expect("function runs");
    assert_eq!(result, vec![WasmValue::I32(4)]);
}
