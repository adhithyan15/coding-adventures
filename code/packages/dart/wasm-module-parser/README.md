# coding_adventures_wasm_module_parser

Core `.wasm` binary parser for the Dart WebAssembly stack: all twelve
sections (including struct types, shared/64-bit memories and tables,
multi-mode element/data segments, and the data-count section with its
cross-checks), strict LEB128/mutability/limits validation, section
ordering and size checks, and DoS caps on locals and pre-allocation —
mirroring the reference decoder section for section.
