import 'dart:typed_data';

import 'package:coding_adventures_wasm_types/wasm_types.dart';
import 'package:test/test.dart';

void main() {
  test('resolves value types from bytes', () {
    expect(ValueType.fromCode(0x7f), ValueType.i32);
    expect(ValueType.fromCode(0x7c), ValueType.f64);
  });

  test('builds a mutable module container', () {
    final module = WasmModule();
    module.types
        .add(FuncType(params: [ValueType.i32], results: [ValueType.i32]));
    module.functions.add(0);

    expect(module.types.single.params, [ValueType.i32]);
    expect(module.functions.single, 0);
  });

  test('value_type_byte_values', () {
    expect(ValueType.i32.encode(), [0x7f], reason: 'i32 tag');
    expect(ValueType.i64.encode(), [0x7e], reason: 'i64 tag');
    expect(ValueType.f32.encode(), [0x7d], reason: 'f32 tag');
    expect(ValueType.f64.encode(), [0x7c], reason: 'f64 tag');
    expect(ValueType.anyref.encode(), [0x6e], reason: 'anyref tag');
    expect(ValueType.i31ref.encode(), [0x6c], reason: 'i31ref tag');
    expect(const ValueTypeStructRef(0).encode(), [0x63, 0x00],
        reason: 'struct ref tag');
    expect(const ValueTypeStructRef(1).encode(), [0x63, 0x01]);
    expect(const ValueTypeConcreteFuncRef(0).encode(), [0x63, 0x00],
        reason: 'concrete func ref tag');
    expect(const ValueTypeConcreteFuncRef(1).encode(), [0x63, 0x01]);
    expect(ValueType.funcref.encode(), [0x70], reason: 'funcref tag');
    expect(ValueType.externref.encode(), [0x6f], reason: 'externref tag');
  });

  test('value_type_byte_tag_singles', () {
    expect(ValueType.i32.byteTag, 0x7f);
    expect(ValueType.i64.byteTag, 0x7e);
    expect(ValueType.f32.byteTag, 0x7d);
    expect(ValueType.f64.byteTag, 0x7c);
    expect(ValueType.anyref.byteTag, 0x6e);
    expect(ValueType.i31ref.byteTag, 0x6c);
    expect(const ValueTypeStructRef(0).byteTag, isNull);
    expect(const ValueTypeConcreteFuncRef(0).byteTag, isNull);
    expect(ValueType.funcref.byteTag, 0x70);
    expect(ValueType.externref.byteTag, 0x6f);
  });

  test('every_value_type_variant_encodes_decodes_and_names', () {
    // Port-wide table: name, tag, and encoding for all 25 variants.
    // (tag == null for the multi-byte reference encodings.)
    final rows = <(ValueType, String, int?, List<int>)>[
      (ValueType.i32, 'i32', 0x7f, [0x7f]),
      (ValueType.i64, 'i64', 0x7e, [0x7e]),
      (ValueType.f32, 'f32', 0x7d, [0x7d]),
      (ValueType.f64, 'f64', 0x7c, [0x7c]),
      (ValueType.v128, 'v128', 0x7b, [0x7b]),
      (ValueType.anyref, 'anyref', 0x6e, [0x6e]),
      (ValueType.eqref, 'eqref', 0x6d, [0x6d]),
      (ValueType.structRefAny, 'structRefAny', 0x6b, [0x6b]),
      (ValueType.i31ref, 'i31ref', 0x6c, [0x6c]),
      (ValueType.arrayRefAny, 'arrayRefAny', 0x6a, [0x6a]),
      (ValueType.funcref, 'funcref', 0x70, [0x70]),
      (ValueType.externref, 'externref', 0x6f, [0x6f]),
      (ValueType.exnref, 'exnref', 0x69, [0x69]),
      (ValueType.nullFuncref, 'nullFuncref', 0x73, [0x73]),
      (ValueType.nullExternref, 'nullExternref', 0x72, [0x72]),
      (ValueType.nullExnref, 'nullExnref', 0x74, [0x74]),
      (ValueType.nullRef, 'nullRef', 0x71, [0x71]),
      (ValueType.nonNullArrayAny, 'nonNullArrayAny', null, [0x64, 0x66]),
      (ValueType.nonNullAnyref, 'nonNullAnyref', null, [0x64, 0x6e]),
      (const ValueTypeStructRef(300), 'structRef', null, [0x63, 0xac, 0x02]),
      (
        const ValueTypeConcreteFuncRef(300),
        'concreteFuncRef',
        null,
        [0x63, 0xac, 0x02]
      ),
      (
        const ValueTypeNonNullStructRef(300),
        'nonNullStructRef',
        null,
        [0x64, 0xac, 0x02]
      ),
      (
        const ValueTypeNonNullConcreteFuncRef(300),
        'nonNullConcreteFuncRef',
        null,
        [0x64, 0xac, 0x02]
      ),
      (const ValueTypeArrayRef(300), 'arrayRef', null, [0x63, 0xac, 0x02]),
      (
        const ValueTypeNonNullArrayRef(300),
        'nonNullArrayRef',
        null,
        [0x64, 0xac, 0x02]
      ),
    ];
    expect(rows.length, 25);
    final hashes = <int>{};
    for (final (v, name, tag, bytes) in rows) {
      expect(v.name, name);
      expect(v.byteTag, tag);
      expect(v.encode(), bytes);
      if (tag != null) expect(ValueType.fromCode(tag), v);
      hashes.add(v.hashCode);
      expect(v.toString(), isNotEmpty);
    }
    // Distinct variants hash distinctly (singletons) at least across
    // the single-byte tags.
    expect(hashes.length, greaterThan(15));
    // Multi-byte tags cannot be decoded from one byte.
    expect(() => ValueType.fromCode(0x63), throwsArgumentError);
    expect(() => ValueType.fromCode(0x64), throwsArgumentError);
    expect(() => ValueType.fromCode(0x00), throwsArgumentError);
  });

  test('value_type_funcref_externref_are_distinct', () {
    expect(ValueType.funcref, isNot(ValueType.externref));
    expect(ValueType.funcref, isNot(ValueType.anyref));
    expect(ValueType.externref, isNot(ValueType.anyref));
  });

  test('value_type_concrete_func_ref_distinct_from_struct_ref_and_funcref', () {
    expect(
        const ValueTypeConcreteFuncRef(0), isNot(const ValueTypeStructRef(0)));
    expect(const ValueTypeConcreteFuncRef(0), isNot(ValueType.funcref));
    expect(const ValueTypeConcreteFuncRef(0),
        isNot(const ValueTypeConcreteFuncRef(1)));
    expect(
        const ValueTypeConcreteFuncRef(3), const ValueTypeConcreteFuncRef(3));
  });

  test('external_kind_byte_values', () {
    expect(ExternalKind.function.code, 0x00);
    expect(ExternalKind.table.code, 0x01);
    expect(ExternalKind.memory.code, 0x02);
    expect(ExternalKind.global.code, 0x03);
    expect(ExternalKind.tag.code, 0x04);
    expect(ExternalKind.fromCode(0x04), ExternalKind.tag);
    expect(() => ExternalKind.fromCode(0x05), throwsArgumentError);
  });

  test('block_type_empty_constant', () {
    expect(emptyBlockType, 0x40);
  });

  test('func_type_construction_and_equality', () {
    final a = FuncType(
      params: [ValueType.i32, ValueType.i64],
      results: [ValueType.f32],
    );
    final b = FuncType(
      params: [ValueType.i32, ValueType.i64],
      results: [ValueType.f32],
    );
    expect(a, b);
    expect(a.hashCode, b.hashCode);
    expect(a.toString(), isNotEmpty);
    expect(makeFuncType([ValueType.i32], [ValueType.i32]),
        FuncType(params: [ValueType.i32], results: [ValueType.i32]));
  });

  test('func_type_empty', () {
    final ft = FuncType(params: [], results: []);
    expect(ft.params, isEmpty);
    expect(ft.results, isEmpty);
  });

  test('func_type_multiple_params_and_results', () {
    final ft = FuncType(
      params: [ValueType.i32, ValueType.i32, ValueType.f64],
      results: [ValueType.i64, ValueType.f32],
    );
    expect(ft.params.length, 3);
    expect(ft.results.length, 2);
    expect(ft.params[2], ValueType.f64);
    expect(ft.results[0], ValueType.i64);
  });

  test('limits_min_only', () {
    const lim = Limits(min: 1);
    expect(lim.min, 1);
    expect(lim.max, isNull);
  });

  test('limits_min_and_max', () {
    expect(const Limits(min: 1, max: 4), const Limits(min: 1, max: 4));
    const lim = Limits(min: 1, max: 4);
    expect(lim.min, 1);
    expect(lim.max, 4);
  });

  test('memory_type_construction', () {
    const mt = MemoryType(Limits(min: 2, max: 8));
    expect(mt.limits.min, 2);
    expect(mt.limits.max, 8);
    expect(mt.shared, isFalse);
    expect(mt.is64, isFalse);
  });

  test('memory_type_is64_construction', () {
    // A real 64-bit memory's limits can exceed u32 max.
    final big = 0xffffffff + 1;
    final mt = MemoryType(Limits(min: big, max: big * 2), is64: true);
    expect(mt.is64, isTrue);
    expect(mt.limits.min, big);
    expect(mt.limits.max, big * 2);
  });

  test('table_type_default_element_type', () {
    const tt = TableType(elementType: funcRef, limits: Limits(min: 0));
    expect(tt.elementType, 0x70);
    expect(tt.elementType, funcRef);
    expect(tt.is64, isFalse);
  });

  test('table_type_is64_construction', () {
    final big = 0xffffffff + 1;
    final tt = TableType(
        elementType: funcRef,
        limits: Limits(min: big, max: big * 2),
        is64: true);
    expect(tt.is64, isTrue);
    expect(tt.limits.min, big);
    expect(tt.limits.max, big * 2);
  });

  test('global_type_mutability', () {
    const mutableG = GlobalType(valueType: ValueType.i32, mutable: true);
    const constG = GlobalType(valueType: ValueType.f64, mutable: false);
    expect(mutableG.mutable, isTrue);
    expect(constG.mutable, isFalse);
    expect(mutableG.valueType, ValueType.i32);
    expect(constG.valueType, ValueType.f64);
    expect(mutableG.valueType.encode(), [0x7f]);
    expect(constG.valueType.encode(), [0x7c]);
  });

  test('import_function', () {
    const imp = ImportEntry(
      moduleName: 'env',
      name: 'abort',
      kind: ExternalKind.function,
      typeInfo: ImportFunction(0),
    );
    expect(imp.kind, ExternalKind.function);
    expect(imp.typeInfo, const ImportFunction(0));
  });

  test('import_table', () {
    const imp = ImportEntry(
      moduleName: 'env',
      name: 'table',
      kind: ExternalKind.table,
      typeInfo:
          ImportTable(TableType(elementType: funcRef, limits: Limits(min: 0))),
    );
    expect(imp.kind, ExternalKind.table);
    expect(
        imp.typeInfo,
        const ImportTable(
            TableType(elementType: funcRef, limits: Limits(min: 0))));
  });

  test('import_memory', () {
    const imp = ImportEntry(
      moduleName: 'env',
      name: 'memory',
      kind: ExternalKind.memory,
      typeInfo: ImportMemory(MemoryType(Limits(min: 1, max: 2))),
    );
    expect(imp.kind, ExternalKind.memory);
    expect(
        imp.typeInfo, const ImportMemory(MemoryType(Limits(min: 1, max: 2))));
  });

  test('import_global', () {
    const imp = ImportEntry(
      moduleName: 'env',
      name: 'stack_ptr',
      kind: ExternalKind.global,
      typeInfo:
          ImportGlobal(GlobalType(valueType: ValueType.i32, mutable: true)),
    );
    expect(imp.kind, ExternalKind.global);
  });

  test('import_tag', () {
    const imp = ImportEntry(
      moduleName: 'env',
      name: 'e',
      kind: ExternalKind.tag,
      typeInfo: ImportTag(1),
    );
    expect(imp.kind, ExternalKind.tag);
    expect(imp.typeInfo, const ImportTag(1));
    expect(imp.typeInfo.hashCode, const ImportTag(1).hashCode);
  });

  test('export_construction', () {
    const exp =
        ExportEntry(name: 'main', kind: ExternalKind.function, index: 3);
    expect(exp.name, 'main');
    expect(exp.kind, ExternalKind.function);
    expect(exp.index, 3);
  });

  test('global_with_init_expr', () {
    // i32.const 42 ; end -> [0x41, 0x2A, 0x0B]
    final g = GlobalEntry(
      globalType: const GlobalType(valueType: ValueType.i32, mutable: false),
      initExpr: Uint8List.fromList([0x41, 0x2a, 0x0b]),
    );
    expect(g.initExpr, [0x41, 0x2a, 0x0b]);
    expect(g.globalType.valueType, ValueType.i32);
  });

  test('element_with_function_indices', () {
    final elem = ElementSegment(
      tableIndex: 0,
      offsetExpr: Uint8List.fromList([0x41, 0x00, 0x0b]), // i32.const 0; end
      functionIndices: [1, 3, 5, 7],
      isPassive: false,
      isDeclarative: false,
      itemExprs: [],
      declaredType: ValueType.funcref,
    );
    expect(elem.tableIndex, 0);
    expect(elem.functionIndices, [1, 3, 5, 7]);
    expect(elem.functionIndices.length, 4);
  });

  test('element_segment_defaults_and_null_entries', () {
    final elem = ElementSegment(
      tableIndex: 0,
      offsetExpr: Uint8List(0),
      functionIndices: [1, null],
    );
    expect(elem.isPassive, isFalse);
    expect(elem.isDeclarative, isFalse);
    expect(elem.declaredType, ValueType.funcref);
    expect(elem.itemExprs.length, 2);
    expect(
        ElementSegment(
            tableIndex: 0,
            offsetExpr: Uint8List(0),
            functionIndices: [1, null]),
        elem);
  });

  test('data_segment', () {
    final seg = DataSegment(
      memoryIndex: 0,
      offsetExpr: Uint8List.fromList([0x41, 0x80, 0x08, 0x0b]),
      data: Uint8List.fromList('hello'.codeUnits),
      isPassive: false,
    );
    expect(seg.memoryIndex, 0);
    expect(seg.data, 'hello'.codeUnits);
  });

  test('function_body', () {
    final body = FunctionBody(
      locals: [ValueType.i32, ValueType.i32],
      code: Uint8List.fromList([0x41, 0x01, 0x0b]), // i32.const 1; end
    );
    expect(body.locals.length, 2);
    expect(body.locals[0], ValueType.i32);
    expect(body.code, [0x41, 0x01, 0x0b]);
  });

  test('custom_section', () {
    final sec = CustomSection(
      name: 'name',
      data: Uint8List.fromList([0x01, 0x02, 0x03]),
    );
    expect(sec.name, 'name');
    expect(sec.data.length, 3);
  });

  test('wasm_module_has_all_fields', () {
    final m = WasmModule()
      ..types.add(FuncType(params: [], results: [ValueType.i32]))
      ..functions.add(0)
      ..memories.add(const MemoryType(Limits(min: 1)))
      ..exports.add(const ExportEntry(
          name: 'main', kind: ExternalKind.function, index: 0))
      ..start = 0
      ..code.add(FunctionBody(locals: [], code: Uint8List.fromList([0x0b])));
    expect(m.types.length, 1);
    expect(m.structTypes.length, 0);
    expect(m.functions, [0]);
    expect(m.start, 0);
    expect(m.exports[0].name, 'main');
    expect(m.tags, isEmpty);
    expect(m.typeSubtyping, isEmpty);
    expect(m.arrayTypes, isEmpty);
    expect(m.typeKinds, isEmpty);
    expect(m.tableConcreteElementTypes, isEmpty);
    expect(m.missingDataCountSection, isFalse);
  });

  test('wasm_module_default_is_empty', () {
    final m = WasmModule();
    expect(m.types, isEmpty);
    expect(m.structTypes, isEmpty);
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
    expect(m.tags, isEmpty);
    expect(m.missingDataCountSection, isFalse);
  });

  test('field_type_construction', () {
    final f = FieldType.plain(ValueType.anyref, true);
    expect(f.storage, const StorageTypeVal(ValueType.anyref));
    expect(f.mutable, isTrue);

    final g = FieldType.plain(ValueType.i32, false);
    expect(g.storage, const StorageTypeVal(ValueType.i32));
    expect(g.mutable, isFalse);
  });

  test('struct_type_lispy_pair', () {
    final lispyPair = StructType(fields: [
      FieldType.plain(ValueType.anyref, true), // $head
      FieldType.plain(ValueType.anyref, true), // $tail
    ]);
    expect(lispyPair.fields.length, 2);
    expect(lispyPair.fields[0].storage, const StorageTypeVal(ValueType.anyref));
    expect(lispyPair.fields[0].mutable, isTrue);
    expect(lispyPair.fields[1].storage, const StorageTypeVal(ValueType.anyref));
    expect(lispyPair.fields[1].mutable, isTrue);
  });

  test('wasm_module_with_struct_types', () {
    final m = WasmModule()
      ..types.add(FuncType(params: [], results: []))
      ..structTypes.add(StructType(fields: [
        FieldType.plain(ValueType.anyref, true),
        FieldType.plain(ValueType.anyref, true),
      ]));
    expect(m.types.length, 1);
    expect(m.structTypes.length, 1);
  });

  test('storage_type_widened_type_extends_packed_to_i32_and_passes_through_val',
      () {
    expect(widenedType(const StorageTypeI8()), ValueType.i32);
    expect(widenedType(const StorageTypeI16()), ValueType.i32);
    expect(widenedType(const StorageTypeVal(ValueType.f64)), ValueType.f64);
  });

  test('storage_type_is_packed_and_packed_bits', () {
    expect(isPackedStorage(const StorageTypeI8()), isTrue);
    expect(isPackedStorage(const StorageTypeI16()), isTrue);
    expect(isPackedStorage(const StorageTypeVal(ValueType.i32)), isFalse);
    expect(packedBits(const StorageTypeI8()), 8);
    expect(packedBits(const StorageTypeI16()), 16);
    expect(packedBits(const StorageTypeVal(ValueType.i32)), isNull);
    expect(const StorageTypeI8().toString(), 'I8');
    expect(const StorageTypeI16().toString(), 'I16');
    expect(const StorageTypeVal(ValueType.i32).toString(), 'Val(I32)');
  });

  test('field_type_plain_matches_the_old_val_type_shape', () {
    final f = FieldType.plain(ValueType.i32, true);
    expect(f.storage, const StorageTypeVal(ValueType.i32));
    expect(f.mutable, isTrue);
  });

  test('array_type_carries_its_element_field', () {
    final at = ArrayType(element: FieldType.plain(ValueType.f32, false));
    expect(at.element.storage, const StorageTypeVal(ValueType.f32));
    expect(at.element.mutable, isFalse);
  });

  test('type_kind_equality_and_shape', () {
    expect(const TypeKindFunc(), const TypeKindFunc());
    expect(const TypeKindStruct(0), const TypeKindStruct(0));
    expect(const TypeKindStruct(0), isNot(const TypeKindStruct(1)));
    expect(const TypeKindArray(2), const TypeKindArray(2));
    expect(const TypeKindFunc(), isNot(const TypeKindStruct(0)));
    expect(const TypeKindFunc().toString(), 'Func');
    expect(const TypeKindStruct(1).toString(), 'Struct(1)');
    expect(const TypeKindArray(2).toString(), 'Array(2)');
  });

  test('struct_type_at_uses_type_kinds_when_present', () {
    // A struct declared between two funcs in flat index space (index 1)
    // — exactly the interleaving the legacy formula cannot represent.
    final m = WasmModule()
      ..types.addAll([
        FuncType(params: [], results: []),
        FuncType(params: [], results: []), // dummy at struct's flat index
        FuncType(params: [ValueType.i32], results: []),
      ])
      ..typeKinds.addAll([
        const TypeKindFunc(),
        const TypeKindStruct(0),
        const TypeKindFunc(),
      ])
      ..structTypes.add(StructType(fields: [
        FieldType.plain(ValueType.i64, false),
      ]));
    expect(m.structTypeAt(0), isNull, reason: 'index 0 is a func');
    final st = m.structTypeAt(1);
    expect(st, isNotNull, reason: 'index 1 is the struct');
    expect(st!.fields.length, 1);
    expect(m.structTypeAt(2), isNull, reason: 'index 2 is a func');
    expect(m.structTypeAt(99), isNull, reason: 'out of range');
  });

  test('struct_type_at_falls_back_to_legacy_offset_when_type_kinds_is_empty',
      () {
    final m = WasmModule()
      ..types.add(FuncType(params: [], results: []))
      ..structTypes.add(StructType(fields: [
        FieldType.plain(ValueType.anyref, true),
      ]));
    expect(m.typeKinds, isEmpty);
    final st = m.structTypeAt(1);
    expect(st, isNotNull, reason: 'legacy offset: struct 0 is at 1');
    expect(st!.fields.length, 1);
    expect(m.structTypeAt(0), isNull,
        reason: 'index 0 is the func type, not the struct');
  });

  test('array_type_at_uses_type_kinds_when_present', () {
    final m = WasmModule()
      ..types.add(FuncType(params: [], results: []))
      ..typeKinds.add(const TypeKindArray(0))
      ..arrayTypes
          .add(ArrayType(element: FieldType.plain(ValueType.i32, true)));
    final at = m.arrayTypeAt(0);
    expect(at, isNotNull, reason: 'index 0 is the array');
    expect(at!.element.mutable, isTrue);
    expect(m.structTypeAt(0), isNull, reason: 'an array is not a struct');
  });

  test('array_type_at_falls_back_to_legacy_offset_past_struct_types', () {
    final m = WasmModule()
      ..types.add(FuncType(params: [], results: []))
      ..structTypes.add(StructType(fields: []))
      ..arrayTypes
          .add(ArrayType(element: FieldType.plain(ValueType.f32, false)));
    // Legacy offset: array 0 is at types.length + structTypes.length = 2.
    expect(m.arrayTypeAt(2), isNotNull);
    expect(m.arrayTypeAt(1), isNull,
        reason: 'index 1 is the struct, not the array');
  });

  test('struct_ref_encoding', () {
    expect(const ValueTypeStructRef(0).encode(), [0x63, 0x00]);
    expect(const ValueTypeStructRef(5).encode(), [0x63, 0x05]);
    // Large index: 128 needs 2 LEB128 bytes.
    final enc = const ValueTypeStructRef(128).encode();
    expect(enc[0], 0x63);
    expect(enc.length, greaterThanOrEqualTo(3));
  });

  test('anyref_i31ref_single_byte', () {
    expect(ValueType.anyref.encode(), [0x6e]);
    expect(ValueType.i31ref.encode(), [0x6c]);
  });

  test('funcref_constant', () {
    expect(funcRef, 0x70);
    expect(externRef, 0x6f);
  });

  test('bottom_ref_types_encode_to_the_verified_tag_bytes', () {
    expect(ValueType.nullFuncref.encode(), [0x73],
        reason: 'nullfuncref / nofunc');
    expect(ValueType.nullExternref.encode(), [0x72],
        reason: 'nullexternref / noextern');
    expect(ValueType.nullExnref.encode(), [0x74], reason: 'nullexnref / noexn');
    expect(ValueType.nullRef.encode(), [0x71], reason: 'nullref / none');
  });

  test('bottom_ref_types_byte_tag_matches_encode', () {
    expect(ValueType.nullFuncref.byteTag, 0x73);
    expect(ValueType.nullExternref.byteTag, 0x72);
    expect(ValueType.nullExnref.byteTag, 0x74);
    expect(ValueType.nullRef.byteTag, 0x71);
  });

  test('bottom_ref_types_are_distinct_from_each_other_and_their_supertypes',
      () {
    expect(ValueType.nullFuncref, isNot(ValueType.funcref));
    expect(ValueType.nullExternref, isNot(ValueType.externref));
    expect(ValueType.nullExnref, isNot(ValueType.exnref));
    expect(ValueType.nullRef, isNot(ValueType.anyref));
    expect(ValueType.nullRef, isNot(ValueType.i31ref));
    expect(ValueType.nullRef, isNot(const ValueTypeStructRef(0)));
    expect(ValueType.nullFuncref, isNot(ValueType.nullExternref));
    expect(ValueType.nullFuncref, isNot(ValueType.nullExnref));
    expect(ValueType.nullFuncref, isNot(ValueType.nullRef));
    expect(ValueType.nullExternref, isNot(ValueType.nullExnref));
    expect(ValueType.nullExternref, isNot(ValueType.nullRef));
    expect(ValueType.nullExnref, isNot(ValueType.nullRef));
  });

  test('array_ref_and_non_null_array_ref_encode_like_struct_ref', () {
    expect(const ValueTypeArrayRef(0).encode(), [0x63, 0x00]);
    expect(const ValueTypeArrayRef(5).encode(), [0x63, 0x05]);
    expect(const ValueTypeNonNullArrayRef(0).encode(), [0x64, 0x00]);
    expect(const ValueTypeArrayRef(0).byteTag, isNull);
    expect(const ValueTypeNonNullArrayRef(0).byteTag, isNull);
  });

  test('non_null_concrete_refs_encode_to_the_verified_0x64_tag_byte', () {
    expect(const ValueTypeNonNullStructRef(0).encode(), [0x64, 0x00],
        reason: 'non-null struct ref tag');
    expect(const ValueTypeNonNullStructRef(5).encode(), [0x64, 0x05]);
    expect(const ValueTypeNonNullConcreteFuncRef(0).encode(), [0x64, 0x00],
        reason: 'non-null concrete func ref tag');
    expect(const ValueTypeNonNullConcreteFuncRef(1).encode(), [0x64, 0x01]);
    final enc = const ValueTypeNonNullStructRef(128).encode();
    expect(enc[0], 0x64);
    expect(enc.length, greaterThanOrEqualTo(3));
  });

  test('non_null_concrete_refs_have_no_single_byte_tag', () {
    expect(const ValueTypeNonNullStructRef(0).byteTag, isNull);
    expect(const ValueTypeNonNullConcreteFuncRef(0).byteTag, isNull);
  });

  test(
      'non_null_concrete_refs_are_distinct_rust_variants_from_their_nullable_counterparts',
      () {
    expect(
        const ValueTypeNonNullStructRef(0), isNot(const ValueTypeStructRef(0)));
    expect(const ValueTypeNonNullConcreteFuncRef(0),
        isNot(const ValueTypeConcreteFuncRef(0)));
    expect(const ValueTypeNonNullStructRef(0),
        isNot(const ValueTypeNonNullConcreteFuncRef(0)));
    expect(const ValueTypeNonNullStructRef(0),
        isNot(const ValueTypeNonNullStructRef(1)));
    expect(const ValueTypeNonNullConcreteFuncRef(3),
        const ValueTypeNonNullConcreteFuncRef(3));
  });

  test('type_subtyping_default_is_final_no_supertype_singleton_group', () {
    const st = TypeSubtyping.defaultSubtyping;
    expect(st.supertype, isNull);
    expect(st.isFinal, isTrue);
    expect(st.recGroupSize, 1);
    expect(st.recGroupPosition, 0);
  });

  test('type_subtyping_at_falls_back_to_default_when_module_never_populated_it',
      () {
    final m = WasmModule()..types.add(FuncType(params: [], results: []));
    expect(m.typeSubtypingAt(0), TypeSubtyping.defaultSubtyping);
    expect(m.typeSubtypingAt(99), TypeSubtyping.defaultSubtyping);
  });

  test('func_type_is_nominal_subtype_is_reflexive', () {
    final m = WasmModule()..types.add(FuncType(params: [], results: []));
    expect(m.funcTypeIsNominalSubtype(0, 0), isTrue);
  });

  test('func_type_is_nominal_subtype_walks_a_direct_parent_chain', () {
    // t2 sub t1, t3 sub t2 — t3 <: t2 <: t1, transitively t3 <: t1.
    final m = WasmModule()
      ..types.addAll([
        FuncType(params: [], results: []),
        FuncType(params: [], results: []),
        FuncType(params: [], results: []),
      ])
      ..typeSubtyping.addAll([
        TypeSubtyping.defaultSubtyping,
        const TypeSubtyping(
            supertype: 0, isFinal: true, recGroupSize: 1, recGroupPosition: 0),
        const TypeSubtyping(
            supertype: 1, isFinal: true, recGroupSize: 1, recGroupPosition: 0),
      ]);
    expect(m.funcTypeIsNominalSubtype(1, 0), isTrue); // direct
    expect(m.funcTypeIsNominalSubtype(2, 1), isTrue); // direct
    expect(m.funcTypeIsNominalSubtype(2, 0), isTrue); // transitive
    expect(m.funcTypeIsNominalSubtype(0, 1), isFalse);
    expect(m.funcTypeIsNominalSubtype(0, 2), isFalse);
    expect(m.funcTypeIsNominalSubtype(1, 2), isFalse);
  });

  test('func_type_is_nominal_subtype_false_for_unrelated_types', () {
    final m = WasmModule()
      ..types.addAll([
        FuncType(params: [], results: []),
        FuncType(params: [], results: []),
      ]);
    expect(m.funcTypeIsNominalSubtype(0, 1), isFalse);
    expect(m.funcTypeIsNominalSubtype(1, 0), isFalse);
  });

  test(
      'nominal_subtype_chain_with_empty_canonical_table_matches_old_nominal_only_behavior',
      () {
    final m = WasmModule()
      ..types.addAll([
        FuncType(params: [ValueType.i32], results: []),
        FuncType(params: [ValueType.i32], results: []),
        FuncType(params: [], results: []),
      ])
      ..typeSubtyping.addAll([
        TypeSubtyping.defaultSubtyping,
        const TypeSubtyping(
            supertype: 0, isFinal: true, recGroupSize: 1, recGroupPosition: 0),
        TypeSubtyping.defaultSubtyping,
      ]);
    // Declared sub chain still works with no canonical data at all.
    expect(nominalSubtypeChain(m.typeSubtyping, [], 1, 0), isTrue);
    expect(nominalSubtypeChain(m.typeSubtyping, [], 0, 2), isFalse);
  });

  test('nominal_subtype_chain_accepts_canonically_equivalent_entries', () {
    // Hand-built canonical table (no canonicalizer in this port):
    // indices 0 and 1 are structurally identical groups.
    CanonicalGroup group() => CanonicalGroup(members: [
          CanonicalSubtype(
            isFinal: true,
            supertype: null,
            comp: CanonicalCompFunc(
              params: [const CanonicalValI32()],
              results: [],
            ),
          ),
        ]);
    final table = [
      CanonicalTypeEntry(group: group(), position: 0),
      CanonicalTypeEntry(group: group(), position: 0),
    ];
    expect(nominalSubtypeChain([], table, 0, 1), isTrue);
    expect(nominalSubtypeChain([], table, 1, 0), isTrue);
    // A genuinely different member position is not equivalent.
    final other = [
      CanonicalTypeEntry(group: group(), position: 0),
      CanonicalTypeEntry(group: group(), position: 1),
    ];
    expect(nominalSubtypeChain([], other, 0, 1), isFalse);
  });

  test('func_type_is_nominal_subtype_never_loops_forever_on_a_cycle', () {
    final m = WasmModule()
      ..types.addAll([
        FuncType(params: [], results: []),
        FuncType(params: [], results: []),
      ])
      ..typeSubtyping.addAll([
        const TypeSubtyping(
            supertype: 1, isFinal: true, recGroupSize: 1, recGroupPosition: 0),
        const TypeSubtyping(
            supertype: 0, isFinal: true, recGroupSize: 1, recGroupPosition: 0),
      ]);
    expect(m.funcTypeIsNominalSubtype(0, 99), isFalse);
  });

  test('func_type_is_nominal_subtype_bounds_chain_walk_to_a_fixed_hop_cap', () {
    final n = maxSubtypeChainHops + 10;
    final m = WasmModule()
      ..types.addAll(
          List.generate(n + 1, (_) => FuncType(params: [], results: [])))
      ..typeSubtyping.add(TypeSubtyping.defaultSubtyping);
    for (var i = 1; i <= n; i++) {
      m.typeSubtyping.add(TypeSubtyping(
          supertype: i - 1,
          isFinal: false,
          recGroupSize: 1,
          recGroupPosition: 0));
    }
    // A query landing within the cap still succeeds.
    expect(m.funcTypeIsNominalSubtype(10, 0), isTrue);
    // A query past the cap reports false — a safe false negative.
    expect(m.funcTypeIsNominalSubtype(n, 0), isFalse);
  });

  test('type_group_shape_reports_size_and_position', () {
    final m = WasmModule()
      ..types.addAll([
        FuncType(params: [], results: []),
        FuncType(params: [], results: []),
      ])
      ..typeSubtyping.addAll([
        const TypeSubtyping(
            supertype: null,
            isFinal: true,
            recGroupSize: 2,
            recGroupPosition: 0),
        const TypeSubtyping(
            supertype: null,
            isFinal: true,
            recGroupSize: 2,
            recGroupPosition: 1),
      ]);
    expect(m.typeGroupShape(0), (2, 0));
    expect(m.typeGroupShape(1), (2, 1));
    expect(m.typeGroupShape(5), (1, 0));
  });

  test('canonical_type_entries_equivalent', () {
    CanonicalGroup group() => CanonicalGroup(members: [
          CanonicalSubtype(
            isFinal: true,
            supertype: null,
            comp: CanonicalCompFunc(params: [], results: []),
          ),
        ]);
    final a = CanonicalTypeEntry(group: group(), position: 0);
    final b = CanonicalTypeEntry(group: group(), position: 0);
    final c = CanonicalTypeEntry(group: group(), position: 1);
    expect(canonicalTypeEntriesEquivalent(a, b), isTrue);
    expect(canonicalTypeEntriesEquivalent(a, c), isFalse);
    expect(canonicalTypeEntriesEquivalent(null, b), isFalse);
    expect(canonicalTypeEntriesEquivalent(a, null), isFalse);
    expect(canonicalTypeEntriesEquivalent(null, null), isFalse);
    // Table-level lookup: out-of-range and null entries fail closed.
    expect(canonicalTypesEquivalent([a, null], 0, 0), isTrue);
    expect(canonicalTypesEquivalent([a, null], 0, 1), isFalse);
    expect(canonicalTypesEquivalent([a], 0, 5), isFalse);
    expect(canonicalTypesEquivalent([a], -1, 0), isFalse);
  });

  test('canonical structural equality covers every member shape', () {
    // Exercises ==/hashCode for every canonical data class.
    const field = CanonicalFieldType(
        storage: CanonicalStorageVal(CanonicalValI32()), mutable: true);
    const packed =
        CanonicalFieldType(storage: CanonicalStorageI8(), mutable: false);
    const packed16 =
        CanonicalFieldType(storage: CanonicalStorageI16(), mutable: false);
    expect(field, field);
    expect(field.hashCode, field.hashCode);
    expect(packed, isNot(field));
    expect(packed16, isNot(packed));
    expect(CanonicalCompStruct(fields: [field]),
        CanonicalCompStruct(fields: [field]));
    expect(const CanonicalCompArray(field), const CanonicalCompArray(field));
    expect(
        CanonicalCompFunc(params: const [
          CanonicalValI64(),
          CanonicalValF32()
        ], results: const [
          CanonicalValF64(),
          CanonicalValV128(),
          CanonicalValRef(
              nullable: true,
              heap: CanonicalHeapAbstract(AbstractHeapKind.any)),
          CanonicalValRef(nullable: false, heap: CanonicalHeapRec(0)),
        ]),
        CanonicalCompFunc(params: const [
          CanonicalValI64(),
          CanonicalValF32()
        ], results: const [
          CanonicalValF64(),
          CanonicalValV128(),
          CanonicalValRef(
              nullable: true,
              heap: CanonicalHeapAbstract(AbstractHeapKind.any)),
          CanonicalValRef(nullable: false, heap: CanonicalHeapRec(0)),
        ]));
    final inner = CanonicalGroup(members: [
      CanonicalSubtype(
          isFinal: false,
          supertype: const CanonicalHeapRec(0),
          comp: CanonicalCompFunc(params: [], results: [])),
    ]);
    const kinds = AbstractHeapKind.values;
    expect(kinds.length, 12);
    final outer = CanonicalHeapOuter(group: inner, position: 0);
    expect(outer, CanonicalHeapOuter(group: inner, position: 0));
    expect(outer.hashCode, outer.hashCode);
    expect(CanonicalTypeEntry(group: inner, position: 0).hashCode,
        CanonicalTypeEntry(group: inner, position: 0).hashCode);
  });

  test('eqref_structref_any_single_byte', () {
    expect(ValueType.eqref.encode(), [0x6d],
        reason: "eqref tag, mirroring Anyref's 0x6E/I31ref's 0x6C");
    expect(ValueType.structRefAny.encode(), [0x6b], reason: 'structref tag');
  });

  test('eqref_structref_any_byte_tag_matches_encode', () {
    expect(ValueType.eqref.byteTag, 0x6d);
    expect(ValueType.structRefAny.byteTag, 0x6b);
  });

  test('eqref_and_structref_any_are_distinct_from_every_other_reftype', () {
    expect(ValueType.structRefAny, isNot(const ValueTypeStructRef(0)));
    expect(ValueType.eqref, isNot(ValueType.anyref));
    expect(ValueType.eqref, isNot(ValueType.i31ref));
    expect(ValueType.structRefAny, isNot(ValueType.anyref));
    expect(ValueType.structRefAny, isNot(ValueType.eqref));
    expect(ValueType.nullRef, isNot(ValueType.eqref));
    expect(ValueType.nullRef, isNot(ValueType.structRefAny));
  });

  test('arrayref_any_single_byte', () {
    expect(ValueType.arrayRefAny.encode(), [0x6a],
        reason: "arrayref tag, one less than structref's 0x6B");
  });

  test('arrayref_any_byte_tag_matches_encode', () {
    expect(ValueType.arrayRefAny.byteTag, 0x6a);
  });

  test('arrayref_any_is_distinct_from_every_other_reftype', () {
    expect(ValueType.arrayRefAny, isNot(const ValueTypeArrayRef(0)));
    expect(ValueType.arrayRefAny, isNot(ValueType.nonNullArrayAny));
    expect(ValueType.arrayRefAny, isNot(ValueType.anyref));
    expect(ValueType.arrayRefAny, isNot(ValueType.eqref));
    expect(ValueType.arrayRefAny, isNot(ValueType.structRefAny));
    expect(ValueType.nullRef, isNot(ValueType.arrayRefAny));
  });

  test('value_object_equality_hashing_and_strings', () {
    // Exercises ==/hashCode/toString for every data class, plus the
    // positive, negative, and length-mismatch branches of list ==.
    final all = <ValueType>[
      ValueType.i32,
      ValueType.i64,
      ValueType.f32,
      ValueType.f64,
      ValueType.v128,
      ValueType.anyref,
      ValueType.eqref,
      ValueType.structRefAny,
      ValueType.i31ref,
      ValueType.arrayRefAny,
      ValueType.funcref,
      ValueType.externref,
      ValueType.exnref,
      ValueType.nullFuncref,
      ValueType.nullExternref,
      ValueType.nullExnref,
      ValueType.nullRef,
      ValueType.nonNullArrayAny,
      ValueType.nonNullAnyref,
      const ValueTypeStructRef(1),
      const ValueTypeConcreteFuncRef(1),
      const ValueTypeNonNullStructRef(1),
      const ValueTypeNonNullConcreteFuncRef(1),
      const ValueTypeArrayRef(1),
      const ValueTypeNonNullArrayRef(1),
    ];
    for (var i = 0; i < all.length; i++) {
      expect(all[i] == all[i], isTrue);
      expect(all[i].hashCode, all[i].hashCode);
      expect(all[i] == all[(i + 1) % all.length], isFalse);
      expect(all[i] == 'not a value type', isFalse);
    }
    expect(const ValueTypeStructRef(2), isNot(const ValueTypeStructRef(3)));

    final storages = [
      const StorageTypeVal(ValueType.i32),
      const StorageTypeI8(),
      const StorageTypeI16(),
    ];
    for (var i = 0; i < storages.length; i++) {
      expect(storages[i] == storages[i], isTrue);
      expect(storages[i] == storages[(i + 1) % storages.length], isFalse);
      expect(storages[i].hashCode, storages[i].hashCode);
    }

    FieldType f(ValueType v, bool m) => FieldType.plain(v, m);
    expect(f(ValueType.i32, true) == f(ValueType.i32, true), isTrue);
    expect(f(ValueType.i32, true) == f(ValueType.i32, false), isFalse);
    expect(f(ValueType.i32, true) == f(ValueType.i64, true), isFalse);
    expect(f(ValueType.i32, true) == 'x', isFalse);
    expect(f(ValueType.i32, true).hashCode, f(ValueType.i32, true).hashCode);

    StructType st(List<FieldType> fields) => StructType(fields: fields);
    expect(
        st([f(ValueType.i32, true)]) == st([f(ValueType.i32, true)]), isTrue);
    expect(
        st([f(ValueType.i32, true)]) == st([f(ValueType.i32, false)]), isFalse);
    expect(st([f(ValueType.i32, true)]) == st([]), isFalse);
    expect(st([]) == 'x', isFalse);
    expect(st([]).hashCode, st([]).hashCode);

    ArrayType at(FieldType e) => ArrayType(element: e);
    expect(at(f(ValueType.i32, true)) == at(f(ValueType.i32, true)), isTrue);
    expect(at(f(ValueType.i32, true)) == at(f(ValueType.i32, false)), isFalse);
    expect(at(f(ValueType.i32, true)) == 'x', isFalse);
    expect(at(f(ValueType.i32, true)).hashCode,
        at(f(ValueType.i32, true)).hashCode);

    const st1 = TypeSubtyping.defaultSubtyping;
    const st2 = TypeSubtyping(
        supertype: 1, isFinal: false, recGroupSize: 2, recGroupPosition: 1);
    expect(st1 == TypeSubtyping.defaultSubtyping, isTrue);
    expect(st1 == st2, isFalse);
    expect(st1 == 'x', isFalse);
    expect(st1.hashCode, TypeSubtyping.defaultSubtyping.hashCode);

    const tk = [
      TypeKindFunc(),
      TypeKindStruct(0),
      TypeKindArray(0),
    ];
    for (var i = 0; i < tk.length; i++) {
      expect(tk[i] == tk[i], isTrue);
      expect(tk[i] == tk[(i + 1) % tk.length], isFalse);
      expect(tk[i].hashCode, tk[i].hashCode);
    }

    expect(
        const Limits(min: 1, max: 2) == const Limits(min: 1, max: 2), isTrue);
    expect(const Limits(min: 1) == const Limits(min: 2), isFalse);
    expect(const Limits(min: 1) == 'x', isFalse);
    expect(const Limits(min: 1).hashCode, const Limits(min: 1).hashCode);

    const mt = MemoryType(Limits(min: 1));
    expect(mt == const MemoryType(Limits(min: 1)), isTrue);
    expect(mt == const MemoryType(Limits(min: 2)), isFalse);
    expect(mt == const MemoryType(Limits(min: 1), shared: true), isFalse);
    expect(mt == 'x', isFalse);
    expect(mt.hashCode, mt.hashCode);

    const tt = TableType(elementType: funcRef, limits: Limits(min: 0));
    expect(tt == const TableType(elementType: funcRef, limits: Limits(min: 0)),
        isTrue);
    expect(
        tt == const TableType(elementType: externRef, limits: Limits(min: 0)),
        isFalse);
    expect(tt == 'x', isFalse);
    expect(tt.hashCode, tt.hashCode);

    const gt = GlobalType(valueType: ValueType.i32, mutable: true);
    expect(gt == const GlobalType(valueType: ValueType.i32, mutable: true),
        isTrue);
    expect(gt == const GlobalType(valueType: ValueType.i32, mutable: false),
        isFalse);
    expect(gt == 'x', isFalse);
    expect(gt.hashCode, gt.hashCode);

    const infos = [
      ImportFunction(0),
      ImportTable(TableType(elementType: funcRef, limits: Limits(min: 0))),
      ImportMemory(MemoryType(Limits(min: 1))),
      ImportGlobal(GlobalType(valueType: ValueType.i32, mutable: true)),
      ImportTag(0),
    ];
    for (var i = 0; i < infos.length; i++) {
      expect(infos[i] == infos[i], isTrue);
      expect(infos[i] == infos[(i + 1) % infos.length], isFalse);
      expect(infos[i].hashCode, infos[i].hashCode);
    }
    expect(const ImportFunction(0) == const ImportFunction(1), isFalse);

    const ie = ImportEntry(
        moduleName: 'a',
        name: 'b',
        kind: ExternalKind.function,
        typeInfo: ImportFunction(0));
    expect(
        ie ==
            const ImportEntry(
                moduleName: 'a',
                name: 'b',
                kind: ExternalKind.function,
                typeInfo: ImportFunction(0)),
        isTrue);
    expect(
        ie ==
            const ImportEntry(
                moduleName: 'a',
                name: 'c',
                kind: ExternalKind.function,
                typeInfo: ImportFunction(0)),
        isFalse);
    expect(ie == 'x', isFalse);
    expect(ie.hashCode, ie.hashCode);

    const ee = ExportEntry(name: 'm', kind: ExternalKind.function, index: 0);
    expect(
        ee ==
            const ExportEntry(name: 'm', kind: ExternalKind.function, index: 0),
        isTrue);
    expect(
        ee ==
            const ExportEntry(name: 'm', kind: ExternalKind.function, index: 1),
        isFalse);
    expect(ee == 'x', isFalse);
    expect(ee.hashCode, ee.hashCode);

    GlobalEntry ge(List<int> bytes) => GlobalEntry(
        globalType: const GlobalType(valueType: ValueType.i32, mutable: false),
        initExpr: Uint8List.fromList(bytes));
    expect(ge([1]) == ge([1]), isTrue);
    expect(ge([1]) == ge([2]), isFalse);
    expect(ge([1]) == 'x', isFalse);
    expect(ge([1]).hashCode, ge([1]).hashCode);

    ElementSegment es(List<int?> idx, List<Uint8List> exprs) => ElementSegment(
        tableIndex: 0,
        offsetExpr: Uint8List(0),
        functionIndices: idx,
        itemExprs: exprs);
    expect(es([1], [Uint8List(0)]) == es([1], [Uint8List(0)]), isTrue);
    expect(es([1], [Uint8List(0)]) == es([2], [Uint8List(0)]), isFalse);
    expect(
        es([1], [Uint8List(0)]) ==
            es([
              1
            ], [
              Uint8List.fromList([1])
            ]),
        isFalse);
    expect(es([1], [Uint8List(0)]) == 'x', isFalse);
    expect(es([1], [Uint8List(0)]).hashCode, es([1], [Uint8List(0)]).hashCode);

    DataSegment ds(List<int> bytes) => DataSegment(
        memoryIndex: 0,
        offsetExpr: Uint8List(0),
        data: Uint8List.fromList(bytes));
    expect(ds([1]) == ds([1]), isTrue);
    expect(ds([1]) == ds([2]), isFalse);
    expect(ds([1]) == 'x', isFalse);
    expect(ds([1]).hashCode, ds([1]).hashCode);

    FunctionBody fb(List<int> code) =>
        FunctionBody(locals: [ValueType.i32], code: Uint8List.fromList(code));
    expect(fb([1]) == fb([1]), isTrue);
    expect(fb([1]) == fb([2]), isFalse);
    expect(fb([1]) == 'x', isFalse);
    expect(fb([1]).hashCode, fb([1]).hashCode);

    CustomSection cs(String name) =>
        CustomSection(name: name, data: Uint8List.fromList([1]));
    expect(cs('a') == cs('a'), isTrue);
    expect(cs('a') == cs('b'), isFalse);
    expect(cs('a') == 'x', isFalse);
    expect(cs('a').hashCode, cs('a').hashCode);

    FuncType ft(List<ValueType> p, List<ValueType> r) =>
        FuncType(params: p, results: r);
    expect(ft([ValueType.i32], []) == ft([ValueType.i64], []), isFalse);
    expect(ft([], [ValueType.i32]) == ft([], [ValueType.i64]), isFalse);
    expect(ft([], []) == ft([ValueType.i32], []), isFalse);
  });
}
