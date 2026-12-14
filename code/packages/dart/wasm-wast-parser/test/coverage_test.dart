import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_wasm_types/wasm_types.dart';
import 'package:coding_adventures_wasm_wast_parser/src/errors.dart';
import 'package:coding_adventures_wasm_wast_parser/src/module.dart';
import 'package:coding_adventures_wasm_wast_parser/src/numeric.dart';
import 'package:coding_adventures_wasm_wast_parser/src/script.dart';
import 'package:coding_adventures_wasm_wast_parser/src/sexpr.dart';
import 'package:coding_adventures_wasm_wast_parser/src/tokenizer.dart';

bool hasWindow(List<int> code, List<int> window) {
  for (var i = 0; i + window.length <= code.length; i++) {
    var match = true;
    for (var j = 0; j < window.length; j++) {
      if (code[i + j] != window[j]) {
        match = false;
        break;
      }
    }
    if (match) return true;
  }
  return false;
}

List<int> _codeOf(WasmModule m, int funcIdx) => m.code[funcIdx].code;

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('module-entry-and-desugar-edges/parseModuleExpr_rejects_non_list',
        (_) {
      expect(() => parseModuleExpr(SExprAtom('x', 0))).toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'module-entry-and-desugar-edges/parseModuleExpr_rejects_non_module_list',
        (_) {
      final e = parseSource('(func)').single;
      expect(() => parseModuleExpr(e)).toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'module-entry-and-desugar-edges/bare_atom_module_field_is_rejected_not_silently_dropped',
        (_) {
      expect(() => parseModule('(module foo)')).toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'module-entry-and-desugar-edges/malformed_inline_import_falls_through_to_a_real_error',
        (_) {
      try {
        (() => parseModule('(module (func (import "m")))'))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module-entry-and-desugar-edges/unnamed_inline_import_with_export_gets_a_synthetic_name',
        (_) {
      final m = parseModule(
          r'''(module (func (export "e") (import "m" "n") (param i32)))''');
      expect(m.imports.length).toEqual(1);
      expect(m.exports.length).toEqual(1);
      expect(m.exports[0].name).toEqual('e');
      expect(m.exports[0].index).toEqual(0);

      return const Pass();
    })
    ..add('module-entry-and-desugar-edges/resolve_idx_rejects_a_list', (_) {
      expect(() => parseModule('(module (func (call (i32.const 0))))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'module-entry-and-desugar-edges/ref_null_heap_with_list_form_is_rejected',
        (_) {
      expect(() => parseModule('(module (func (param (ref null (i32)))))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'module-entry-and-desugar-edges/string_literal_as_value_type_is_rejected',
        (_) {
      expect(() => parseModule('(module (func (param "x")))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'module-entry-and-desugar-edges/ref_null_with_list_heap_type_is_rejected',
        (_) {
      expect(() => parseModule('(module (global funcref (ref.null (foo))))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('module-entry-and-desugar-edges/ref_null_any_and_exn_heap_bytes',
        (_) {
      final m = parseModule(
          '(module (global anyref (ref.null any)) (global exnref (ref.null exn)))');
      expect(m.globals[0].initExpr.toList()).toEqual([0xd0, 0x6e, 0x0b]);
      expect(m.globals[1].initExpr.toList()).toEqual([0xd0, 0x69, 0x0b]);

      return const Pass();
    })
    ..add('composite-type-edges/sub_with_no_body_is_rejected', (_) {
      expect(() => parseModule('(module (type (sub)))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('composite-type-edges/unknown_composite_keyword_is_rejected', (_) {
      expect(() => parseModule('(module (type (foo)))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('composite-type-edges/struct_field_must_be_a_field_clause', (_) {
      expect(() => parseModule('(module (type (struct i32)))'))
          .toThrow(UnexpectedToken);
      expect(() => parseModule('(module (type (struct (foo))))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'composite-type-edges/named_struct_field_with_two_storages_is_rejected',
        (_) {
      expect(() => parseModule('(module (type (struct (field \$x i32 i64))))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('composite-type-edges/array_with_no_element_is_rejected', (_) {
      expect(() => parseModule('(module (type (array)))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'composite-type-edges/type_kinds_backfill_across_multiple_preceding_funcs',
        (_) {
      final m = parseModule(
          '(module (type (func)) (type (func (param i32))) (type (struct)))');
      expect(m.typeKinds).toEqual([
        const TypeKindFunc(),
        const TypeKindFunc(),
        const TypeKindStruct(0)
      ]);

      return const Pass();
    })
    ..add('collect-and-build-edges/import_with_no_description_is_rejected',
        (_) {
      expect(() => parseModule(r'''(module (import "m" "n"))'''))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('collect-and-build-edges/duplicate_func_name_is_rejected', (_) {
      expect(() => parseModule('(module (func \$f) (func \$f))'))
          .toThrow(DuplicateIdentifier);

      return const Pass();
    })
    ..add(
        'collect-and-build-edges/import_with_non_string_module_name_is_rejected',
        (_) {
      expect(() => parseModule(r'''(module (import 0 "n" (func)))'''))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'collect-and-build-edges/table_import_with_non_reference_element_is_rejected',
        (_) {
      expect(() => parseModule(r'''(module (import "m" "t" (table 1 i32)))'''))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('collect-and-build-edges/memory_with_wrong_limits_count_is_rejected',
        (_) {
      expect(() => parseModule('(module (memory 1 2 3))'))
          .toThrow(UnexpectedToken);
      expect(() => parseModule('(module (memory i64 1 2 3))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('collect-and-build-edges/export_with_non_string_name_is_rejected',
        (_) {
      expect(() => parseModule('(module (func) (export 0 (func 0)))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('collect-and-build-edges/export_with_non_list_target_is_rejected',
        (_) {
      expect(() => parseModule('(module (func) (export "e" 0))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('collect-and-build-edges/export_table_memory_global_kinds', (_) {
      final m = parseModule(
          '(module (table 1 funcref) (memory 1) (global i32 (i32.const 0)) (export "t" (table 0)) (export "m" (memory 0)) (export "g" (global 0)))');
      expect(m.exports[0].kind == ExternalKind.table).toBeTruthy();
      expect(m.exports[1].kind == ExternalKind.memory).toBeTruthy();
      expect(m.exports[2].kind == ExternalKind.global).toBeTruthy();

      return const Pass();
    })
    ..add('collect-and-build-edges/export_with_unknown_kind_is_rejected', (_) {
      expect(() => parseModule('(module (func) (export "e" (foo 0)))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('collect-and-build-edges/start_directive_sets_entry_index', (_) {
      final m = parseModule('(module (func) (func) (start 1))');
      expect(m.start).toEqual(1);

      return const Pass();
    })
    ..add(
        'collect-and-build-edges/table_with_non_reference_reftype_is_rejected',
        (_) {
      expect(() => parseModule('(module (table 1 bogusref))'))
          .toThrow(UnexpectedToken);
      expect(() => parseModule('(module (table bogusref (elem)))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'collect-and-build-edges/table_richer_reftype_with_trailing_init_is_rejected',
        (_) {
      expect(() => parseModule(
              '(module (type \$t (func)) (table 1 (ref \$t) (i32.const 0)))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'collect-and-build-edges/table_shorthand_with_externref_and_concrete_reftype',
        (_) {
      final m = parseModule(
          '(module (type \$t (func)) (func \$a) (func \$b) (table externref (elem \$a)) (table (ref \$t) (elem \$b)))');
      expect(m.tables[0].elementType == externRef).toBeTruthy();
      expect(m.tables[1].elementType == funcRef).toBeTruthy();
      expect(m.tableConcreteElementTypes[1] ==
              const ValueTypeNonNullConcreteFuncRef(0))
          .toBeTruthy();

      return const Pass();
    })
    ..add('collect-and-build-edges/memory_inline_data_abbreviation', (_) {
      final m = parseModule(r'''(module (memory (data "hi")))''');
      expect(m.memories.single.limits == const Limits(min: 1, max: 1))
          .toBeTruthy();
      expect(m.data.single.data.toList()).toEqual([0x68, 0x69]);
      expect(m.data.single.isPassive).toBeFalsy();

      return const Pass();
    })
    ..add('collect-and-build-edges/elem_explicit_offset_form', (_) {
      final m = parseModule(
          '(module (func) (table 1 funcref) (elem (table 0) (offset (i32.const 3)) func 0))');
      expect(m.elements.single.offsetExpr.toList()).toEqual([0x41, 0x03, 0x0b]);

      return const Pass();
    })
    ..add(
        'collect-and-build-edges/elem_exprs_item_atom_is_rejected_item_form_is_accepted',
        (_) {
      expect(() => parseModule('(module (func) (elem funcref 0))'))
          .toThrow(UnexpectedToken);
      final m =
          parseModule('(module (func) (elem funcref (item (ref.func 0))))');
      expect(m.elements.single.functionIndices).toEqual([0]);

      return const Pass();
    })
    ..add('collect-and-build-edges/data_explicit_memory_and_offset_forms', (_) {
      final m = parseModule(
          '(module (memory 1) (memory 1) (data (memory 1) (offset (i32.const 7)) "x"))');
      expect(m.data.single.memoryIndex).toEqual(1);
      expect(m.data.single.offsetExpr.toList()).toEqual([0x41, 0x07, 0x0b]);

      return const Pass();
    })
    ..add('collect-and-build-edges/resolve_label_forms', (_) {
      // Unknown $name.
      expect(() => parseModule('(module (func (br \$nope)))'))
          .toThrow(UnknownIdentifier);
      // Numeric depth.
      final m = parseModule('(module (func (block (br 0))))');
      expect(hasWindow(_codeOf(m, 0), [0x0c, 0x00])).toBeTruthy();
      // List is not a label.
      expect(() => parseModule('(module (func (br (i32.const 0))))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('collect-and-build-edges/resolve_idx_bad_text', (_) {
      expect(() => parseModule('(module (func (call abc)))'))
          .toThrow(UnexpectedToken);
      expect(() => parseModule('(module (func (call 99999999999999999999)))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'gc-ref.test-ref.cast-br_on_cast/ref_test_nullable_and_non_null_concrete_func',
        (_) {
      final m = parseModule(
          '(module (type \$t (func)) (func (param (ref \$t)) (result i32) (ref.test (ref \$t) (local.get 0))) (func (param (ref null \$t)) (result i32) (ref.test (ref null \$t) (local.get 0))))');
      expect(_codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x14, 0x00, 0x0b]);
      expect(_codeOf(m, 1).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x15, 0x00, 0x0b]);

      return const Pass();
    })
    ..add(
        'gc-ref.test-ref.cast-br_on_cast/ref_cast_nullable_and_non_null_concrete_func',
        (_) {
      final m = parseModule(
          '(module (type \$t (func)) (func (param (ref \$t)) (result (ref \$t)) (ref.cast (ref \$t) (local.get 0))) (func (param (ref null \$t)) (result (ref null \$t)) (ref.cast (ref null \$t) (local.get 0))))');
      expect(_codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x16, 0x00, 0x0b]);
      expect(_codeOf(m, 1).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x17, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('gc-ref.test-ref.cast-br_on_cast/ref_test_struct_and_array_concrete',
        (_) {
      final m = parseModule(
          '(module (type \$s (struct)) (type \$a (array i32)) (func (param (ref \$s)) (result i32) (ref.test (ref \$s) (local.get 0))) (func (param (ref null \$a)) (result i32) (ref.test (ref null \$a) (local.get 0))))');
      expect(_codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x14, 0x00, 0x0b]);
      expect(_codeOf(m, 1).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x15, 0x01, 0x0b]);

      return const Pass();
    })
    ..add('gc-ref.test-ref.cast-br_on_cast/ref_test_abstract_heap_forms', (_) {
      final m = parseModule('(module '
          '(func (result i32) (ref.test (ref i31) (i32.const 0))) '
          '(func (result i32) (ref.test (ref null i31) (i32.const 0))) '
          '(func (result i32) (ref.test (ref eq) (i32.const 0))) '
          '(func (result i32) (ref.test (ref null eq) (i32.const 0))) '
          '(func (result i32) (ref.test (ref struct) (i32.const 0))) '
          '(func (result i32) (ref.test (ref null struct) (i32.const 0))) '
          '(func (result i32) (ref.test (ref any) (i32.const 0))) '
          '(func (result i32) (ref.test (ref null any) (i32.const 0))) '
          '(func (result i32) (ref.test (ref func) (i32.const 0))) '
          '(func (result i32) (ref.test (ref null func) (i32.const 0))) '
          '(func (result i32) (ref.test (ref extern) (i32.const 0))) '
          '(func (result i32) (ref.test (ref null extern) (i32.const 0))))');
      // Non-null forms take 0x14, nullable forms 0x15.
      expect(_codeOf(m, 0).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x14, 0x6c, 0x0b]);
      expect(_codeOf(m, 1).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x6c, 0x0b]);
      expect(_codeOf(m, 2).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x14, 0x6d, 0x0b]);
      expect(_codeOf(m, 3).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x6d, 0x0b]);
      expect(_codeOf(m, 4).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x14, 0x6b, 0x0b]);
      expect(_codeOf(m, 5).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x6b, 0x0b]);
      expect(_codeOf(m, 6).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x14, 0x6e, 0x0b]);
      expect(_codeOf(m, 7).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x6e, 0x0b]);
      expect(_codeOf(m, 8).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x14, 0x70, 0x0b]);
      expect(_codeOf(m, 9).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x70, 0x0b]);
      expect(_codeOf(m, 10).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x14, 0x6f, 0x0b]);
      expect(_codeOf(m, 11).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x6f, 0x0b]);

      return const Pass();
    })
    ..add('gc-ref.test-ref.cast-br_on_cast/ref_test_bottom_and_array_tops',
        (_) {
      final m = parseModule('(module '
          '(func (result i32) (ref.test exnref (i32.const 0))) '
          '(func (result i32) (ref.test arrayref (i32.const 0))) '
          '(func (result i32) (ref.test (ref array) (i32.const 0))) '
          '(func (result i32) (ref.test nullref (i32.const 0))) '
          '(func (result i32) (ref.test nullfuncref (i32.const 0))) '
          '(func (result i32) (ref.test nullexternref (i32.const 0))) '
          '(func (result i32) (ref.test nullexnref (i32.const 0))))');
      expect(_codeOf(m, 0).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x69, 0x0b]);
      expect(_codeOf(m, 1).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x6a, 0x0b]);
      expect(_codeOf(m, 2).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x14, 0x6a, 0x0b]);
      expect(_codeOf(m, 3).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x71, 0x0b]);
      expect(_codeOf(m, 4).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x73, 0x0b]);
      expect(_codeOf(m, 5).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x72, 0x0b]);
      expect(_codeOf(m, 6).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x74, 0x0b]);

      return const Pass();
    })
    ..add('gc-ref.test-ref.cast-br_on_cast/ref_test_bottom_heap_keywords', (_) {
      final m = parseModule('(module '
          '(func (result i32) (ref.test (ref null none) (i32.const 0))) '
          '(func (result i32) (ref.test (ref null nofunc) (i32.const 0))) '
          '(func (result i32) (ref.test (ref null noextern) (i32.const 0))) '
          '(func (result i32) (ref.test (ref null noexn) (i32.const 0))))');
      expect(_codeOf(m, 0).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x71, 0x0b]);
      expect(_codeOf(m, 1).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x73, 0x0b]);
      expect(_codeOf(m, 2).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x72, 0x0b]);
      expect(_codeOf(m, 3).toList())
          .toEqual([0x41, 0x00, 0xfb, 0x15, 0x74, 0x0b]);

      return const Pass();
    })
    ..add(
        'gc-ref.test-ref.cast-br_on_cast/ref_test_with_non_reference_type_is_rejected',
        (_) {
      expect(() => parseModule('(module (func (ref.test i32 (i32.const 0))))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('gc-ref.test-ref.cast-br_on_cast/br_on_cast_flag_combinations', (_) {
      final m = parseModule('(module (type \$t (func)) '
          '(func (param (ref \$t)) (block \$l (br_on_cast \$l (ref \$t) (ref \$t) (local.get 0)))) '
          '(func (param (ref null \$t)) (block \$l (br_on_cast \$l (ref null \$t) (ref \$t) (local.get 0)))) '
          '(func (param (ref \$t)) (block \$l (br_on_cast \$l (ref \$t) (ref null \$t) (local.get 0)))) '
          '(func (param (ref null \$t)) (block \$l (br_on_cast \$l (ref null \$t) (ref null \$t) (local.get 0)))) '
          '(func (param (ref \$t)) (block \$l (br_on_cast_fail \$l (ref \$t) (ref \$t) (local.get 0))))'
          ')');
      // flags: bit0 = ht1-nullable, bit1 = ht2-nullable.
      expect(_codeOf(m, 0).toList()).toEqual([
        0x02,
        0x40,
        0x20,
        0x00,
        0xfb,
        0x18,
        0x00,
        0x00,
        0x00,
        0x00,
        0x0b,
        0x0b
      ]);
      expect(_codeOf(m, 1).toList()).toEqual([
        0x02,
        0x40,
        0x20,
        0x00,
        0xfb,
        0x18,
        0x01,
        0x00,
        0x00,
        0x00,
        0x0b,
        0x0b
      ]);
      expect(_codeOf(m, 2).toList()).toEqual([
        0x02,
        0x40,
        0x20,
        0x00,
        0xfb,
        0x18,
        0x02,
        0x00,
        0x00,
        0x00,
        0x0b,
        0x0b
      ]);
      expect(_codeOf(m, 3).toList()).toEqual([
        0x02,
        0x40,
        0x20,
        0x00,
        0xfb,
        0x18,
        0x03,
        0x00,
        0x00,
        0x00,
        0x0b,
        0x0b
      ]);
      expect(_codeOf(m, 4).toList()).toEqual([
        0x02,
        0x40,
        0x20,
        0x00,
        0xfb,
        0x19,
        0x00,
        0x00,
        0x00,
        0x00,
        0x0b,
        0x0b
      ]);

      return const Pass();
    })
    ..add('stream-and-folded-edges/stream_select_without_result_clause', (_) {
      final m = parseModule(
          '(module (func (result i32) i32.const 0 i32.const 1 i32.const 2 select))');
      expect(_codeOf(m, 0).toList())
          .toEqual([0x41, 0x00, 0x41, 0x01, 0x41, 0x02, 0x1b, 0x0b]);

      return const Pass();
    })
    ..add(
        'stream-and-folded-edges/memarg_with_unparseable_values_stops_scanning',
        (_) {
      // `offset=abc` is not an attribute; encoding it as an operand
      // then fails with an unknown instruction.
      expect(() => parseModule(
              '(module (memory 1) (func (i32.load offset=abc (i32.const 0))))'))
          .toThrow(UnknownInstruction);
      expect(() => parseModule(
              '(module (memory 1) (func (i32.load align=abc (i32.const 0))))'))
          .toThrow(UnknownInstruction);

      return const Pass();
    })
    ..add('stream-and-folded-edges/stream_table_grow_size_fill_default_to_zero',
        (_) {
      final m = parseModule(
          '(module (table 1 funcref) (func table.size drop (ref.null func) i32.const 0 table.grow drop (ref.null func) i32.const 0 i32.const 0 table.fill))');
      final code = _codeOf(m, 0);
      expect(hasWindow(code, [0xfc, 0x10, 0x00])).toBeTruthy();
      expect(hasWindow(code, [0xfc, 0x0f, 0x00])).toBeTruthy();
      expect(hasWindow(code, [0xfc, 0x11, 0x00])).toBeTruthy();

      return const Pass();
    })
    ..add(
        'stream-and-folded-edges/stream_table_init_and_elem_drop_with_no_following_error',
        (_) {
      expect(() => parseModule('(module (func table.init))'))
          .toThrow(UnexpectedEof);
      expect(() => parseModule('(module (func elem.drop))'))
          .toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add('stream-and-folded-edges/stream_ref_eq_and_conversions', (_) {
      final m = parseModule(
          '(module (func (param externref) (result externref) local.get 0 ref.is_null drop local.get 0 local.get 0 ref.eq drop local.get 0 any.convert_extern extern.convert_any drop unreachable))');
      final code = _codeOf(m, 0);
      expect(hasWindow(code, [0xd3])).toBeTruthy();
      expect(hasWindow(code, [0xfb, 0x1a])).toBeTruthy();
      expect(hasWindow(code, [0xfb, 0x1b])).toBeTruthy();

      return const Pass();
    })
    ..add('stream-and-folded-edges/folded_any_extern_conversions', (_) {
      final m = parseModule(
          '(module (func (param externref) (result externref) (extern.convert_any (any.convert_extern (local.get 0)))))');
      expect(_codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x1a, 0xfb, 0x1b, 0x0b]);

      return const Pass();
    })
    ..add('stream-and-folded-edges/stream_unknown_instruction_is_a_clear_error',
        (_) {
      expect(() => parseModule('(module (func nosuchop))'))
          .toThrow(UnknownInstruction);

      return const Pass();
    })
    ..add('stream-and-folded-edges/stream_br_table', (_) {
      // Flat br_table greedily consumes every following atom as a label,
      // so it can only sit where nothing trails it (faithful to the
      // reference's own greedy scan).
      final m =
          parseModule('(module (func (result i32) i32.const 0 br_table 0 0))');
      expect(_codeOf(m, 0).toList())
          .toEqual([0x41, 0x00, 0x0e, 0x01, 0x00, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('stream-and-folded-edges/stream_load_with_memargs', (_) {
      final m = parseModule(
          '(module (memory 1) (func (result i32) i32.const 0 i32.load offset=8 align=4))');
      expect(_codeOf(m, 0).toList())
          .toEqual([0x41, 0x00, 0x28, 0x02, 0x08, 0x0b]);

      return const Pass();
    })
    ..add('stream-and-folded-edges/stream_const_with_no_literal_errors', (_) {
      expect(() => parseModule('(module (func i32.const))'))
          .toThrow(UnexpectedToken);
      expect(() => parseModule('(module (func i64.const))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'stream-and-folded-edges/folded_call_indirect_with_inline_signature_dedups',
        (_) {
      final m = parseModule(
          '(module (table 1 funcref) (func (result i32) (call_indirect (param i32) (result i32) (i32.const 5) (i32.const 0))))');
      expect(m.types[1] ==
              FuncType(params: [ValueType.i32], results: [ValueType.i32]))
          .toBeTruthy();
      expect(_codeOf(m, 0).toList())
          .toEqual([0x41, 0x05, 0x41, 0x00, 0x11, 0x01, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('stream-and-folded-edges/folded_f64_const_encodes_little_endian_bits',
        (_) {
      final m = parseModule('(module (func (result f64) (f64.const 1.5)))');
      expect(_codeOf(m, 0).toList()).toEqual(
          [0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf8, 0x3f, 0x0b]);

      return const Pass();
    })
    ..add(
        'stream-and-folded-edges/folded_if_without_then_double_encodes_like_the_reference',
        (_) {
      // Quirk, faithfully mirrored: with no `(then)` list, the whole
      // body (else/end atoms included, as bare opcodes) is encoded once
      // as the "condition" and then AGAIN by the flat else/end scan.
      final withElse = parseModule(
          '(module (func (result i32) (if (i32.const 1) (i32.const 2) else (i32.const 3) end)))');
      expect(_codeOf(withElse, 0).toList()).toEqual([
        0x41, 0x01, 0x41, 0x02, 0x05, 0x41, 0x03, 0x0b, // "condition"
        0x04, 0x40, // if, empty blocktype (no signature given)
        0x41, 0x01, 0x41, 0x02, 0x05, 0x41, 0x03, // re-scanned body
        0x0b, // if end
        0x0b, // func end
      ]);

      return const Pass();
    })
    ..add(
        'stream-and-folded-edges/empty_list_and_bare_string_are_not_instructions',
        (_) {
      expect(() => parseModule('(module (func ()))')).toThrow(UnexpectedToken);
      expect(() => parseModule('(module (func "x"))')).toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('script-enum-equality/action_const_expected_equality_and_hashing',
        (_) {
      const inv =
          ActionInvoke(module: '\$m', name: 'f', args: [ConstValueI32(1)]);
      expect(inv ==
              const ActionInvoke(
                  module: '\$m', name: 'f', args: [ConstValueI32(1)]))
          .toBeTruthy();
      expect(inv.hashCode ==
              const ActionInvoke(
                  module: '\$m', name: 'f', args: [ConstValueI32(1)]).hashCode)
          .toBeTruthy();
      expect(inv == const ActionInvoke(name: 'f', args: [ConstValueI32(1)]))
          .toBeFalsy();
      expect(inv ==
              const ActionInvoke(
                  module: '\$m',
                  name: 'f',
                  args: [ConstValueI32(1), ConstValueI32(2)]))
          .toBeFalsy();
      expect(inv == 'x').toBeFalsy();

      const get = ActionGet(module: '\$m', name: 'g');
      expect(get == const ActionGet(module: '\$m', name: 'g')).toBeTruthy();
      expect(get.hashCode == const ActionGet(module: '\$m', name: 'g').hashCode)
          .toBeTruthy();
      expect(get == const ActionGet(name: 'g')).toBeFalsy();
      expect(get == 'x').toBeFalsy();

      expect(const ConstValueI32(1) == const ConstValueI32(2)).toBeFalsy();
      expect(const ConstValueI32(1).hashCode == const ConstValueI32(1).hashCode)
          .toBeTruthy();
      expect(const ConstValueI64(1) == const ConstValueI64(2)).toBeFalsy();
      expect(const ConstValueI64(1).hashCode == const ConstValueI64(1).hashCode)
          .toBeTruthy();
      expect(const ConstValueF32Bits(1) == const ConstValueF32Bits(2))
          .toBeFalsy();
      expect(const ConstValueF32Bits(1).hashCode ==
              const ConstValueF32Bits(1).hashCode)
          .toBeTruthy();
      expect(const ConstValueF64Bits(1) == const ConstValueF64Bits(2))
          .toBeFalsy();
      expect(const ConstValueF64Bits(1).hashCode ==
              const ConstValueF64Bits(1).hashCode)
          .toBeTruthy();
      expect(const ConstValueRef(1) == const ConstValueRef(2)).toBeFalsy();
      expect(const ConstValueRef(1).hashCode == const ConstValueRef(1).hashCode)
          .toBeTruthy();
      final v0 = ConstValueV128(Uint8List(16));
      final v1 = ConstValueV128(
          Uint8List.fromList([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
      expect(v0 == v1).toBeFalsy();
      expect(v0.hashCode == v0.hashCode).toBeTruthy();

      expect(const F32LaneExact(1) == const F32LaneExact(2)).toBeFalsy();
      expect(const F32LaneExact(1).hashCode == const F32LaneExact(1).hashCode)
          .toBeTruthy();
      expect(const F32LaneNanCanonical() == const F32LaneNanArithmetic())
          .toBeFalsy();
      expect(const F64LaneExact(1) == const F64LaneExact(2)).toBeFalsy();
      expect(const F64LaneExact(1).hashCode == const F64LaneExact(1).hashCode)
          .toBeTruthy();
      expect(const F64LaneNanCanonical() == const F64LaneNanArithmetic())
          .toBeFalsy();

      expect(const ExpectedValue(ConstValueI32(1)) ==
              const ExpectedValue(ConstValueI32(2)))
          .toBeFalsy();
      expect(const ExpectedV128F32x4([F32LaneExact(1)]) ==
              const ExpectedV128F32x4([F32LaneExact(2)]))
          .toBeFalsy();
      expect(const ExpectedV128F64x2([F64LaneExact(1)]) ==
              const ExpectedV128F64x2([F64LaneExact(2)]))
          .toBeFalsy();
      expect(const ExpectedEither(
                  ExpectedNanCanonicalF32(), ExpectedNanCanonicalF32()) ==
              const ExpectedEither(
                  ExpectedNanCanonicalF32(), ExpectedNanArithmeticF32()))
          .toBeFalsy();
      expect(const ExpectedEither(
                      ExpectedNanCanonicalF32(), ExpectedNanCanonicalF32())
                  .hashCode ==
              const ExpectedEither(
                      ExpectedNanCanonicalF32(), ExpectedNanCanonicalF32())
                  .hashCode)
          .toBeTruthy();

      final reg = const DirectiveRegister(name: 'a', moduleName: '\$m');
      expect(reg == const DirectiveRegister(name: 'a', moduleName: '\$m'))
          .toBeTruthy();
      expect(reg.hashCode == reg.hashCode).toBeTruthy();
      expect(reg == const DirectiveRegister(name: 'a')).toBeFalsy();
      expect(reg == 'x').toBeFalsy();

      return const Pass();
    })
    ..add(
        'script-directive-edges/inline_module_with_unbuildable_body_captures_the_error',
        (_) {
      final dirs = parseScript('(func (call \$nope))');
      expect(dirs.length).toEqual(1);
      final d = dirs.single as DirectiveModule;
      expect(d.result.isErr).toBeTruthy();

      return const Pass();
    })
    ..add('script-directive-edges/top_level_atom_is_rejected', (_) {
      expect(() => parseScript('foo')).toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('script-directive-edges/empty_list_directive_is_rejected', (_) {
      expect(() => parseScript('(())')).toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('script-directive-edges/module_instance_with_bad_names_is_rejected',
        (_) {
      expect(() => parseScript('(module instance foo)'))
          .toThrow(UnexpectedToken);
      expect(() => parseScript('(module instance)')).toThrow(UnexpectedToken);
      expect(() => parseScript('(module instance \$a \$b \$c)'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('script-directive-edges/bare_invoke_and_get_are_action_directives',
        (_) {
      final dirs = parseScript('(invoke "f") (get "g")');
      expect(dirs.length).toEqual(2);
      expect((dirs[0] as DirectiveAction).action is ActionInvoke).toBeTruthy();
      expect((dirs[1] as DirectiveAction).action is ActionGet).toBeTruthy();

      return const Pass();
    })
    ..add('script-directive-edges/assert_trap_with_module_form_is_unlinkable',
        (_) {
      final dirs = parseScript(
          r'''(assert_trap (module (func (import "" ""))) "msg")''');
      final d = dirs.single as DirectiveAssertUnlinkable;
      expect(d.module is ModuleSourceText).toBeTruthy();
      expect(d.message).toEqual('msg');

      return const Pass();
    })
    ..add('script-directive-edges/assert_exhaustion_with_action_and_message',
        (_) {
      final dirs =
          parseScript(r'''(assert_exhaustion (invoke "f") "out of fuel")''');
      final d = dirs.single as DirectiveAssertExhaustion;
      expect((d.action as ActionInvoke).name).toEqual('f');
      expect(d.message).toEqual('out of fuel');

      return const Pass();
    })
    ..add('script-directive-edges/assert_unlinkable_directive', (_) {
      final dirs = parseScript(r'''(assert_unlinkable (module) "msg")''');
      final d = dirs.single as DirectiveAssertUnlinkable;
      expect(d.message).toEqual('msg');

      return const Pass();
    })
    ..add('script-directive-edges/action_must_be_a_list', (_) {
      expect(() => parseScript('(assert_return "x" (i32.const 1))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('script-directive-edges/get_action_with_module_reference', (_) {
      final dirs =
          parseScript(r'''(assert_return (get $m "g") (i32.const 1))''');
      final d = dirs.single as DirectiveAssertReturn;
      final g = d.action as ActionGet;
      expect(g.module).toEqual('\$m');
      expect(g.name).toEqual('g');

      return const Pass();
    })
    ..add('script-directive-edges/invoke_arg_must_be_a_const_expression', (_) {
      expect(() => parseScript('(assert_return (invoke "f" 5) (i32.const 1))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('script-directive-edges/f64_invoke_arg', (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f" (f64.const 1.5)) (f64.const 1.5))''');
      final d = dirs.single as DirectiveAssertReturn;
      expect((d.action as ActionInvoke).args.single ==
              const ConstValueF64Bits(0x3ff8000000000000))
          .toBeTruthy();

      return const Pass();
    })
    ..add('script-directive-edges/v128_const_with_extra_lane_is_rejected', (_) {
      expect(() => parseScript(
              r'''(assert_return (invoke "f" (v128.const i32x4 1 2 3 4 5)) (i32.const 1))'''))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('script-directive-edges/ref_null_any_literal', (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f" (ref.null any)) (ref.null any))''');
      final d = dirs.single as DirectiveAssertReturn;
      expect((d.action as ActionInvoke).args.single ==
              const ConstValueRef(null))
          .toBeTruthy();

      return const Pass();
    })
    ..add('script-directive-edges/ref_null_with_bad_keyword_is_rejected', (_) {
      expect(() => parseScript(
              r'''(assert_return (invoke "f" (ref.null bogus)) (i32.const 1))'''))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('script-directive-edges/bad_const_kind_is_rejected', (_) {
      expect(() => parseScript(
              r'''(assert_return (invoke "f" (foo 1)) (i32.const 1))'''))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('script-directive-edges/f64x2_mixed_exact_and_nan_lanes', (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f") (v128.const f64x2 nan:canonical 1.5))''');
      final d = dirs.single as DirectiveAssertReturn;
      expect(d.expected.single ==
              const ExpectedV128F64x2(
                  [F64LaneNanCanonical(), F64LaneExact(0x3ff8000000000000)]))
          .toBeTruthy();

      return const Pass();
    })
    ..add('script-directive-edges/nan_lane_path_with_non_atom_lane_is_rejected',
        (_) {
      expect(() => parseScript(
              r'''(assert_return (invoke "f") (v128.const f32x4 nan:canonical (i32.const 0) 0 0))'''))
          .toThrow(UnexpectedToken);
      expect(() => parseScript(
              r'''(assert_return (invoke "f") (v128.const f64x2 nan:canonical (i32.const 0)))'''))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('script-directive-edges/expected_must_be_a_list', (_) {
      expect(() => parseScript('(assert_return (invoke "f") 5)'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'script-directive-edges/module_quote_with_invalid_utf8_captures_a_build_error',
        (_) {
      final dirs = parseScript(r'''(module quote "\80")''');
      final d = dirs.single as DirectiveModule;
      expect(d.result.isErr).toBeTruthy();

      return const Pass();
    })
    ..add('script-directive-edges/module_binary_with_bad_bytes_is_captured',
        (_) {
      final dirs = parseScript(r'''(module binary "\00")''');
      final d = dirs.single as DirectiveModule;
      expect(d.result.isErr).toBeTruthy();

      return const Pass();
    })
    ..add(
        'script-directive-edges/assert_invalid_with_non_list_module_is_rejected',
        (_) {
      expect(() => parseScript('(assert_invalid "x" "msg")'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'script-directive-edges/module_binary_with_non_string_chunk_captures_a_build_error',
        (_) {
      final dirs = parseScript('(module binary 5)');
      final d = dirs.single as DirectiveModule;
      expect(d.result.isErr).toBeTruthy();

      return const Pass();
    })
    ..add('script-directive-edges/register_with_non_string_name_is_rejected',
        (_) {
      expect(() => parseScript('(register 5)')).toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('numeric-edges/leading_plus_forms_parse', (_) {
      expect(parseI32('+5', 0)).toEqual(5);
      expect(parseF32Bits('+1.0', 0)).toEqual(0x3f800000);
      expect(parseF64Bits('+1.0', 0)).toEqual(0x3ff0000000000000);

      return const Pass();
    })
    ..add('numeric-edges/integer_overflow_edges', (_) {
      expect(() => parseU64('18446744073709551616', 0))
          .toThrow(InvalidNumericLiteralForType);
      expect(parseU64('18446744073709551615', 0) ==
              BigInt.parse('18446744073709551615'))
          .toBeTruthy();
      expect(() => parseI64('-9223372036854775809', 0))
          .toThrow(InvalidNumericLiteralForType);
      expect(() => parseI64('18446744073709551616', 0))
          .toThrow(InvalidNumericLiteralForType);
      expect(parseI64('18446744073709551615', 0)).toEqual(-1);
      expect(() => parseLaneIndex('256', 0))
          .toThrow(InvalidNumericLiteralForType);

      return const Pass();
    })
    ..add('numeric-edges/magnitude_grammar_edges', (_) {
      try {
        (() => parseI32('-', 0))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }
      try {
        (() => parseI32('+', 0))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }
      try {
        (() => parseI32('', 0))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }
      // A second sign is malformed (Rust's inner parsers take none).
      try {
        (() => parseI32('++5', 0))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }
      try {
        (() => parseI32('--5', 0))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }
      try {
        (() => parseI32('-+5', 0))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }
      try {
        (() => parseI32('0x+12', 0))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }
      try {
        (() => parseU64('340282366920938463463374607431768211456', 0))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }

      return const Pass();
    })
    ..add('numeric-edges/float_grammar_edges', (_) {
      // Empty int+frac parts, bad hex digits, empty/binary exponents.
      expect(() => parseF32Bits('0x.p1', 0)).toThrow(InvalidNumericLiteral);
      expect(() => parseF32Bits('0x1.zzp1', 0)).toThrow(InvalidNumericLiteral);
      expect(() => parseF32Bits('0x1p', 0)).toThrow(InvalidNumericLiteral);
      expect(() => parseF32Bits('0x1p+', 0)).toThrow(InvalidNumericLiteral);
      expect(() => parseF64Bits('1.0e', 0)).toThrow(InvalidNumericLiteral);
      expect(() => parseF64Bits('1.2.3', 0)).toThrow(InvalidNumericLiteral);
      expect(() => parseF32Bits('nan:0x0', 0)).toThrow(InvalidNumericLiteral);
      expect(() => parseF32Bits('nan:0x1000000', 0))
          .toThrow(InvalidNumericLiteral);
      expect(() => parseF64Bits('nan:0x0', 0)).toThrow(InvalidNumericLiteral);
      expect(() => parseF64Bits('nan:0x100000000000000', 0))
          .toThrow(InvalidNumericLiteral);

      return const Pass();
    })
    ..add('numeric-edges/decimal_carry_rounds_into_next_power_of_two', (_) {
      // 2^25 - 1: kept bits all ones + round-up -> carry.
      expect(parseF32Bits('33554431', 0)).toEqual(0x4c000000);
      // 2^24 - 0.5: same carry through the fractional path.
      expect(parseF32Bits('16777215.5', 0)).toEqual(0x4b800000);

      return const Pass();
    })
    ..add('sexpr-and-tokenizer-edges/sexpr_value_equality_hashing_and_strings',
        (_) {
      const a = SExprAtom('x', 1);
      final b = SExprStr(Uint8List.fromList([1, 2]), 3);
      final l = SExprList([a, b], 5);
      expect(a.pos).toEqual(1);
      expect(b.pos).toEqual(3);
      expect(l.pos).toEqual(5);
      expect(a == const SExprAtom('x', 1)).toBeTruthy();
      expect(a.hashCode == const SExprAtom('x', 1).hashCode).toBeTruthy();
      expect(a == const SExprAtom('y', 1)).toBeFalsy();
      expect(a.toString()).toContain('x');
      expect(b == SExprStr(Uint8List.fromList([1, 2]), 3)).toBeTruthy();
      expect(b.hashCode == b.hashCode).toBeTruthy();
      expect(b == SExprStr(Uint8List.fromList([1, 3]), 3)).toBeFalsy();
      expect(b == SExprStr(Uint8List.fromList([1]), 3)).toBeFalsy();
      expect(b == a).toBeFalsy();
      expect(a == b).toBeFalsy();
      expect(b.toString()).toContain('Str');
      expect(l == SExprList([a, b], 5)).toBeTruthy();
      expect(l.hashCode == l.hashCode).toBeTruthy();
      expect(l == SExprList([a], 5)).toBeFalsy();
      expect(l.toString()).toContain('List');
      expect(a == 'x').toBeFalsy();

      return const Pass();
    })
    ..add(
        'sexpr-and-tokenizer-edges/annotation_with_invalid_utf8_id_is_rejected',
        (_) {
      expect(() => parseSource('(@"\\80") (func)')).toThrow(InvalidUtf8);

      return const Pass();
    })
    ..add(
        'sexpr-and-tokenizer-edges/annotation_with_non_string_second_is_rejected',
        (_) {
      expect(() => parseSource('(@ 5) (func)')).toThrow(EmptyAnnotationId);

      return const Pass();
    })
    ..add('sexpr-and-tokenizer-edges/token_value_equality_hashing_and_strings',
        (_) {
      const a = Atom('x');
      final s = Str(Uint8List.fromList([1, 2]));
      const t = SpannedToken(Atom('x'), 4);
      expect(a == const Atom('x')).toBeTruthy();
      expect(a.hashCode == const Atom('x').hashCode).toBeTruthy();
      expect(a == const Atom('y')).toBeFalsy();
      expect(a.toString()).toContain('x');
      expect(s == Str(Uint8List.fromList([1, 2]))).toBeTruthy();
      expect(s.hashCode == s.hashCode).toBeTruthy();
      expect(s == Str(Uint8List.fromList([9]))).toBeFalsy();
      expect(s.toString()).toContain('Str');
      expect(t == const SpannedToken(Atom('x'), 4)).toBeTruthy();
      expect(t.hashCode == t.hashCode).toBeTruthy();
      expect(t == const SpannedToken(Atom('x'), 5)).toBeFalsy();
      expect(t.toString()).toContain('SpannedToken');

      return const Pass();
    })
    ..add('sexpr-and-tokenizer-edges/tokenizer_error_edges', (_) {
      // Lone surrogate: invalid UTF-8 in the source itself.
      expect(() => tokenize('\ud800')).toThrow(InvalidUtf8);
      // NUL byte is not an idchar.
      expect(() => tokenize('\x00')).toThrow(UnexpectedByte);
      // Unterminated string.
      expect(() => tokenize('"abc')).toThrow(UnterminatedString);
      // Bad escapes: unterminated unicode, bad hex, unknown letter.
      expect(() => tokenize(r'''"\u"''')).toThrow(InvalidEscape);
      expect(() => tokenize(r'''"\xg"''')).toThrow(InvalidEscape);
      expect(() => tokenize(r'''"\q"''')).toThrow(InvalidEscape);

      return const Pass();
    })
    ..add('sexpr-and-tokenizer-edges/error_quoting_escapes_special_characters',
        (_) {
      const e = UnknownInstruction(0, 'a"b\\c\nd\re\tf\x7fg\xe9');
      expect(e.message).toContain(r'\"');
      expect(e.message).toContain(r'\\');
      expect(e.message).toContain(r'\n');
      expect(e.message).toContain(r'\r');
      expect(e.message).toContain(r'\t');
      expect(e.message).toContain(r'\u{7f}');

      return const Pass();
    })
    ..add(
        'final-coverage-edges/named_inline_import_with_export_uses_the_real_name',
        (_) {
      final m =
          parseModule(r'''(module (func $f (export "e") (import "m" "n")))''');
      expect(m.imports.length).toEqual(1);
      expect(m.exports.single.name).toEqual('e');
      expect(m.exports.single.index).toEqual(0);

      return const Pass();
    })
    ..add('final-coverage-edges/memory_with_non_data_form_is_rejected', (_) {
      expect(() => parseModule('(module (memory (foo)))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('final-coverage-edges/i64_memory_inline_data_emits_i64_offset', (_) {
      final m = parseModule(r'''(module (memory i64 (data "hi")))''');
      expect(m.data.single.offsetExpr.toList()).toEqual([0x42, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('final-coverage-edges/struct_get_with_list_field_is_rejected', (_) {
      expect(() => parseModule(
              '(module (type \$s (struct (field f32))) (func (param (ref \$s)) (struct.get \$s (i32.const 0) (local.get 0))))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'final-coverage-edges/array_new_fixed_with_non_literal_count_is_rejected',
        (_) {
      expect(() => parseModule(
              '(module (type \$a (array i32)) (func (array.new_fixed \$a x (i32.const 0))))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('final-coverage-edges/array_new_elem_and_init_elem_encode_correctly',
        (_) {
      final m = parseModule(r'''(module
                   (type $mvec (array (mut i32)))
                   (func $f)
                   (elem $e (i32.const 0) func 0)
                   (func (param $s i32) (param $n i32) (result (ref $mvec))
                     (array.new_elem $mvec $e (local.get $s) (local.get $n)))
                   (func (param $dest (ref $mvec)) (param $d i32) (param $s i32) (param $n i32)
                     (array.init_elem $mvec $e (local.get $dest) (local.get $d) (local.get $s) (local.get $n)))
                 )''');
      expect(_codeOf(m, 1).toList())
          .toEqual([0x20, 0x00, 0x20, 0x01, 0xfb, 0x0a, 0x00, 0x00, 0x0b]);
      expect(_codeOf(m, 2).toList()).toEqual([
        0x20,
        0x00,
        0x20,
        0x01,
        0x20,
        0x02,
        0x20,
        0x03,
        0xfb,
        0x13,
        0x00,
        0x00,
        0x0b
      ]);

      return const Pass();
    })
    ..add('final-coverage-edges/ref_null_with_no_heap_arg_errors', (_) {
      expect(() => parseModule('(module (func (ref.null)))'))
          .toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add('final-coverage-edges/hex_float_exponent_edges', (_) {
      expect(() => parseF32Bits('0x1p1x', 0)).toThrow(InvalidNumericLiteral);
      expect(() => parseF32Bits('0x1p99999999999999999999', 0))
          .toThrow(InvalidNumericLiteral);
      expect(() => parseF32Bits('0x_1p1', 0)).toThrow(InvalidNumericLiteral);
      expect(() => parseF64Bits('0x_1p1', 0)).toThrow(InvalidNumericLiteral);

      return const Pass();
    })
    ..add('final-coverage-edges/token_paren_equality_and_escapes', (_) {
      final l1 = LParen();
      const l2 = LParen();
      const r = RParen();
      expect(l1 == l2).toBeTruthy();
      expect(l1.hashCode == l2.hashCode).toBeTruthy();
      expect(l1 == r).toBeFalsy();
      expect(r.hashCode == l1.hashCode).toBeFalsy();
      // Astral character inside a string: the well-formed surrogate
      // pair passes the pre-scan, then decodes normally.
      expect(tokenize('"\\u{1F600}"').single.token is Str).toBeTruthy();
      // The same pair in atom position passes the pre-scan too, then
      // fails as a non-idchar byte like any other punctuation.
      expect(() => tokenize('\\u{1F600}')).toThrow(UnexpectedByte);
      // String ending right after a backslash.
      expect(() => tokenize('"abc\\')).toThrow(UnterminatedString);
      // Hex digit then non-hex.
      expect(() => tokenize(r'''"\ag"''')).toThrow(InvalidEscape);
      // Unterminated \u{...}.
      expect(() => tokenize(r'''"\u{12"''')).toThrow(InvalidEscape);

      return const Pass();
    })
    ..add('final-coverage-edges/script_enum_nonconst_equality', (_) {
      // Non-const instances (defeats canonicalization fast paths).
      final a = ActionInvoke(module: null, name: 'f', args: []);
      final b = ActionInvoke(module: null, name: 'f', args: []);
      expect(a == b).toBeTruthy();
      expect(a.hashCode == b.hashCode).toBeTruthy();
      final e1 = ExpectedValue(ConstValueI32(1));
      final e2 = ExpectedValue(ConstValueI32(2));
      expect(e1 == e2).toBeFalsy();
      expect(ExpectedNanCanonicalF32() == ExpectedNanCanonicalF32())
          .toBeTruthy();

      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
