/// Coverage-driven tests for arms the reference mirrors don't reach.
///
/// Every test here targets behavior ported from the reference (verified
/// line-by-line against it); the mirrors alone leave these lines cold.
library;

import 'dart:typed_data';

import 'package:coding_adventures_wasm_types/wasm_types.dart';
import 'package:coding_adventures_wasm_wast_parser/src/errors.dart';
import 'package:coding_adventures_wasm_wast_parser/src/module.dart';
import 'package:coding_adventures_wasm_wast_parser/src/numeric.dart';
import 'package:coding_adventures_wasm_wast_parser/src/script.dart';
import 'package:coding_adventures_wasm_wast_parser/src/sexpr.dart';
import 'package:coding_adventures_wasm_wast_parser/src/tokenizer.dart';
import 'package:test/test.dart';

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

void main() {

  group('module entry and desugar edges', () {
    test('parseModuleExpr_rejects_non_list', () {
      expect(() => parseModuleExpr(SExprAtom('x', 0)),
          throwsA(isA<UnexpectedToken>()));
    });

    test('parseModuleExpr_rejects_non_module_list', () {
      final e = parseSource('(func)').single;
      expect(
          () => parseModuleExpr(e), throwsA(isA<UnexpectedToken>()));
    });

    test('bare_atom_module_field_is_rejected_not_silently_dropped', () {
      expect(() => parseModule('(module foo)'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('malformed_inline_import_falls_through_to_a_real_error', () {
      expect(() => parseModule('(module (func (import "m")))'),
          throwsA(isA<WastParseError>()));
    });

    test('unnamed_inline_import_with_export_gets_a_synthetic_name', () {
      final m = parseModule(
          r'''(module (func (export "e") (import "m" "n") (param i32)))''');
      expect(m.imports.length, 1);
      expect(m.exports.length, 1);
      expect(m.exports[0].name, 'e');
      expect(m.exports[0].index, 0);
    });

    test('resolve_idx_rejects_a_list', () {
      expect(() => parseModule('(module (func (call (i32.const 0))))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('ref_null_heap_with_list_form_is_rejected', () {
      expect(
          () => parseModule(
              '(module (func (param (ref null (i32)))))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('string_literal_as_value_type_is_rejected', () {
      expect(() => parseModule('(module (func (param "x")))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('ref_null_with_list_heap_type_is_rejected', () {
      expect(
          () => parseModule(
              '(module (global funcref (ref.null (foo))))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('ref_null_any_and_exn_heap_bytes', () {
      final m = parseModule(
          '(module (global anyref (ref.null any)) (global exnref (ref.null exn)))');
      expect(m.globals[0].initExpr, [0xd0, 0x6e, 0x0b]);
      expect(m.globals[1].initExpr, [0xd0, 0x69, 0x0b]);
    });
  });

  group('composite type edges', () {
    test('sub_with_no_body_is_rejected', () {
      expect(() => parseModule('(module (type (sub)))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('unknown_composite_keyword_is_rejected', () {
      expect(() => parseModule('(module (type (foo)))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('struct_field_must_be_a_field_clause', () {
      expect(() => parseModule('(module (type (struct i32)))'),
          throwsA(isA<UnexpectedToken>()));
      expect(() => parseModule('(module (type (struct (foo))))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('named_struct_field_with_two_storages_is_rejected', () {
      expect(
          () => parseModule(
              '(module (type (struct (field \$x i32 i64))))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('array_with_no_element_is_rejected', () {
      expect(() => parseModule('(module (type (array)))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('type_kinds_backfill_across_multiple_preceding_funcs', () {
      final m = parseModule(
          '(module (type (func)) (type (func (param i32))) (type (struct)))');
      expect(m.typeKinds, [
        const TypeKindFunc(),
        const TypeKindFunc(),
        const TypeKindStruct(0)
      ]);
    });
  });

  group('collect and build edges', () {
    test('import_with_no_description_is_rejected', () {
      expect(() => parseModule(r'''(module (import "m" "n"))'''),
          throwsA(isA<UnexpectedToken>()));
    });

    test('duplicate_func_name_is_rejected', () {
      expect(() => parseModule('(module (func \$f) (func \$f))'),
          throwsA(isA<DuplicateIdentifier>()));
    });

    test('import_with_non_string_module_name_is_rejected', () {
      expect(() => parseModule(r'''(module (import 0 "n" (func)))'''),
          throwsA(isA<UnexpectedToken>()));
    });

    test('table_import_with_non_reference_element_is_rejected', () {
      expect(
          () => parseModule(
              r'''(module (import "m" "t" (table 1 i32)))'''),
          throwsA(isA<UnexpectedToken>()));
    });

    test('memory_with_wrong_limits_count_is_rejected', () {
      expect(() => parseModule('(module (memory 1 2 3))'),
          throwsA(isA<UnexpectedToken>()));
      expect(() => parseModule('(module (memory i64 1 2 3))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('export_with_non_string_name_is_rejected', () {
      expect(() => parseModule('(module (func) (export 0 (func 0)))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('export_with_non_list_target_is_rejected', () {
      expect(() => parseModule('(module (func) (export "e" 0))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('export_table_memory_global_kinds', () {
      final m = parseModule(
          '(module (table 1 funcref) (memory 1) (global i32 (i32.const 0)) (export "t" (table 0)) (export "m" (memory 0)) (export "g" (global 0)))');
      expect(m.exports[0].kind, ExternalKind.table);
      expect(m.exports[1].kind, ExternalKind.memory);
      expect(m.exports[2].kind, ExternalKind.global);
    });

    test('export_with_unknown_kind_is_rejected', () {
      expect(() => parseModule('(module (func) (export "e" (foo 0)))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('start_directive_sets_entry_index', () {
      final m =
          parseModule('(module (func) (func) (start 1))');
      expect(m.start, 1);
    });

    test('table_with_non_reference_reftype_is_rejected', () {
      expect(() => parseModule('(module (table 1 bogusref))'),
          throwsA(isA<UnexpectedToken>()));
      expect(() => parseModule('(module (table bogusref (elem)))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('table_richer_reftype_with_trailing_init_is_rejected', () {
      expect(
          () => parseModule(
              '(module (type \$t (func)) (table 1 (ref \$t) (i32.const 0)))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('table_shorthand_with_externref_and_concrete_reftype', () {
      final m = parseModule(
          '(module (type \$t (func)) (func \$a) (func \$b) (table externref (elem \$a)) (table (ref \$t) (elem \$b)))');
      expect(m.tables[0].elementType, externRef);
      expect(m.tables[1].elementType, funcRef);
      expect(m.tableConcreteElementTypes[1],
          const ValueTypeNonNullConcreteFuncRef(0));
    });

    test('memory_inline_data_abbreviation', () {
      final m =
          parseModule(r'''(module (memory (data "hi")))''');
      expect(m.memories.single.limits, const Limits(min: 1, max: 1));
      expect(m.data.single.data, [0x68, 0x69]);
      expect(m.data.single.isPassive, isFalse);
    });

    test('elem_explicit_offset_form', () {
      final m = parseModule(
          '(module (func) (table 1 funcref) (elem (table 0) (offset (i32.const 3)) func 0))');
      expect(m.elements.single.offsetExpr, [0x41, 0x03, 0x0b]);
    });

    test('elem_exprs_item_atom_is_rejected_item_form_is_accepted', () {
      expect(
          () => parseModule(
              '(module (func) (elem funcref 0))'),
          throwsA(isA<UnexpectedToken>()));
      final m = parseModule(
          '(module (func) (elem funcref (item (ref.func 0))))');
      expect(m.elements.single.functionIndices, [0]);
    });

    test('data_explicit_memory_and_offset_forms', () {
      final m = parseModule(
          '(module (memory 1) (memory 1) (data (memory 1) (offset (i32.const 7)) "x"))');
      expect(m.data.single.memoryIndex, 1);
      expect(m.data.single.offsetExpr, [0x41, 0x07, 0x0b]);
    });

    test('resolve_label_forms', () {
      // Unknown $name.
      expect(() => parseModule('(module (func (br \$nope)))'),
          throwsA(isA<UnknownIdentifier>()));
      // Numeric depth.
      final m = parseModule('(module (func (block (br 0))))');
      expect(hasWindow(_codeOf(m, 0), [0x0c, 0x00]), isTrue);
      // List is not a label.
      expect(() => parseModule('(module (func (br (i32.const 0))))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('resolve_idx_bad_text', () {
      expect(() => parseModule('(module (func (call abc)))'),
          throwsA(isA<UnexpectedToken>()));
      expect(
          () => parseModule(
              '(module (func (call 99999999999999999999)))'),
          throwsA(isA<UnexpectedToken>()));
    });
  });

  group('gc ref.test ref.cast br_on_cast', () {
    test('ref_test_nullable_and_non_null_concrete_func', () {
      final m = parseModule(
          '(module (type \$t (func)) (func (param (ref \$t)) (result i32) (ref.test (ref \$t) (local.get 0))) (func (param (ref null \$t)) (result i32) (ref.test (ref null \$t) (local.get 0))))');
      expect(_codeOf(m, 0), [0x20, 0x00, 0xfb, 0x14, 0x00, 0x0b]);
      expect(_codeOf(m, 1), [0x20, 0x00, 0xfb, 0x15, 0x00, 0x0b]);
    });

    test('ref_cast_nullable_and_non_null_concrete_func', () {
      final m = parseModule(
          '(module (type \$t (func)) (func (param (ref \$t)) (result (ref \$t)) (ref.cast (ref \$t) (local.get 0))) (func (param (ref null \$t)) (result (ref null \$t)) (ref.cast (ref null \$t) (local.get 0))))');
      expect(_codeOf(m, 0), [0x20, 0x00, 0xfb, 0x16, 0x00, 0x0b]);
      expect(_codeOf(m, 1), [0x20, 0x00, 0xfb, 0x17, 0x00, 0x0b]);
    });

    test('ref_test_struct_and_array_concrete', () {
      final m = parseModule(
          '(module (type \$s (struct)) (type \$a (array i32)) (func (param (ref \$s)) (result i32) (ref.test (ref \$s) (local.get 0))) (func (param (ref null \$a)) (result i32) (ref.test (ref null \$a) (local.get 0))))');
      expect(_codeOf(m, 0), [0x20, 0x00, 0xfb, 0x14, 0x00, 0x0b]);
      expect(_codeOf(m, 1), [0x20, 0x00, 0xfb, 0x15, 0x01, 0x0b]);
    });

    test('ref_test_abstract_heap_forms', () {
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
      expect(_codeOf(m, 0), [0x41, 0x00, 0xfb, 0x14, 0x6c, 0x0b]);
      expect(_codeOf(m, 1), [0x41, 0x00, 0xfb, 0x15, 0x6c, 0x0b]);
      expect(_codeOf(m, 2), [0x41, 0x00, 0xfb, 0x14, 0x6d, 0x0b]);
      expect(_codeOf(m, 3), [0x41, 0x00, 0xfb, 0x15, 0x6d, 0x0b]);
      expect(_codeOf(m, 4), [0x41, 0x00, 0xfb, 0x14, 0x6b, 0x0b]);
      expect(_codeOf(m, 5), [0x41, 0x00, 0xfb, 0x15, 0x6b, 0x0b]);
      expect(_codeOf(m, 6), [0x41, 0x00, 0xfb, 0x14, 0x6e, 0x0b]);
      expect(_codeOf(m, 7), [0x41, 0x00, 0xfb, 0x15, 0x6e, 0x0b]);
      expect(_codeOf(m, 8), [0x41, 0x00, 0xfb, 0x14, 0x70, 0x0b]);
      expect(_codeOf(m, 9), [0x41, 0x00, 0xfb, 0x15, 0x70, 0x0b]);
      expect(_codeOf(m, 10), [0x41, 0x00, 0xfb, 0x14, 0x6f, 0x0b]);
      expect(_codeOf(m, 11), [0x41, 0x00, 0xfb, 0x15, 0x6f, 0x0b]);
    });

    test('ref_test_bottom_and_array_tops', () {
      final m = parseModule('(module '
          '(func (result i32) (ref.test exnref (i32.const 0))) '
          '(func (result i32) (ref.test arrayref (i32.const 0))) '
          '(func (result i32) (ref.test (ref array) (i32.const 0))) '
          '(func (result i32) (ref.test nullref (i32.const 0))) '
          '(func (result i32) (ref.test nullfuncref (i32.const 0))) '
          '(func (result i32) (ref.test nullexternref (i32.const 0))) '
          '(func (result i32) (ref.test nullexnref (i32.const 0))))');
      expect(_codeOf(m, 0), [0x41, 0x00, 0xfb, 0x15, 0x69, 0x0b]);
      expect(_codeOf(m, 1), [0x41, 0x00, 0xfb, 0x15, 0x6a, 0x0b]);
      expect(_codeOf(m, 2), [0x41, 0x00, 0xfb, 0x14, 0x6a, 0x0b]);
      expect(_codeOf(m, 3), [0x41, 0x00, 0xfb, 0x15, 0x71, 0x0b]);
      expect(_codeOf(m, 4), [0x41, 0x00, 0xfb, 0x15, 0x73, 0x0b]);
      expect(_codeOf(m, 5), [0x41, 0x00, 0xfb, 0x15, 0x72, 0x0b]);
      expect(_codeOf(m, 6), [0x41, 0x00, 0xfb, 0x15, 0x74, 0x0b]);
    });

    test('ref_test_bottom_heap_keywords', () {
      final m = parseModule('(module '
          '(func (result i32) (ref.test (ref null none) (i32.const 0))) '
          '(func (result i32) (ref.test (ref null nofunc) (i32.const 0))) '
          '(func (result i32) (ref.test (ref null noextern) (i32.const 0))) '
          '(func (result i32) (ref.test (ref null noexn) (i32.const 0))))');
      expect(_codeOf(m, 0), [0x41, 0x00, 0xfb, 0x15, 0x71, 0x0b]);
      expect(_codeOf(m, 1), [0x41, 0x00, 0xfb, 0x15, 0x73, 0x0b]);
      expect(_codeOf(m, 2), [0x41, 0x00, 0xfb, 0x15, 0x72, 0x0b]);
      expect(_codeOf(m, 3), [0x41, 0x00, 0xfb, 0x15, 0x74, 0x0b]);
    });

    test('ref_test_with_non_reference_type_is_rejected', () {
      expect(() => parseModule('(module (func (ref.test i32 (i32.const 0))))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('br_on_cast_flag_combinations', () {
      final m = parseModule('(module (type \$t (func)) '
          '(func (param (ref \$t)) (block \$l (br_on_cast \$l (ref \$t) (ref \$t) (local.get 0)))) '
          '(func (param (ref null \$t)) (block \$l (br_on_cast \$l (ref null \$t) (ref \$t) (local.get 0)))) '
          '(func (param (ref \$t)) (block \$l (br_on_cast \$l (ref \$t) (ref null \$t) (local.get 0)))) '
          '(func (param (ref null \$t)) (block \$l (br_on_cast \$l (ref null \$t) (ref null \$t) (local.get 0)))) '
          '(func (param (ref \$t)) (block \$l (br_on_cast_fail \$l (ref \$t) (ref \$t) (local.get 0))))'
          ')');
      // flags: bit0 = ht1-nullable, bit1 = ht2-nullable.
      expect(_codeOf(m, 0),
          [0x02, 0x40, 0x20, 0x00, 0xfb, 0x18, 0x00, 0x00, 0x00, 0x00, 0x0b, 0x0b]);
      expect(_codeOf(m, 1),
          [0x02, 0x40, 0x20, 0x00, 0xfb, 0x18, 0x01, 0x00, 0x00, 0x00, 0x0b, 0x0b]);
      expect(_codeOf(m, 2),
          [0x02, 0x40, 0x20, 0x00, 0xfb, 0x18, 0x02, 0x00, 0x00, 0x00, 0x0b, 0x0b]);
      expect(_codeOf(m, 3),
          [0x02, 0x40, 0x20, 0x00, 0xfb, 0x18, 0x03, 0x00, 0x00, 0x00, 0x0b, 0x0b]);
      expect(_codeOf(m, 4),
          [0x02, 0x40, 0x20, 0x00, 0xfb, 0x19, 0x00, 0x00, 0x00, 0x00, 0x0b, 0x0b]);
    });
  });

  group('stream and folded edges', () {
    test('stream_select_without_result_clause', () {
      final m = parseModule(
          '(module (func (result i32) i32.const 0 i32.const 1 i32.const 2 select))');
      expect(_codeOf(m, 0),
          [0x41, 0x00, 0x41, 0x01, 0x41, 0x02, 0x1b, 0x0b]);
    });

    test('memarg_with_unparseable_values_stops_scanning', () {
      // `offset=abc` is not an attribute; encoding it as an operand
      // then fails with an unknown instruction.
      expect(
          () => parseModule(
              '(module (memory 1) (func (i32.load offset=abc (i32.const 0))))'),
          throwsA(isA<UnknownInstruction>()));
      expect(
          () => parseModule(
              '(module (memory 1) (func (i32.load align=abc (i32.const 0))))'),
          throwsA(isA<UnknownInstruction>()));
    });

    test('stream_table_grow_size_fill_default_to_zero', () {
      final m = parseModule(
          '(module (table 1 funcref) (func table.size drop (ref.null func) i32.const 0 table.grow drop (ref.null func) i32.const 0 i32.const 0 table.fill))');
      final code = _codeOf(m, 0);
      expect(hasWindow(code, [0xfc, 0x10, 0x00]), isTrue);
      expect(hasWindow(code, [0xfc, 0x0f, 0x00]), isTrue);
      expect(hasWindow(code, [0xfc, 0x11, 0x00]), isTrue);
    });

    test('stream_table_init_and_elem_drop_with_no_following_error', () {
      expect(() => parseModule('(module (func table.init))'),
          throwsA(isA<UnexpectedEof>()));
      expect(() => parseModule('(module (func elem.drop))'),
          throwsA(isA<UnexpectedEof>()));
    });

    test('stream_ref_eq_and_conversions', () {
      final m = parseModule(
          '(module (func (param externref) (result externref) local.get 0 ref.is_null drop local.get 0 local.get 0 ref.eq drop local.get 0 any.convert_extern extern.convert_any drop unreachable))');
      final code = _codeOf(m, 0);
      expect(hasWindow(code, [0xd3]), isTrue);
      expect(hasWindow(code, [0xfb, 0x1a]), isTrue);
      expect(hasWindow(code, [0xfb, 0x1b]), isTrue);
    });

    test('folded_any_extern_conversions', () {
      final m = parseModule(
          '(module (func (param externref) (result externref) (extern.convert_any (any.convert_extern (local.get 0)))))');
      expect(_codeOf(m, 0), [0x20, 0x00, 0xfb, 0x1a, 0xfb, 0x1b, 0x0b]);
    });

    test('stream_unknown_instruction_is_a_clear_error', () {
      expect(() => parseModule('(module (func nosuchop))'),
          throwsA(isA<UnknownInstruction>()));
    });

    test('stream_br_table', () {
      // Flat br_table greedily consumes every following atom as a label,
      // so it can only sit where nothing trails it (faithful to the
      // reference's own greedy scan).
      final m = parseModule(
          '(module (func (result i32) i32.const 0 br_table 0 0))');
      expect(_codeOf(m, 0), [0x41, 0x00, 0x0e, 0x01, 0x00, 0x00, 0x0b]);
    });

    test('stream_load_with_memargs', () {
      final m = parseModule(
          '(module (memory 1) (func (result i32) i32.const 0 i32.load offset=8 align=4))');
      expect(_codeOf(m, 0), [0x41, 0x00, 0x28, 0x02, 0x08, 0x0b]);
    });

    test('stream_const_with_no_literal_errors', () {
      expect(() => parseModule('(module (func i32.const))'),
          throwsA(isA<UnexpectedToken>()));
      expect(() => parseModule('(module (func i64.const))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('folded_call_indirect_with_inline_signature_dedups', () {
      final m = parseModule(
          '(module (table 1 funcref) (func (result i32) (call_indirect (param i32) (result i32) (i32.const 5) (i32.const 0))))');
      expect(m.types[1],
          FuncType(params: [ValueType.i32], results: [ValueType.i32]));
      expect(_codeOf(m, 0),
          [0x41, 0x05, 0x41, 0x00, 0x11, 0x01, 0x00, 0x0b]);
    });

    test('folded_f64_const_encodes_little_endian_bits', () {
      final m = parseModule('(module (func (result f64) (f64.const 1.5)))');
      expect(_codeOf(m, 0),
          [0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf8, 0x3f, 0x0b]);
    });

    test('folded_if_without_then_double_encodes_like_the_reference', () {
      // Quirk, faithfully mirrored: with no `(then)` list, the whole
      // body (else/end atoms included, as bare opcodes) is encoded once
      // as the "condition" and then AGAIN by the flat else/end scan.
      final withElse = parseModule(
          '(module (func (result i32) (if (i32.const 1) (i32.const 2) else (i32.const 3) end)))');
      expect(_codeOf(withElse, 0), [
        0x41, 0x01, 0x41, 0x02, 0x05, 0x41, 0x03, 0x0b, // "condition"
        0x04, 0x40, // if, empty blocktype (no signature given)
        0x41, 0x01, 0x41, 0x02, 0x05, 0x41, 0x03, // re-scanned body
        0x0b, // if end
        0x0b, // func end
      ]);
    });

    test('empty_list_and_bare_string_are_not_instructions', () {
      expect(() => parseModule('(module (func ()))'),
          throwsA(isA<UnexpectedToken>()));
      expect(() => parseModule('(module (func "x"))'),
          throwsA(isA<UnexpectedToken>()));
    });
  });
  group('script enum equality', () {
    test('action_const_expected_equality_and_hashing', () {
      const inv =
          ActionInvoke(module: '\$m', name: 'f', args: [ConstValueI32(1)]);
      expect(
          inv,
          const ActionInvoke(
              module: '\$m', name: 'f', args: [ConstValueI32(1)]));
      expect(inv.hashCode,
          const ActionInvoke(
                  module: '\$m', name: 'f', args: [ConstValueI32(1)])
              .hashCode);
      expect(
          inv ==
              const ActionInvoke(
                  name: 'f', args: [ConstValueI32(1)]),
          isFalse);
      expect(
          inv ==
              const ActionInvoke(
                  module: '\$m',
                  name: 'f',
                  args: [ConstValueI32(1), ConstValueI32(2)]),
          isFalse);
      expect(inv == 'x', isFalse);

      const get = ActionGet(module: '\$m', name: 'g');
      expect(get, const ActionGet(module: '\$m', name: 'g'));
      expect(get.hashCode,
          const ActionGet(module: '\$m', name: 'g').hashCode);
      expect(get == const ActionGet(name: 'g'), isFalse);
      expect(get == 'x', isFalse);

      expect(const ConstValueI32(1) == const ConstValueI32(2), isFalse);
      expect(const ConstValueI32(1).hashCode,
          const ConstValueI32(1).hashCode);
      expect(const ConstValueI64(1) == const ConstValueI64(2), isFalse);
      expect(const ConstValueI64(1).hashCode,
          const ConstValueI64(1).hashCode);
      expect(
          const ConstValueF32Bits(1) == const ConstValueF32Bits(2),
          isFalse);
      expect(const ConstValueF32Bits(1).hashCode,
          const ConstValueF32Bits(1).hashCode);
      expect(
          const ConstValueF64Bits(1) == const ConstValueF64Bits(2),
          isFalse);
      expect(const ConstValueF64Bits(1).hashCode,
          const ConstValueF64Bits(1).hashCode);
      expect(
          const ConstValueRef(1) == const ConstValueRef(2), isFalse);
      expect(const ConstValueRef(1).hashCode,
          const ConstValueRef(1).hashCode);
      final v0 = ConstValueV128(Uint8List(16));
      final v1 = ConstValueV128(Uint8List.fromList(
          [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
      expect(v0 == v1, isFalse);
      expect(v0.hashCode, v0.hashCode);

      expect(const F32LaneExact(1) == const F32LaneExact(2), isFalse);
      expect(const F32LaneExact(1).hashCode,
          const F32LaneExact(1).hashCode);
      expect(const F32LaneNanCanonical() == const F32LaneNanArithmetic(),
          isFalse);
      expect(const F64LaneExact(1) == const F64LaneExact(2), isFalse);
      expect(const F64LaneExact(1).hashCode,
          const F64LaneExact(1).hashCode);
      expect(const F64LaneNanCanonical() == const F64LaneNanArithmetic(),
          isFalse);

      expect(
          const ExpectedValue(ConstValueI32(1)) ==
              const ExpectedValue(ConstValueI32(2)),
          isFalse);
      expect(
          const ExpectedV128F32x4([F32LaneExact(1)]) ==
              const ExpectedV128F32x4([F32LaneExact(2)]),
          isFalse);
      expect(
          const ExpectedV128F64x2([F64LaneExact(1)]) ==
              const ExpectedV128F64x2([F64LaneExact(2)]),
          isFalse);
      expect(
          const ExpectedEither(
                  ExpectedNanCanonicalF32(), ExpectedNanCanonicalF32()) ==
              const ExpectedEither(ExpectedNanCanonicalF32(),
                  ExpectedNanArithmeticF32()),
          isFalse);
      expect(
          const ExpectedEither(
                  ExpectedNanCanonicalF32(), ExpectedNanCanonicalF32())
              .hashCode,
          const ExpectedEither(
                  ExpectedNanCanonicalF32(), ExpectedNanCanonicalF32())
              .hashCode);

      final reg =
          const DirectiveRegister(name: 'a', moduleName: '\$m');
      expect(reg,
          const DirectiveRegister(name: 'a', moduleName: '\$m'));
      expect(reg.hashCode, reg.hashCode);
      expect(
          reg == const DirectiveRegister(name: 'a'), isFalse);
      expect(reg == 'x', isFalse);
    });
  });

  group('script directive edges', () {
    test('inline_module_with_unbuildable_body_captures_the_error', () {
      final dirs = parseScript('(func (call \$nope))');
      expect(dirs.length, 1);
      final d = dirs.single as DirectiveModule;
      expect(d.result.isErr, isTrue);
    });

    test('top_level_atom_is_rejected', () {
      expect(() => parseScript('foo'), throwsA(isA<UnexpectedToken>()));
    });

    test('empty_list_directive_is_rejected', () {
      expect(
          () => parseScript('(())'), throwsA(isA<UnexpectedToken>()));
    });

    test('module_instance_with_bad_names_is_rejected', () {
      expect(() => parseScript('(module instance foo)'),
          throwsA(isA<UnexpectedToken>()));
      expect(() => parseScript('(module instance)'),
          throwsA(isA<UnexpectedToken>()));
      expect(() => parseScript('(module instance \$a \$b \$c)'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('bare_invoke_and_get_are_action_directives', () {
      final dirs = parseScript('(invoke "f") (get "g")');
      expect(dirs.length, 2);
      expect(
          (dirs[0] as DirectiveAction).action, isA<ActionInvoke>());
      expect((dirs[1] as DirectiveAction).action, isA<ActionGet>());
    });

    test('assert_trap_with_module_form_is_unlinkable', () {
      final dirs = parseScript(
          r'''(assert_trap (module (func (import "" ""))) "msg")''');
      final d = dirs.single as DirectiveAssertUnlinkable;
      expect(d.module, isA<ModuleSourceText>());
      expect(d.message, 'msg');
    });

    test('assert_exhaustion_with_action_and_message', () {
      final dirs = parseScript(
          r'''(assert_exhaustion (invoke "f") "out of fuel")''');
      final d = dirs.single as DirectiveAssertExhaustion;
      expect((d.action as ActionInvoke).name, 'f');
      expect(d.message, 'out of fuel');
    });

    test('assert_unlinkable_directive', () {
      final dirs = parseScript(
          r'''(assert_unlinkable (module) "msg")''');
      final d = dirs.single as DirectiveAssertUnlinkable;
      expect(d.message, 'msg');
    });

    test('action_must_be_a_list', () {
      expect(() => parseScript('(assert_return "x" (i32.const 1))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('get_action_with_module_reference', () {
      final dirs = parseScript(
          r'''(assert_return (get $m "g") (i32.const 1))''');
      final d = dirs.single as DirectiveAssertReturn;
      final g = d.action as ActionGet;
      expect(g.module, '\$m');
      expect(g.name, 'g');
    });

    test('invoke_arg_must_be_a_const_expression', () {
      expect(() => parseScript('(assert_return (invoke "f" 5) (i32.const 1))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('f64_invoke_arg', () {
      final dirs = parseScript(
          r'''(assert_return (invoke "f" (f64.const 1.5)) (f64.const 1.5))''');
      final d = dirs.single as DirectiveAssertReturn;
      expect((d.action as ActionInvoke).args.single,
          const ConstValueF64Bits(0x3ff8000000000000));
    });

    test('v128_const_with_extra_lane_is_rejected', () {
      expect(
          () => parseScript(
              r'''(assert_return (invoke "f" (v128.const i32x4 1 2 3 4 5)) (i32.const 1))'''),
          throwsA(isA<UnexpectedToken>()));
    });

    test('ref_null_any_literal', () {
      final dirs = parseScript(
          r'''(assert_return (invoke "f" (ref.null any)) (ref.null any))''');
      final d = dirs.single as DirectiveAssertReturn;
      expect((d.action as ActionInvoke).args.single,
          const ConstValueRef(null));
    });

    test('ref_null_with_bad_keyword_is_rejected', () {
      expect(
          () => parseScript(
              r'''(assert_return (invoke "f" (ref.null bogus)) (i32.const 1))'''),
          throwsA(isA<UnexpectedToken>()));
    });

    test('bad_const_kind_is_rejected', () {
      expect(
          () => parseScript(
              r'''(assert_return (invoke "f" (foo 1)) (i32.const 1))'''),
          throwsA(isA<UnexpectedToken>()));
    });

    test('f64x2_mixed_exact_and_nan_lanes', () {
      final dirs = parseScript(
          r'''(assert_return (invoke "f") (v128.const f64x2 nan:canonical 1.5))''');
      final d = dirs.single as DirectiveAssertReturn;
      expect(d.expected.single,
          const ExpectedV128F64x2([
            F64LaneNanCanonical(),
            F64LaneExact(0x3ff8000000000000)
          ]));
    });

    test('nan_lane_path_with_non_atom_lane_is_rejected', () {
      expect(
          () => parseScript(
              r'''(assert_return (invoke "f") (v128.const f32x4 nan:canonical (i32.const 0) 0 0))'''),
          throwsA(isA<UnexpectedToken>()));
      expect(
          () => parseScript(
              r'''(assert_return (invoke "f") (v128.const f64x2 nan:canonical (i32.const 0)))'''),
          throwsA(isA<UnexpectedToken>()));
    });

    test('expected_must_be_a_list', () {
      expect(() => parseScript('(assert_return (invoke "f") 5)'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('module_quote_with_invalid_utf8_captures_a_build_error', () {
      final dirs = parseScript(r'''(module quote "\80")''');
      final d = dirs.single as DirectiveModule;
      expect(d.result.isErr, isTrue);
    });

    test('module_binary_with_bad_bytes_is_captured', () {
      final dirs = parseScript(r'''(module binary "\00")''');
      final d = dirs.single as DirectiveModule;
      expect(d.result.isErr, isTrue);
    });

    test('assert_invalid_with_non_list_module_is_rejected', () {
      expect(() => parseScript('(assert_invalid "x" "msg")'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('module_binary_with_non_string_chunk_captures_a_build_error', () {
      final dirs = parseScript('(module binary 5)');
      final d = dirs.single as DirectiveModule;
      expect(d.result.isErr, isTrue);
    });

    test('register_with_non_string_name_is_rejected', () {
      expect(() => parseScript('(register 5)'),
          throwsA(isA<UnexpectedToken>()));
    });
  });

  group('numeric edges', () {
    test('leading_plus_forms_parse', () {
      expect(parseI32('+5', 0), 5);
      expect(parseF32Bits('+1.0', 0), 0x3f800000);
      expect(parseF64Bits('+1.0', 0), 0x3ff0000000000000);
    });

    test('integer_overflow_edges', () {
      expect(() => parseU64('18446744073709551616', 0),
          throwsA(isA<InvalidNumericLiteralForType>()));
      expect(
          parseU64('18446744073709551615', 0), BigInt.parse('18446744073709551615'));
      expect(() => parseI64('-9223372036854775809', 0),
          throwsA(isA<InvalidNumericLiteralForType>()));
      expect(() => parseI64('18446744073709551616', 0),
          throwsA(isA<InvalidNumericLiteralForType>()));
      expect(parseI64('18446744073709551615', 0), -1,
          reason: 'u64max is valid i64 input, wrapping to -1');
      expect(() => parseLaneIndex('256', 0),
          throwsA(isA<InvalidNumericLiteralForType>()));
    });

    test('magnitude_grammar_edges', () {
      expect(() => parseI32('-', 0), throwsA(isA<WastParseError>()));
      expect(() => parseI32('+', 0), throwsA(isA<WastParseError>()));
      expect(() => parseI32('', 0), throwsA(isA<WastParseError>()));
      // A second sign is malformed (Rust's inner parsers take none).
      expect(() => parseI32('++5', 0), throwsA(isA<WastParseError>()));
      expect(() => parseI32('--5', 0), throwsA(isA<WastParseError>()));
      expect(() => parseI32('-+5', 0), throwsA(isA<WastParseError>()));
      expect(() => parseI32('0x+12', 0), throwsA(isA<WastParseError>()));
      expect(() => parseU64('340282366920938463463374607431768211456', 0),
          throwsA(isA<WastParseError>()));
    });

    test('float_grammar_edges', () {
      // Empty int+frac parts, bad hex digits, empty/binary exponents.
      expect(() => parseF32Bits('0x.p1', 0),
          throwsA(isA<InvalidNumericLiteral>()));
      expect(() => parseF32Bits('0x1.zzp1', 0),
          throwsA(isA<InvalidNumericLiteral>()));
      expect(() => parseF32Bits('0x1p', 0),
          throwsA(isA<InvalidNumericLiteral>()));
      expect(() => parseF32Bits('0x1p+', 0),
          throwsA(isA<InvalidNumericLiteral>()));
      expect(() => parseF64Bits('1.0e', 0),
          throwsA(isA<InvalidNumericLiteral>()));
      expect(() => parseF64Bits('1.2.3', 0),
          throwsA(isA<InvalidNumericLiteral>()));
      expect(() => parseF32Bits('nan:0x0', 0),
          throwsA(isA<InvalidNumericLiteral>()));
      expect(() => parseF32Bits('nan:0x1000000', 0),
          throwsA(isA<InvalidNumericLiteral>()));
      expect(() => parseF64Bits('nan:0x0', 0),
          throwsA(isA<InvalidNumericLiteral>()));
      expect(
          () => parseF64Bits('nan:0x100000000000000', 0),
          throwsA(isA<InvalidNumericLiteral>()));
    });

    test('decimal_carry_rounds_into_next_power_of_two', () {
      // 2^25 - 1: kept bits all ones + round-up -> carry.
      expect(parseF32Bits('33554431', 0), 0x4c000000);
      // 2^24 - 0.5: same carry through the fractional path.
      expect(parseF32Bits('16777215.5', 0), 0x4b800000);
    });
  });

  group('sexpr and tokenizer edges', () {
    test('sexpr_value_equality_hashing_and_strings', () {
      const a = SExprAtom('x', 1);
      final b = SExprStr(Uint8List.fromList([1, 2]), 3);
      final l = SExprList([a, b], 5);
      expect(a.pos, 1);
      expect(b.pos, 3);
      expect(l.pos, 5);
      expect(a, const SExprAtom('x', 1));
      expect(a.hashCode, const SExprAtom('x', 1).hashCode);
      expect(a == const SExprAtom('y', 1), isFalse);
      expect(a.toString(), contains('x'));
      expect(b, SExprStr(Uint8List.fromList([1, 2]), 3));
      expect(b.hashCode, b.hashCode);
      expect(b == SExprStr(Uint8List.fromList([1, 3]), 3), isFalse);
      expect(b == SExprStr(Uint8List.fromList([1]), 3), isFalse);
      expect(b == a, isFalse);
      expect(a == b, isFalse);
      expect(b.toString(), contains('Str'));
      expect(l, SExprList([a, b], 5));
      expect(l.hashCode, l.hashCode);
      expect(l == SExprList([a], 5), isFalse);
      expect(l.toString(), contains('List'));
      expect(a == 'x', isFalse);
    });

    test('annotation_with_invalid_utf8_id_is_rejected', () {
      expect(() => parseSource('(@"\\80") (func)'),
          throwsA(isA<InvalidUtf8>()));
    });

    test('annotation_with_non_string_second_is_rejected', () {
      expect(() => parseSource('(@ 5) (func)'),
          throwsA(isA<EmptyAnnotationId>()));
    });

    test('token_value_equality_hashing_and_strings', () {
      const a = Atom('x');
      final s = Str(Uint8List.fromList([1, 2]));
      const t = SpannedToken(Atom('x'), 4);
      expect(a, const Atom('x'));
      expect(a.hashCode, const Atom('x').hashCode);
      expect(a == const Atom('y'), isFalse);
      expect(a.toString(), contains('x'));
      expect(s, Str(Uint8List.fromList([1, 2])));
      expect(s.hashCode, s.hashCode);
      expect(s == Str(Uint8List.fromList([9])), isFalse);
      expect(s.toString(), contains('Str'));
      expect(t, const SpannedToken(Atom('x'), 4));
      expect(t.hashCode, t.hashCode);
      expect(t == const SpannedToken(Atom('x'), 5), isFalse);
      expect(t.toString(), contains('SpannedToken'));
    });

    test('tokenizer_error_edges', () {
      // Lone surrogate: invalid UTF-8 in the source itself.
      expect(() => tokenize('\ud800'), throwsA(isA<InvalidUtf8>()));
      // NUL byte is not an idchar.
      expect(() => tokenize('\x00'), throwsA(isA<UnexpectedByte>()));
      // Unterminated string.
      expect(() => tokenize('"abc'), throwsA(isA<UnterminatedString>()));
      // Bad escapes: unterminated unicode, bad hex, unknown letter.
      expect(() => tokenize(r'''"\u"'''), throwsA(isA<InvalidEscape>()));
      expect(() => tokenize(r'''"\xg"'''), throwsA(isA<InvalidEscape>()));
      expect(() => tokenize(r'''"\q"'''), throwsA(isA<InvalidEscape>()));
    });

    test('error_quoting_escapes_special_characters', () {
      const e = UnknownInstruction(0, 'a"b\\c\nd\re\tf\x7fg\xe9');
      expect(e.message, contains(r'\"'));
      expect(e.message, contains(r'\\'));
      expect(e.message, contains(r'\n'));
      expect(e.message, contains(r'\r'));
      expect(e.message, contains(r'\t'));
      expect(e.message, contains(r'\u{7f}'));
    });
  });
  group('final coverage edges', () {
    test('named_inline_import_with_export_uses_the_real_name', () {
      final m = parseModule(
          r'''(module (func $f (export "e") (import "m" "n")))''');
      expect(m.imports.length, 1);
      expect(m.exports.single.name, 'e');
      expect(m.exports.single.index, 0);
    });

    test('memory_with_non_data_form_is_rejected', () {
      expect(() => parseModule('(module (memory (foo)))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('i64_memory_inline_data_emits_i64_offset', () {
      final m = parseModule(r'''(module (memory i64 (data "hi")))''');
      expect(m.data.single.offsetExpr, [0x42, 0x00, 0x0b]);
    });

    test('struct_get_with_list_field_is_rejected', () {
      expect(
          () => parseModule(
              '(module (type \$s (struct (field f32))) (func (param (ref \$s)) (struct.get \$s (i32.const 0) (local.get 0))))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('array_new_fixed_with_non_literal_count_is_rejected', () {
      expect(
          () => parseModule(
              '(module (type \$a (array i32)) (func (array.new_fixed \$a x (i32.const 0))))'),
          throwsA(isA<UnexpectedToken>()));
    });

    test('array_new_elem_and_init_elem_encode_correctly', () {
      final m = parseModule(r'''(module
                 (type $mvec (array (mut i32)))
                 (func $f)
                 (elem $e (i32.const 0) func 0)
                 (func (param $s i32) (param $n i32) (result (ref $mvec))
                   (array.new_elem $mvec $e (local.get $s) (local.get $n)))
                 (func (param $dest (ref $mvec)) (param $d i32) (param $s i32) (param $n i32)
                   (array.init_elem $mvec $e (local.get $dest) (local.get $d) (local.get $s) (local.get $n)))
               )''');
      expect(_codeOf(m, 1), [0x20, 0x00, 0x20, 0x01, 0xfb, 0x0a, 0x00, 0x00, 0x0b]);
      expect(_codeOf(m, 2),
          [0x20, 0x00, 0x20, 0x01, 0x20, 0x02, 0x20, 0x03, 0xfb, 0x13, 0x00, 0x00, 0x0b]);
    });

    test('ref_null_with_no_heap_arg_errors', () {
      expect(() => parseModule('(module (func (ref.null)))'),
          throwsA(isA<UnexpectedEof>()));
    });

    test('hex_float_exponent_edges', () {
      expect(() => parseF32Bits('0x1p1x', 0),
          throwsA(isA<InvalidNumericLiteral>()));
      expect(() => parseF32Bits('0x1p99999999999999999999', 0),
          throwsA(isA<InvalidNumericLiteral>()));
      expect(() => parseF32Bits('0x_1p1', 0),
          throwsA(isA<InvalidNumericLiteral>()));
      expect(() => parseF64Bits('0x_1p1', 0),
          throwsA(isA<InvalidNumericLiteral>()));
    });

    test('token_paren_equality_and_escapes', () {
      final l1 = LParen();
      const l2 = LParen();
      const r = RParen();
      expect(l1 == l2, isTrue);
      expect(l1.hashCode, l2.hashCode);
      expect(l1 == r, isFalse);
      expect(r.hashCode, isNot(l1.hashCode));
      // Astral character inside a string: the well-formed surrogate
      // pair passes the pre-scan, then decodes normally.
      expect(tokenize('"\\u{1F600}"').single.token, isA<Str>());
      // The same pair in atom position passes the pre-scan too, then
      // fails as a non-idchar byte like any other punctuation.
      expect(() => tokenize('\\u{1F600}'), throwsA(isA<UnexpectedByte>()));
      // String ending right after a backslash.
      expect(() => tokenize('"abc\\'), throwsA(isA<UnterminatedString>()));
      // Hex digit then non-hex.
      expect(() => tokenize(r'''"\ag"'''), throwsA(isA<InvalidEscape>()));
      // Unterminated \u{...}.
      expect(() => tokenize(r'''"\u{12"'''), throwsA(isA<InvalidEscape>()));
    });

    test('script_enum_nonconst_equality', () {
      // Non-const instances (defeats canonicalization fast paths).
      final a = ActionInvoke(module: null, name: 'f', args: []);
      final b = ActionInvoke(module: null, name: 'f', args: []);
      expect(a == b, isTrue);
      expect(a.hashCode, b.hashCode);
      final e1 = ExpectedValue(ConstValueI32(1));
      final e2 = ExpectedValue(ConstValueI32(2));
      expect(e1 == e2, isFalse);
      expect(ExpectedNanCanonicalF32() == ExpectedNanCanonicalF32(), isTrue);
    });
  });
}
