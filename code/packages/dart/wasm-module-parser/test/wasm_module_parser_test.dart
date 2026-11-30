/// Mirror of the reference `wasm-module-parser` test module.
library;

import 'dart:convert';

import 'package:coding_adventures_wasm_leb128/wasm_leb128.dart';
import 'package:coding_adventures_wasm_module_parser/wasm_module_parser.dart';
import 'package:coding_adventures_wasm_types/wasm_types.dart';
import 'package:test/test.dart';

final _parser = WasmModuleParser();

/// Minimal valid WASM module: just the 8-byte header, no sections.
List<int> _minimalModule() => [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

/// Build a section: id + u32leb(size) + payload.
List<int> _makeSection(int id, List<int> payload) =>
    [id, ...encodeUnsigned(payload.length), ...payload];

/// Encode a length-prefixed UTF-8 string.
List<int> _encodeStr(String s) {
  final bytes = utf8.encode(s);
  return [...encodeUnsigned(bytes.length), ...bytes];
}

/// Build a complete WASM module binary: header + sections.
List<int> _wasmWithSections(List<List<int>> sections) =>
    [..._minimalModule(), for (final s in sections) ...s];

/// The `$LispyPair` cons cell: two mutable `anyref` fields.
List<int> _lispyPairStructBytes() => [
      0x50, // sub-type open tag
      0x00, // zero supertypes
      0x5f, // struct composite-type marker
      0x02, // 2 fields
      0x6e, 0x01, // field 0: anyref, mutable
      0x6e, 0x01, // field 1: anyref, mutable
    ];

void main() {
  test('test_minimal_module', () {
    final m = _parser.parse(_minimalModule());
    expect(m.types, isEmpty);
    expect(m.imports, isEmpty);
    expect(m.functions, isEmpty);
    expect(m.tables, isEmpty);
    expect(m.memories, isEmpty);
    expect(m.globals, isEmpty);
    expect(m.exports, isEmpty);
    expect(m.start, isNull);
    expect(m.elements, isEmpty);
    expect(m.code, isEmpty);
    expect(m.data, isEmpty);
    expect(m.customs, isEmpty);
  });

  test('test_type_section', () {
    // One function type (i32,i32) -> i32.
    final payload = [
      0x01, // count = 1
      0x60, // func type tag
      0x02, 0x7f, 0x7f, // 2 params: i32, i32
      0x01, 0x7f, // 1 result: i32
    ];
    final data = _wasmWithSections([_makeSection(1, payload)]);
    final m = _parser.parse(data);
    expect(m.types.length, 1);
    expect(
        m.types[0],
        FuncType(
            params: [ValueType.i32, ValueType.i32], results: [ValueType.i32]));
  });

  test('test_struct_type_section', () {
    // A type section containing only the $LispyPair struct type.
    final payload = [0x01, ..._lispyPairStructBytes()]; // count = 1
    final data = _wasmWithSections([_makeSection(1, payload)]);
    final m = _parser.parse(data);

    expect(m.types, isEmpty, reason: 'no function types in this module');
    expect(m.structTypes.length, 1,
        reason: 'the \$LispyPair struct is recovered');
    final st = m.structTypes[0];
    expect(st.fields.length, 2);
    expect(st.fields[0].storage, const StorageTypeVal(ValueType.anyref));
    expect(st.fields[0].mutable, isTrue);
    expect(st.fields[1].storage, const StorageTypeVal(ValueType.anyref));
    expect(st.fields[1].mutable, isTrue);
  });

  test('test_func_and_struct_types_share_section_with_aligned_indices', () {
    // Two function types FIRST, then the struct type.
    final payload = [
      0x03, // count = 3 (2 func + 1 struct)
      0x60, 0x00, 0x00, // type 0: () -> ()
      0x60, 0x01, 0x7f, 0x01, 0x7e, // type 1: (i32) -> (i64)
      ..._lispyPairStructBytes(), // type 2: $LispyPair
    ];
    final data = _wasmWithSections([_makeSection(1, payload)]);
    final m = _parser.parse(data);

    expect(m.types.length, 2, reason: 'two function types');
    expect(m.types[0], FuncType(params: [], results: []));
    expect(m.types[1],
        FuncType(params: [ValueType.i32], results: [ValueType.i64]));
    expect(m.structTypes.length, 1, reason: 'one struct type');
    expect(m.structTypes[0].fields.length, 2);
  });

  test('test_struct_field_immutable_and_ref_types_roundtrip', () {
    // A struct with an immutable i31ref field and a concrete structref
    // field (`0x63 <typeidx>`) — exercises multi-byte ref decoding.
    final payload = [
      0x01, // count = 1
      0x50, 0x00, 0x5f, // sub-type, 0 supers, struct
      0x02, // 2 fields
      0x6c, 0x00, // field 0: i31ref, immutable
      0x63, 0x00, 0x01, // field 1: (ref null $0), mutable
    ];
    final data = _wasmWithSections([_makeSection(1, payload)]);
    final m = _parser.parse(data);

    final st = m.structTypes[0];
    expect(st.fields[0].storage, const StorageTypeVal(ValueType.i31ref));
    expect(st.fields[0].mutable, isFalse, reason: 'field 0 is immutable');
    expect(st.fields[1].storage, const StorageTypeVal(ValueTypeStructRef(0)));
    expect(st.fields[1].mutable, isTrue, reason: 'field 1 is mutable');
  });

  test('test_struct_field_non_null_concrete_ref_roundtrips', () {
    // `0x64 <typeidx>` — the non-null counterpart to `0x63`.
    final payload = [
      0x01, // count = 1
      0x50, 0x00, 0x5f, // sub-type, 0 supers, struct
      0x02, // 2 fields
      0x64, 0x00, 0x01, // field 0: (ref $0), mutable
      0x64, 0x01, 0x00, // field 1: (ref $1), immutable
    ];
    final data = _wasmWithSections([_makeSection(1, payload)]);
    final m = _parser.parse(data);

    final st = m.structTypes[0];
    expect(st.fields[0].storage,
        const StorageTypeVal(ValueTypeNonNullStructRef(0)));
    expect(st.fields[0].mutable, isTrue);
    expect(st.fields[1].storage,
        const StorageTypeVal(ValueTypeNonNullStructRef(1)));
    expect(st.fields[1].mutable, isFalse);
  });

  test('test_struct_type_bad_marker_is_clean_error', () {
    // 0x50 followed by a non-0x5F composite marker must be a clean Err.
    final payload = [
      0x01, // count = 1
      0x50, 0x00, 0x99, // sub-type, 0 supers, BOGUS marker
    ];
    final data = _wasmWithSections([_makeSection(1, payload)]);
    expect(() => _parser.parse(data), throwsA(isA<WasmParseException>()));
  });

  test('test_struct_supertypes_unsupported_is_clean_error', () {
    // A sub-type that declares a supertype (count != 0) is unsupported.
    final payload = [
      0x01, // count = 1
      0x50, 0x01, 0x00, // sub-type, ONE supertype (idx 0)
      0x5f, 0x00, // struct, 0 fields
    ];
    final data = _wasmWithSections([_makeSection(1, payload)]);
    expect(() => _parser.parse(data), throwsA(isA<WasmParseException>()));
  });

  test('test_truncated_struct_type_is_clean_error', () {
    // Claims 2 fields but the bytes end after the first.
    final payload = [
      0x01, // count = 1
      0x50, 0x00, 0x5f, // sub-type, 0 supers, struct
      0x02, // 2 fields...
      0x6e, 0x01, // ...but only one field's bytes are present
    ];
    final data = _wasmWithSections([_makeSection(1, payload)]);
    expect(() => _parser.parse(data), throwsA(isA<WasmParseException>()));
  });

  test('test_unknown_type_tag_is_clean_error', () {
    // A type entry that is neither 0x60 nor 0x50 must be a clean Err.
    final payload = [0x01, 0x42]; // count = 1, bogus tag 0x42
    final data = _wasmWithSections([_makeSection(1, payload)]);
    expect(() => _parser.parse(data), throwsA(isA<WasmParseException>()));
  });

  test('test_function_section', () {
    final payload = [0x02, 0x00, 0x01]; // count = 2: type 0, type 1

    // Two trivial matching bodies (function/code counts must agree).
    final body = [0x00, 0x0b]; // 0 local decls, end
    final codePayload = [
      ...encodeUnsigned(2), // 2 functions
      ...encodeUnsigned(body.length),
      ...body,
      ...encodeUnsigned(body.length),
      ...body,
    ];

    final data = _wasmWithSections(
        [_makeSection(3, payload), _makeSection(10, codePayload)]);
    final m = _parser.parse(data);
    expect(m.functions, [0, 1]);
  });

  test('test_function_code_length_mismatch_is_rejected', () {
    // Function section declares 1 function; code section declares 0.
    final funcPayload = [...encodeUnsigned(1), ...encodeUnsigned(0)];
    final data = _wasmWithSections([_makeSection(3, funcPayload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message,
          contains('function and code section have inconsistent lengths'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('test_export_section', () {
    // Export function 0 as "main".
    final payload = [
      0x01, // count = 1
      ..._encodeStr('main'),
      0x00, // Function
      ...encodeUnsigned(0), // index = 0
    ];
    final data = _wasmWithSections([_makeSection(7, payload)]);
    final m = _parser.parse(data);
    expect(m.exports.length, 1);
    expect(m.exports[0],
        const ExportEntry(name: 'main', kind: ExternalKind.function, index: 0));
  });

  test('test_code_section', () {
    // Function body: 1 local decl (2 x i32), code = [0x0B].
    final body = [
      ...encodeUnsigned(1), // 1 local decl
      ...encodeUnsigned(2), // 2 locals
      0x7f, // type: i32
      0x0b, // end opcode
    ];
    final payload = [
      ...encodeUnsigned(1), // count = 1
      ...encodeUnsigned(body.length), // body_size
      ...body,
    ];

    final funcPayload = [...encodeUnsigned(1), ...encodeUnsigned(0)];
    final data = _wasmWithSections(
        [_makeSection(3, funcPayload), _makeSection(10, payload)]);
    final m = _parser.parse(data);
    expect(m.code.length, 1);
    expect(m.code[0].locals, [ValueType.i32, ValueType.i32]);
    expect(m.code[0].code, [0x0b]);
  });

  test('test_import_section_function', () {
    final payload = [
      0x01, // count = 1
      ..._encodeStr('env'),
      ..._encodeStr('abort'),
      0x00, // Function
      ...encodeUnsigned(0), // type index = 0
    ];
    final data = _wasmWithSections([_makeSection(2, payload)]);
    final m = _parser.parse(data);
    expect(m.imports.length, 1);
    expect(m.imports[0].moduleName, 'env');
    expect(m.imports[0].name, 'abort');
    expect(m.imports[0].kind, ExternalKind.function);
    expect(m.imports[0].typeInfo, const ImportFunction(0));
  });

  test('test_memory_section', () {
    // One memory with min=1 page, no max.
    final payload = [0x01, 0x00, 0x01]; // count=1, flags=0, min=1
    final data = _wasmWithSections([_makeSection(5, payload)]);
    final m = _parser.parse(data);
    expect(m.memories.length, 1);
    expect(m.memories[0], const MemoryType(Limits(min: 1)));
  });

  test('test_memory_section_is64', () {
    // One 64-bit memory with min=1 page, no max.
    final payload = [0x01, 0x04, 0x01]; // count=1, flags=0x04, min=1
    final data = _wasmWithSections([_makeSection(5, payload)]);
    final m = _parser.parse(data);
    expect(m.memories.length, 1);
    expect(m.memories[0], const MemoryType(Limits(min: 1), is64: true));
  });

  test('test_memory_section_is64_wide_limits', () {
    final big = 0xffffffff + 42;
    final payload = [
      0x01, 0x05, // count=1, flags=0x05 (64-bit, has max)
      ...encodeUnsigned(big),
      ...encodeUnsigned(big + 8),
    ];
    final data = _wasmWithSections([_makeSection(5, payload)]);
    final m = _parser.parse(data);
    expect(m.memories.length, 1);
    expect(m.memories[0].is64, isTrue);
    expect(m.memories[0].limits.min, big);
    expect(m.memories[0].limits.max, big + 8);
  });

  test('test_table_section_is64', () {
    final payload = [
      0x01, // count = 1
      0x70, // funcref
      0x04, // flags = 0x04 (64-bit index)
      ...encodeUnsigned(1), // min = 1 (u64leb)
    ];
    final data = _wasmWithSections([_makeSection(4, payload)]);
    final m = _parser.parse(data);
    expect(m.tables.length, 1);
    expect(
        m.tables[0],
        const TableType(
            elementType: funcRef, limits: Limits(min: 1), is64: true));
  });

  test('test_table_section_is64_wide_limits', () {
    final big = 0xffffffff + 42;
    final payload = [
      0x01, // count = 1
      0x70, // funcref
      0x05, // flags = 0x05 (64-bit index, has max)
      ...encodeUnsigned(big),
      ...encodeUnsigned(big + 8),
    ];
    final data = _wasmWithSections([_makeSection(4, payload)]);
    final m = _parser.parse(data);
    expect(m.tables.length, 1);
    expect(m.tables[0].is64, isTrue);
    expect(m.tables[0].limits.min, big);
    expect(m.tables[0].limits.max, big + 8);
  });

  test('test_table_section', () {
    // One funcref table with min=0, max=100.
    final payload = [
      0x01, // count = 1
      0x70, // funcref
      0x01, // flags: has max
      ...encodeUnsigned(0), // min = 0
      ...encodeUnsigned(100), // max = 100
    ];
    final data = _wasmWithSections([_makeSection(4, payload)]);
    final m = _parser.parse(data);
    expect(m.tables.length, 1);
    expect(m.tables[0].elementType, 0x70);
    expect(m.tables[0].limits, const Limits(min: 0, max: 100));
  });

  test('test_global_section', () {
    // global i32 (i32.const 42).
    final payload = [
      0x01, // count = 1
      0x7f, // i32
      0x00, // immutable
      0x41, 0x2a, 0x0b, // i32.const 42; end
    ];
    final data = _wasmWithSections([_makeSection(6, payload)]);
    final m = _parser.parse(data);
    expect(m.globals.length, 1);
    expect(m.globals[0].globalType,
        const GlobalType(valueType: ValueType.i32, mutable: false));
    expect(m.globals[0].initExpr, [0x41, 0x2a, 0x0b]);
  });

  test('test_global_ref_func_funcidx_immediate_is_not_misparsed_as_end', () {
    // (global funcref (ref.func 11)): the funcidx byte 0x0B must not
    // misread as an early `end`.
    final payload = [
      0x01, // count = 1
      0x70, // funcref
      0x00, // immutable
      0xd2, 0x0b, 0x0b, // ref.func 11; end
    ];
    final data = _wasmWithSections([_makeSection(6, payload)]);
    final m = _parser.parse(data);
    expect(m.globals.length, 1);
    expect(m.globals[0].initExpr, [0xd2, 0x0b, 0x0b]);
  });

  test(
      'test_global_ref_null_concrete_typeidx_immediate_is_not_misparsed_as_end',
      () {
    // ref.null with a 2-byte concrete type index whose LEB byte equals
    // 0x0B (11) must not misread as `end` one byte early.
    final payload = [
      0x01, // count = 1
      0x6e, // anyref (the global's own declared type)
      0x00, // immutable
      0xd0, 0x63, 0x0b, 0x0b, // ref.null (struct-type index 11); end
    ];
    final data = _wasmWithSections([_makeSection(6, payload)]);
    final m = _parser.parse(data);
    expect(m.globals.length, 1);
    expect(m.globals[0].initExpr, [0xd0, 0x63, 0x0b, 0x0b]);
  });

  test('test_global_section_rejects_malformed_mutability_byte', () {
    final payload = [
      0x01, // count = 1
      0x7f, // i32
      0x04, // malformed mutability (not 0 or 1)
      0x41, 0x2a, 0x0b, // i32.const 42; end
    ];
    final data = _wasmWithSections([_makeSection(6, payload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('malformed mutability'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('test_import_global_rejects_malformed_mutability_byte', () {
    final payload = [
      0x01, // import count = 1
      ..._encodeStr('m'),
      ..._encodeStr('g'),
      0x03, // ExternalKind::Global
      0x7f, // i32
      0x04, // malformed mutability
    ];
    final data = _wasmWithSections([_makeSection(2, payload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('malformed mutability'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('test_struct_field_rejects_malformed_mutability_byte', () {
    final payload = [
      0x01, // type count = 1
      0x50, // sub-type open tag
      0x00, // zero supertypes
      0x5f, // struct composite-type marker
      0x01, // field count = 1
      0x7f, // i32
      0x04, // malformed mutability
    ];
    final data = _wasmWithSections([_makeSection(1, payload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('malformed mutability'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('test_data_section', () {
    // Data at memory 0, offset i32.const 0, content = [0xDE, 0xAD].
    final payload = [
      0x01, // count = 1
      0x00, // mem_idx = 0
      0x41, 0x00, 0x0b, // i32.const 0; end
      0x02, 0xde, 0xad, // 2 bytes
    ];
    final data = _wasmWithSections([_makeSection(11, payload)]);
    final m = _parser.parse(data);
    expect(m.data.length, 1);
    expect(m.data[0].memoryIndex, 0);
    expect(m.data[0].offsetExpr, [0x41, 0x00, 0x0b]);
    expect(m.data[0].data, [0xde, 0xad]);
  });

  test('test_data_count_section_matching_data_section_parses_fine', () {
    final dataCountPayload = [0x01]; // declares 1 segment
    final dataPayload = [
      0x01, // count = 1
      0x00, // mem_idx = 0
      0x41, 0x00, 0x0b, // i32.const 0; end
      0x02, 0xde, 0xad, // 2 bytes
    ];
    final data = _wasmWithSections(
        [_makeSection(12, dataCountPayload), _makeSection(11, dataPayload)]);
    final m = _parser.parse(data);
    expect(m.data.length, 1);
  });

  test('test_data_count_section_mismatch_is_rejected', () {
    final dataCountPayload = [0x02]; // declares 2 segments
    final dataPayload = [
      0x01, // count = 1 (mismatch!)
      0x00, // mem_idx = 0
      0x41, 0x00, 0x0b, // i32.const 0; end
      0x02, 0xde, 0xad, // 2 bytes
    ];
    final data = _wasmWithSections(
        [_makeSection(12, dataCountPayload), _makeSection(11, dataPayload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message,
          contains('data count and data section have inconsistent lengths'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('test_missing_data_count_section_flag_set_when_section_absent', () {
    final data = _wasmWithSections([]);
    final m = _parser.parse(data);
    expect(m.missingDataCountSection, isTrue);
  });

  test('test_missing_data_count_section_flag_false_when_section_present', () {
    final dataCountPayload = [0x00]; // declares 0 segments
    final data = _wasmWithSections([_makeSection(12, dataCountPayload)]);
    final m = _parser.parse(data);
    expect(m.missingDataCountSection, isFalse);
  });

  test('test_element_section', () {
    // Element for table 0, offset i32.const 0, func indices = [0, 1].
    final payload = [
      0x01, // count = 1
      0x00, // flags = 0 (active, implicit table 0)
      0x41, 0x00, 0x0b, // i32.const 0; end
      0x02, // func_count = 2
      0x00, // func 0
      0x01, // func 1
    ];
    final data = _wasmWithSections([_makeSection(9, payload)]);
    final m = _parser.parse(data);
    expect(m.elements.length, 1);
    expect(m.elements[0].tableIndex, 0);
    expect(m.elements[0].offsetExpr, [0x41, 0x00, 0x0b]);
    expect(m.elements[0].functionIndices, [0, 1]);
  });

  test('element_section_func_count_does_not_preallocate_beyond_max_prealloc',
      () {
    // A crafted func_count of u32::MAX on a truncated stream must error
    // cleanly (a missing byte on the first read), not hang allocating.
    final payload = [
      0x01, // count = 1
      0x00, // table_idx = 0
      0x41, 0x00, 0x0b, // offset_expr
      ...encodeUnsigned(0xffffffff), // func_count, nothing follows
    ];
    final data = _wasmWithSections([_makeSection(9, payload)]);
    expect(() => _parser.parse(data), throwsA(isA<WasmParseException>()),
        reason:
            'a truncated stream with a huge func_count must error, not allocate/panic');
  });

  test('test_start_section', () {
    final payload = [...encodeUnsigned(5)]; // start = func 5
    final data = _wasmWithSections([_makeSection(8, payload)]);
    final m = _parser.parse(data);
    expect(m.start, 5);
  });

  test('test_custom_section', () {
    final payload = [..._encodeStr('name'), 0x01, 0x02, 0x03];
    final data = _wasmWithSections([_makeSection(0, payload)]);
    final m = _parser.parse(data);
    expect(m.customs.length, 1);
    expect(m.customs[0].name, 'name');
    expect(m.customs[0].data, [0x01, 0x02, 0x03]);
  });

  test('test_multi_section_module', () {
    // Type section: (i32) -> i32.
    final typePayload = [0x01, 0x60, 0x01, 0x7f, 0x01, 0x7f];

    // Function section: func 0 -> type 0.
    final funcPayload = [...encodeUnsigned(1), ...encodeUnsigned(0)];

    // Export section: export func 0 as "add".
    final expPayload = [
      0x01,
      ..._encodeStr('add'),
      0x00,
      ...encodeUnsigned(0),
    ];

    // Code section: empty body (0 locals, just end).
    final body = [...encodeUnsigned(0), 0x0b];
    final codePayload = [
      ...encodeUnsigned(1),
      ...encodeUnsigned(body.length),
      ...body,
    ];

    final data = _wasmWithSections([
      _makeSection(1, typePayload),
      _makeSection(3, funcPayload),
      _makeSection(7, expPayload),
      _makeSection(10, codePayload),
    ]);

    final m = _parser.parse(data);
    expect(m.types.length, 1);
    expect(m.functions, [0]);
    expect(m.exports[0].name, 'add');
    expect(m.code.length, 1);
    expect(m.code[0].locals, isEmpty);
  });

  test('test_error_bad_magic', () {
    final data = [0xff, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.offset, 0);
      expect(e.message, contains('bad magic'),
          reason: 'message was: ${e.message}');
    }
  });

  test('test_error_wrong_version', () {
    final data = [0x00, 0x61, 0x73, 0x6d, 0x02, 0x00, 0x00, 0x00];
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.offset, 4);
      expect(e.message, contains('version'),
          reason: 'message was: ${e.message}');
    }
  });

  test('test_error_empty_data', () {
    try {
      _parser.parse([]);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message.contains('too short') || e.message.contains('8 bytes'),
          isTrue,
          reason: 'message was: ${e.message}');
    }
  });

  test('test_error_truncated_header', () {
    final data = [0x00, 0x61, 0x73]; // only 3 bytes
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message.contains('too short') || e.message.contains('8 bytes'),
          isTrue,
          reason: 'message was: ${e.message}');
    }
  });

  test('test_error_truncated_section_payload', () {
    // Type section that claims 10 bytes but only has 1.
    final data = [
      ..._minimalModule(),
      0x01, // section id = type
      ...encodeUnsigned(10), // size = 10 bytes
      0x01, // only 1 byte of payload
    ];
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(
          e.message.contains('unexpected end') ||
              e.message.contains('need') ||
              e.message.contains('remain'),
          isTrue,
          reason: 'message was: ${e.message}');
    }
  });

  test('test_round_trip', () {
    final typePayload = [
      0x01, // 1 type
      0x60, 0x00, 0x00, // () -> ()
    ];
    final funcPayload = [...encodeUnsigned(1), ...encodeUnsigned(0)];
    final expPayload = [
      0x01,
      ..._encodeStr('nop'),
      0x00,
      ...encodeUnsigned(0),
    ];
    final body = [...encodeUnsigned(0), 0x0b];
    final codePayload = [
      ...encodeUnsigned(1),
      ...encodeUnsigned(body.length),
      ...body,
    ];

    final wasm = _wasmWithSections([
      _makeSection(1, typePayload),
      _makeSection(3, funcPayload),
      _makeSection(7, expPayload),
      _makeSection(10, codePayload),
    ]);

    final m = _parser.parse(wasm);
    expect(m.types[0], FuncType(params: [], results: []));
    expect(m.functions, [0]);
    expect(m.exports[0],
        const ExportEntry(name: 'nop', kind: ExternalKind.function, index: 0));
    expect(m.code[0].locals, isEmpty);
    expect(m.code[0].code, [0x0b]);
  });

  test('test_import_table', () {
    final payload = [
      0x01, // count = 1
      ..._encodeStr('host'),
      ..._encodeStr('tbl'),
      0x01, // Table
      0x70, // funcref
      0x00, // no max
      ...encodeUnsigned(10), // min = 10
    ];
    final data = _wasmWithSections([_makeSection(2, payload)]);
    final m = _parser.parse(data);
    final info = m.imports[0].typeInfo;
    expect(info, isA<ImportTable>());
    expect((info as ImportTable).tableType.elementType, 0x70);
    expect(info.tableType.limits.min, 10);
  });

  test('test_import_memory', () {
    final payload = [
      0x01, // count = 1
      ..._encodeStr('env'),
      ..._encodeStr('memory'),
      0x02, // Memory
      0x01, // has max
      ...encodeUnsigned(1), // min = 1
      ...encodeUnsigned(4), // max = 4
    ];
    final data = _wasmWithSections([_makeSection(2, payload)]);
    final m = _parser.parse(data);
    final info = m.imports[0].typeInfo;
    expect(info, isA<ImportMemory>());
    expect(
        (info as ImportMemory).memoryType.limits, const Limits(min: 1, max: 4));
  });

  test('test_import_global', () {
    final payload = [
      0x01, // count = 1
      ..._encodeStr('env'),
      ..._encodeStr('sp'),
      0x03, // Global
      0x7f, // i32
      0x01, // mutable
    ];
    final data = _wasmWithSections([_makeSection(2, payload)]);
    final m = _parser.parse(data);
    final info = m.imports[0].typeInfo;
    expect(info, isA<ImportGlobal>());
    expect((info as ImportGlobal).globalType.valueType, ValueType.i32);
    expect(info.globalType.mutable, isTrue);
  });

  test('test_multiple_type_entries', () {
    // Two function types: (i32)->() and ()->(f64).
    final payload = [
      0x02, // 2 types
      0x60, 0x01, 0x7f, 0x00, // (i32) -> ()
      0x60, 0x00, 0x01, 0x7c, // () -> (f64)
    ];
    final data = _wasmWithSections([_makeSection(1, payload)]);
    final m = _parser.parse(data);
    expect(m.types.length, 2);
    expect(m.types[0].params, [ValueType.i32]);
    expect(m.types[0].results, isEmpty);
    expect(m.types[1].params, isEmpty);
    expect(m.types[1].results, [ValueType.f64]);
  });

  test('v128_result_type_decodes_from_the_type_section', () {
    final payload = [
      0x01, // 1 type
      0x60, 0x00, 0x01, 0x7b, // () -> (v128)
    ];
    final data = _wasmWithSections([_makeSection(1, payload)]);
    final m = _parser.parse(data);
    expect(m.types.length, 1);
    expect(m.types[0].params, isEmpty);
    expect(m.types[0].results, [ValueType.v128]);
  });

  test('v128_param_and_local_type_decode_from_a_real_function_body', () {
    final typePayload = [
      0x01, // 1 type
      0x60, 0x01, 0x7b, 0x01, 0x7b, // (v128) -> (v128)
    ];
    final funcPayload = [0x01, 0x00]; // 1 function, type index 0
    final body = [
      0x01, // 1 local-decl run
      0x01, 0x7b, // 1 local of type v128
      0x20, // local.get
      0x00, // local index 0
      0x0b, // end
    ];
    final codePayload = [
      0x01, // 1 function body
      body.length,
      ...body,
    ];
    final data = _wasmWithSections([
      _makeSection(1, typePayload),
      _makeSection(3, funcPayload),
      _makeSection(10, codePayload),
    ]);
    final m = _parser.parse(data);
    expect(m.types[0].params, [ValueType.v128]);
    expect(m.types[0].results, [ValueType.v128]);
    expect(m.code[0].locals, [ValueType.v128]);
  });

  test('test_error_display', () {
    const err = WasmParseException('test error', 42);
    final s = err.toString();
    expect(s, contains('42'));
    expect(s, contains('test error'));
  });

  test('test_custom_section_before_type', () {
    // Custom sections may appear anywhere.
    final customPayload = [..._encodeStr('debug'), ...utf8.encode('hello')];
    final typePayload = [0x01, 0x60, 0x00, 0x00]; // () -> ()

    final data = _wasmWithSections([
      _makeSection(0, customPayload),
      _makeSection(1, typePayload),
      _makeSection(0, [..._encodeStr('after'), 0xff]),
    ]);
    final m = _parser.parse(data);
    expect(m.types.length, 1);
    expect(m.customs.length, 2);
    expect(m.customs[0].name, 'debug');
    expect(m.customs[1].name, 'after');
  });

  test('test_memory_with_max', () {
    final payload = [
      0x01, // count = 1
      0x01, // flags: has max
      ...encodeUnsigned(2), // min = 2
      ...encodeUnsigned(8), // max = 8
    ];
    final data = _wasmWithSections([_makeSection(5, payload)]);
    final m = _parser.parse(data);
    expect(m.memories[0].limits, const Limits(min: 2, max: 8));
  });

  test('test_code_multiple_local_decls', () {
    // Body with local decls: (2 x i32) + (1 x f64) + code [0x0B].
    final body = [
      ...encodeUnsigned(2), // 2 local decls
      ...encodeUnsigned(2), // 2 x i32
      0x7f,
      ...encodeUnsigned(1), // 1 x f64
      0x7c,
      0x0b, // end
    ];
    final payload = [
      ...encodeUnsigned(1), // 1 function
      ...encodeUnsigned(body.length),
      ...body,
    ];
    final funcPayload = [...encodeUnsigned(1), ...encodeUnsigned(0)];
    final data = _wasmWithSections(
        [_makeSection(3, funcPayload), _makeSection(10, payload)]);
    final m = _parser.parse(data);
    expect(m.code[0].locals, [ValueType.i32, ValueType.i32, ValueType.f64]);
  });

  test('u32_field_non_minimal_but_in_budget_is_accepted', () {
    // 5 bytes (the max for a u32 field) encoding the value 2.
    final payload = [0x01, 0x00, 0x82, 0x80, 0x80, 0x80, 0x00];
    final data = _wasmWithSections([_makeSection(5, payload)]);
    final m = _parser.parse(data);
    expect(m.memories[0].limits.min, 2);
  });

  test('u32_field_overlong_is_rejected', () {
    // 6-byte LEB, one too many.
    final payload = [0x01, 0x00, 0x82, 0x80, 0x80, 0x80, 0x80, 0x00];
    final data = _wasmWithSections([_makeSection(5, payload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('too long'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('u32_field_out_of_range_is_rejected', () {
    // min = 2^32: in-budget byte count, value one bit too wide.
    final payload = [0x01, 0x00, 0x80, 0x80, 0x80, 0x80, 0x10];
    final data = _wasmWithSections([_makeSection(5, payload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('too large'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('i32_const_overlong_is_rejected', () {
    final payload = [
      0x01, 0x7f, 0x00, // 1 global, i32, immutable
      0x41, // i32.const
      0x80, 0x80, 0x80, 0x80, 0x80, 0x00, // 6-byte signed LEB — one too many
      0x0b, // end
    ];
    final data = _wasmWithSections([_makeSection(6, payload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('too long'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('i32_const_out_of_range_padding_is_rejected', () {
    final payload = [
      0x01, 0x7f, 0x00, // 1 global, i32, immutable
      0x41, // i32.const
      0x80, 0x80, 0x80, 0x80, 0x70, // padding bits inconsistent with sign
      0x0b, // end
    ];
    final data = _wasmWithSections([_makeSection(6, payload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('too large'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('u32_field_truncated_mid_leb128_is_rejected', () {
    final payload = [0x01, 0x00, 0x82, 0x80]; // partial LEB, wants more
    final data = _wasmWithSections([_makeSection(5, payload)]);
    expect(() => _parser.parse(data), throwsA(isA<WasmParseException>()));
  });

  test('u64_field_out_of_range_is_rejected', () {
    final payload = [
      0x01, // count = 1
      0x05, // flags: is64 (0x04) + has-max (0x01)
      0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80,
      0x02, // min = one bit past u64 max
      ...encodeUnsigned(1), // max (won't be reached)
    ];
    final data = _wasmWithSections([_makeSection(5, payload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('too large'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('unrecognized_section_id_is_rejected', () {
    final data = [
      ..._minimalModule(),
      0x0e, // id 14 — not Custom(0), not in 1..=12
      ...encodeUnsigned(1),
      0x00,
    ];
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('malformed section id'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('repeated_section_is_rejected', () {
    // Two Global sections back to back — same id twice.
    final payload = [0x00]; // count = 0
    final data =
        _wasmWithSections([_makeSection(6, payload), _makeSection(6, payload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('unexpected content after last section'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('out_of_order_sections_are_rejected', () {
    // Export(7) before Import(2) — valid ids, wrong order.
    final exportPayload = [0x00]; // count = 0
    final importPayload = [0x00]; // count = 0
    final data = _wasmWithSections(
        [_makeSection(7, exportPayload), _makeSection(2, importPayload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('unexpected content after last section'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('data_count_before_code_is_accepted_despite_higher_numeric_id', () {
    final dataCountPayload = [...encodeUnsigned(0)]; // 0 data segments
    final body = [0x00, 0x0b];
    final codePayload = [
      ...encodeUnsigned(1),
      ...encodeUnsigned(body.length),
      ...body,
    ];
    final funcPayload = [...encodeUnsigned(1), ...encodeUnsigned(0)];
    final data = _wasmWithSections([
      _makeSection(3, funcPayload),
      _makeSection(12, dataCountPayload), // DataCount, id=12
      _makeSection(10, codePayload), // Code, id=10 — canonically AFTER
    ]);
    expect(() => _parser.parse(data), returnsNormally);
  });

  test('custom_sections_may_repeat_and_appear_anywhere', () {
    List<int> custom(String name) => [..._encodeStr(name), 1, 2, 3];
    final data = _wasmWithSections([
      _makeSection(0, custom('a')),
      _makeSection(1, [0x00]), // empty type section
      _makeSection(0, custom('b')),
      _makeSection(0, custom('c')),
    ]);
    final m = _parser.parse(data);
    expect(m.customs.length, 3);
  });

  test('section_size_mismatch_with_leftover_bytes_is_rejected', () {
    // Type section declares size 5 but its content accounts for 4.
    final data = [
      ..._minimalModule(),
      0x01, // type section
      ...encodeUnsigned(5), // declared size
      0x01, // count = 1
      0x60, 0x00, 0x00, // () -> ()
      0xff, // stray byte within the declared section size
    ];
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('section size mismatch'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('malformed_limits_flags_is_rejected', () {
    final payload = [0x01, 0x08, 0x00]; // count=1, flags=0x08, min=0
    final data = _wasmWithSections([_makeSection(5, payload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('malformed limits flags'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('too_many_locals_is_rejected', () {
    final body = [
      ...encodeUnsigned(1), // 1 local decl group
      ...encodeUnsigned(0xffffffff), // an absurd count
      0x7f, // i32
      0x0b, // end (never reached — rejected before this)
    ];
    final codePayload = [
      ...encodeUnsigned(1),
      ...encodeUnsigned(body.length),
      ...body,
    ];
    final funcPayload = [...encodeUnsigned(1), ...encodeUnsigned(0)];
    final data = _wasmWithSections(
        [_makeSection(3, funcPayload), _makeSection(10, codePayload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('too many locals'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('function_body_not_ending_in_end_opcode_is_rejected', () {
    final body = [
      0x00,
      0x41,
      0x01,
      0x1a
    ]; // 0 locals, i32.const 1, drop — NO end
    final codePayload = [
      ...encodeUnsigned(1),
      ...encodeUnsigned(body.length),
      ...body,
    ];
    final funcPayload = [...encodeUnsigned(1), ...encodeUnsigned(0)];
    final data = _wasmWithSections(
        [_makeSection(3, funcPayload), _makeSection(10, codePayload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('END opcode expected'),
          reason: 'unexpected error: ${e.message}');
    }
  });

  test('rejects_unknown_external_kind_bytes', () {
    // Preserved pre-extension intent: kind bytes outside 0x00-0x03
    // (including the tag byte 0x04, which this binary decoder leaves
    // to the text pipeline) are clean rejections.
    final badImport = _wasmWithSections([
      _makeSection(1, [1, 0x60, 0, 0]),
      _makeSection(2, [
        1,
        ..._encodeStr('env'),
        ..._encodeStr('x'),
        0x99,
        0x00,
      ]),
    ]);
    final tagImport = _wasmWithSections([
      _makeSection(1, [1, 0x60, 0, 0]),
      _makeSection(2, [
        1,
        ..._encodeStr('env'),
        ..._encodeStr('t'),
        0x04,
        0x00,
      ]),
    ]);
    final badExport = _wasmWithSections([
      _makeSection(1, [1, 0x60, 0, 0]),
      _makeSection(3, [1, 0]),
      _makeSection(7, [1, ..._encodeStr('fn'), 0x99, 0x00]),
      _makeSection(10, [1, 2, 0, 0x0b]),
    ]);
    for (final bytes in [badImport, tagImport, badExport]) {
      expect(() => _parser.parse(bytes), throwsA(isA<WasmParseException>()));
    }
  });

  test('rejects_truncated_constant_expression', () {
    // Preserved pre-extension intent: an init expression cut off
    // before its end opcode is a clean rejection.
    final badGlobal = _wasmWithSections([
      _makeSection(6, [1, 0x7f, 0x00, 0x41, 0x2a]),
    ]);
    expect(() => _parser.parse(badGlobal), throwsA(isA<WasmParseException>()));
  });

  test('error_equality_and_display', () {
    const err = WasmParseException('test error', 42);
    expect(err.toString(), 'WASM parse error at offset 42: test error');
    expect(err, const WasmParseException('test error', 42));
    expect(err.hashCode, const WasmParseException('test error', 42).hashCode);
    expect(err, isNot(const WasmParseException('other', 42)));
  });

  test('rejects_invalid_utf8_in_names', () {
    // Import module name with a non-UTF-8 byte sequence.
    final payload = [
      0x01, // count = 1
      ...encodeUnsigned(2), 0xc0, 0xaf, // bad 2-byte name
      ..._encodeStr('x'),
      0x00, 0x00,
    ];
    final data = _wasmWithSections([_makeSection(2, payload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('invalid UTF-8'));
    }
  });

  test('init_expr_immediate_shapes', () {
    // One global per constant-expression shape: i64/f32/f64.const and
    // global.get immediates must be consumed exactly.
    List<int> globalEntry(int type, List<int> expr) => [type, 0x00, ...expr];
    final payload = [
      0x04, // count = 4
      ...globalEntry(0x7e, [0x42, 0x01, 0x0b]), // i64.const 1; end
      ...globalEntry(0x7d, [0x43, 0x00, 0x00, 0x80, 0x3f, 0x0b]),
      ...globalEntry(
          0x7c, [0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf0, 0x3f, 0x0b]),
      ...globalEntry(0x7f, [0x23, 0x00, 0x0b]), // global.get 0; end
    ];
    final data = _wasmWithSections([_makeSection(6, payload)]);
    final m = _parser.parse(data);
    expect(m.globals.length, 4);
    expect(m.globals[0].initExpr, [0x42, 0x01, 0x0b]);
    expect(m.globals[1].initExpr, [0x43, 0x00, 0x00, 0x80, 0x3f, 0x0b]);
    expect(m.globals[2].initExpr,
        [0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf0, 0x3f, 0x0b]);
    expect(m.globals[3].initExpr, [0x23, 0x00, 0x0b]);
  });

  test('rejects_overlong_global_get_index_in_init_expr', () {
    // global.get with a 6-byte (overlong) u32 index.
    final payload = [
      0x01,
      0x7f,
      0x00,
      0x23,
      0x80,
      0x80,
      0x80,
      0x80,
      0x80,
      0x00,
      0x0b,
    ];
    final data = _wasmWithSections([_makeSection(6, payload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('too long'));
    }
  });

  test('reference_type_bytes_decode_as_global_types', () {
    final rows = <(int, ValueType)>[
      (0x70, ValueType.funcref),
      (0x6f, ValueType.externref),
      (0x69, ValueType.exnref),
      (0x73, ValueType.nullFuncref),
      (0x72, ValueType.nullExternref),
      (0x74, ValueType.nullExnref),
      (0x71, ValueType.nullRef),
    ];
    for (final (byte, expected) in rows) {
      final payload = [0x01, byte, 0x00, 0x41, 0x00, 0x0b];
      final data = _wasmWithSections([_makeSection(6, payload)]);
      final m = _parser.parse(data);
      expect(m.globals.single.globalType.valueType, expected);
    }
  });

  test('rejects_unknown_value_type_byte', () {
    final payload = [0x01, 0x00, 0x00, 0x41, 0x00, 0x0b];
    final data = _wasmWithSections([_makeSection(6, payload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('unknown value type byte'));
    }
  });

  test('rejects_table_with_init_expression', () {
    // 0x40 leading byte: a longer entry shape this decoder cannot
    // represent — a loud error, never a silent misparse.
    final payload = [0x01, 0x40, 0x00, 0x70, 0x00, 0x00, 0x41, 0x00, 0x0b];
    final data = _wasmWithSections([_makeSection(4, payload)]);
    try {
      _parser.parse(data);
      fail('expected WasmParseException');
    } on WasmParseException catch (e) {
      expect(e.message, contains('explicit init expression'));
    }
  });

  test('element_section_passive_mode', () {
    // flags=1: passive funcidx-list with elemkind byte.
    final payload = [
      0x01, // count = 1
      0x01, // flags = 1 (passive)
      0x00, // elemkind = funcref
      0x02, 0x05, 0x06, // 2 entries
    ];
    final data = _wasmWithSections([_makeSection(9, payload)]);
    final m = _parser.parse(data);
    expect(m.elements.single.isPassive, isTrue);
    expect(m.elements.single.functionIndices, [5, 6]);
    expect(m.elements.single.itemExprs.length, 2);
  });

  test('element_section_explicit_table_mode', () {
    // flags=2: active with explicit table index + elemkind after offset.
    final payload = [
      0x01, // count = 1
      0x02, // flags = 2
      0x03, // table_idx = 3
      0x41, 0x00, 0x0b, // offset
      0x00, // elemkind = funcref
      0x01, 0x07, // 1 entry
    ];
    final data = _wasmWithSections([_makeSection(9, payload)]);
    final m = _parser.parse(data);
    expect(m.elements.single.tableIndex, 3);
    expect(m.elements.single.isPassive, isFalse);
    expect(m.elements.single.functionIndices, [7]);
  });

  test('element_section_exprs_mode', () {
    // flags=5: passive exprs-list (ref.func + ref.null entries).
    final payload = [
      0x01, // count = 1
      0x05, // flags = 5
      0x70, // reftype = funcref
      0x02, // 2 entries
      0xd2, 0x09, 0x0b, // ref.func 9; end
      0xd0, 0x70, 0x0b, // ref.null func; end
    ];
    final data = _wasmWithSections([_makeSection(9, payload)]);
    final m = _parser.parse(data);
    expect(m.elements.single.isPassive, isTrue);
    expect(m.elements.single.functionIndices, [9, null]);
    expect(m.elements.single.itemExprs[0], [0xd2, 0x09, 0x0b]);
    expect(m.elements.single.itemExprs[1], [0xd0, 0x70, 0x0b]);
    expect(m.elements.single.declaredType, ValueType.funcref);
  });

  test('element_section_rejects_bad_modes_and_tags', () {
    List<int> seg(List<int> body) => _wasmWithSections([
          _makeSection(9, [0x01, ...body])
        ]);
    bool throwsWith(String text, List<int> bytes) {
      try {
        _parser.parse(bytes);
        return false;
      } on WasmParseException catch (e) {
        return e.message.contains(text);
      }
    }

    // Bad elemkind in mode 1.
    expect(throwsWith('elemkind', seg([0x01, 0x01, 0x00])), isTrue);
    // Bad elemkind in mode 2.
    expect(
        throwsWith('elemkind', seg([0x02, 0x00, 0x41, 0x00, 0x0b, 0x01, 0x00])),
        isTrue);
    // Bad reftype in mode 5.
    expect(throwsWith('reftype', seg([0x05, 0x6f, 0x00])), isTrue);
    // Unsupported modes 3/4/6/7.
    for (final flags in [0x03, 0x04, 0x06, 0x07]) {
      expect(throwsWith('mode flags', seg([flags, 0x00])), isTrue,
          reason: 'flags=$flags');
    }
    // Bad exprs-list opcode and missing end in mode 5.
    expect(
        throwsWith('exprs-list entry opcode',
            seg([0x05, 0x70, 0x01, 0x41, 0x00, 0x0b])),
        isTrue);
    expect(
        throwsWith('terminating end opcode',
            seg([0x05, 0x70, 0x01, 0xd2, 0x00, 0x00])),
        isTrue);
  });

  test('data_section_passive_and_explicit_modes', () {
    final passive = [0x01, 0x01, 0x02, 0xaa, 0xbb]; // flags=1, 2 bytes
    final explicit = [
      0x01, // count = 1
      0x02, // flags = 2
      0x01, // mem_idx = 1
      0x41, 0x00, 0x0b, // offset
      0x01, 0xcc, // 1 byte
    ];
    final m1 = _parser.parse(_wasmWithSections([_makeSection(11, passive)]));
    expect(m1.data.single.isPassive, isTrue);
    expect(m1.data.single.data, [0xaa, 0xbb]);
    final m2 = _parser.parse(_wasmWithSections([_makeSection(11, explicit)]));
    expect(m2.data.single.memoryIndex, 1);
    expect(m2.data.single.isPassive, isFalse);
    // Unsupported mode.
    expect(
        () => _parser.parse(_wasmWithSections([
              _makeSection(11, [0x01, 0x03, 0x00])
            ])),
        throwsA(predicate((e) =>
            e is WasmParseException && e.message.contains('mode flags'))));
  });
}
