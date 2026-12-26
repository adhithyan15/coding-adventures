//! # Section ids, transcribed from the specification (LANG110 SM20a)
//!
//! §5.5.2 of the WebAssembly Core Specification numbers the sections. The
//! machine's binary reader is written separately from the back end's writer,
//! so the check that means something is a module assembled **by hand from the
//! specification**, one section per id, and read back through the machine.
//!
//! The tag section (id 13) is not listed: the binary reader does not read it,
//! and no back end here writes it.

use wasm_runtime::WasmRuntime;

#[rustfmt::skip]
const MODULE: &[u8] = &[
    0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // §5.5.16 magic, version
    0, 3, 1, b'n', 0xAA,                 // id 0  custom: name "n"
    1, 4, 1, 0x60, 0, 0,                 // id 1  type: [] -> []
    2, 7, 1, 1, b'm', 1, b'f', 0x00, 0,  // id 2  import: m.f, func type 0
    3, 2, 1, 0,                          // id 3  function: type 0
    4, 4, 1, 0x70, 0x00, 1,              // id 4  table: funcref, min 1
    5, 3, 1, 0x00, 1,                    // id 5  memory: min 1 page
    6, 6, 1, 0x7F, 0x00, 0x41, 7, 0x0B,  // id 6  global: const i32 7
    7, 5, 1, 1, b'g', 0x00, 1,           // id 7  export: "g" = func 1
    8, 1, 1,                             // id 8  start: func 1
    9, 7, 1, 0x00, 0x41, 0, 0x0B, 1, 1,  // id 9  element: table 0 at 0, [func 1]
    12, 1, 1,                            // id 12 data count: 1
    10, 4, 1, 2, 0, 0x0B,                // id 10 code: no locals, end
    11, 7, 1, 0x00, 0x41, 0, 0x0B, 1, 42, // id 11 data: memory 0 at 0, [42]
];

#[test]
fn every_section_id_is_read_as_the_specification_numbers_it() {
    let module = WasmRuntime::new().load(MODULE).expect("a well-formed module");
    assert_eq!(module.customs.len(), 1);
    assert_eq!(module.customs[0].name, "n");
    assert_eq!(module.types.len(), 1);
    assert_eq!(module.imports.len(), 1);
    assert_eq!(module.functions, vec![0]);
    assert_eq!(module.tables.len(), 1);
    assert_eq!(module.memories.len(), 1);
    assert_eq!(module.globals.len(), 1);
    assert_eq!(module.exports.len(), 1);
    assert_eq!(module.start, Some(1));
    assert_eq!(module.elements.len(), 1);
    assert!(!module.missing_data_count_section);
    assert_eq!(module.code.len(), 1);
    assert_eq!(module.data.len(), 1);
}
