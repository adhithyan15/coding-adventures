import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_wasm_types/wasm_types.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('wasm_types/resolves-value-types-from-bytes', (_) {
      expect(ValueType.fromCode(0x7f) == ValueType.i32).toBeTruthy();
      expect(ValueType.fromCode(0x7c) == ValueType.f64).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/builds-a-mutable-module-container', (_) {
      final module = WasmModule();
      module.types
          .add(FuncType(params: [ValueType.i32], results: [ValueType.i32]));
      module.functions.add(0);

      expect(module.types.single.params).toEqual([ValueType.i32]);
      expect(module.functions.single).toEqual(0);

      return const Pass();
    })
    ..add('wasm_types/value_type_byte_values', (_) {
      expect(ValueType.i32.encode()).toEqual([0x7f]);
      expect(ValueType.i64.encode()).toEqual([0x7e]);
      expect(ValueType.f32.encode()).toEqual([0x7d]);
      expect(ValueType.f64.encode()).toEqual([0x7c]);
      expect(ValueType.anyref.encode()).toEqual([0x6e]);
      expect(ValueType.i31ref.encode()).toEqual([0x6c]);
      expect(const ValueTypeStructRef(0).encode()).toEqual([0x63, 0x00]);
      expect(const ValueTypeStructRef(1).encode()).toEqual([0x63, 0x01]);
      expect(const ValueTypeConcreteFuncRef(0).encode()).toEqual([0x63, 0x00]);
      expect(const ValueTypeConcreteFuncRef(1).encode()).toEqual([0x63, 0x01]);
      expect(ValueType.funcref.encode()).toEqual([0x70]);
      expect(ValueType.externref.encode()).toEqual([0x6f]);

      return const Pass();
    })
    ..add('wasm_types/value_type_byte_tag_singles', (_) {
      expect(ValueType.i32.byteTag).toEqual(0x7f);
      expect(ValueType.i64.byteTag).toEqual(0x7e);
      expect(ValueType.f32.byteTag).toEqual(0x7d);
      expect(ValueType.f64.byteTag).toEqual(0x7c);
      expect(ValueType.anyref.byteTag).toEqual(0x6e);
      expect(ValueType.i31ref.byteTag).toEqual(0x6c);
      expect(const ValueTypeStructRef(0).byteTag).toBeNull();
      expect(const ValueTypeConcreteFuncRef(0).byteTag).toBeNull();
      expect(ValueType.funcref.byteTag).toEqual(0x70);
      expect(ValueType.externref.byteTag).toEqual(0x6f);

      return const Pass();
    })
    ..add('wasm_types/every_value_type_variant_encodes_decodes_and_names', (_) {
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
        (ValueType.nonNullArrayAny, 'nonNullArrayAny', null, [0x64, 0x6a]),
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
      expect(rows.length).toEqual(25);
      final hashes = <int>{};
      for (final (v, name, tag, bytes) in rows) {
        expect(v.name == name).toBeTruthy();
        expect(v.byteTag == tag).toBeTruthy();
        expect(v.encode()).toEqual(bytes);
        if (tag != null) expect(ValueType.fromCode(tag) == v).toBeTruthy();
        hashes.add(v.hashCode);
        expect(v.toString()).not.toHaveLength(0);
      }
      // Distinct variants hash distinctly (singletons) at least across
      // the single-byte tags.
      expect(hashes.length).toBeGreaterThan(15);
      // Multi-byte tags cannot be decoded from one byte.
      expect(() => ValueType.fromCode(0x63)).toThrow(ArgumentError);
      expect(() => ValueType.fromCode(0x64)).toThrow(ArgumentError);
      expect(() => ValueType.fromCode(0x00)).toThrow(ArgumentError);

      return const Pass();
    })
    ..add('wasm_types/concrete_type_index_is_an_s33', (_) {
      // Expected bytes written from the specification's signed LEB128.
      for (final (index, bytes) in <(int, List<int>)>[
        (0, [0x63, 0x00]),
        (63, [0x63, 0x3f]),
        (64, [0x63, 0xc0, 0x00]),
        (127, [0x63, 0xff, 0x00]),
        (128, [0x63, 0x80, 0x01]),
        (0xffffffff, [0x63, 0xff, 0xff, 0xff, 0xff, 0x0f]),
      ]) {
        expect(ValueTypeStructRef(index).encode()).toEqual(bytes);
      }
      expect(() => const ValueTypeArrayRef(-1).encode()).toThrow(RangeError);
      expect(() => const ValueTypeArrayRef(0x100000000).encode())
          .toThrow(RangeError);

      return const Pass();
    })
    ..add('wasm_types/value_type_funcref_externref_are_distinct', (_) {
      expect(ValueType.funcref == ValueType.externref).toBeFalsy();
      expect(ValueType.funcref == ValueType.anyref).toBeFalsy();
      expect(ValueType.externref == ValueType.anyref).toBeFalsy();

      return const Pass();
    })
    ..add(
        'wasm_types/value_type_concrete_func_ref_distinct_from_struct_ref_and_funcref',
        (_) {
      expect(const ValueTypeConcreteFuncRef(0) == const ValueTypeStructRef(0))
          .toBeFalsy();
      expect(const ValueTypeConcreteFuncRef(0) == ValueType.funcref)
          .toBeFalsy();
      expect(const ValueTypeConcreteFuncRef(0) ==
              const ValueTypeConcreteFuncRef(1))
          .toBeFalsy();
      expect(const ValueTypeConcreteFuncRef(3) ==
              const ValueTypeConcreteFuncRef(3))
          .toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/external_kind_byte_values', (_) {
      expect(ExternalKind.function.code).toEqual(0x00);
      expect(ExternalKind.table.code).toEqual(0x01);
      expect(ExternalKind.memory.code).toEqual(0x02);
      expect(ExternalKind.global.code).toEqual(0x03);
      expect(ExternalKind.tag.code).toEqual(0x04);
      expect(ExternalKind.fromCode(0x04) == ExternalKind.tag).toBeTruthy();
      expect(() => ExternalKind.fromCode(0x05)).toThrow(ArgumentError);

      return const Pass();
    })
    ..add('wasm_types/block_type_empty_constant', (_) {
      expect(emptyBlockType).toEqual(0x40);

      return const Pass();
    })
    ..add('wasm_types/func_type_construction_and_equality', (_) {
      final a = FuncType(
        params: [ValueType.i32, ValueType.i64],
        results: [ValueType.f32],
      );
      final b = FuncType(
        params: [ValueType.i32, ValueType.i64],
        results: [ValueType.f32],
      );
      expect(a == b).toBeTruthy();
      expect(a.hashCode == b.hashCode).toBeTruthy();
      expect(a.toString()).not.toHaveLength(0);
      expect(makeFuncType([ValueType.i32], [ValueType.i32]) ==
              FuncType(params: [ValueType.i32], results: [ValueType.i32]))
          .toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/func_type_empty', (_) {
      final ft = FuncType(params: [], results: []);
      expect(ft.params).toHaveLength(0);
      expect(ft.results).toHaveLength(0);

      return const Pass();
    })
    ..add('wasm_types/func_type_multiple_params_and_results', (_) {
      final ft = FuncType(
        params: [ValueType.i32, ValueType.i32, ValueType.f64],
        results: [ValueType.i64, ValueType.f32],
      );
      expect(ft.params.length).toEqual(3);
      expect(ft.results.length).toEqual(2);
      expect(ft.params[2] == ValueType.f64).toBeTruthy();
      expect(ft.results[0] == ValueType.i64).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/limits_min_only', (_) {
      const lim = Limits(min: 1);
      expect(lim.min).toEqual(1);
      expect(lim.max).toBeNull();

      return const Pass();
    })
    ..add('wasm_types/limits_min_and_max', (_) {
      expect(const Limits(min: 1, max: 4) == const Limits(min: 1, max: 4))
          .toBeTruthy();
      const lim = Limits(min: 1, max: 4);
      expect(lim.min).toEqual(1);
      expect(lim.max).toEqual(4);

      return const Pass();
    })
    ..add('wasm_types/memory_type_construction', (_) {
      const mt = MemoryType(Limits(min: 2, max: 8));
      expect(mt.limits.min).toEqual(2);
      expect(mt.limits.max).toEqual(8);
      expect(mt.shared).toBeFalsy();
      expect(mt.is64).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_types/memory_type_is64_construction', (_) {
      // A real 64-bit memory's limits can exceed u32 max.
      final big = 0xffffffff + 1;
      final mt = MemoryType(Limits(min: big, max: big * 2), is64: true);
      expect(mt.is64).toBeTruthy();
      expect(mt.limits.min == big).toBeTruthy();
      expect(mt.limits.max == big * 2).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/table_type_default_element_type', (_) {
      const tt = TableType(elementType: funcRef, limits: Limits(min: 0));
      expect(tt.elementType).toEqual(0x70);
      expect(tt.elementType == funcRef).toBeTruthy();
      expect(tt.is64).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_types/table_type_is64_construction', (_) {
      final big = 0xffffffff + 1;
      final tt = TableType(
          elementType: funcRef,
          limits: Limits(min: big, max: big * 2),
          is64: true);
      expect(tt.is64).toBeTruthy();
      expect(tt.limits.min == big).toBeTruthy();
      expect(tt.limits.max == big * 2).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/global_type_mutability', (_) {
      const mutableG = GlobalType(valueType: ValueType.i32, mutable: true);
      const constG = GlobalType(valueType: ValueType.f64, mutable: false);
      expect(mutableG.mutable).toBeTruthy();
      expect(constG.mutable).toBeFalsy();
      expect(mutableG.valueType == ValueType.i32).toBeTruthy();
      expect(constG.valueType == ValueType.f64).toBeTruthy();
      expect(mutableG.valueType.encode()).toEqual([0x7f]);
      expect(constG.valueType.encode()).toEqual([0x7c]);

      return const Pass();
    })
    ..add('wasm_types/import_function', (_) {
      const imp = ImportEntry(
        moduleName: 'env',
        name: 'abort',
        kind: ExternalKind.function,
        typeInfo: ImportFunction(0),
      );
      expect(imp.kind == ExternalKind.function).toBeTruthy();
      expect(imp.typeInfo == const ImportFunction(0)).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/import_table', (_) {
      const imp = ImportEntry(
        moduleName: 'env',
        name: 'table',
        kind: ExternalKind.table,
        typeInfo: ImportTable(
            TableType(elementType: funcRef, limits: Limits(min: 0))),
      );
      expect(imp.kind == ExternalKind.table).toBeTruthy();
      expect(imp.typeInfo ==
              const ImportTable(
                  TableType(elementType: funcRef, limits: Limits(min: 0))))
          .toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/import_memory', (_) {
      const imp = ImportEntry(
        moduleName: 'env',
        name: 'memory',
        kind: ExternalKind.memory,
        typeInfo: ImportMemory(MemoryType(Limits(min: 1, max: 2))),
      );
      expect(imp.kind == ExternalKind.memory).toBeTruthy();
      expect(imp.typeInfo ==
              const ImportMemory(MemoryType(Limits(min: 1, max: 2))))
          .toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/import_global', (_) {
      const imp = ImportEntry(
        moduleName: 'env',
        name: 'stack_ptr',
        kind: ExternalKind.global,
        typeInfo:
            ImportGlobal(GlobalType(valueType: ValueType.i32, mutable: true)),
      );
      expect(imp.kind == ExternalKind.global).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/import_tag', (_) {
      const imp = ImportEntry(
        moduleName: 'env',
        name: 'e',
        kind: ExternalKind.tag,
        typeInfo: ImportTag(1),
      );
      expect(imp.kind == ExternalKind.tag).toBeTruthy();
      expect(imp.typeInfo == const ImportTag(1)).toBeTruthy();
      expect(imp.typeInfo.hashCode == const ImportTag(1).hashCode).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/export_construction', (_) {
      const exp =
          ExportEntry(name: 'main', kind: ExternalKind.function, index: 3);
      expect(exp.name).toEqual('main');
      expect(exp.kind == ExternalKind.function).toBeTruthy();
      expect(exp.index).toEqual(3);

      return const Pass();
    })
    ..add('wasm_types/global_with_init_expr', (_) {
      // i32.const 42 ; end -> [0x41, 0x2A, 0x0B]
      final g = GlobalEntry(
        globalType: const GlobalType(valueType: ValueType.i32, mutable: false),
        initExpr: Uint8List.fromList([0x41, 0x2a, 0x0b]),
      );
      expect(g.initExpr.toList()).toEqual([0x41, 0x2a, 0x0b]);
      expect(g.globalType.valueType == ValueType.i32).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/element_with_function_indices', (_) {
      final elem = ElementSegment(
        tableIndex: 0,
        offsetExpr: Uint8List.fromList([0x41, 0x00, 0x0b]), // i32.const 0; end
        functionIndices: [1, 3, 5, 7],
        isPassive: false,
        isDeclarative: false,
        itemExprs: [],
        declaredType: ValueType.funcref,
      );
      expect(elem.tableIndex).toEqual(0);
      expect(elem.functionIndices).toEqual([1, 3, 5, 7]);
      expect(elem.functionIndices.length).toEqual(4);

      return const Pass();
    })
    ..add('wasm_types/element_segment_defaults_and_null_entries', (_) {
      final elem = ElementSegment(
        tableIndex: 0,
        offsetExpr: Uint8List(0),
        functionIndices: [1, null],
      );
      expect(elem.isPassive).toBeFalsy();
      expect(elem.isDeclarative).toBeFalsy();
      expect(elem.declaredType == ValueType.funcref).toBeTruthy();
      expect(elem.itemExprs.length).toEqual(2);
      expect(ElementSegment(
                  tableIndex: 0,
                  offsetExpr: Uint8List(0),
                  functionIndices: [1, null]) ==
              elem)
          .toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/data_segment', (_) {
      final seg = DataSegment(
        memoryIndex: 0,
        offsetExpr: Uint8List.fromList([0x41, 0x80, 0x08, 0x0b]),
        data: Uint8List.fromList('hello'.codeUnits),
        isPassive: false,
      );
      expect(seg.memoryIndex).toEqual(0);
      expect(seg.data.toList()).toEqual('hello'.codeUnits);

      return const Pass();
    })
    ..add('wasm_types/function_body', (_) {
      final body = FunctionBody(
        locals: [ValueType.i32, ValueType.i32],
        code: Uint8List.fromList([0x41, 0x01, 0x0b]), // i32.const 1; end
      );
      expect(body.locals.length).toEqual(2);
      expect(body.locals[0] == ValueType.i32).toBeTruthy();
      expect(body.code.toList()).toEqual([0x41, 0x01, 0x0b]);

      return const Pass();
    })
    ..add('wasm_types/custom_section', (_) {
      final sec = CustomSection(
        name: 'name',
        data: Uint8List.fromList([0x01, 0x02, 0x03]),
      );
      expect(sec.name).toEqual('name');
      expect(sec.data.length).toEqual(3);

      return const Pass();
    })
    ..add('wasm_types/wasm_module_has_all_fields', (_) {
      final m = WasmModule()
        ..types.add(FuncType(params: [], results: [ValueType.i32]))
        ..functions.add(0)
        ..memories.add(const MemoryType(Limits(min: 1)))
        ..exports.add(const ExportEntry(
            name: 'main', kind: ExternalKind.function, index: 0))
        ..start = 0
        ..code.add(FunctionBody(locals: [], code: Uint8List.fromList([0x0b])));
      expect(m.types.length).toEqual(1);
      expect(m.structTypes.length).toEqual(0);
      expect(m.functions).toEqual([0]);
      expect(m.start).toEqual(0);
      expect(m.exports[0].name).toEqual('main');
      expect(m.tags).toHaveLength(0);
      expect(m.typeSubtyping).toHaveLength(0);
      expect(m.arrayTypes).toHaveLength(0);
      expect(m.typeKinds).toHaveLength(0);
      expect(m.tableConcreteElementTypes).toHaveLength(0);
      expect(m.missingDataCountSection).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_types/wasm_module_default_is_empty', (_) {
      final m = WasmModule();
      expect(m.types).toHaveLength(0);
      expect(m.structTypes).toHaveLength(0);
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
      expect(m.tags).toHaveLength(0);
      expect(m.missingDataCountSection).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_types/field_type_construction', (_) {
      final f = FieldType.plain(ValueType.anyref, true);
      expect(f.storage == const StorageTypeVal(ValueType.anyref)).toBeTruthy();
      expect(f.mutable).toBeTruthy();

      final g = FieldType.plain(ValueType.i32, false);
      expect(g.storage == const StorageTypeVal(ValueType.i32)).toBeTruthy();
      expect(g.mutable).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_types/struct_type_lispy_pair', (_) {
      final lispyPair = StructType(fields: [
        FieldType.plain(ValueType.anyref, true), // $head
        FieldType.plain(ValueType.anyref, true), // $tail
      ]);
      expect(lispyPair.fields.length).toEqual(2);
      expect(lispyPair.fields[0].storage ==
              const StorageTypeVal(ValueType.anyref))
          .toBeTruthy();
      expect(lispyPair.fields[0].mutable).toBeTruthy();
      expect(lispyPair.fields[1].storage ==
              const StorageTypeVal(ValueType.anyref))
          .toBeTruthy();
      expect(lispyPair.fields[1].mutable).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/wasm_module_with_struct_types', (_) {
      final m = WasmModule()
        ..types.add(FuncType(params: [], results: []))
        ..structTypes.add(StructType(fields: [
          FieldType.plain(ValueType.anyref, true),
          FieldType.plain(ValueType.anyref, true),
        ]));
      expect(m.types.length).toEqual(1);
      expect(m.structTypes.length).toEqual(1);

      return const Pass();
    })
    ..add(
        'wasm_types/storage_type_widened_type_extends_packed_to_i32_and_passes_through_val',
        (_) {
      expect(widenedType(const StorageTypeI8()) == ValueType.i32).toBeTruthy();
      expect(widenedType(const StorageTypeI16()) == ValueType.i32).toBeTruthy();
      expect(widenedType(const StorageTypeVal(ValueType.f64)) == ValueType.f64)
          .toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/storage_type_is_packed_and_packed_bits', (_) {
      expect(isPackedStorage(const StorageTypeI8())).toBeTruthy();
      expect(isPackedStorage(const StorageTypeI16())).toBeTruthy();
      expect(isPackedStorage(const StorageTypeVal(ValueType.i32))).toBeFalsy();
      expect(packedBits(const StorageTypeI8())).toEqual(8);
      expect(packedBits(const StorageTypeI16())).toEqual(16);
      expect(packedBits(const StorageTypeVal(ValueType.i32))).toBeNull();
      expect(const StorageTypeI8().toString()).toEqual('I8');
      expect(const StorageTypeI16().toString()).toEqual('I16');
      expect(const StorageTypeVal(ValueType.i32).toString())
          .toEqual('Val(I32)');

      return const Pass();
    })
    ..add('wasm_types/field_type_plain_matches_the_old_val_type_shape', (_) {
      final f = FieldType.plain(ValueType.i32, true);
      expect(f.storage == const StorageTypeVal(ValueType.i32)).toBeTruthy();
      expect(f.mutable).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/array_type_carries_its_element_field', (_) {
      final at = ArrayType(element: FieldType.plain(ValueType.f32, false));
      expect(at.element.storage == const StorageTypeVal(ValueType.f32))
          .toBeTruthy();
      expect(at.element.mutable).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_types/type_kind_equality_and_shape', (_) {
      expect(const TypeKindFunc() == const TypeKindFunc()).toBeTruthy();
      expect(const TypeKindStruct(0) == const TypeKindStruct(0)).toBeTruthy();
      expect(const TypeKindStruct(0) == const TypeKindStruct(1)).toBeFalsy();
      expect(const TypeKindArray(2) == const TypeKindArray(2)).toBeTruthy();
      expect(const TypeKindFunc() == const TypeKindStruct(0)).toBeFalsy();
      expect(const TypeKindFunc().toString()).toEqual('Func');
      expect(const TypeKindStruct(1).toString()).toEqual('Struct(1)');
      expect(const TypeKindArray(2).toString()).toEqual('Array(2)');

      return const Pass();
    })
    ..add('wasm_types/struct_type_at_uses_type_kinds_when_present', (_) {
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
      expect(m.structTypeAt(0)).toBeNull();
      final st = m.structTypeAt(1);
      expect(st).not.toBeNull();
      expect(st!.fields.length).toEqual(1);
      expect(m.structTypeAt(2)).toBeNull();
      expect(m.structTypeAt(99)).toBeNull();

      return const Pass();
    })
    ..add(
        'wasm_types/struct_type_at_falls_back_to_legacy_offset_when_type_kinds_is_empty',
        (_) {
      final m = WasmModule()
        ..types.add(FuncType(params: [], results: []))
        ..structTypes.add(StructType(fields: [
          FieldType.plain(ValueType.anyref, true),
        ]));
      expect(m.typeKinds).toHaveLength(0);
      final st = m.structTypeAt(1);
      expect(st).not.toBeNull();
      expect(st!.fields.length).toEqual(1);
      expect(m.structTypeAt(0)).toBeNull();

      return const Pass();
    })
    ..add('wasm_types/array_type_at_uses_type_kinds_when_present', (_) {
      final m = WasmModule()
        ..types.add(FuncType(params: [], results: []))
        ..typeKinds.add(const TypeKindArray(0))
        ..arrayTypes
            .add(ArrayType(element: FieldType.plain(ValueType.i32, true)));
      final at = m.arrayTypeAt(0);
      expect(at).not.toBeNull();
      expect(at!.element.mutable).toBeTruthy();
      expect(m.structTypeAt(0)).toBeNull();

      return const Pass();
    })
    ..add(
        'wasm_types/array_type_at_falls_back_to_legacy_offset_past_struct_types',
        (_) {
      final m = WasmModule()
        ..types.add(FuncType(params: [], results: []))
        ..structTypes.add(StructType(fields: []))
        ..arrayTypes
            .add(ArrayType(element: FieldType.plain(ValueType.f32, false)));
      // Legacy offset: array 0 is at types.length + structTypes.length = 2.
      expect(m.arrayTypeAt(2)).not.toBeNull();
      expect(m.arrayTypeAt(1)).toBeNull();

      return const Pass();
    })
    ..add('wasm_types/struct_ref_encoding', (_) {
      expect(const ValueTypeStructRef(0).encode()).toEqual([0x63, 0x00]);
      expect(const ValueTypeStructRef(5).encode()).toEqual([0x63, 0x05]);
      // Large index: 128 needs 2 LEB128 bytes.
      final enc = const ValueTypeStructRef(128).encode();
      expect(enc[0]).toEqual(0x63);
      expect(enc.length).toBeGreaterThanOrEqual(3);

      return const Pass();
    })
    ..add('wasm_types/anyref_i31ref_single_byte', (_) {
      expect(ValueType.anyref.encode()).toEqual([0x6e]);
      expect(ValueType.i31ref.encode()).toEqual([0x6c]);

      return const Pass();
    })
    ..add('wasm_types/funcref_constant', (_) {
      expect(funcRef).toEqual(0x70);
      expect(externRef).toEqual(0x6f);

      return const Pass();
    })
    ..add('wasm_types/bottom_ref_types_encode_to_the_verified_tag_bytes', (_) {
      expect(ValueType.nullFuncref.encode()).toEqual([0x73]);
      expect(ValueType.nullExternref.encode()).toEqual([0x72]);
      expect(ValueType.nullExnref.encode()).toEqual([0x74]);
      expect(ValueType.nullRef.encode()).toEqual([0x71]);

      return const Pass();
    })
    ..add('wasm_types/bottom_ref_types_byte_tag_matches_encode', (_) {
      expect(ValueType.nullFuncref.byteTag).toEqual(0x73);
      expect(ValueType.nullExternref.byteTag).toEqual(0x72);
      expect(ValueType.nullExnref.byteTag).toEqual(0x74);
      expect(ValueType.nullRef.byteTag).toEqual(0x71);

      return const Pass();
    })
    ..add(
        'wasm_types/bottom_ref_types_are_distinct_from_each_other_and_their_supertypes',
        (_) {
      expect(ValueType.nullFuncref == ValueType.funcref).toBeFalsy();
      expect(ValueType.nullExternref == ValueType.externref).toBeFalsy();
      expect(ValueType.nullExnref == ValueType.exnref).toBeFalsy();
      expect(ValueType.nullRef == ValueType.anyref).toBeFalsy();
      expect(ValueType.nullRef == ValueType.i31ref).toBeFalsy();
      expect(ValueType.nullRef == const ValueTypeStructRef(0)).toBeFalsy();
      expect(ValueType.nullFuncref == ValueType.nullExternref).toBeFalsy();
      expect(ValueType.nullFuncref == ValueType.nullExnref).toBeFalsy();
      expect(ValueType.nullFuncref == ValueType.nullRef).toBeFalsy();
      expect(ValueType.nullExternref == ValueType.nullExnref).toBeFalsy();
      expect(ValueType.nullExternref == ValueType.nullRef).toBeFalsy();
      expect(ValueType.nullExnref == ValueType.nullRef).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_types/array_ref_and_non_null_array_ref_encode_like_struct_ref',
        (_) {
      expect(const ValueTypeArrayRef(0).encode()).toEqual([0x63, 0x00]);
      expect(const ValueTypeArrayRef(5).encode()).toEqual([0x63, 0x05]);
      expect(const ValueTypeNonNullArrayRef(0).encode()).toEqual([0x64, 0x00]);
      expect(const ValueTypeArrayRef(0).byteTag).toBeNull();
      expect(const ValueTypeNonNullArrayRef(0).byteTag).toBeNull();

      return const Pass();
    })
    ..add(
        'wasm_types/non_null_concrete_refs_encode_to_the_verified_0x64_tag_byte',
        (_) {
      expect(const ValueTypeNonNullStructRef(0).encode()).toEqual([0x64, 0x00]);
      expect(const ValueTypeNonNullStructRef(5).encode()).toEqual([0x64, 0x05]);
      expect(const ValueTypeNonNullConcreteFuncRef(0).encode())
          .toEqual([0x64, 0x00]);
      expect(const ValueTypeNonNullConcreteFuncRef(1).encode())
          .toEqual([0x64, 0x01]);
      final enc = const ValueTypeNonNullStructRef(128).encode();
      expect(enc[0]).toEqual(0x64);
      expect(enc.length).toBeGreaterThanOrEqual(3);

      return const Pass();
    })
    ..add('wasm_types/non_null_concrete_refs_have_no_single_byte_tag', (_) {
      expect(const ValueTypeNonNullStructRef(0).byteTag).toBeNull();
      expect(const ValueTypeNonNullConcreteFuncRef(0).byteTag).toBeNull();

      return const Pass();
    })
    ..add(
        'wasm_types/non_null_concrete_refs_are_distinct_rust_variants_from_their_nullable_counterparts',
        (_) {
      expect(const ValueTypeNonNullStructRef(0) == const ValueTypeStructRef(0))
          .toBeFalsy();
      expect(const ValueTypeNonNullConcreteFuncRef(0) ==
              const ValueTypeConcreteFuncRef(0))
          .toBeFalsy();
      expect(const ValueTypeNonNullStructRef(0) ==
              const ValueTypeNonNullConcreteFuncRef(0))
          .toBeFalsy();
      expect(const ValueTypeNonNullStructRef(0) ==
              const ValueTypeNonNullStructRef(1))
          .toBeFalsy();
      expect(const ValueTypeNonNullConcreteFuncRef(3) ==
              const ValueTypeNonNullConcreteFuncRef(3))
          .toBeTruthy();

      return const Pass();
    })
    ..add(
        'wasm_types/type_subtyping_default_is_final_no_supertype_singleton_group',
        (_) {
      const st = TypeSubtyping.defaultSubtyping;
      expect(st.supertype).toBeNull();
      expect(st.isFinal).toBeTruthy();
      expect(st.recGroupSize).toEqual(1);
      expect(st.recGroupPosition).toEqual(0);

      return const Pass();
    })
    ..add(
        'wasm_types/type_subtyping_at_falls_back_to_default_when_module_never_populated_it',
        (_) {
      final m = WasmModule()..types.add(FuncType(params: [], results: []));
      expect(m.typeSubtypingAt(0) == TypeSubtyping.defaultSubtyping)
          .toBeTruthy();
      expect(m.typeSubtypingAt(99) == TypeSubtyping.defaultSubtyping)
          .toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/func_type_is_nominal_subtype_is_reflexive', (_) {
      final m = WasmModule()..types.add(FuncType(params: [], results: []));
      expect(m.funcTypeIsNominalSubtype(0, 0)).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/func_type_is_nominal_subtype_walks_a_direct_parent_chain',
        (_) {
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
              supertype: 0,
              isFinal: true,
              recGroupSize: 1,
              recGroupPosition: 0),
          const TypeSubtyping(
              supertype: 1,
              isFinal: true,
              recGroupSize: 1,
              recGroupPosition: 0),
        ]);
      expect(m.funcTypeIsNominalSubtype(1, 0)).toBeTruthy(); // direct
      expect(m.funcTypeIsNominalSubtype(2, 1)).toBeTruthy(); // direct
      expect(m.funcTypeIsNominalSubtype(2, 0)).toBeTruthy(); // transitive
      expect(m.funcTypeIsNominalSubtype(0, 1)).toBeFalsy();
      expect(m.funcTypeIsNominalSubtype(0, 2)).toBeFalsy();
      expect(m.funcTypeIsNominalSubtype(1, 2)).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_types/func_type_is_nominal_subtype_false_for_unrelated_types',
        (_) {
      final m = WasmModule()
        ..types.addAll([
          FuncType(params: [], results: []),
          FuncType(params: [], results: []),
        ]);
      expect(m.funcTypeIsNominalSubtype(0, 1)).toBeFalsy();
      expect(m.funcTypeIsNominalSubtype(1, 0)).toBeFalsy();

      return const Pass();
    })
    ..add(
        'wasm_types/nominal_subtype_chain_with_empty_canonical_table_matches_old_nominal_only_behavior',
        (_) {
      final m = WasmModule()
        ..types.addAll([
          FuncType(params: [ValueType.i32], results: []),
          FuncType(params: [ValueType.i32], results: []),
          FuncType(params: [], results: []),
        ])
        ..typeSubtyping.addAll([
          TypeSubtyping.defaultSubtyping,
          const TypeSubtyping(
              supertype: 0,
              isFinal: true,
              recGroupSize: 1,
              recGroupPosition: 0),
          TypeSubtyping.defaultSubtyping,
        ]);
      // Declared sub chain still works with no canonical data at all.
      expect(nominalSubtypeChain(m.typeSubtyping, [], 1, 0)).toBeTruthy();
      expect(nominalSubtypeChain(m.typeSubtyping, [], 0, 2)).toBeFalsy();

      return const Pass();
    })
    ..add(
        'wasm_types/nominal_subtype_chain_accepts_canonically_equivalent_entries',
        (_) {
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
      expect(nominalSubtypeChain([], table, 0, 1)).toBeTruthy();
      expect(nominalSubtypeChain([], table, 1, 0)).toBeTruthy();
      // A genuinely different member position is not equivalent.
      final other = [
        CanonicalTypeEntry(group: group(), position: 0),
        CanonicalTypeEntry(group: group(), position: 1),
      ];
      expect(nominalSubtypeChain([], other, 0, 1)).toBeFalsy();

      return const Pass();
    })
    ..add(
        'wasm_types/func_type_is_nominal_subtype_never_loops_forever_on_a_cycle',
        (_) {
      final m = WasmModule()
        ..types.addAll([
          FuncType(params: [], results: []),
          FuncType(params: [], results: []),
        ])
        ..typeSubtyping.addAll([
          const TypeSubtyping(
              supertype: 1,
              isFinal: true,
              recGroupSize: 1,
              recGroupPosition: 0),
          const TypeSubtyping(
              supertype: 0,
              isFinal: true,
              recGroupSize: 1,
              recGroupPosition: 0),
        ]);
      expect(m.funcTypeIsNominalSubtype(0, 99)).toBeFalsy();

      return const Pass();
    })
    ..add(
        'wasm_types/func_type_is_nominal_subtype_bounds_chain_walk_to_a_fixed_hop_cap',
        (_) {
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
      expect(m.funcTypeIsNominalSubtype(10, 0)).toBeTruthy();
      // A query past the cap reports false — a safe false negative.
      expect(m.funcTypeIsNominalSubtype(n, 0)).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_types/type_group_shape_reports_size_and_position', (_) {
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
      expect(m.typeGroupShape(0) == (2, 0)).toBeTruthy();
      expect(m.typeGroupShape(1) == (2, 1)).toBeTruthy();
      expect(m.typeGroupShape(5) == (1, 0)).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/canonical_type_entries_equivalent', (_) {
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
      expect(canonicalTypeEntriesEquivalent(a, b)).toBeTruthy();
      expect(canonicalTypeEntriesEquivalent(a, c)).toBeFalsy();
      expect(canonicalTypeEntriesEquivalent(null, b)).toBeFalsy();
      expect(canonicalTypeEntriesEquivalent(a, null)).toBeFalsy();
      expect(canonicalTypeEntriesEquivalent(null, null)).toBeFalsy();
      // Table-level lookup: out-of-range and null entries fail closed.
      expect(canonicalTypesEquivalent([a, null], 0, 0)).toBeTruthy();
      expect(canonicalTypesEquivalent([a, null], 0, 1)).toBeFalsy();
      expect(canonicalTypesEquivalent([a], 0, 5)).toBeFalsy();
      expect(canonicalTypesEquivalent([a], -1, 0)).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_types/canonical-structural-equality-covers-every-member-shape',
        (_) {
      // Exercises ==/hashCode for every canonical data class.
      const field = CanonicalFieldType(
          storage: CanonicalStorageVal(CanonicalValI32()), mutable: true);
      const packed =
          CanonicalFieldType(storage: CanonicalStorageI8(), mutable: false);
      const packed16 =
          CanonicalFieldType(storage: CanonicalStorageI16(), mutable: false);
      expect(field == field).toBeTruthy();
      expect(field.hashCode == field.hashCode).toBeTruthy();
      expect(packed == field).toBeFalsy();
      expect(packed16 == packed).toBeFalsy();
      expect(CanonicalCompStruct(fields: [field]) ==
              CanonicalCompStruct(fields: [field]))
          .toBeTruthy();
      expect(const CanonicalCompArray(field) == const CanonicalCompArray(field))
          .toBeTruthy();
      expect(CanonicalCompFunc(params: const [
                CanonicalValI64(),
                CanonicalValF32()
              ], results: const [
                CanonicalValF64(),
                CanonicalValV128(),
                CanonicalValRef(
                    nullable: true,
                    heap: CanonicalHeapAbstract(AbstractHeapKind.any)),
                CanonicalValRef(nullable: false, heap: CanonicalHeapRec(0)),
              ]) ==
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
              ]))
          .toBeTruthy();
      final inner = CanonicalGroup(members: [
        CanonicalSubtype(
            isFinal: false,
            supertype: const CanonicalHeapRec(0),
            comp: CanonicalCompFunc(params: [], results: [])),
      ]);
      const kinds = AbstractHeapKind.values;
      expect(kinds.length).toEqual(12);
      final outer = CanonicalHeapOuter(group: inner, position: 0);
      expect(outer == CanonicalHeapOuter(group: inner, position: 0))
          .toBeTruthy();
      expect(outer.hashCode == outer.hashCode).toBeTruthy();
      expect(CanonicalTypeEntry(group: inner, position: 0).hashCode ==
              CanonicalTypeEntry(group: inner, position: 0).hashCode)
          .toBeTruthy();

      return const Pass();
    })
    ..add('wasm_types/eqref_structref_any_single_byte', (_) {
      expect(ValueType.eqref.encode()).toEqual([0x6d]);
      expect(ValueType.structRefAny.encode()).toEqual([0x6b]);

      return const Pass();
    })
    ..add('wasm_types/eqref_structref_any_byte_tag_matches_encode', (_) {
      expect(ValueType.eqref.byteTag).toEqual(0x6d);
      expect(ValueType.structRefAny.byteTag).toEqual(0x6b);

      return const Pass();
    })
    ..add(
        'wasm_types/eqref_and_structref_any_are_distinct_from_every_other_reftype',
        (_) {
      expect(ValueType.structRefAny == const ValueTypeStructRef(0)).toBeFalsy();
      expect(ValueType.eqref == ValueType.anyref).toBeFalsy();
      expect(ValueType.eqref == ValueType.i31ref).toBeFalsy();
      expect(ValueType.structRefAny == ValueType.anyref).toBeFalsy();
      expect(ValueType.structRefAny == ValueType.eqref).toBeFalsy();
      expect(ValueType.nullRef == ValueType.eqref).toBeFalsy();
      expect(ValueType.nullRef == ValueType.structRefAny).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_types/arrayref_any_single_byte', (_) {
      expect(ValueType.arrayRefAny.encode()).toEqual([0x6a]);

      return const Pass();
    })
    ..add('wasm_types/arrayref_any_byte_tag_matches_encode', (_) {
      expect(ValueType.arrayRefAny.byteTag).toEqual(0x6a);

      return const Pass();
    })
    ..add('wasm_types/arrayref_any_is_distinct_from_every_other_reftype', (_) {
      expect(ValueType.arrayRefAny == const ValueTypeArrayRef(0)).toBeFalsy();
      expect(ValueType.arrayRefAny == ValueType.nonNullArrayAny).toBeFalsy();
      expect(ValueType.arrayRefAny == ValueType.anyref).toBeFalsy();
      expect(ValueType.arrayRefAny == ValueType.eqref).toBeFalsy();
      expect(ValueType.arrayRefAny == ValueType.structRefAny).toBeFalsy();
      expect(ValueType.nullRef == ValueType.arrayRefAny).toBeFalsy();

      return const Pass();
    })
    ..add('wasm_types/value_object_equality_hashing_and_strings', (_) {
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
        expect(all[i] == all[i]).toBeTruthy();
        expect(all[i].hashCode == all[i].hashCode).toBeTruthy();
        expect(all[i] == all[(i + 1) % all.length]).toBeFalsy();
        expect(all[i] == 'not a value type').toBeFalsy();
      }
      expect(const ValueTypeStructRef(2) == const ValueTypeStructRef(3))
          .toBeFalsy();

      final storages = [
        const StorageTypeVal(ValueType.i32),
        const StorageTypeI8(),
        const StorageTypeI16(),
      ];
      for (var i = 0; i < storages.length; i++) {
        expect(storages[i] == storages[i]).toBeTruthy();
        expect(storages[i] == storages[(i + 1) % storages.length]).toBeFalsy();
        expect(storages[i].hashCode == storages[i].hashCode).toBeTruthy();
      }

      FieldType f(ValueType v, bool m) => FieldType.plain(v, m);
      expect(f(ValueType.i32, true) == f(ValueType.i32, true)).toBeTruthy();
      expect(f(ValueType.i32, true) == f(ValueType.i32, false)).toBeFalsy();
      expect(f(ValueType.i32, true) == f(ValueType.i64, true)).toBeFalsy();
      expect(f(ValueType.i32, true) == 'x').toBeFalsy();
      expect(f(ValueType.i32, true).hashCode == f(ValueType.i32, true).hashCode)
          .toBeTruthy();

      StructType st(List<FieldType> fields) => StructType(fields: fields);
      expect(st([f(ValueType.i32, true)]) == st([f(ValueType.i32, true)]))
          .toBeTruthy();
      expect(st([f(ValueType.i32, true)]) == st([f(ValueType.i32, false)]))
          .toBeFalsy();
      expect(st([f(ValueType.i32, true)]) == st([])).toBeFalsy();
      expect(st([]) == 'x').toBeFalsy();
      expect(st([]).hashCode == st([]).hashCode).toBeTruthy();

      ArrayType at(FieldType e) => ArrayType(element: e);
      expect(at(f(ValueType.i32, true)) == at(f(ValueType.i32, true)))
          .toBeTruthy();
      expect(at(f(ValueType.i32, true)) == at(f(ValueType.i32, false)))
          .toBeFalsy();
      expect(at(f(ValueType.i32, true)) == 'x').toBeFalsy();
      expect(at(f(ValueType.i32, true)).hashCode ==
              at(f(ValueType.i32, true)).hashCode)
          .toBeTruthy();

      const st1 = TypeSubtyping.defaultSubtyping;
      const st2 = TypeSubtyping(
          supertype: 1, isFinal: false, recGroupSize: 2, recGroupPosition: 1);
      expect(st1 == TypeSubtyping.defaultSubtyping).toBeTruthy();
      expect(st1 == st2).toBeFalsy();
      expect(st1 == 'x').toBeFalsy();
      expect(st1.hashCode == TypeSubtyping.defaultSubtyping.hashCode)
          .toBeTruthy();

      const tk = [
        TypeKindFunc(),
        TypeKindStruct(0),
        TypeKindArray(0),
      ];
      for (var i = 0; i < tk.length; i++) {
        expect(tk[i] == tk[i]).toBeTruthy();
        expect(tk[i] == tk[(i + 1) % tk.length]).toBeFalsy();
        expect(tk[i].hashCode == tk[i].hashCode).toBeTruthy();
      }

      expect(const Limits(min: 1, max: 2) == const Limits(min: 1, max: 2))
          .toBeTruthy();
      expect(const Limits(min: 1) == const Limits(min: 2)).toBeFalsy();
      expect(const Limits(min: 1) == 'x').toBeFalsy();
      expect(const Limits(min: 1).hashCode == const Limits(min: 1).hashCode)
          .toBeTruthy();

      const mt = MemoryType(Limits(min: 1));
      expect(mt == const MemoryType(Limits(min: 1))).toBeTruthy();
      expect(mt == const MemoryType(Limits(min: 2))).toBeFalsy();
      expect(mt == const MemoryType(Limits(min: 1), shared: true)).toBeFalsy();
      expect(mt == 'x').toBeFalsy();
      expect(mt.hashCode == mt.hashCode).toBeTruthy();

      const tt = TableType(elementType: funcRef, limits: Limits(min: 0));
      expect(tt ==
              const TableType(elementType: funcRef, limits: Limits(min: 0)))
          .toBeTruthy();
      expect(tt ==
              const TableType(elementType: externRef, limits: Limits(min: 0)))
          .toBeFalsy();
      expect(tt == 'x').toBeFalsy();
      expect(tt.hashCode == tt.hashCode).toBeTruthy();

      const gt = GlobalType(valueType: ValueType.i32, mutable: true);
      expect(gt == const GlobalType(valueType: ValueType.i32, mutable: true))
          .toBeTruthy();
      expect(gt == const GlobalType(valueType: ValueType.i32, mutable: false))
          .toBeFalsy();
      expect(gt == 'x').toBeFalsy();
      expect(gt.hashCode == gt.hashCode).toBeTruthy();

      const infos = [
        ImportFunction(0),
        ImportTable(TableType(elementType: funcRef, limits: Limits(min: 0))),
        ImportMemory(MemoryType(Limits(min: 1))),
        ImportGlobal(GlobalType(valueType: ValueType.i32, mutable: true)),
        ImportTag(0),
      ];
      for (var i = 0; i < infos.length; i++) {
        expect(infos[i] == infos[i]).toBeTruthy();
        expect(infos[i] == infos[(i + 1) % infos.length]).toBeFalsy();
        expect(infos[i].hashCode == infos[i].hashCode).toBeTruthy();
      }
      expect(const ImportFunction(0) == const ImportFunction(1)).toBeFalsy();

      const ie = ImportEntry(
          moduleName: 'a',
          name: 'b',
          kind: ExternalKind.function,
          typeInfo: ImportFunction(0));
      expect(ie ==
              const ImportEntry(
                  moduleName: 'a',
                  name: 'b',
                  kind: ExternalKind.function,
                  typeInfo: ImportFunction(0)))
          .toBeTruthy();
      expect(ie ==
              const ImportEntry(
                  moduleName: 'a',
                  name: 'c',
                  kind: ExternalKind.function,
                  typeInfo: ImportFunction(0)))
          .toBeFalsy();
      expect(ie == 'x').toBeFalsy();
      expect(ie.hashCode == ie.hashCode).toBeTruthy();

      const ee = ExportEntry(name: 'm', kind: ExternalKind.function, index: 0);
      expect(ee ==
              const ExportEntry(
                  name: 'm', kind: ExternalKind.function, index: 0))
          .toBeTruthy();
      expect(ee ==
              const ExportEntry(
                  name: 'm', kind: ExternalKind.function, index: 1))
          .toBeFalsy();
      expect(ee == 'x').toBeFalsy();
      expect(ee.hashCode == ee.hashCode).toBeTruthy();

      GlobalEntry ge(List<int> bytes) => GlobalEntry(
          globalType:
              const GlobalType(valueType: ValueType.i32, mutable: false),
          initExpr: Uint8List.fromList(bytes));
      expect(ge([1]) == ge([1])).toBeTruthy();
      expect(ge([1]) == ge([2])).toBeFalsy();
      expect(ge([1]) == 'x').toBeFalsy();
      expect(ge([1]).hashCode == ge([1]).hashCode).toBeTruthy();

      ElementSegment es(List<int?> idx, List<Uint8List> exprs) =>
          ElementSegment(
              tableIndex: 0,
              offsetExpr: Uint8List(0),
              functionIndices: idx,
              itemExprs: exprs);
      expect(es([1], [Uint8List(0)]) == es([1], [Uint8List(0)])).toBeTruthy();
      expect(es([1], [Uint8List(0)]) == es([2], [Uint8List(0)])).toBeFalsy();
      expect(es([1], [Uint8List(0)]) ==
              es([
                1
              ], [
                Uint8List.fromList([1])
              ]))
          .toBeFalsy();
      expect(es([1], [Uint8List(0)]) == 'x').toBeFalsy();
      expect(es([1], [Uint8List(0)]).hashCode ==
              es([1], [Uint8List(0)]).hashCode)
          .toBeTruthy();

      DataSegment ds(List<int> bytes) => DataSegment(
          memoryIndex: 0,
          offsetExpr: Uint8List(0),
          data: Uint8List.fromList(bytes));
      expect(ds([1]) == ds([1])).toBeTruthy();
      expect(ds([1]) == ds([2])).toBeFalsy();
      expect(ds([1]) == 'x').toBeFalsy();
      expect(ds([1]).hashCode == ds([1]).hashCode).toBeTruthy();

      FunctionBody fb(List<int> code) =>
          FunctionBody(locals: [ValueType.i32], code: Uint8List.fromList(code));
      expect(fb([1]) == fb([1])).toBeTruthy();
      expect(fb([1]) == fb([2])).toBeFalsy();
      expect(fb([1]) == 'x').toBeFalsy();
      expect(fb([1]).hashCode == fb([1]).hashCode).toBeTruthy();

      CustomSection cs(String name) =>
          CustomSection(name: name, data: Uint8List.fromList([1]));
      expect(cs('a') == cs('a')).toBeTruthy();
      expect(cs('a') == cs('b')).toBeFalsy();
      expect(cs('a') == 'x').toBeFalsy();
      expect(cs('a').hashCode == cs('a').hashCode).toBeTruthy();

      FuncType ft(List<ValueType> p, List<ValueType> r) =>
          FuncType(params: p, results: r);
      expect(ft([ValueType.i32], []) == ft([ValueType.i64], [])).toBeFalsy();
      expect(ft([], [ValueType.i32]) == ft([], [ValueType.i64])).toBeFalsy();
      expect(ft([], []) == ft([ValueType.i32], [])).toBeFalsy();

      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
