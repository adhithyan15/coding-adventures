import 'dart:io';
import 'dart:convert';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_wasm_module_parser/wasm_module_parser.dart';
import 'package:coding_adventures_wasm_leb128/wasm_leb128.dart';
import 'package:coding_adventures_wasm_types/wasm_types.dart';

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

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('wasm_module_parser/test_minimal_module', (_) {
      final m = _parser.parse(_minimalModule());
      expect(m.types).toHaveLength(0);
      expect(m.imports).toHaveLength(0);
      expect(m.functions).toHaveLength(0);
      expect(m.tables).toHaveLength(0);
      expect(m.memories).toHaveLength(0);
      expect(m.globals).toHaveLength(0);
      expect(m.exports).toHaveLength(0);
      expect(m.start).toBeNull();
      expect(m.elements).toHaveLength(0);
      expect(m.code).toHaveLength(0);
      expect(m.data).toHaveLength(0);
      expect(m.customs).toHaveLength(0);

      return const Pass();
    })
    ..add('wasm_module_parser/test_type_section', (_) {
      // One function type (i32,i32) -> i32.
      final payload = [
        0x01, // count = 1
        0x60, // func type tag
        0x02, 0x7f, 0x7f, // 2 params: i32, i32
        0x01, 0x7f, // 1 result: i32
      ];
      final data = _wasmWithSections([_makeSection(1, payload)]);
      final m = _parser.parse(data);
      expect(m.types.length).toEqual(1);
      expect(m.types[0] ==
              FuncType(
                  params: [ValueType.i32, ValueType.i32],
                  results: [ValueType.i32]))
          .toBeTruthy();

      return const Pass();
    })
    ..add('wasm_module_parser/test_struct_type_section', (_) {
      // A type section containing only the $LispyPair struct type.
      final payload = [0x01, ..._lispyPairStructBytes()]; // count = 1
      final data = _wasmWithSections([_makeSection(1, payload)]);
      final m = _parser.parse(data);

      expect(m.types).toHaveLength(0);
      expect(m.structTypes.length).toEqual(1);
      final st = m.structTypes[0];
      expect(st.fields.length).toEqual(2);
      expect(st.fields[0].storage == const StorageTypeVal(ValueType.anyref))
          .toBeTruthy();
      expect(st.fields[0].mutable).toBeTruthy();
      expect(st.fields[1].storage == const StorageTypeVal(ValueType.anyref))
          .toBeTruthy();
      expect(st.fields[1].mutable).toBeTruthy();

      return const Pass();
    })
    ..add(
        'wasm_module_parser/test_func_and_struct_types_share_section_with_aligned_indices',
        (_) {
      // Two function types FIRST, then the struct type.
      final payload = [
        0x03, // count = 3 (2 func + 1 struct)
        0x60, 0x00, 0x00, // type 0: () -> ()
        0x60, 0x01, 0x7f, 0x01, 0x7e, // type 1: (i32) -> (i64)
        ..._lispyPairStructBytes(), // type 2: $LispyPair
      ];
      final data = _wasmWithSections([_makeSection(1, payload)]);
      final m = _parser.parse(data);

      expect(m.types.length).toEqual(2);
      expect(m.types[0] == FuncType(params: [], results: [])).toBeTruthy();
      expect(m.types[1] ==
              FuncType(params: [ValueType.i32], results: [ValueType.i64]))
          .toBeTruthy();
      expect(m.structTypes.length).toEqual(1);
      expect(m.structTypes[0].fields.length).toEqual(2);

      return const Pass();
    })
    ..add(
        'wasm_module_parser/test_struct_field_immutable_and_ref_types_roundtrip',
        (_) {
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
      expect(st.fields[0].storage == const StorageTypeVal(ValueType.i31ref))
          .toBeTruthy();
      expect(st.fields[0].mutable).toBeFalsy();
      expect(st.fields[1].storage ==
              const StorageTypeVal(ValueTypeStructRef(0)))
          .toBeTruthy();
      expect(st.fields[1].mutable).toBeTruthy();

      return const Pass();
    })
    ..add(
        'wasm_module_parser/test_struct_field_non_null_concrete_ref_roundtrips',
        (_) {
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
      expect(st.fields[0].storage ==
              const StorageTypeVal(ValueTypeNonNullStructRef(0)))
          .toBeTruthy();
      expect(st.fields[0].mutable).toBeTruthy();
      expect(st.fields[1].storage ==
              const StorageTypeVal(ValueTypeNonNullStructRef(1)))
          .toBeTruthy();
      expect(st.fields[1].mutable).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_module_parser/test_struct_type_bad_marker_is_clean_error', (_) {
      // 0x50 followed by a non-0x5F composite marker must be a clean Err.
      final payload = [
        0x01, // count = 1
        0x50, 0x00, 0x99, // sub-type, 0 supers, BOGUS marker
      ];
      final data = _wasmWithSections([_makeSection(1, payload)]);
      expect(() => _parser.parse(data)).toThrow(WasmParseException);

      return const Pass();
    })
    ..add(
        'wasm_module_parser/test_struct_supertypes_unsupported_is_clean_error',
        (_) {
      // A sub-type that declares a supertype (count != 0) is unsupported.
      final payload = [
        0x01, // count = 1
        0x50, 0x01, 0x00, // sub-type, ONE supertype (idx 0)
        0x5f, 0x00, // struct, 0 fields
      ];
      final data = _wasmWithSections([_makeSection(1, payload)]);
      expect(() => _parser.parse(data)).toThrow(WasmParseException);

      return const Pass();
    })
    ..add('wasm_module_parser/test_truncated_struct_type_is_clean_error', (_) {
      // Claims 2 fields but the bytes end after the first.
      final payload = [
        0x01, // count = 1
        0x50, 0x00, 0x5f, // sub-type, 0 supers, struct
        0x02, // 2 fields...
        0x6e, 0x01, // ...but only one field's bytes are present
      ];
      final data = _wasmWithSections([_makeSection(1, payload)]);
      expect(() => _parser.parse(data)).toThrow(WasmParseException);

      return const Pass();
    })
    ..add('wasm_module_parser/test_unknown_type_tag_is_clean_error', (_) {
      // A type entry that is neither 0x60 nor 0x50 must be a clean Err.
      final payload = [0x01, 0x42]; // count = 1, bogus tag 0x42
      final data = _wasmWithSections([_makeSection(1, payload)]);
      expect(() => _parser.parse(data)).toThrow(WasmParseException);

      return const Pass();
    })
    ..add('wasm_module_parser/test_function_section', (_) {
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
      expect(m.functions).toEqual([0, 1]);

      return const Pass();
    })
    ..add('wasm_module_parser/test_function_code_length_mismatch_is_rejected',
        (_) {
      // Function section declares 1 function; code section declares 0.
      final funcPayload = [...encodeUnsigned(1), ...encodeUnsigned(0)];
      final data = _wasmWithSections([_makeSection(3, funcPayload)]);
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message)
            .toContain('function and code section have inconsistent lengths');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/test_export_section', (_) {
      // Export function 0 as "main".
      final payload = [
        0x01, // count = 1
        ..._encodeStr('main'),
        0x00, // Function
        ...encodeUnsigned(0), // index = 0
      ];
      final data = _wasmWithSections([_makeSection(7, payload)]);
      final m = _parser.parse(data);
      expect(m.exports.length).toEqual(1);
      expect(m.exports[0] ==
              const ExportEntry(
                  name: 'main', kind: ExternalKind.function, index: 0))
          .toBeTruthy();

      return const Pass();
    })
    ..add('wasm_module_parser/test_code_section', (_) {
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
      expect(m.code.length).toEqual(1);
      expect(m.code[0].locals).toEqual([ValueType.i32, ValueType.i32]);
      expect(m.code[0].code.toList()).toEqual([0x0b]);

      return const Pass();
    })
    ..add('wasm_module_parser/test_import_section_function', (_) {
      final payload = [
        0x01, // count = 1
        ..._encodeStr('env'),
        ..._encodeStr('abort'),
        0x00, // Function
        ...encodeUnsigned(0), // type index = 0
      ];
      final data = _wasmWithSections([_makeSection(2, payload)]);
      final m = _parser.parse(data);
      expect(m.imports.length).toEqual(1);
      expect(m.imports[0].moduleName).toEqual('env');
      expect(m.imports[0].name).toEqual('abort');
      expect(m.imports[0].kind == ExternalKind.function).toBeTruthy();
      expect(m.imports[0].typeInfo == const ImportFunction(0)).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_module_parser/test_memory_section', (_) {
      // One memory with min=1 page, no max.
      final payload = [0x01, 0x00, 0x01]; // count=1, flags=0, min=1
      final data = _wasmWithSections([_makeSection(5, payload)]);
      final m = _parser.parse(data);
      expect(m.memories.length).toEqual(1);
      expect(m.memories[0] == const MemoryType(Limits(min: 1))).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_module_parser/test_memory_section_is64', (_) {
      // One 64-bit memory with min=1 page, no max.
      final payload = [0x01, 0x04, 0x01]; // count=1, flags=0x04, min=1
      final data = _wasmWithSections([_makeSection(5, payload)]);
      final m = _parser.parse(data);
      expect(m.memories.length).toEqual(1);
      expect(m.memories[0] == const MemoryType(Limits(min: 1), is64: true))
          .toBeTruthy();

      return const Pass();
    })
    ..add('wasm_module_parser/test_memory_section_is64_wide_limits', (_) {
      final big = 0xffffffff + 42;
      final payload = [
        0x01, 0x05, // count=1, flags=0x05 (64-bit, has max)
        ...encodeUnsigned(big),
        ...encodeUnsigned(big + 8),
      ];
      final data = _wasmWithSections([_makeSection(5, payload)]);
      final m = _parser.parse(data);
      expect(m.memories.length).toEqual(1);
      expect(m.memories[0].is64).toBeTruthy();
      expect(m.memories[0].limits.min == big).toBeTruthy();
      expect(m.memories[0].limits.max == big + 8).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_module_parser/test_table_section_is64', (_) {
      final payload = [
        0x01, // count = 1
        0x70, // funcref
        0x04, // flags = 0x04 (64-bit index)
        ...encodeUnsigned(1), // min = 1 (u64leb)
      ];
      final data = _wasmWithSections([_makeSection(4, payload)]);
      final m = _parser.parse(data);
      expect(m.tables.length).toEqual(1);
      expect(m.tables[0] ==
              const TableType(
                  elementType: funcRef, limits: Limits(min: 1), is64: true))
          .toBeTruthy();

      return const Pass();
    })
    ..add('wasm_module_parser/test_table_section_is64_wide_limits', (_) {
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
      expect(m.tables.length).toEqual(1);
      expect(m.tables[0].is64).toBeTruthy();
      expect(m.tables[0].limits.min == big).toBeTruthy();
      expect(m.tables[0].limits.max == big + 8).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_module_parser/test_table_section', (_) {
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
      expect(m.tables.length).toEqual(1);
      expect(m.tables[0].elementType).toEqual(0x70);
      expect(m.tables[0].limits == const Limits(min: 0, max: 100)).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_module_parser/test_global_section', (_) {
      // global i32 (i32.const 42).
      final payload = [
        0x01, // count = 1
        0x7f, // i32
        0x00, // immutable
        0x41, 0x2a, 0x0b, // i32.const 42; end
      ];
      final data = _wasmWithSections([_makeSection(6, payload)]);
      final m = _parser.parse(data);
      expect(m.globals.length).toEqual(1);
      expect(m.globals[0].globalType ==
              const GlobalType(valueType: ValueType.i32, mutable: false))
          .toBeTruthy();
      expect(m.globals[0].initExpr.toList()).toEqual([0x41, 0x2a, 0x0b]);

      return const Pass();
    })
    ..add(
        'wasm_module_parser/test_global_ref_func_funcidx_immediate_is_not_misparsed_as_end',
        (_) {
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
      expect(m.globals.length).toEqual(1);
      expect(m.globals[0].initExpr.toList()).toEqual([0xd2, 0x0b, 0x0b]);

      return const Pass();
    })
    ..add(
        'wasm_module_parser/test_global_ref_null_concrete_typeidx_immediate_is_not_misparsed_as_end',
        (_) {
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
      expect(m.globals.length).toEqual(1);
      expect(m.globals[0].initExpr.toList()).toEqual([0xd0, 0x63, 0x0b, 0x0b]);

      return const Pass();
    })
    ..add(
        'wasm_module_parser/test_global_section_rejects_malformed_mutability_byte',
        (_) {
      final payload = [
        0x01, // count = 1
        0x7f, // i32
        0x04, // malformed mutability (not 0 or 1)
        0x41, 0x2a, 0x0b, // i32.const 42; end
      ];
      final data = _wasmWithSections([_makeSection(6, payload)]);
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('malformed mutability');
      }

      return const Pass();
    })
    ..add(
        'wasm_module_parser/test_import_global_rejects_malformed_mutability_byte',
        (_) {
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
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('malformed mutability');
      }

      return const Pass();
    })
    ..add(
        'wasm_module_parser/test_struct_field_rejects_malformed_mutability_byte',
        (_) {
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
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('malformed mutability');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/test_data_section', (_) {
      // Data at memory 0, offset i32.const 0, content = [0xDE, 0xAD].
      final payload = [
        0x01, // count = 1
        0x00, // mem_idx = 0
        0x41, 0x00, 0x0b, // i32.const 0; end
        0x02, 0xde, 0xad, // 2 bytes
      ];
      final data = _wasmWithSections([_makeSection(11, payload)]);
      final m = _parser.parse(data);
      expect(m.data.length).toEqual(1);
      expect(m.data[0].memoryIndex).toEqual(0);
      expect(m.data[0].offsetExpr.toList()).toEqual([0x41, 0x00, 0x0b]);
      expect(m.data[0].data.toList()).toEqual([0xde, 0xad]);

      return const Pass();
    })
    ..add(
        'wasm_module_parser/test_data_count_section_matching_data_section_parses_fine',
        (_) {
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
      expect(m.data.length).toEqual(1);

      return const Pass();
    })
    ..add('wasm_module_parser/test_data_count_section_mismatch_is_rejected',
        (_) {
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
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message)
            .toContain('data count and data section have inconsistent lengths');
      }

      return const Pass();
    })
    ..add(
        'wasm_module_parser/test_missing_data_count_section_flag_set_when_section_absent',
        (_) {
      final data = _wasmWithSections([]);
      final m = _parser.parse(data);
      expect(m.missingDataCountSection).toBeTruthy();

      return const Pass();
    })
    ..add(
        'wasm_module_parser/test_missing_data_count_section_flag_false_when_section_present',
        (_) {
      final dataCountPayload = [0x00]; // declares 0 segments
      final data = _wasmWithSections([_makeSection(12, dataCountPayload)]);
      final m = _parser.parse(data);
      expect(m.missingDataCountSection).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_module_parser/test_element_section', (_) {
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
      expect(m.elements.length).toEqual(1);
      expect(m.elements[0].tableIndex).toEqual(0);
      expect(m.elements[0].offsetExpr.toList()).toEqual([0x41, 0x00, 0x0b]);
      expect(m.elements[0].functionIndices).toEqual([0, 1]);

      return const Pass();
    })
    ..add(
        'wasm_module_parser/element_section_func_count_does_not_preallocate_beyond_max_prealloc',
        (_) {
      // A crafted func_count of u32::MAX on a truncated stream must error
      // cleanly (a missing byte on the first read), not hang allocating.
      final payload = [
        0x01, // count = 1
        0x00, // table_idx = 0
        0x41, 0x00, 0x0b, // offset_expr
        ...encodeUnsigned(0xffffffff), // func_count, nothing follows
      ];
      final data = _wasmWithSections([_makeSection(9, payload)]);
      expect(() => _parser.parse(data)).toThrow(WasmParseException);

      return const Pass();
    })
    ..add('wasm_module_parser/test_start_section', (_) {
      final payload = [...encodeUnsigned(5)]; // start = func 5
      final data = _wasmWithSections([_makeSection(8, payload)]);
      final m = _parser.parse(data);
      expect(m.start).toEqual(5);

      return const Pass();
    })
    ..add('wasm_module_parser/test_custom_section', (_) {
      final payload = [..._encodeStr('name'), 0x01, 0x02, 0x03];
      final data = _wasmWithSections([_makeSection(0, payload)]);
      final m = _parser.parse(data);
      expect(m.customs.length).toEqual(1);
      expect(m.customs[0].name).toEqual('name');
      expect(m.customs[0].data.toList()).toEqual([0x01, 0x02, 0x03]);

      return const Pass();
    })
    ..add('wasm_module_parser/test_multi_section_module', (_) {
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
      expect(m.types.length).toEqual(1);
      expect(m.functions).toEqual([0]);
      expect(m.exports[0].name).toEqual('add');
      expect(m.code.length).toEqual(1);
      expect(m.code[0].locals).toHaveLength(0);

      return const Pass();
    })
    ..add('wasm_module_parser/test_error_bad_magic', (_) {
      final data = [0xff, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.offset).toEqual(0);
        expect(e.message).toContain('bad magic');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/test_error_wrong_version', (_) {
      final data = [0x00, 0x61, 0x73, 0x6d, 0x02, 0x00, 0x00, 0x00];
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.offset).toEqual(4);
        expect(e.message).toContain('version');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/test_error_empty_data', (_) {
      try {
        _parser.parse([]);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message.contains('too short') || e.message.contains('8 bytes'))
            .toBeTruthy();
      }

      return const Pass();
    })
    ..add('wasm_module_parser/test_error_truncated_header', (_) {
      final data = [0x00, 0x61, 0x73]; // only 3 bytes
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message.contains('too short') || e.message.contains('8 bytes'))
            .toBeTruthy();
      }

      return const Pass();
    })
    ..add('wasm_module_parser/test_error_truncated_section_payload', (_) {
      // Type section that claims 10 bytes but only has 1.
      final data = [
        ..._minimalModule(),
        0x01, // section id = type
        ...encodeUnsigned(10), // size = 10 bytes
        0x01, // only 1 byte of payload
      ];
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message.contains('unexpected end') ||
                e.message.contains('need') ||
                e.message.contains('remain'))
            .toBeTruthy();
      }

      return const Pass();
    })
    ..add('wasm_module_parser/test_round_trip', (_) {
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
      expect(m.types[0] == FuncType(params: [], results: [])).toBeTruthy();
      expect(m.functions).toEqual([0]);
      expect(m.exports[0] ==
              const ExportEntry(
                  name: 'nop', kind: ExternalKind.function, index: 0))
          .toBeTruthy();
      expect(m.code[0].locals).toHaveLength(0);
      expect(m.code[0].code.toList()).toEqual([0x0b]);

      return const Pass();
    })
    ..add('wasm_module_parser/test_import_table', (_) {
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
      expect(info is ImportTable).toBeTruthy();
      expect((info as ImportTable).tableType.elementType).toEqual(0x70);
      expect(info.tableType.limits.min).toEqual(10);

      return const Pass();
    })
    ..add('wasm_module_parser/test_import_memory', (_) {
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
      expect(info is ImportMemory).toBeTruthy();
      expect((info as ImportMemory).memoryType.limits ==
              const Limits(min: 1, max: 4))
          .toBeTruthy();

      return const Pass();
    })
    ..add('wasm_module_parser/test_import_global', (_) {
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
      expect(info is ImportGlobal).toBeTruthy();
      expect((info as ImportGlobal).globalType.valueType == ValueType.i32)
          .toBeTruthy();
      expect(info.globalType.mutable).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_module_parser/test_multiple_type_entries', (_) {
      // Two function types: (i32)->() and ()->(f64).
      final payload = [
        0x02, // 2 types
        0x60, 0x01, 0x7f, 0x00, // (i32) -> ()
        0x60, 0x00, 0x01, 0x7c, // () -> (f64)
      ];
      final data = _wasmWithSections([_makeSection(1, payload)]);
      final m = _parser.parse(data);
      expect(m.types.length).toEqual(2);
      expect(m.types[0].params).toEqual([ValueType.i32]);
      expect(m.types[0].results).toHaveLength(0);
      expect(m.types[1].params).toHaveLength(0);
      expect(m.types[1].results).toEqual([ValueType.f64]);

      return const Pass();
    })
    ..add('wasm_module_parser/v128_result_type_decodes_from_the_type_section',
        (_) {
      final payload = [
        0x01, // 1 type
        0x60, 0x00, 0x01, 0x7b, // () -> (v128)
      ];
      final data = _wasmWithSections([_makeSection(1, payload)]);
      final m = _parser.parse(data);
      expect(m.types.length).toEqual(1);
      expect(m.types[0].params).toHaveLength(0);
      expect(m.types[0].results).toEqual([ValueType.v128]);

      return const Pass();
    })
    ..add(
        'wasm_module_parser/v128_param_and_local_type_decode_from_a_real_function_body',
        (_) {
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
      expect(m.types[0].params).toEqual([ValueType.v128]);
      expect(m.types[0].results).toEqual([ValueType.v128]);
      expect(m.code[0].locals).toEqual([ValueType.v128]);

      return const Pass();
    })
    ..add('wasm_module_parser/test_error_display', (_) {
      const err = WasmParseException('test error', 42);
      final s = err.toString();
      expect(s).toContain('42');
      expect(s).toContain('test error');

      return const Pass();
    })
    ..add('wasm_module_parser/test_custom_section_before_type', (_) {
      // Custom sections may appear anywhere.
      final customPayload = [..._encodeStr('debug'), ...utf8.encode('hello')];
      final typePayload = [0x01, 0x60, 0x00, 0x00]; // () -> ()

      final data = _wasmWithSections([
        _makeSection(0, customPayload),
        _makeSection(1, typePayload),
        _makeSection(0, [..._encodeStr('after'), 0xff]),
      ]);
      final m = _parser.parse(data);
      expect(m.types.length).toEqual(1);
      expect(m.customs.length).toEqual(2);
      expect(m.customs[0].name).toEqual('debug');
      expect(m.customs[1].name).toEqual('after');

      return const Pass();
    })
    ..add('wasm_module_parser/test_memory_with_max', (_) {
      final payload = [
        0x01, // count = 1
        0x01, // flags: has max
        ...encodeUnsigned(2), // min = 2
        ...encodeUnsigned(8), // max = 8
      ];
      final data = _wasmWithSections([_makeSection(5, payload)]);
      final m = _parser.parse(data);
      expect(m.memories[0].limits == const Limits(min: 2, max: 8)).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_module_parser/test_code_multiple_local_decls', (_) {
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
      expect(m.code[0].locals)
          .toEqual([ValueType.i32, ValueType.i32, ValueType.f64]);

      return const Pass();
    })
    ..add('wasm_module_parser/u32_field_non_minimal_but_in_budget_is_accepted',
        (_) {
      // 5 bytes (the max for a u32 field) encoding the value 2.
      final payload = [0x01, 0x00, 0x82, 0x80, 0x80, 0x80, 0x00];
      final data = _wasmWithSections([_makeSection(5, payload)]);
      final m = _parser.parse(data);
      expect(m.memories[0].limits.min).toEqual(2);

      return const Pass();
    })
    ..add('wasm_module_parser/u32_field_overlong_is_rejected', (_) {
      // 6-byte LEB, one too many.
      final payload = [0x01, 0x00, 0x82, 0x80, 0x80, 0x80, 0x80, 0x00];
      final data = _wasmWithSections([_makeSection(5, payload)]);
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('too long');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/u32_field_out_of_range_is_rejected', (_) {
      // min = 2^32: in-budget byte count, value one bit too wide.
      final payload = [0x01, 0x00, 0x80, 0x80, 0x80, 0x80, 0x10];
      final data = _wasmWithSections([_makeSection(5, payload)]);
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('too large');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/i32_const_overlong_is_rejected', (_) {
      final payload = [
        0x01, 0x7f, 0x00, // 1 global, i32, immutable
        0x41, // i32.const
        0x80, 0x80, 0x80, 0x80, 0x80, 0x00, // 6-byte signed LEB — one too many
        0x0b, // end
      ];
      final data = _wasmWithSections([_makeSection(6, payload)]);
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('too long');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/i32_const_out_of_range_padding_is_rejected', (_) {
      final payload = [
        0x01, 0x7f, 0x00, // 1 global, i32, immutable
        0x41, // i32.const
        0x80, 0x80, 0x80, 0x80, 0x70, // padding bits inconsistent with sign
        0x0b, // end
      ];
      final data = _wasmWithSections([_makeSection(6, payload)]);
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('too large');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/u32_field_truncated_mid_leb128_is_rejected', (_) {
      final payload = [0x01, 0x00, 0x82, 0x80]; // partial LEB, wants more
      final data = _wasmWithSections([_makeSection(5, payload)]);
      expect(() => _parser.parse(data)).toThrow(WasmParseException);

      return const Pass();
    })
    ..add('wasm_module_parser/u64_field_out_of_range_is_rejected', (_) {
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
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('too large');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/unrecognized_section_id_is_rejected', (_) {
      final data = [
        ..._minimalModule(),
        0x0e, // id 14 — not Custom(0), not in 1..=12
        ...encodeUnsigned(1),
        0x00,
      ];
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('malformed section id');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/repeated_section_is_rejected', (_) {
      // Two Global sections back to back — same id twice.
      final payload = [0x00]; // count = 0
      final data = _wasmWithSections(
          [_makeSection(6, payload), _makeSection(6, payload)]);
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('unexpected content after last section');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/out_of_order_sections_are_rejected', (_) {
      // Export(7) before Import(2) — valid ids, wrong order.
      final exportPayload = [0x00]; // count = 0
      final importPayload = [0x00]; // count = 0
      final data = _wasmWithSections(
          [_makeSection(7, exportPayload), _makeSection(2, importPayload)]);
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('unexpected content after last section');
      }

      return const Pass();
    })
    ..add(
        'wasm_module_parser/data_count_before_code_is_accepted_despite_higher_numeric_id',
        (_) {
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
      (() => _parser.parse(data))();

      return const Pass();
    })
    ..add('wasm_module_parser/custom_sections_may_repeat_and_appear_anywhere',
        (_) {
      List<int> custom(String name) => [..._encodeStr(name), 1, 2, 3];
      final data = _wasmWithSections([
        _makeSection(0, custom('a')),
        _makeSection(1, [0x00]), // empty type section
        _makeSection(0, custom('b')),
        _makeSection(0, custom('c')),
      ]);
      final m = _parser.parse(data);
      expect(m.customs.length).toEqual(3);

      return const Pass();
    })
    ..add(
        'wasm_module_parser/section_size_mismatch_with_leftover_bytes_is_rejected',
        (_) {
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
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('section size mismatch');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/malformed_limits_flags_is_rejected', (_) {
      final payload = [0x01, 0x08, 0x00]; // count=1, flags=0x08, min=0
      final data = _wasmWithSections([_makeSection(5, payload)]);
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('malformed limits flags');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/too_many_locals_is_rejected', (_) {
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
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('too many locals');
      }

      return const Pass();
    })
    ..add(
        'wasm_module_parser/function_body_not_ending_in_end_opcode_is_rejected',
        (_) {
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
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('END opcode expected');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/rejects_unknown_external_kind_bytes', (_) {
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
        expect(() => _parser.parse(bytes)).toThrow(WasmParseException);
      }

      return const Pass();
    })
    ..add('wasm_module_parser/rejects_truncated_constant_expression', (_) {
      // Preserved pre-extension intent: an init expression cut off
      // before its end opcode is a clean rejection.
      final badGlobal = _wasmWithSections([
        _makeSection(6, [1, 0x7f, 0x00, 0x41, 0x2a]),
      ]);
      expect(() => _parser.parse(badGlobal)).toThrow(WasmParseException);

      return const Pass();
    })
    ..add('wasm_module_parser/error_equality_and_display', (_) {
      const err = WasmParseException('test error', 42);
      expect(err.toString())
          .toEqual('WASM parse error at offset 42: test error');
      expect(err == const WasmParseException('test error', 42)).toBeTruthy();
      expect(err.hashCode ==
              const WasmParseException('test error', 42).hashCode)
          .toBeTruthy();
      expect(err == const WasmParseException('other', 42)).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_module_parser/rejects_invalid_utf8_in_names', (_) {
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
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('invalid UTF-8');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/init_expr_immediate_shapes', (_) {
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
      expect(m.globals.length).toEqual(4);
      expect(m.globals[0].initExpr.toList()).toEqual([0x42, 0x01, 0x0b]);
      expect(m.globals[1].initExpr.toList())
          .toEqual([0x43, 0x00, 0x00, 0x80, 0x3f, 0x0b]);
      expect(m.globals[2].initExpr.toList()).toEqual(
          [0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf0, 0x3f, 0x0b]);
      expect(m.globals[3].initExpr.toList()).toEqual([0x23, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('wasm_module_parser/rejects_overlong_global_get_index_in_init_expr',
        (_) {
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
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('too long');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/reference_type_bytes_decode_as_global_types',
        (_) {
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
        expect(m.globals.single.globalType.valueType == expected).toBeTruthy();
      }

      return const Pass();
    })
    ..add('wasm_module_parser/rejects_unknown_value_type_byte', (_) {
      final payload = [0x01, 0x00, 0x00, 0x41, 0x00, 0x0b];
      final data = _wasmWithSections([_makeSection(6, payload)]);
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('unknown value type byte');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/rejects_table_with_init_expression', (_) {
      // 0x40 leading byte: a longer entry shape this decoder cannot
      // represent — a loud error, never a silent misparse.
      final payload = [0x01, 0x40, 0x00, 0x70, 0x00, 0x00, 0x41, 0x00, 0x0b];
      final data = _wasmWithSections([_makeSection(4, payload)]);
      try {
        _parser.parse(data);
        throw BootstrapAssertionError('expected WasmParseException');
      } on WasmParseException catch (e) {
        expect(e.message).toContain('explicit init expression');
      }

      return const Pass();
    })
    ..add('wasm_module_parser/element_section_passive_mode', (_) {
      // flags=1: passive funcidx-list with elemkind byte.
      final payload = [
        0x01, // count = 1
        0x01, // flags = 1 (passive)
        0x00, // elemkind = funcref
        0x02, 0x05, 0x06, // 2 entries
      ];
      final data = _wasmWithSections([_makeSection(9, payload)]);
      final m = _parser.parse(data);
      expect(m.elements.single.isPassive).toBeTruthy();
      expect(m.elements.single.functionIndices).toEqual([5, 6]);
      expect(m.elements.single.itemExprs.length).toEqual(2);

      return const Pass();
    })
    ..add('wasm_module_parser/element_section_explicit_table_mode', (_) {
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
      expect(m.elements.single.tableIndex).toEqual(3);
      expect(m.elements.single.isPassive).toBeFalsy();
      expect(m.elements.single.functionIndices).toEqual([7]);

      return const Pass();
    })
    ..add('wasm_module_parser/element_section_exprs_mode', (_) {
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
      expect(m.elements.single.isPassive).toBeTruthy();
      expect(m.elements.single.functionIndices).toEqual([9, null]);
      expect(m.elements.single.itemExprs[0].toList())
          .toEqual([0xd2, 0x09, 0x0b]);
      expect(m.elements.single.itemExprs[1].toList())
          .toEqual([0xd0, 0x70, 0x0b]);
      expect(m.elements.single.declaredType == ValueType.funcref).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_module_parser/element_section_rejects_bad_modes_and_tags', (_) {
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
      expect(throwsWith('elemkind', seg([0x01, 0x01, 0x00]))).toBeTruthy();
      // Bad elemkind in mode 2.
      expect(throwsWith(
              'elemkind', seg([0x02, 0x00, 0x41, 0x00, 0x0b, 0x01, 0x00])))
          .toBeTruthy();
      // Bad reftype in mode 5.
      expect(throwsWith('reftype', seg([0x05, 0x6f, 0x00]))).toBeTruthy();
      // Unsupported modes 3/4/6/7.
      for (final flags in [0x03, 0x04, 0x06, 0x07]) {
        expect(throwsWith('mode flags', seg([flags, 0x00]))).toBeTruthy();
      }
      // Bad exprs-list opcode and missing end in mode 5.
      expect(throwsWith('exprs-list entry opcode',
          seg([0x05, 0x70, 0x01, 0x41, 0x00, 0x0b]))).toBeTruthy();
      expect(throwsWith('terminating end opcode',
          seg([0x05, 0x70, 0x01, 0xd2, 0x00, 0x00]))).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_module_parser/data_section_passive_and_explicit_modes', (_) {
      final passive = [0x01, 0x01, 0x02, 0xaa, 0xbb]; // flags=1, 2 bytes
      final explicit = [
        0x01, // count = 1
        0x02, // flags = 2
        0x01, // mem_idx = 1
        0x41, 0x00, 0x0b, // offset
        0x01, 0xcc, // 1 byte
      ];
      final m1 = _parser.parse(_wasmWithSections([_makeSection(11, passive)]));
      expect(m1.data.single.isPassive).toBeTruthy();
      expect(m1.data.single.data.toList()).toEqual([0xaa, 0xbb]);
      final m2 = _parser.parse(_wasmWithSections([_makeSection(11, explicit)]));
      expect(m2.data.single.memoryIndex).toEqual(1);
      expect(m2.data.single.isPassive).toBeFalsy();
      // Unsupported mode.
      try {
        (() => _parser.parse(_wasmWithSections([
              _makeSection(11, [0x01, 0x03, 0x00])
            ])))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(((e) =>
                e is WasmParseException && e.message.contains('mode flags'))(e))
            .toBeTruthy();
      }

      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
