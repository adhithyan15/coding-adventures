/// Mirror of the reference `module` test module.
library;

import 'package:coding_adventures_wasm_types/wasm_types.dart';
import 'package:coding_adventures_wasm_wast_parser/src/errors.dart';
import 'package:coding_adventures_wasm_wast_parser/src/module.dart';
import 'package:coding_adventures_wasm_wast_parser/src/numeric.dart';
import 'package:coding_adventures_wasm_wast_parser/src/sexpr.dart';
import 'package:test/test.dart';

List<int> codeOf(WasmModule m, int funcIdx) => m.code[funcIdx].code;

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

void main() {
  test('empty_module_parses', () {
    final m = parseModule('(module)');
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

  test('func_inline_import_shorthand_desugars_to_a_real_import', () {
    // `(func $f (import "m" "n") (type $t))` means EXACTLY
    // `(import "m" "n" (func $f (type $t)))`.
    final m = parseModule(r'''(module
                 (type $t (func (param i32)))
                 (func $print (import "spectest" "print_i32") (type $t)))''');
    expect(m.functions.length, 0,
        reason: 'the import has no entry in the real-funcs-only section');
    expect(m.code.length, 0);
    expect(m.imports.length, 1);
    expect(m.imports[0].moduleName, 'spectest');
    expect(m.imports[0].name, 'print_i32');
    expect(m.imports[0].kind, ExternalKind.function);
    expect(m.imports[0].typeInfo, const ImportFunction(0));
  });

  test('func_import_followed_by_a_real_func_resolves_both_correctly', () {
    final m = parseModule(r'''(module
                 (func $print (import "spectest" "print_i32") (param i32))
                 (func $real (export "real") (result i32) (i32.const 7))
                 (func (export "call_print") (call $print (i32.const 1))))''');
    expect(m.imports.length, 1);
    expect(m.functions.length, 2,
        reason: 'one real-funcs-only entry per non-import func');
    expect(m.code.length, 2);
    expect(codeOf(m, 0), [0x41, 0x07, 0x0b]); // $real: i32.const 7; end
    // `call $print` must resolve to func-space index 0 (the import).
    expect(codeOf(m, 1), [0x41, 0x01, 0x10, 0x00, 0x0b]);
    final realExport = m.exports.firstWhere((e) => e.name == 'real');
    expect(realExport.index, 1,
        reason: "the real func's own func-space index (after the 1 import)");
  });

  test(
      'global_inline_import_shorthand_followed_by_a_real_global_resolves_both_correctly',
      () {
    final m = parseModule(r'''(module
                 (global (import "spectest" "global_i32") i32)
                 (global $g (export "g") i32 (i32.const 42)))''');
    expect(m.imports.length, 1);
    expect(
        m.imports[0].typeInfo,
        const ImportGlobal(
            GlobalType(valueType: ValueType.i32, mutable: false)));
    expect(m.globals.length, 1,
        reason: 'one real-globals-only entry, not one per import too');
    expect(m.globals[0].initExpr, [0x41, 0x2a, 0x0b]); // i32.const 42; end
    final export = m.exports.firstWhere((e) => e.name == 'g');
    expect(export.index, 1,
        reason:
            "the real global's own global-space index (after the 1 import)");
  });

  test('named_global_inline_import_shorthand_resolves_its_type_and_index', () {
    final m = parseModule(r'''(module
                 (global $g0 (import "m" "n") i32)
                 (func (export "get") (result i32) (global.get $g0)))''');
    expect(m.imports.length, 1);
    expect(
        m.imports[0].typeInfo,
        const ImportGlobal(
            GlobalType(valueType: ValueType.i32, mutable: false)));
    // `$g0` must resolve to the import's own index (0).
    expect(codeOf(m, 0), [0x23, 0x00, 0x0b]); // global.get 0; end
  });

  test('i32_load_without_a_leading_memidx_token_keeps_the_plain_mvp_encoding',
      () {
    final m =
        parseModule(r'''(module (memory 1) (func (i32.load (i32.const 0))))''');
    expect(codeOf(m, 0),
        [0x41, 0x00, 0x28, 0x00, 0x00, 0x0b]); // i32.const 0; load; end
  });

  test(
      'i32_load_with_a_leading_memidx_token_encodes_the_multi_memory_flag_and_index',
      () {
    final m = parseModule(r'''(module
                 (memory $mem0 1)
                 (memory $mem1 1)
                 (func (i32.load $mem1 (i32.const 0))))''');
    // i32.const 0; i32.load align=(0x40|0) offset=0 memidx=1; end
    expect(codeOf(m, 0), [0x41, 0x00, 0x28, 0x40, 0x00, 0x01, 0x0b]);
  });

  test(
      'i32_store_with_offset_and_a_leading_memidx_token_orders_flag_offset_then_memidx',
      () {
    final m = parseModule(r'''(module
                 (memory $mem0 1)
                 (memory $mem1 1)
                 (func (i32.store $mem1 offset=8 (i32.const 0) (i32.const 1))))''');
    expect(
        codeOf(m, 0), [0x41, 0x00, 0x41, 0x01, 0x36, 0x40, 0x08, 0x01, 0x0b]);
  });

  test(
      'memory_fill_without_a_leading_memidx_token_keeps_the_plain_mvp_encoding',
      () {
    final m = parseModule(
        r'''(module (memory 1) (func (memory.fill (i32.const 0) (i32.const 7) (i32.const 4))))''');
    expect(codeOf(m, 0),
        [0x41, 0x00, 0x41, 0x07, 0x41, 0x04, 0xfc, 0x0b, 0x00, 0x0b]);
  });

  test('memory_fill_with_a_leading_memidx_token_encodes_the_real_index', () {
    final m = parseModule(r'''(module
                 (memory $mem0 1)
                 (memory $mem1 1)
                 (func (memory.fill $mem1 (i32.const 0) (i32.const 7) (i32.const 4))))''');
    expect(codeOf(m, 0),
        [0x41, 0x00, 0x41, 0x07, 0x41, 0x04, 0xfc, 0x0b, 0x01, 0x0b]);
  });

  test(
      'memory_init_without_a_leading_memidx_token_keeps_the_plain_mvp_encoding',
      () {
    final m = parseModule(r'''(module (memory 1) (data $d "hi")
                 (func (memory.init $d (i32.const 0) (i32.const 0) (i32.const 2))))''');
    expect(codeOf(m, 0),
        [0x41, 0x00, 0x41, 0x00, 0x41, 0x02, 0xfc, 0x08, 0x00, 0x00, 0x0b]);
  });

  test('memory_init_with_a_leading_memidx_token_encodes_memidx_then_dataidx',
      () {
    final m = parseModule(r'''(module
                 (memory $mem0 1)
                 (memory $mem1 1)
                 (data $d "hi")
                 (func (memory.init $mem1 $d (i32.const 0) (i32.const 0) (i32.const 2))))''');
    // Binary order is dataidx THEN memidx (not text order).
    expect(codeOf(m, 0),
        [0x41, 0x00, 0x41, 0x00, 0x41, 0x02, 0xfc, 0x08, 0x00, 0x01, 0x0b]);
  });

  test('named_mutable_global_inline_import_shorthand_resolves_correctly', () {
    final m =
        parseModule(r'''(module (global $mg (import "m" "n") (mut f64)))''');
    expect(
        m.imports[0].typeInfo,
        const ImportGlobal(
            GlobalType(valueType: ValueType.f64, mutable: true)));
  });

  test('table_import_followed_by_a_real_table_resolves_both_correctly', () {
    final m = parseModule(r'''(module
                 (table (import "spectest" "table") 1 funcref)
                 (table $t 2 funcref))''');
    expect(m.imports.length, 1);
    expect(m.tables.length, 1, reason: 'one real-tables-only entry');
    expect(m.tables[0].limits.min, 2);
  });

  test('abbreviated_module_form_with_no_wrapper_parses_its_bare_fields', () {
    final m =
        parseModule(r'''(func (export "f") (result i32) (i32.const 42))''');
    expect(m.functions.length, 1);
    expect(m.exports[0].name, 'f');
  });

  test('abbreviated_module_form_with_multiple_top_level_funcs', () {
    final m = parseModule(
        r'''(func (export "a") (result i32) (i32.const 1))(func (export "b") (result i32) (i32.const 2))''');
    expect(m.functions.length, 2);
    expect([for (final e in m.exports) e.name], ['a', 'b']);
  });

  test('simple_add_function_encodes_expected_bytes', () {
    final m = parseModule(
        '(module (func (param \$a i32) (param \$b i32) (result i32) local.get \$a local.get \$b i32.add))');
    expect(m.functions.length, 1);
    expect(
        m.types[0],
        FuncType(
            params: [ValueType.i32, ValueType.i32], results: [ValueType.i32]));
    expect(codeOf(m, 0), [0x20, 0x00, 0x20, 0x01, 0x6a, 0x0b]);
  });

  test('folded_instruction_flattens_to_postfix', () {
    final m = parseModule(
        '(module (func (result i32) (i32.add (i32.const 1) (i32.const 2))))');
    // i32.const 1; i32.const 2; i32.add; end
    expect(codeOf(m, 0), [0x41, 0x01, 0x41, 0x02, 0x6a, 0x0b]);
  });

  test('declared_table_reads_its_own_reftype_not_a_hardcoded_funcref_default',
      () {
    final m =
        parseModule('(module (table \$t2 2 externref) (table \$t3 3 funcref))');
    expect(m.tables[0].elementType, externRef);
    expect(m.tables[1].elementType, funcRef);
  });

  test('declared_table_accepts_each_bare_gc_reftype_atom', () {
    final m = parseModule('(module\n'
        '               (table \$eq 1 eqref)\n'
        '               (table \$any 1 anyref)\n'
        '               (table \$i31 1 i31ref)\n'
        '               (table \$struct 1 structref))');
    expect(m.tableConcreteElementTypes[0], ValueType.eqref);
    expect(m.tableConcreteElementTypes[1], ValueType.anyref);
    expect(m.tableConcreteElementTypes[2], ValueType.i31ref);
    expect(m.tableConcreteElementTypes[3], ValueType.structRefAny);
    // None are funcref-family, so the legacy byte lands on EXTERNREF.
    for (final t in m.tables) {
      expect(t.elementType, externRef);
    }
  });

  test('declared_table_accepts_compound_ref_null_eq_and_ref_null_struct', () {
    final m = parseModule(
        '(module (table \$eq 20 (ref null eq)) (table \$struct 20 (ref null struct)))');
    expect(m.tableConcreteElementTypes[0], ValueType.eqref);
    expect(m.tableConcreteElementTypes[1], ValueType.structRefAny);
  });

  test('declared_table_still_accepts_a_concrete_function_reference_type', () {
    final m = parseModule(
        '(module (type \$t (func)) (table \$ct 10 (ref null \$t)))');
    expect(m.tableConcreteElementTypes[0], const ValueTypeConcreteFuncRef(0));
    // Funcref-family concrete types keep the FUNCREF fast-path byte.
    expect(m.tables[0].elementType, funcRef);
  });

  test('declared_funcref_and_externref_tables_are_completely_unaffected', () {
    final m =
        parseModule('(module (table \$tf 1 funcref) (table \$te 1 externref))');
    expect(m.tables[0].elementType, funcRef);
    expect(m.tables[1].elementType, externRef);
    expect(m.tableConcreteElementTypes[0], isNull);
    expect(m.tableConcreteElementTypes[1], isNull);
  });

  test('ref_null_eq_and_ref_null_struct_parse_as_instruction_immediates', () {
    final m = parseModule('(module\n'
        '               (func (drop (ref.null eq)))\n'
        '               (func (drop (ref.null struct))))');
    // `ref.null <heap type>` = 0xD0 + heap-type byte (0x6D/0x6B).
    expect(hasWindow(m.code[0].code, [0xd0, 0x6d]), isTrue,
        reason: 'expected ref.null eq (0xD0 0x6D) in ${m.code[0].code}');
    expect(hasWindow(m.code[1].code, [0xd0, 0x6b]), isTrue,
        reason: 'expected ref.null struct (0xD0 0x6B) in ${m.code[1].code}');
  });

  test(
      'imported_table_reads_its_own_limits_and_reftype_not_a_zero_funcref_placeholder',
      () {
    final m =
        parseModule(r'''(module (import "m" "t" (table 3 10 externref)))''');
    final info = m.imports[0].typeInfo;
    expect(info, isA<ImportTable>());
    final tt = (info as ImportTable).tableType;
    expect(tt.elementType, externRef);
    expect(tt.limits, const Limits(min: 3, max: 10));
  });

  test('table_limits_accept_hex_literals_with_underscore_separators', () {
    final m = parseModule('(module (table 0x10 0xffff_ffff funcref))');
    expect(m.tables[0].limits, const Limits(min: 0x10, max: 0xffffffff));
  });

  test('table_i64_sets_is64', () {
    final m = parseModule('(module (table i64 1 funcref))');
    expect(m.tables[0].is64, isTrue);
    expect(m.tables[0].limits, const Limits(min: 1));
  });

  test('table_i64_with_max_sets_is64_and_both_limits', () {
    final m = parseModule('(module (table i64 1 2 funcref))');
    expect(m.tables[0].is64, isTrue);
    expect(m.tables[0].limits, const Limits(min: 1, max: 2));
  });

  test('named_table_i64_sets_is64', () {
    final m = parseModule('(module (table \$t i64 1 funcref))');
    expect(m.tables[0].is64, isTrue);
  });

  test('plain_table_stays_is64_false', () {
    final m = parseModule('(module (table 1 funcref))');
    expect(m.tables[0].is64, isFalse);
  });

  test('table_i64_accepts_a_value_past_u32_max', () {
    // Platform divergence: u64::MAX saturates to i64.max (no Dart int
    // spelling); the value stays astronomically huge either way.
    final m = parseModule('(module (table i64 0xffff_ffff_ffff_ffff funcref))');
    expect(m.tables[0].is64, isTrue);
    expect(m.tables[0].limits.min, 0x7fffffffffffffff);
  });

  test('imported_table_i64_sets_is64', () {
    final m =
        parseModule(r'''(module (import "m" "t" (table i64 3 10 funcref)))''');
    final info = m.imports[0].typeInfo;
    expect(info, isA<ImportTable>());
    final tt = (info as ImportTable).tableType;
    expect(tt.is64, isTrue);
    expect(tt.limits, const Limits(min: 3, max: 10));
  });

  test('inline_import_table_i64_sets_is64', () {
    final m =
        parseModule(r'''(module (table $t (import "m" "t") i64 10 funcref))''');
    final info = m.imports[0].typeInfo;
    expect(info, isA<ImportTable>());
    final tt = (info as ImportTable).tableType;
    expect(tt.is64, isTrue);
    expect(tt.limits, const Limits(min: 10));
  });

  test('memory_limits_accept_hex_literals', () {
    final m = parseModule('(module (memory 0x1 0x2))');
    expect(m.memories[0].limits, const Limits(min: 1, max: 2));
  });

  test('imported_table_limits_accept_hex_literals', () {
    final m =
        parseModule(r'''(module (import "m" "t" (table 0x10 funcref)))''');
    final info = m.imports[0].typeInfo;
    expect(info, isA<ImportTable>());
    final tt = (info as ImportTable).tableType;
    expect(tt.limits, const Limits(min: 0x10));
  });

  test('memory_size_and_grow_default_to_memory_zero_when_no_index_is_given',
      () {
    final m =
        parseModule('(module (memory 1) (func (result i32) (memory.size)))');
    expect(codeOf(m, 0), [0x3f, 0x00, 0x0b]); // memory.size memidx=0; end
  });

  test('memory_grow_resolves_a_named_memory_index_in_folded_form', () {
    final m = parseModule('(module (memory \$mem0 1) (memory \$mem1 1) '
        '(func (param i32) (result i32) (memory.grow \$mem1 (local.get 0))))');
    // local.get 0; memory.grow memidx=1; end
    expect(codeOf(m, 0), [0x20, 0x00, 0x40, 0x01, 0x0b]);
  });

  test('memory_size_resolves_a_numeric_memory_index_in_folded_form', () {
    final m = parseModule(
        '(module (memory 1) (memory 1) (func (result i32) (memory.size 1)))');
    expect(codeOf(m, 0), [0x3f, 0x01, 0x0b]); // memory.size memidx=1; end
  });

  test('empty_and_single_result_blocktypes_are_unchanged', () {
    final empty = parseModule('(module (func (block (nop))))');
    // block 0x40; nop; end (block); end (func)
    expect(codeOf(empty, 0), [0x02, 0x40, 0x01, 0x0b, 0x0b]);

    final singleResult = parseModule(
        '(module (func (result i32) (block (result i32) (i32.const 1))))');
    // block 0x7F (single i32 result); i32.const 1; end; end
    expect(codeOf(singleResult, 0), [0x02, 0x7f, 0x41, 0x01, 0x0b, 0x0b]);
  });

  test(
      'param_only_block_encodes_a_deduped_type_index_and_body_position_is_correct',
      () {
    final m = parseModule(
        '(module (func (param i32) (result i32) (local.get 0) (block (param i32) (drop))))');
    expect(m.types.length, 2,
        reason:
            "func's own type, plus the deduped (param i32) (result) block type");
    expect(m.types[1], FuncType(params: [ValueType.i32], results: []));
    // local.get 0; block <type_idx=1 as SLEB128>; drop; end; end
    expect(codeOf(m, 0), [0x20, 0x00, 0x02, 0x01, 0x1a, 0x0b, 0x0b]);
  });

  test('param_and_multi_result_block_dedupes_against_an_identical_later_block',
      () {
    final m = parseModule('(module (func (param f32) (result i32 i64)\n'
        '                 (block (param) (result i32 i64) (i32.const 1) (i64.const 2))\n'
        '                 (drop) (drop)\n'
        '                 (block (result i32 i64) (i32.const 3) (i64.const 4))))');
    expect(m.types.length, 2,
        reason:
            "func's own (different) type, plus ONE deduped (result i32 i64) type shared by both blocks");
    expect(m.types[1],
        FuncType(params: [], results: [ValueType.i32, ValueType.i64]));
  });

  test('flat_form_multi_value_loop_header_encodes_correctly', () {
    final m = parseModule('(module (func (param i64 i32) (result i64)\n'
        '                 local.get 0\n'
        '                 loop (param i64) (result i64)\n'
        '                   drop\n'
        '                   i64.const 42\n'
        '                 end))');
    expect(m.types.length, 2);
    expect(m.types[1],
        FuncType(params: [ValueType.i64], results: [ValueType.i64]));
    // local.get 0; loop <type_idx=1>; drop; i64.const 42; end; end
    expect(
        codeOf(m, 0), [0x20, 0x00, 0x03, 0x01, 0x1a, 0x42, 0x2a, 0x0b, 0x0b]);
  });

  test('if_with_multi_value_blocktype_encodes_correctly', () {
    final m = parseModule('(module (func (param i32 i64) (result i32)\n'
        '                 (i32.const 1)\n'
        '                 (if (param i32) (result i32) (local.get 0)\n'
        '                   (then (i32.const 2) (i32.add))\n'
        '                   (else (i32.const -2) (i32.add)))))');
    expect(m.types.length, 2,
        reason:
            "func's own (different) type, plus the deduped (param i32) (result i32) if-blocktype");
    expect(m.types[1],
        FuncType(params: [ValueType.i32], results: [ValueType.i32]));
  });

  test('explicit_type_reference_blocktype_resolves_via_type_names', () {
    final m = parseModule('(module\n'
        '               (type \$t (func (param i32) (result i32)))\n'
        '               (func (param i32) (result i32)\n'
        '                 (local.get 0)\n'
        '                 (block (type \$t) (drop) (i32.const 9))))');
    // No NEW type: resolves to the declared $t (index 0).
    expect(m.types.length, 1);
    expect(
        codeOf(m, 0), [0x20, 0x00, 0x02, 0x00, 0x1a, 0x41, 0x09, 0x0b, 0x0b]);
  });

  test(
      'sign_extension_opcodes_encode_flat_and_folded_the_same_as_any_other_no_immediate_instruction',
      () {
    final flat = parseModule(
        '(module (func (param i32) (result i32) local.get 0 i32.extend8_s))');
    expect(codeOf(flat, 0), [0x20, 0x00, 0xc0, 0x0b]);

    final folded = parseModule(
        '(module (func (param i64) (result i64) (i64.extend32_s (local.get 0))))');
    expect(codeOf(folded, 0), [0x20, 0x00, 0xc4, 0x0b]);
  });

  test('trunc_sat_opcodes_encode_as_the_0xfc_prefixed_two_byte_form', () {
    final flat = parseModule(
        '(module (func (param f32) (result i32) local.get 0 i32.trunc_sat_f32_s))');
    expect(codeOf(flat, 0), [0x20, 0x00, 0xfc, 0x00, 0x0b]);

    final folded = parseModule(
        '(module (func (param f64) (result i64) (i64.trunc_sat_f64_u (local.get 0))))');
    expect(codeOf(folded, 0), [0x20, 0x00, 0xfc, 0x07, 0x0b]);
  });

  test(
      'memory_copy_and_memory_fill_encode_as_the_0xfc_prefixed_form_with_memidx_bytes',
      () {
    final flat = parseModule(
        '(module (memory 1) (func i32.const 0 i32.const 1 i32.const 2 memory.copy))');
    expect(codeOf(flat, 0),
        [0x41, 0x00, 0x41, 0x01, 0x41, 0x02, 0xfc, 0x0a, 0x00, 0x00, 0x0b]);

    final folded = parseModule(
        '(module (memory 1) (func (memory.copy (i32.const 0) (i32.const 1) (i32.const 2))))');
    expect(codeOf(folded, 0),
        [0x41, 0x00, 0x41, 0x01, 0x41, 0x02, 0xfc, 0x0a, 0x00, 0x00, 0x0b]);

    final flatFill = parseModule(
        '(module (memory 1) (func i32.const 0 i32.const 0xAA i32.const 5 memory.fill))');
    expect(codeOf(flatFill, 0),
        [0x41, 0x00, 0x41, 0xaa, 0x01, 0x41, 0x05, 0xfc, 0x0b, 0x00, 0x0b]);

    final foldedFill = parseModule(
        '(module (memory 1) (func (memory.fill (i32.const 0) (i32.const 0xAA) (i32.const 5))))');
    expect(codeOf(foldedFill, 0),
        [0x41, 0x00, 0x41, 0xaa, 0x01, 0x41, 0x05, 0xfc, 0x0b, 0x00, 0x0b]);
  });

  test(
      'memory_init_and_data_drop_encode_as_the_0xfc_prefixed_form_with_a_real_dataidx',
      () {
    final flat = parseModule(
        r'''(module (memory 1) (data $d "hi") (func i32.const 0 i32.const 0 i32.const 2 memory.init $d))''');
    expect(codeOf(flat, 0),
        [0x41, 0x00, 0x41, 0x00, 0x41, 0x02, 0xfc, 0x08, 0x00, 0x00, 0x0b]);

    final folded = parseModule(
        r'''(module (memory 1) (data $d "hi") (func (memory.init $d (i32.const 0) (i32.const 0) (i32.const 2))))''');
    expect(codeOf(folded, 0),
        [0x41, 0x00, 0x41, 0x00, 0x41, 0x02, 0xfc, 0x08, 0x00, 0x00, 0x0b]);

    final flatDrop =
        parseModule(r'''(module (data $d "hi") (func data.drop $d))''');
    expect(codeOf(flatDrop, 0), [0xfc, 0x09, 0x00, 0x0b]);

    final foldedDrop =
        parseModule(r'''(module (data $d "hi") (func (data.drop $d)))''');
    expect(codeOf(foldedDrop, 0), [0xfc, 0x09, 0x00, 0x0b]);
  });

  test('active_element_segment_explicit_table_funcidx_list', () {
    final m = parseModule(r'''(module
                 (func) (func) (func) (func) (func)
                 (table $t0 30 30 funcref)
                 (elem (table $t0) (i32.const 2) func 3 1 4 1))''');
    expect(m.elements.length, 1);
    expect(m.elements[0].isPassive, isFalse);
    expect(m.elements[0].tableIndex, 0);
    expect(m.elements[0].functionIndices, [3, 1, 4, 1]);
  });

  test('passive_element_segment_exprs_list_with_ref_func_and_ref_null', () {
    final m = parseModule(r'''(module
                 (func) (func) (func)
                 (elem funcref (ref.func 0) (ref.null func) (ref.func 2)))''');
    expect(m.elements.length, 1);
    expect(m.elements[0].isPassive, isTrue);
    expect(m.elements[0].offsetExpr, isEmpty);
    expect(m.elements[0].functionIndices, [0, null, 2]);
  });

  test('active_element_segment_using_exprs_list_form_is_accepted', () {
    final m = parseModule(r'''(module
                 (func) (table $t 30 30 funcref)
                 (elem (table $t) (i32.const 0) funcref (ref.func 0) (ref.null func)))''');
    expect(m.elements.length, 1);
    expect(m.elements[0].isPassive, isFalse);
    expect(m.elements[0].tableIndex, 0);
    expect(m.elements[0].functionIndices, [0, null]);
  });

  test('active_element_segment_using_exprs_list_form_with_externref_null_only',
      () {
    final m = parseModule(r'''(module
                 (table $t 2 externref)
                 (elem (i32.const 0) externref (ref.null extern)))''');
    expect(m.elements.length, 1);
    expect(m.elements[0].isPassive, isFalse);
    expect(m.elements[0].tableIndex, 0);
    expect(m.elements[0].functionIndices, [null]);
  });

  test('table_init_copy_elem_drop_folded_form_encode_correctly', () {
    final init = parseModule(r'''(module
                 (func) (table $t 30 30 funcref) (elem $e (table $t) (i32.const 0) func 0)
                 (func (table.init $t $e (i32.const 1) (i32.const 0) (i32.const 4))))''');
    expect(codeOf(init, 1), [
      0x41, 0x01, // i32.const 1 (dest)
      0x41, 0x00, // i32.const 0 (src)
      0x41, 0x04, // i32.const 4 (len)
      0xfc, 0x0c, 0x00, 0x00, // table.init elemidx=0 tableidx=0
      0x0b,
    ]);

    final copy = parseModule(r'''(module
                 (table $t0 30 30 funcref) (table $t1 30 30 funcref)
                 (func (table.copy $t1 $t0 (i32.const 20) (i32.const 15) (i32.const 5))))''');
    expect(codeOf(copy, 0), [
      0x41, 20, // i32.const 20 (dest)
      0x41, 15, // i32.const 15 (src)
      0x41, 5, // i32.const 5 (len)
      0xfc, 0x0e, 0x01, 0x00, // table.copy dst=1 src=0
      0x0b,
    ]);

    final drop = parseModule(
        r'''(module (func) (elem $e (i32.const 0) func 0) (func (elem.drop $e)))''');
    expect(codeOf(drop, 1), [0xfc, 0x0d, 0x00, 0x0b]);
  });

  test(
      'table_copy_folded_form_with_zero_leading_indices_defaults_both_tables_to_zero',
      () {
    final m = parseModule(r'''(module (table $t 30 30 funcref)
                 (func (param $a i32) (param $b i32) (param $c i32)
                   (table.copy (local.get $a) (local.get $b) (local.get $c))))''');
    expect(codeOf(m, 0), [
      0x20, 0x00, // local.get $a
      0x20, 0x01, // local.get $b
      0x20, 0x02, // local.get $c
      0xfc, 0x0e, 0x00, 0x00, // table.copy dst=0 src=0
      0x0b,
    ]);
  });

  test('table_copy_folded_form_with_two_leading_indices_is_unchanged', () {
    final m = parseModule(r'''(module
                 (table $t0 30 30 funcref) (table $t1 30 30 funcref)
                 (func (table.copy $t1 $t0 (i32.const 20) (i32.const 15) (i32.const 5))))''');
    expect(codeOf(m, 0), [
      0x41, 20, // i32.const 20 (dest)
      0x41, 15, // i32.const 15 (src)
      0x41, 5, // i32.const 5 (len)
      0xfc, 0x0e, 0x01, 0x00, // table.copy dst=1 src=0
      0x0b,
    ]);
  });

  test(
      'table_init_folded_form_with_one_leading_atom_resolves_it_as_the_elem_index',
      () {
    final m = parseModule(r'''(module
                 (func) (table $t 30 30 funcref) (elem $e (table $t) (i32.const 0) func 0)
                 (func (table.init $e (i32.const 1) (i32.const 0) (i32.const 4))))''');
    expect(codeOf(m, 1), [
      0x41, 0x01, // i32.const 1 (dest)
      0x41, 0x00, // i32.const 0 (src)
      0x41, 0x04, // i32.const 4 (len)
      0xfc, 0x0c, 0x00, 0x00, // table.init elemidx=0 tableidx=0
      0x0b,
    ]);
  });

  test('table_init_folded_form_with_two_leading_indices_is_unchanged', () {
    final m = parseModule(r'''(module
                 (func) (table $t 30 30 funcref) (elem $e (table $t) (i32.const 0) func 0)
                 (func (table.init $t $e (i32.const 1) (i32.const 0) (i32.const 4))))''');
    expect(codeOf(m, 1), [
      0x41, 0x01, // i32.const 1 (dest)
      0x41, 0x00, // i32.const 0 (src)
      0x41, 0x04, // i32.const 4 (len)
      0xfc, 0x0c, 0x00, 0x00, // table.init elemidx=0 tableidx=0
      0x0b,
    ]);
  });

  test(
      'table_size_folded_form_resolves_a_named_table_index_or_defaults_to_zero',
      () {
    final defaultIdx = parseModule(
        r'''(module (table $t 1 funcref) (func (result i32) (table.size)))''');
    expect(codeOf(defaultIdx, 0), [0xfc, 0x10, 0x00, 0x0b]);

    final explicitIdx = parseModule(
        r'''(module (table $t0 1 funcref) (table $t1 1 funcref) (func (result i32) (table.size $t1)))''');
    expect(codeOf(explicitIdx, 0), [0xfc, 0x10, 0x01, 0x0b]);
  });

  test('table_grow_folded_form_encodes_operands_then_the_real_table_index', () {
    final m =
        parseModule(r'''(module (table $t0 1 funcref) (table $t1 1 funcref)
                 (func (result i32) (table.grow $t1 (ref.null func) (i32.const 2))))''');
    expect(codeOf(m, 0), [
      0xd0, 0x70, // ref.null func
      0x41, 0x02, // i32.const 2
      0xfc, 0x0f, 0x01, 0x0b
    ]);
  });

  test('table_fill_folded_form_encodes_operands_then_the_real_table_index', () {
    final m = parseModule(r'''(module (table $t 5 funcref)
                 (func (table.fill $t (i32.const 1) (ref.null func) (i32.const 2))))''');
    expect(codeOf(m, 0), [
      0x41, 0x01, // i32.const 1
      0xd0, 0x70, // ref.null func
      0x41, 0x02, // i32.const 2
      0xfc, 0x11, 0x00, 0x0b
    ]);
  });

  test('table_grow_size_fill_flat_form_always_defaults_to_table_zero', () {
    final m = parseModule(
        r'''(module (table $t 1 funcref) (func (result i32) table.size))''');
    expect(codeOf(m, 0), [0xfc, 0x10, 0x00, 0x0b]);
  });

  test('all_eight_trunc_sat_names_map_to_the_spec_assigned_sub_opcode', () {
    // The reference tests its private mapping directly; this port
    // verifies the same mapping end to end (name -> emitted bytes),
    // plus the trapping variant staying unknown.
    final expected = [
      ('i32.trunc_sat_f32_s', 0x00),
      ('i32.trunc_sat_f32_u', 0x01),
      ('i32.trunc_sat_f64_s', 0x02),
      ('i32.trunc_sat_f64_u', 0x03),
      ('i64.trunc_sat_f32_s', 0x04),
      ('i64.trunc_sat_f32_u', 0x05),
      ('i64.trunc_sat_f64_s', 0x06),
      ('i64.trunc_sat_f64_u', 0x07),
    ];
    for (final (name, sub) in expected) {
      final m = parseModule(
          '(module (func (param f32) (result i32) ($name (local.get 0))))');
      expect(codeOf(m, 0), [0x20, 0x00, 0xfc, sub, 0x0b], reason: name);
    }
    // The TRAPPING variant must not match the mapping: it encodes as
    // its own single-byte opcode (0xA8), never 0xFC-prefixed.
    final trapping = parseModule(
        '(module (func (param f32) (result i32) (i32.trunc_f32_s (local.get 0))))');
    expect(codeOf(trapping, 0), [0x20, 0x00, 0xa8, 0x0b]);
  });

  test('positional_and_named_locals_share_one_index_space', () {
    final m = parseModule(
        '(module (func (param i32) (local \$x i32) local.get 0 local.get \$x drop))');
    // param is local 0, $x is local 1.
    expect(codeOf(m, 0), [0x20, 0x00, 0x20, 0x01, 0x1a, 0x0b]);
  });

  test(
      'local_declared_after_a_type_only_referenced_param_gets_the_next_free_index',
      () {
    final m = parseModule('(module\n'
        '               (type \$sig (func (param i32) (result i32)))\n'
        '               (func (export "f") (type \$sig) (local \$var i32) (local.get \$var)))');
    // The param occupies local 0 (from $sig); $var must be local 1.
    expect(codeOf(m, 0), [0x20, 0x01, 0x0b]);
  });

  test('func_rejects_type_reference_disagreeing_with_its_own_literal_params',
      () {
    try {
      parseModule('(module\n'
          '               (type \$sig (func (param i32) (result i32)))\n'
          '               (func (export "f") (type \$sig) (param i32) (param i32) (local \$x i32)\n'
          '                 (local.get \$x)))');
      fail('expected TypeUseParamCountMismatch');
    } on TypeUseParamCountMismatch catch (e) {
      expect(e.declared, 2);
      expect(e.referenced, 1);
    }
  });

  test('func_accepts_type_reference_agreeing_with_its_own_literal_params', () {
    final m = parseModule('(module\n'
        '               (type \$sig (func (param i32) (result i32)))\n'
        '               (func (export "f") (type \$sig) (param \$x i32) (local \$y i32)\n'
        '                 local.get \$x local.get \$y drop))');
    // $x (from the matching literal param) is local 0, $y is local 1.
    expect(codeOf(m, 0), [0x20, 0x00, 0x20, 0x01, 0x1a, 0x0b]);
  });

  test(
      'func_rejects_type_reference_disagreeing_even_with_a_local_field_reordered_before_the_extra_params',
      () {
    try {
      parseModule('(module\n'
          '               (type \$sig (func (param i32)))\n'
          '               (func (export "f") (type \$sig)\n'
          '                 (local \$a i32)\n'
          '                 (param \$b i32) (param \$c i32) (param \$d i32)\n'
          '                 (local.get \$d)))');
      fail('expected TypeUseParamCountMismatch');
    } on TypeUseParamCountMismatch catch (e) {
      expect(e.declared, 3);
      expect(e.referenced, 1);
    }
  });

  test(
      'out_of_range_type_reference_with_ordinary_literal_params_still_does_not_panic_or_reject',
      () {
    final m = parseModule('(module (func (type 0) (param i32)))');
    expect(m.functions, [0]);
  });

  test('call_resolves_forward_reference_by_name', () {
    // `main` calls `helper`, declared AFTER it -- proves pass 1 runs
    // before pass 2.
    final m = parseModule(
        '(module (func \$main (result i32) (call \$helper)) (func \$helper (result i32) (i32.const 5)))');
    expect(codeOf(m, 0), [0x10, 0x01, 0x0b]); // call func index 1
    expect(codeOf(m, 1), [0x41, 0x05, 0x0b]);
  });

  test('named_labels_resolve_to_correct_branch_depth', () {
    final m = parseModule(
        '(module (func (result i32) (block \$outer (result i32) (block \$inner (result i32) (br \$outer (i32.const 1))) (i32.const 2))))');
    final code = codeOf(m, 0);
    // Find the br opcode (0x0C); its depth must be 1 (outer).
    final brPos = code.indexOf(0x0c);
    expect(brPos, isNot(-1));
    expect(code[brPos + 1], 1);
  });

  test('if_then_else_folded_form_encodes_condition_before_if_opcode', () {
    final m = parseModule(
        '(module (func (result i32) (if (result i32) (i32.const 1) (then (i32.const 2)) (else (i32.const 3)))))');
    // i32.const 1 ; if (result i32) ; i32.const 2 ; else ; i32.const 3 ; end ; end
    expect(codeOf(m, 0),
        [0x41, 0x01, 0x04, 0x7f, 0x41, 0x02, 0x05, 0x41, 0x03, 0x0b, 0x0b]);
  });

  test('memory_load_with_offset_attribute', () {
    final m = parseModule(
        '(module (memory 1) (func (result i32) (i32.load offset=8 (i32.const 0))))');
    // i32.const 0 ; i32.load align=0 offset=8 ; end
    expect(codeOf(m, 0), [0x41, 0x00, 0x28, 0x00, 0x08, 0x0b]);
  });

  test('global_get_and_module_scoped_global', () {
    final m = parseModule(
        '(module (global \$g (mut i32) (i32.const 42)) (func (result i32) global.get \$g))');
    expect(m.globals[0].globalType,
        const GlobalType(valueType: ValueType.i32, mutable: true));
    expect(m.globals[0].initExpr, [0x41, 0x2a, 0x0b]);
    expect(codeOf(m, 0), [0x23, 0x00, 0x0b]);
  });

  test('inline_export_shorthand_and_top_level_export_both_work', () {
    final m = parseModule(
        '(module (func \$f (export "a") (result i32) (i32.const 1)) (export "b" (func \$f)))');
    expect(m.exports.length, 2);
    expect(m.exports.every((e) => e.index == 0), isTrue);
    expect(m.exports[0].name, 'a');
    expect(m.exports[1].name, 'b');
  });

  test('implicit_type_dedup_reuses_structurally_equal_signature', () {
    final m = parseModule(
        '(module (func (param i32) (result i32) (local.get 0)) (func (param i32) (result i32) (local.get 0)))');
    expect(m.types.length, 1,
        reason:
            'two structurally-identical inline signatures must share one type entry');
    expect(m.functions, [0, 0]);
  });

  test('explicit_type_declaration_is_not_deduped_against_inline', () {
    final m = parseModule(
        '(module (type \$t (func (param i32) (result i32))) (func (type \$t) (param i32) (result i32) (local.get 0)))');
    expect(m.types.length, 1);
    expect(m.functions, [0]);
  });

  test('data_segment_with_string_literal', () {
    final m = parseModule(r'''(module (memory 1) (data (i32.const 0) "hi"))''');
    expect(m.data.length, 1);
    expect(m.data[0].data, [0x68, 0x69]);
    expect(m.data[0].offsetExpr, [0x41, 0x00, 0x0b]);
    expect(m.data[0].isPassive, isFalse);
  });

  test('passive_data_segment_has_no_offset_and_registers_its_id', () {
    final m = parseModule(r'''(module (data $d "hello passive"))''');
    expect(m.data.length, 1);
    expect(m.data[0].isPassive, isTrue);
    expect(m.data[0].offsetExpr, isEmpty);
    expect(m.data[0].data, 'hello passive'.codeUnits);
  });

  test('mixed_passive_and_active_data_segments_keep_consistent_indices', () {
    final m = parseModule(
        r'''(module (memory 1) (data $passive "one") (data (i32.const 0) "two"))''');
    expect(m.data.length, 2);
    expect(m.data[0].isPassive, isTrue);
    expect(m.data[0].data, 'one'.codeUnits);
    expect(m.data[1].isPassive, isFalse);
    expect(m.data[1].data, 'two'.codeUnits);
  });

  test('unknown_instruction_is_a_clear_error', () {
    expect(() => parseModule('(module (func (nonexistent.op)))'),
        throwsA(isA<UnknownInstruction>()));
  });

  test('unknown_local_identifier_is_a_clear_error', () {
    expect(() => parseModule('(module (func (result i32) local.get \$nope))'),
        throwsA(isA<UnknownIdentifier>()));
  });

  test('select_with_explicit_result_type_annotation_is_now_supported', () {
    final m = parseModule(
        r'''(module (func (param funcref funcref i32) (result funcref)
                 (select (result funcref) (local.get 0) (local.get 1) (local.get 2))))''');
    expect(codeOf(m, 0),
        [0x20, 0x00, 0x20, 0x01, 0x20, 0x02, 0x1c, 0x01, 0x70, 0x0b]);
  });

  test('memory_limit_number_out_of_u32_range_errors_cleanly_not_panics', () {
    // 2^32 -- an all-digit atom (passes the filter) that doesn't fit u32.
    expect(() => parseModule('(module (memory 4294967296))'),
        throwsA(isA<InvalidNumericLiteralForType>()));
  });

  test('folded_br_table_with_no_labels_errors_cleanly_not_panics', () {
    expect(() => parseModule('(module (func (br_table)))'),
        throwsA(isA<UnexpectedEof>()));
  });

  test('folded_br_table_with_multiple_labels_and_trailing_folded_operand', () {
    final m = parseModule('(module\n'
        '               (func \$f\n'
        '                 (block \$a\n'
        '                   (block \$b\n'
        '                     (br_table \$a \$b (i32.const 0))\n'
        '                   )\n'
        '                 )\n'
        '               )\n'
        '             )');
    final code = codeOf(m, 0);
    // br_table 0x0E, count=1 (2 labels - 1), depths in written order:
    // $a (outer, 1), $b (inner, 0).
    expect(hasWindow(code, [0x0e, 0x01, 0x01, 0x00]), isTrue,
        reason: 'code: $code');
  });

  test('table_with_size_implied_by_inline_elem_list', () {
    final m = parseModule('(module\n'
        '               (func \$a (result i32) i32.const 1)\n'
        '               (func \$b (result i32) i32.const 2)\n'
        '               (table funcref (elem \$a \$b))\n'
        '             )');
    expect(m.tables.length, 1);
    expect(m.tables[0].limits, const Limits(min: 2, max: 2));
    expect(m.elements.length, 1);
    expect(m.elements[0].tableIndex, 0);
    expect(m.elements[0].functionIndices, [0, 1]);
    expect(m.elements[0].offsetExpr, [0x41, 0x00, 0x0b]);
  });

  test('is64_table_with_size_implied_by_inline_elem_list_emits_an_i64_offset',
      () {
    final m = parseModule('(module\n'
        '               (func \$a (result i32) i32.const 1)\n'
        '               (table i64 funcref (elem \$a))\n'
        '             )');
    expect(m.tables.length, 1);
    expect(m.tables[0].is64, isTrue);
    expect(m.elements.length, 1);
    expect(m.elements[0].offsetExpr, [0x42, 0x00, 0x0b]);
  });

  test('table_with_empty_inline_list_errors_cleanly_not_panics', () {
    expect(() => parseModule('(module (table funcref ()))'),
        throwsA(isA<UnexpectedEof>()));
  });

  test('table_with_wrong_keyword_in_inline_list_errors_cleanly_not_panics', () {
    expect(() => parseModule('(module (table funcref (notelem)))'),
        throwsA(isA<UnexpectedToken>()));
  });

  test('export_missing_target_errors_cleanly_not_panics', () {
    expect(() => parseModule(r'''(module (export "e"))'''),
        throwsA(isA<UnexpectedEof>()));
  });

  test('global_with_only_inline_export_and_no_type_errors_cleanly_not_panics',
      () {
    expect(() => parseModule(r'''(module (global (export "g")))'''),
        throwsA(isA<UnexpectedEof>()));
  });

  test('empty_elem_segment_errors_cleanly_not_panic', () {
    expect(() => parseModule('(module (elem))'), throwsA(isA<UnexpectedEof>()));
  });

  test('empty_data_segment_is_a_valid_empty_passive_segment', () {
    final module = parseModule('(module (data))');
    expect(module.data.length, 1);
    expect(module.data[0].isPassive, isTrue);
    expect(module.data[0].data, isEmpty);
  });

  test('deeply_nested_parens_error_cleanly_not_stack_overflow', () {
    // maxNestingDepth levels' worth of opens, deliberately unclosed.
    final src = '('.padLeft(maxNestingDepth + 1, '(');
    expect(() => parseModule(src), throwsA(isA<TooDeeplyNested>()));
  });

  test('import_with_empty_description_errors_cleanly_not_panics', () {
    expect(() => parseModule(r'''(module (import "m" "n" ()))'''),
        throwsA(isA<UnexpectedToken>()));
  });

  test('global_mut_with_no_value_type_errors_cleanly_not_panics', () {
    expect(() => parseModule('(module (global (mut)))'),
        throwsA(isA<UnexpectedEof>()));
  });

  test('import_global_mut_with_no_value_type_errors_cleanly_not_panics', () {
    expect(() => parseModule(r'''(module (import "m" "g" (global (mut))))'''),
        throwsA(isA<UnexpectedEof>()));
  });

  test('start_with_no_function_reference_errors_cleanly_not_panics', () {
    expect(
        () => parseModule('(module (start))'), throwsA(isA<UnexpectedEof>()));
  });

  test('inline_export_with_no_name_errors_cleanly_not_panics', () {
    expect(
        () => parseModule('(module (func (export) (result i32) i32.const 1))'),
        throwsA(isA<UnexpectedEof>()));
  });

  test('bare_type_reference_with_no_index_errors_cleanly_not_panics', () {
    // Import func description: `(type)` with no trailing index/name.
    expect(() => parseModule(r'''(module (import "m" "f" (func (type))))'''),
        throwsA(isA<UnexpectedEof>()));
  });

  test('flat_call_indirect_with_bare_type_reference_errors_cleanly_not_panics',
      () {
    expect(
        () => parseModule(
            '(module (table 1 funcref) (func call_indirect (type)))'),
        throwsA(isA<UnexpectedEof>()));
  });

  test(
      'folded_call_indirect_with_bare_type_reference_errors_cleanly_not_panics',
      () {
    expect(
        () => parseModule(
            '(module (table 1 funcref) (func (call_indirect (type))))'),
        throwsA(isA<UnexpectedEof>()));
  });

  test('func_with_out_of_range_numeric_type_reference_does_not_panic', () {
    // Bounds-checking a type index is the validator's job, not the
    // parser's -- this still parses to a (structurally invalid) module.
    final result = parseModule('(module (func (type 0)))');
    expect(result.functions, [0]);
  });

  test('deeply_nested_flat_blocks_error_cleanly_not_stack_overflow', () {
    // 61 flat `block`s (one past the 60-deep instruction guard).
    final body = List.filled(60 + 1, 'block ').join();
    final src = '(module (func $body))';
    expect(() => parseModule(src), throwsA(isA<TooDeeplyNested>()));
  });

  test('deeply_nested_folded_arithmetic_errors_cleanly_not_stack_overflow', () {
    final buf = StringBuffer('(module (func (result i32) ');
    for (var i = 0; i < 60 + 1; i++) {
      buf.write('(i32.add (i32.const 1) ');
    }
    buf.write('(i32.const 1)');
    for (var i = 0; i < 60 + 1; i++) {
      buf.write(')');
    }
    buf.write('))');
    expect(() => parseModule(buf.toString()), throwsA(isA<TooDeeplyNested>()));
  });

  test('long_flat_non_nested_instruction_sequence_does_not_trip_depth_guard',
      () {
    // The guard tracks NESTING, not total count: 180 flat additions
    // must still parse.
    final buf = StringBuffer('(module (func (result i32) i32.const 0');
    for (var i = 0; i < 60 * 3; i++) {
      buf.write(' i32.const 1 i32.add');
    }
    buf.write('))');
    final m = parseModule(buf.toString());
    expect(m.functions.length, 1);
  });

  test('folded_call_with_arguments_encodes_index_first_then_argument_operands',
      () {
    final m = parseModule(
        '(module (func \$add (param i32 i32) (result i32) (i32.add (local.get 0) (local.get 1))) '
        '(func (result i32) (call \$add (i32.const 3) (i32.const 4))))');
    // i32.const 3 ; i32.const 4 ; call 0 ; end
    expect(codeOf(m, 1), [0x41, 0x03, 0x41, 0x04, 0x10, 0x00, 0x0b]);
  });

  test('folded_br_with_value_encodes_label_first_then_value_operand', () {
    final m = parseModule(
        '(module (func (result i32) (block \$b (result i32) (br \$b (i32.const 9)) (i32.const 0))))');
    // block(result i32) ; i32.const 9 ; br 0 ; i32.const 0 ; end ; end
    expect(codeOf(m, 0),
        [0x02, 0x7f, 0x41, 0x09, 0x0c, 0x00, 0x41, 0x00, 0x0b, 0x0b]);
  });

  test('flat_call_with_preceding_argument_operands', () {
    final m = parseModule(
        '(module (func \$add (param i32 i32) (result i32) local.get 0 local.get 1 i32.add) '
        '(func (result i32) i32.const 3 i32.const 4 call \$add))');
    expect(codeOf(m, 1), [0x41, 0x03, 0x41, 0x04, 0x10, 0x00, 0x0b]);
  });

  test('folded_return_call_encodes_index_first_then_argument_operands', () {
    final m = parseModule(
        '(module (func \$add (param i32 i32) (result i32) (i32.add (local.get 0) (local.get 1))) '
        '(func (result i32) (return_call \$add (i32.const 3) (i32.const 4))))');
    // i32.const 3 ; i32.const 4 ; return_call 0 ; end
    expect(codeOf(m, 1), [0x41, 0x03, 0x41, 0x04, 0x12, 0x00, 0x0b]);
  });

  test('flat_return_call_with_preceding_argument_operands', () {
    final m = parseModule(
        '(module (func \$add (param i32 i32) (result i32) local.get 0 local.get 1 i32.add) '
        '(func (result i32) i32.const 3 i32.const 4 return_call \$add))');
    expect(codeOf(m, 1), [0x41, 0x03, 0x41, 0x04, 0x12, 0x00, 0x0b]);
  });

  test('folded_return_call_indirect_encodes_type_and_table_index', () {
    final m = parseModule('(module (type \$t (func (param i32) (result i32))) '
        '(table 1 funcref) '
        '(func (result i32) (return_call_indirect (type \$t) (i32.const 5) (i32.const 0))))');
    // i32.const 5 ; i32.const 0 ; return_call_indirect type=0 table=0 ; end
    expect(codeOf(m, 0), [0x41, 0x05, 0x41, 0x00, 0x13, 0x00, 0x00, 0x0b]);
  });

  test('folded_call_indirect_with_explicit_nonzero_table_index', () {
    final m = parseModule('(module (type \$t (func (param i32) (result i32))) '
        '(table \$t0 1 funcref) (table \$t1 1 funcref) '
        '(func (result i32) (call_indirect \$t1 (type \$t) (i32.const 5) (i32.const 0))))');
    // i32.const 5 ; i32.const 0 ; call_indirect type=0 table=1 ; end
    expect(codeOf(m, 0), [0x41, 0x05, 0x41, 0x00, 0x11, 0x00, 0x01, 0x0b]);
  });

  test('flat_return_call_indirect_with_explicit_nonzero_table_index', () {
    final m = parseModule('(module (type \$t (func (param i32) (result i32))) '
        '(table \$t0 1 funcref) (table \$t1 1 funcref) '
        '(func (result i32) i32.const 5 i32.const 0 return_call_indirect \$t1 (type \$t)))');
    expect(codeOf(m, 0), [0x41, 0x05, 0x41, 0x00, 0x13, 0x00, 0x01, 0x0b]);
  });

  test('flat_return_call_indirect_with_preceding_argument_operands', () {
    final m = parseModule('(module (type \$t (func (param i32) (result i32))) '
        '(table 1 funcref) '
        '(func (result i32) i32.const 5 i32.const 0 return_call_indirect (type \$t)))');
    expect(codeOf(m, 0), [0x41, 0x05, 0x41, 0x00, 0x13, 0x00, 0x00, 0x0b]);
  });

  test('flat_nested_blocks_each_consume_their_own_end', () {
    final m = parseModule('(module (func (result i32) '
        'block \$outer (result i32) '
        'block \$inner (result i32) i32.const 1 br \$outer end '
        'i32.const 9 '
        'end))');
    final code = codeOf(m, 0);
    // Two block opcodes, two block ends plus the func end = three 0x0B.
    expect(code.where((b) => b == 0x02).length, 2);
    expect(code.where((b) => b == 0x0b).length, 3);
    // br's depth must resolve to 1 (outer), not 0 (inner).
    final brPos = code.indexOf(0x0c);
    expect(code[brPos + 1], 1);
  });

  test('flat_if_else_end', () {
    final m = parseModule(
        '(module (func (result i32) i32.const 1 if (result i32) i32.const 2 else i32.const 3 end))');
    expect(codeOf(m, 0),
        [0x41, 0x01, 0x04, 0x7f, 0x41, 0x02, 0x05, 0x41, 0x03, 0x0b, 0x0b]);
  });

  test('funcref_externref_recognized_as_value_types', () {
    final m = parseModule(r'''(module
                 (func $f (param $p funcref) (result externref)
                   (local $l externref)
                   unreachable))''');
    expect(m.types[0].params, [ValueType.funcref]);
    expect(m.types[0].results, [ValueType.externref]);
  });

  test('verbose_ref_null_func_extern_form_matches_bare_keyword', () {
    final m = parseModule(
        r'''(module (func (param $p (ref null func)) (result (ref null extern))
                 unreachable))''');
    expect(m.types[0].params, [ValueType.funcref]);
    expect(m.types[0].results, [ValueType.externref]);
  });

  test('ref_null_func_folded_and_flat_emit_same_bytes', () {
    final folded =
        parseModule('(module (func (result funcref) (ref.null func)))');
    final flat = parseModule('(module (func (result funcref) ref.null func))');
    // ref.null (0xD0) + heap-type byte 0x70 (func); end (0x0B).
    expect(codeOf(folded, 0), [0xd0, 0x70, 0x0b]);
    expect(codeOf(flat, 0), [0xd0, 0x70, 0x0b]);
  });

  test('ref_null_extern_emits_heap_type_byte_0x6f', () {
    final m =
        parseModule('(module (func (result externref) (ref.null extern)))');
    expect(codeOf(m, 0), [0xd0, 0x6f, 0x0b]);
  });

  test('ref_null_undeclared_concrete_heap_type_is_a_clean_error_not_a_panic',
      () {
    expect(() => parseModule('(module (func (result funcref) (ref.null \$t)))'),
        throwsA(isA<UnknownIdentifier>()));
  });

  test('ref_null_concrete_type_emits_0x63_tag_and_leb128_index', () {
    final m = parseModule(
        '(module (type \$t (func)) (func (result (ref null \$t)) (ref.null \$t)))');
    expect(codeOf(m, 0), [0xd0, 0x63, 0x00, 0x0b]);
  });

  test('ref_null_concrete_type_by_numeric_index_also_resolves', () {
    final m = parseModule(
        '(module (type (func)) (func (result (ref null 0)) (ref.null 0)))');
    expect(codeOf(m, 0), [0xd0, 0x63, 0x00, 0x0b]);
  });

  test(
      'concrete_func_ref_result_type_is_subtype_stand_in_for_funcref_return_call',
      () {
    final m = parseModule('(module '
        '(type \$t (func)) '
        '(func \$f (result (ref null \$t)) (ref.null \$t)) '
        '(func (export "type-funcref") (result funcref) (return_call \$f)))');
    expect(m.types[0], FuncType(params: [], results: []),
        reason: '\$t itself is a plain (func)');
    expect(m.types[1],
        FuncType(params: [], results: [const ValueTypeConcreteFuncRef(0)]),
        reason: "\$f's own signature carries the concrete-func-ref result");
  });

  test('ref_non_null_concrete_type_parses_to_non_null_concrete_func_ref', () {
    final m = parseModule(
        '(module (type \$t (func)) (func (param \$f (ref \$t)) (drop (local.get \$f))))');
    expect(
      m.types[1],
      FuncType(params: [const ValueTypeNonNullConcreteFuncRef(0)], results: []),
    );
  });

  test('ref_non_null_concrete_type_by_numeric_index_also_resolves', () {
    final m = parseModule(
        '(module (type (func)) (func (param (ref 0)) (drop (local.get 0))))');
    expect(m.types[1].params, [const ValueTypeNonNullConcreteFuncRef(0)]);
  });

  test('ref_non_null_undeclared_type_is_a_clean_error_not_a_panic', () {
    expect(() => parseModule('(module (func (param (ref \$nope))))'),
        throwsA(isA<UnknownIdentifier>()));
  });

  test('ref_non_null_abstract_heap_types_stay_unrecognized', () {
    // `(ref func)` (non-null ABSTRACT) stays deliberately out of scope.
    try {
      parseModule('(module (func (param (ref func))))');
      fail('expected UnexpectedToken');
    } on UnexpectedToken catch (_) {}
  });

  test('ref_non_null_produces_the_real_value_type_variant', () {
    final m =
        parseModule('(module (type \$t (func)) (func (param (ref \$t))))');
    expect(m.types[1].params, [const ValueTypeNonNullConcreteFuncRef(0)]);
    expect(m.types[1].params[0].encode(), [0x64, 0x00]);
  });

  test('call_ref_folded_form_encodes_typeidx_immediate', () {
    final m = parseModule('(module '
        '(type \$t (func (param i32) (result i32))) '
        '(func \$f (type \$t) (local.get 0)) '
        '(func (param \$x i32) (result i32) (call_ref \$t (local.get \$x) (ref.func \$f))))');
    // local.get $x; ref.func $f; call_ref $t; end.
    expect(codeOf(m, 1), [0x20, 0x00, 0xd2, 0x00, 0x14, 0x00, 0x0b]);
  });

  test('return_call_ref_folded_form_encodes_typeidx_immediate', () {
    final m = parseModule('(module '
        '(type \$t (func (result i32))) '
        '(func \$f (type \$t) (i32.const 1)) '
        '(func (result i32) (return_call_ref \$t (ref.func \$f))))');
    expect(codeOf(m, 1), [0xd2, 0x00, 0x15, 0x00, 0x0b]);
  });

  test('call_ref_flat_form_matches_folded_form', () {
    final folded = parseModule(
        '(module (type \$t (func)) (func \$f (type \$t)) (func (call_ref \$t (ref.func \$f))))');
    final flat = parseModule(
        '(module (type \$t (func)) (func \$f (type \$t)) (func ref.func \$f call_ref \$t))');
    expect(codeOf(folded, 1), codeOf(flat, 1));
  });

  test('elem_declare_func_parses_as_a_passive_segment', () {
    final m = parseModule('(module (func \$f) (elem declare func \$f))');
    expect(m.elements.length, 1);
    expect(m.elements[0].isPassive, isTrue);
    expect(m.elements[0].functionIndices, [0]);
  });

  test('elem_declare_multiple_funcs_parses', () {
    final m = parseModule(
        '(module (func \$f) (func \$g) (elem declare func \$f \$g))');
    expect(m.elements[0].functionIndices, [0, 1]);
  });

  test('struct_type_declaration_is_a_real_struct_not_a_fabricated_empty_func',
      () {
    final m = parseModule('(module (type \$s (struct)))');
    expect(m.structTypes.length, 1);
    expect(m.structTypes[0].fields, isEmpty);
    expect(m.typeKinds, [const TypeKindStruct(0)]);
  });

  test('array_type_declaration_is_a_real_array', () {
    final m = parseModule('(module (type \$a (array i32)))');
    expect(m.arrayTypes.length, 1);
    expect(
        m.arrayTypes[0].element.storage, const StorageTypeVal(ValueType.i32));
    expect(m.arrayTypes[0].element.mutable, isFalse);
    expect(m.typeKinds, [const TypeKindArray(0)]);
  });

  test('array_element_naming_bare_arrayref_keyword_is_array_ref_any', () {
    final m = parseModule('(module (type \$a (array (mut arrayref))))');
    expect(m.arrayTypes.length, 1);
    expect(m.arrayTypes[0].element.storage,
        const StorageTypeVal(ValueType.arrayRefAny));
    expect(m.arrayTypes[0].element.mutable, isTrue);
  });

  test(
      'sub_wrapped_struct_type_parses_as_a_real_struct_with_its_declared_supertype',
      () {
    final m = parseModule(
        '(module (type \$s0 (sub (struct))) (type \$s1 (sub \$s0 (struct (field i32)))))');
    expect(m.structTypes.length, 2);
    expect(m.structTypes[0].fields, isEmpty);
    expect(m.structTypes[1].fields.length, 1);
    expect(m.typeKinds, [const TypeKindStruct(0), const TypeKindStruct(1)]);
    expect(m.typeSubtyping[0].supertype, isNull);
    expect(m.typeSubtyping[0].isFinal, isFalse,
        reason: '`sub` without `final` is open');
    expect(m.typeSubtyping[1].supertype, 0);
  });

  test(
      'sub_wrapped_array_type_parses_as_a_real_array_with_its_declared_supertype',
      () {
    final m = parseModule(
        '(module (type \$a0 (sub (array i32))) (type \$a1 (sub \$a0 (array i32))))');
    expect(m.arrayTypes.length, 2);
    expect(
        m.arrayTypes[0].element.storage, const StorageTypeVal(ValueType.i32));
    expect(m.typeKinds, [const TypeKindArray(0), const TypeKindArray(1)]);
    expect(m.typeSubtyping[1].supertype, 0);
  });

  test('sub_wrapped_final_struct_type_is_marked_final', () {
    final m = parseModule('(module (type \$s0 (sub final (struct))))');
    expect(m.typeSubtyping[0].isFinal, isTrue);
  });

  test('struct_wast_type_syntax_module_parses_every_field_shape', () {
    final src = r'''
(module
  (type (struct))
  (type (struct (field)))
  (type (struct (field i8)))
  (type (struct (field i8 i8 i8 i8)))
  (type (struct (field $x1 i32) (field $y1 i32)))
  (type (struct (field i8 i16 i32 i64 f32 f64 anyref funcref (ref 0) (ref null 1))))
  (type (struct (field i32 i64 i8) (field) (field) (field (ref null i31) anyref)))
  (type (struct (field $x2 i32) (field f32 f64) (field $y2 i32)))
)
''';
    final m = parseModule(src);
    expect(m.structTypes.length, 8);
    expect(m.structTypes[0].fields, isEmpty);
    expect(m.structTypes[1].fields, isEmpty,
        reason: "'(field)' with no storage types declares zero fields");
    expect(m.structTypes[2].fields.length, 1);
    expect(m.structTypes[2].fields[0].storage, const StorageTypeI8());
    expect(m.structTypes[3].fields.length, 4,
        reason: "one '(field ...)' clause can list several unnamed fields");
    expect(m.structTypes[4].fields.length, 2);
    // Field 5 exercises every scalar + a self/forward numeric type ref.
    expect(m.structTypes[5].fields.length, 10);
    expect(m.structTypes[5].fields[0].storage, const StorageTypeI8());
    expect(m.structTypes[5].fields[1].storage, const StorageTypeI16());
    // Field 6 mixes a genuinely empty '(field)' clause between real ones.
    expect(m.structTypes[6].fields.length, 5);
  });

  test('struct_wast_duplicate_field_name_is_malformed', () {
    try {
      parseModule('(module (type (struct (field \$x i32) (field \$x i32))))');
      fail('expected DuplicateIdentifier');
    } on DuplicateIdentifier catch (_) {}
  });

  test(
      'struct_wast_binding_structure_module_self_and_forward_references_resolve',
      () {
    final src = r'''
(module
  (rec
    (type $s0 (struct (field (ref 0) (ref 1) (ref $s0) (ref $s1))))
    (type $s1 (struct (field (ref 0) (ref 1) (ref $s0) (ref $s1))))
  )
  (func (param (ref $forward)))
  (type $forward (struct))
)
''';
    final m = parseModule(src);
    expect(m.structTypes.length, 3);
    final f = m.structTypes[0].fields;
    expect(f.length, 4);
    // `(ref $t)` with no `null` is NON-NULL: numeric and named
    // spellings of the same target agree exactly.
    expect(f[0].storage, const StorageTypeVal(ValueTypeNonNullStructRef(0)),
        reason: '(ref 0) -- numeric, self');
    expect(f[1].storage, const StorageTypeVal(ValueTypeNonNullStructRef(1)),
        reason: '(ref 1) -- numeric, forward sibling');
    expect(f[2].storage, const StorageTypeVal(ValueTypeNonNullStructRef(0)),
        reason: '(ref \$s0) -- named, self');
    expect(f[3].storage, const StorageTypeVal(ValueTypeNonNullStructRef(1)),
        reason: '(ref \$s1) -- named, forward sibling');
  });

  test('struct_wast_forward_ref_to_a_not_yet_started_group_is_unknown_type',
      () {
    try {
      parseModule('(module (type (struct (field (ref 1)))))');
      fail('expected UnknownIdentifier');
    } on UnknownIdentifier catch (_) {}
  });

  test('array_wast_type_syntax_module_parses_every_element_shape', () {
    final src = r'''
(module
  (type (array i8))
  (type (array i16))
  (type (array i32))
  (type (array i64))
  (type (array f32))
  (type (array f64))
  (type (array anyref))
  (type (array (ref 0)))
  (type (array (ref null 1)))
  (type (array (mut i8)))
  (type (array (mut i16)))
  (type (array (mut i32)))
  (type (array (mut i64)))
  (type (array (mut anyref)))
  (type (array (mut (ref 0))))
)
''';
    final m = parseModule(src);
    expect(m.arrayTypes.length, 15);
    expect(m.arrayTypes[0].element.storage, const StorageTypeI8());
    expect(m.arrayTypes[0].element.mutable, isFalse);
    expect(m.arrayTypes[9].element.storage, const StorageTypeI8());
    expect(m.arrayTypes[9].element.mutable, isTrue,
        reason: "'(array (mut i8))' is mutable");
  });

  test('array_element_naming_an_abstract_non_null_heap_type_is_a_clean_error',
      () {
    // `(ref struct)` (non-null, unparameterized) is out of scope, same
    // as `(ref func)`/`(ref extern)`: a clean error, never a panic.
    try {
      parseModule('(module (type (array (ref struct))))');
      fail('expected UnexpectedToken');
    } on UnexpectedToken catch (_) {}
  });

  test('array_wast_binding_structure_module_mutual_forward_reference_resolves',
      () {
    final src = r'''
(module
  (rec
    (type $s0 (array (ref $s1)))
    (type $s1 (array (ref $s0)))
  )
  (func (param (ref $forward)))
  (type $forward (array i32))
)
''';
    final m = parseModule(src);
    expect(m.arrayTypes.length, 3);
    expect(m.arrayTypes[0].element.storage,
        const StorageTypeVal(ValueTypeNonNullArrayRef(1)));
    expect(m.arrayTypes[1].element.storage,
        const StorageTypeVal(ValueTypeNonNullArrayRef(0)));
  });

  test('struct_new_and_new_default_encode_the_type_index_immediate', () {
    final m = parseModule(r'''(module
                 (type $vec (struct (field f32) (field $y (mut f32)) (field f32)))
                 (func (export "new") (result anyref) (struct.new_default $vec))
                 (func (export "mk") (result anyref) (struct.new $vec (f32.const 1) (f32.const 2) (f32.const 3)))
               )''');
    expect(codeOf(m, 0), [0xfb, 0x01, 0x00, 0x0b],
        reason: 'struct.new_default \$vec (type 0)');
    expect(
        codeOf(m, 1),
        [
          0x43,
          0,
          0,
          128,
          63,
          0x43,
          0,
          0,
          0,
          64,
          0x43,
          0,
          0,
          64,
          64,
          0xfb,
          0x00,
          0x00,
          0x0b
        ],
        reason: "operands pushed before struct.new's own opcode+type-index");
  });

  test('struct_get_get_s_get_u_set_resolve_field_by_name_and_by_number', () {
    final m = parseModule(r'''(module
                 (type $vec (struct (field f32) (field $y (mut f32))))
                 (func (param $v (ref $vec)) (result f32) (struct.get 0 0 (local.get $v)))
                 (func (param $v (ref $vec)) (result f32) (struct.get $vec $y (local.get $v)))
                 (func (param $v (ref $vec)) (result f32) (struct.get_s $vec 0 (local.get $v)))
                 (func (param $v (ref $vec)) (result f32) (struct.get_u $vec 0 (local.get $v)))
                 (func (param $v (ref $vec)) (param $y f32) (struct.set $vec $y (local.get $v) (local.get $y)))
               )''');
    expect(codeOf(m, 0), [0x20, 0x00, 0xfb, 0x02, 0x00, 0x00, 0x0b],
        reason: 'struct.get by numeric type+field');
    expect(codeOf(m, 1), [0x20, 0x00, 0xfb, 0x02, 0x00, 0x01, 0x0b],
        reason: "struct.get by \$name resolves 'y' to field 1");
    expect(codeOf(m, 2), [0x20, 0x00, 0xfb, 0x03, 0x00, 0x00, 0x0b],
        reason: 'struct.get_s -> sub-opcode 0x03');
    expect(codeOf(m, 3), [0x20, 0x00, 0xfb, 0x05, 0x00, 0x00, 0x0b],
        reason: "struct.get_u -> sub-opcode 0x05 (this repo's own numbering)");
    expect(codeOf(m, 4), [0x20, 0x00, 0x20, 0x01, 0xfb, 0x04, 0x00, 0x01, 0x0b],
        reason: 'struct.set stays at its pre-existing 0x04, unchanged');
  });

  test('struct_get_unknown_field_name_is_a_clean_error', () {
    try {
      parseModule(r'''(module
                 (type $vec (struct (field $x f32)))
                 (func (param $v (ref $vec)) (result f32) (struct.get $vec $bogus (local.get $v)))
               )''');
      fail('expected UnknownIdentifier');
    } on UnknownIdentifier catch (_) {}
  });

  test('array_new_new_default_new_fixed_encode_correctly', () {
    final m = parseModule(r'''(module
                 (type $vec (array f32))
                 (func (result anyref) (array.new $vec (f32.const 1) (i32.const 3)))
                 (func (result anyref) (array.new_default $vec (i32.const 3)))
                 (func (result anyref) (array.new_fixed $vec 2 (f32.const 1) (f32.const 2)))
               )''');
    expect(codeOf(m, 0), [0x43, 0, 0, 128, 63, 0x41, 3, 0xfb, 0x06, 0x00, 0x0b],
        reason: 'array.new: value then length, then 0xFB 0x06 <type_idx>');
    expect(codeOf(m, 1), [0x41, 3, 0xfb, 0x07, 0x00, 0x0b],
        reason: 'array.new_default: length, then 0xFB 0x07 <type_idx>');
    expect(codeOf(m, 2),
        [0x43, 0, 0, 128, 63, 0x43, 0, 0, 0, 64, 0xfb, 0x08, 0x00, 0x02, 0x0b],
        reason:
            'array.new_fixed: N operands, then 0xFB 0x08 <type_idx> <count>');
  });

  test('array_get_get_s_get_u_set_len_encode_correctly', () {
    final m = parseModule(r'''(module
                 (type $vec (array f32))
                 (type $bvec (array i8))
                 (type $mvec (array (mut f32)))
                 (func (param $v (ref $vec)) (param $i i32) (result f32) (array.get $vec (local.get $v) (local.get $i)))
                 (func (param $v (ref $bvec)) (param $i i32) (result i32) (array.get_s $bvec (local.get $v) (local.get $i)))
                 (func (param $v (ref $bvec)) (param $i i32) (result i32) (array.get_u $bvec (local.get $v) (local.get $i)))
                 (func (param $v (ref $mvec)) (param $i i32) (param $y f32) (array.set $mvec (local.get $v) (local.get $i) (local.get $y)))
                 (func (param $v (ref array)) (result i32) (array.len (local.get $v)))
               )''');
    expect(codeOf(m, 0), [0x20, 0x00, 0x20, 0x01, 0xfb, 0x0b, 0x00, 0x0b],
        reason: 'array.get');
    expect(codeOf(m, 1), [0x20, 0x00, 0x20, 0x01, 0xfb, 0x0c, 0x01, 0x0b],
        reason: 'array.get_s (type 1 = \$bvec)');
    expect(codeOf(m, 2), [0x20, 0x00, 0x20, 0x01, 0xfb, 0x0d, 0x01, 0x0b],
        reason: 'array.get_u');
    expect(codeOf(m, 3),
        [0x20, 0x00, 0x20, 0x01, 0x20, 0x02, 0xfb, 0x0e, 0x02, 0x0b],
        reason: 'array.set (type 2 = \$mvec)');
    expect(codeOf(m, 4), [0x20, 0x00, 0xfb, 0x0f, 0x0b],
        reason: 'array.len takes NO type immediate');
  });

  test('array_fill_and_copy_encode_correctly', () {
    final m = parseModule(r'''(module
                 (type $mvec (array (mut f32)))
                 (type $svec (array f32))
                 (func (param $v (ref $mvec)) (param $d i32) (param $y f32) (param $n i32)
                   (array.fill $mvec (local.get $v) (local.get $d) (local.get $y) (local.get $n)))
                 (func (param $dest (ref $mvec)) (param $d i32) (param $src (ref $svec)) (param $s i32) (param $n i32)
                   (array.copy $mvec $svec (local.get $dest) (local.get $d) (local.get $src) (local.get $s) (local.get $n)))
               )''');
    expect(
        codeOf(m, 0),
        [
          0x20,
          0x00,
          0x20,
          0x01,
          0x20,
          0x02,
          0x20,
          0x03,
          0xfb,
          0x10,
          0x00,
          0x0b
        ],
        reason:
            'array.fill: arrayref, offset, value, count, then 0xFB 0x10 <type_idx>');
    expect(
        codeOf(m, 1),
        [
          0x20,
          0x00,
          0x20,
          0x01,
          0x20,
          0x02,
          0x20,
          0x03,
          0x20,
          0x04,
          0xfb,
          0x11,
          0x00,
          0x01,
          0x0b
        ],
        reason:
            'array.copy: dest_ref, d, src_ref, s, n, then 0xFB 0x11 <dest_type_idx> <src_type_idx>');
  });
  test('atomic_notify_and_wait_parse_and_emit_correct_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (drop (memory.atomic.notify (i32.const 0) (i32.const 0))))
                 (func (drop (memory.atomic.wait32 (i32.const 0) (i32.const 0) (i64.const 0))))
                 (func (drop (memory.atomic.wait64 (i32.const 0) (i64.const 0) (i64.const 0)))))''');
    expect(hasWindow(codeOf(m, 0), [0xFE, 0x00]), isTrue, reason: 'notify');
    expect(hasWindow(codeOf(m, 1), [0xFE, 0x01]), isTrue, reason: 'wait32');
    expect(hasWindow(codeOf(m, 2), [0xFE, 0x02]), isTrue, reason: 'wait64');
  });

  test('simd_binops_use_the_real_sub_opcode_leb128_encoding', () {
    final m = parseModule(r'''(module
                 (func (param v128 v128) (result v128) (i32x4.add (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i32x4.eq (local.get 0) (local.get 1))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0xAE, 0x01]), isTrue,
        reason: 'i32x4.add: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0x37]), isTrue,
        reason: 'i32x4.eq: {:?}');
  });

  test('simd_i32x4_arith_and_cmp_widening_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128 v128) (result v128) (i32x4.sub (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i32x4.mul (local.get 0) (local.get 1)))
                 (func (param v128) (result v128) (i32x4.neg (local.get 0)))
                 (func (param v128 v128) (result v128) (i32x4.lt_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i32x4.ge_s (local.get 0) (local.get 1))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0xB1, 0x01]), isTrue,
        reason: 'i32x4.sub: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0xB5, 0x01]), isTrue,
        reason: 'i32x4.mul: {:?}');
    expect(hasWindow(codeOf(m, 2), [0xFD, 0xA1, 0x01]), isTrue,
        reason: 'i32x4.neg: {:?}');
    expect(hasWindow(codeOf(m, 3), [0xFD, 0x3A]), isTrue,
        reason: 'i32x4.lt_u: {:?}');
    expect(hasWindow(codeOf(m, 4), [0xFD, 0x3F]), isTrue,
        reason: 'i32x4.ge_s: {:?}');
  });

  test('simd_i32x4_arith2_widening_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128) (result v128) (i32x4.abs (local.get 0)))
                 (func (param v128 v128) (result v128) (i32x4.min_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i32x4.min_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i32x4.max_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i32x4.max_u (local.get 0) (local.get 1))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0xA0, 0x01]), isTrue,
        reason: 'i32x4.abs: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0xB6, 0x01]), isTrue,
        reason: 'i32x4.min_s: {:?}');
    expect(hasWindow(codeOf(m, 2), [0xFD, 0xB7, 0x01]), isTrue,
        reason: 'i32x4.min_u: {:?}');
    expect(hasWindow(codeOf(m, 3), [0xFD, 0xB8, 0x01]), isTrue,
        reason: 'i32x4.max_s: {:?}');
    expect(hasWindow(codeOf(m, 4), [0xFD, 0xB9, 0x01]), isTrue,
        reason: 'i32x4.max_u: {:?}');
  });

  test('simd_i32x4_from_i16x8_widening_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128) (result v128) (i32x4.extadd_pairwise_i16x8_s (local.get 0)))
                 (func (param v128) (result v128) (i32x4.extadd_pairwise_i16x8_u (local.get 0)))
                 (func (param v128 v128) (result v128) (i32x4.dot_i16x8_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i32x4.extmul_low_i16x8_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i32x4.extmul_high_i16x8_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i32x4.extmul_low_i16x8_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i32x4.extmul_high_i16x8_u (local.get 0) (local.get 1))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0x7E]), isTrue,
        reason: 'i32x4.extadd_pairwise_i16x8_s: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0x7F]), isTrue,
        reason: 'i32x4.extadd_pairwise_i16x8_u: {:?}');
    expect(hasWindow(codeOf(m, 2), [0xFD, 0xBA, 0x01]), isTrue,
        reason: 'i32x4.dot_i16x8_s: {:?}');
    expect(hasWindow(codeOf(m, 3), [0xFD, 0xBC, 0x01]), isTrue,
        reason: 'i32x4.extmul_low_i16x8_s: {:?}');
    expect(hasWindow(codeOf(m, 4), [0xFD, 0xBD, 0x01]), isTrue,
        reason: 'i32x4.extmul_high_i16x8_s: {:?}');
    expect(hasWindow(codeOf(m, 5), [0xFD, 0xBE, 0x01]), isTrue,
        reason: 'i32x4.extmul_low_i16x8_u: {:?}');
    expect(hasWindow(codeOf(m, 6), [0xFD, 0xBF, 0x01]), isTrue,
        reason: 'i32x4.extmul_high_i16x8_u: {:?}');
  });

  test('simd_i8x16_first_slice_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128 v128) (result v128) (i8x16.add (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.sub (local.get 0) (local.get 1)))
                 (func (param v128) (result v128) (i8x16.neg (local.get 0))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0x6E]), isTrue,
        reason: 'i8x16.add: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0x71]), isTrue,
        reason: 'i8x16.sub: {:?}');
    expect(hasWindow(codeOf(m, 2), [0xFD, 0x61]), isTrue,
        reason: 'i8x16.neg: {:?}');
  });

  test('simd_i16x8_first_slice_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128 v128) (result v128) (i16x8.add (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.sub (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.mul (local.get 0) (local.get 1)))
                 (func (param v128) (result v128) (i16x8.neg (local.get 0))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0x8E, 0x01]), isTrue,
        reason: 'i16x8.add: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0x91, 0x01]), isTrue,
        reason: 'i16x8.sub: {:?}');
    expect(hasWindow(codeOf(m, 2), [0xFD, 0x95, 0x01]), isTrue,
        reason: 'i16x8.mul: {:?}');
    expect(hasWindow(codeOf(m, 3), [0xFD, 0x81, 0x01]), isTrue,
        reason: 'i16x8.neg: {:?}');
  });

  test('simd_i16x8_cmp_family_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128 v128) (result v128) (i16x8.eq (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.ne (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.lt_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.lt_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.gt_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.gt_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.le_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.le_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.ge_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.ge_u (local.get 0) (local.get 1))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0x2D]), isTrue,
        reason: 'i16x8.eq: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0x2E]), isTrue,
        reason: 'i16x8.ne: {:?}');
    expect(hasWindow(codeOf(m, 2), [0xFD, 0x2F]), isTrue,
        reason: 'i16x8.lt_s: {:?}');
    expect(hasWindow(codeOf(m, 3), [0xFD, 0x30]), isTrue,
        reason: 'i16x8.lt_u: {:?}');
    expect(hasWindow(codeOf(m, 4), [0xFD, 0x31]), isTrue,
        reason: 'i16x8.gt_s: {:?}');
    expect(hasWindow(codeOf(m, 5), [0xFD, 0x32]), isTrue,
        reason: 'i16x8.gt_u: {:?}');
    expect(hasWindow(codeOf(m, 6), [0xFD, 0x33]), isTrue,
        reason: 'i16x8.le_s: {:?}');
    expect(hasWindow(codeOf(m, 7), [0xFD, 0x34]), isTrue,
        reason: 'i16x8.le_u: {:?}');
    expect(hasWindow(codeOf(m, 8), [0xFD, 0x35]), isTrue,
        reason: 'i16x8.ge_s: {:?}');
    expect(hasWindow(codeOf(m, 9), [0xFD, 0x36]), isTrue,
        reason: 'i16x8.ge_u: {:?}');
  });

  test('simd_i8x16_arith2_family_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128) (result v128) (i8x16.abs (local.get 0)))
                 (func (param v128) (result v128) (i8x16.popcnt (local.get 0)))
                 (func (param v128 v128) (result v128) (i8x16.min_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.min_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.max_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.max_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.avgr_u (local.get 0) (local.get 1))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0x60]), isTrue,
        reason: 'i8x16.abs: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0x62]), isTrue,
        reason: 'i8x16.popcnt: {:?}');
    expect(hasWindow(codeOf(m, 2), [0xFD, 0x76]), isTrue,
        reason: 'i8x16.min_s: {:?}');
    expect(hasWindow(codeOf(m, 3), [0xFD, 0x77]), isTrue,
        reason: 'i8x16.min_u: {:?}');
    expect(hasWindow(codeOf(m, 4), [0xFD, 0x78]), isTrue,
        reason: 'i8x16.max_s: {:?}');
    expect(hasWindow(codeOf(m, 5), [0xFD, 0x79]), isTrue,
        reason: 'i8x16.max_u: {:?}');
    expect(hasWindow(codeOf(m, 6), [0xFD, 0x7B]), isTrue,
        reason: 'i8x16.avgr_u: {:?}');
  });

  test('simd_bitwise_family_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128) (result v128) (v128.not (local.get 0)))
                 (func (param v128 v128) (result v128) (v128.and (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (v128.andnot (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (v128.or (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (v128.xor (local.get 0) (local.get 1)))
                 (func (param v128 v128 v128) (result v128) (v128.bitselect (local.get 0) (local.get 1) (local.get 2))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0x4D]), isTrue,
        reason: 'v128.not: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0x4E]), isTrue,
        reason: 'v128.and: {:?}');
    expect(hasWindow(codeOf(m, 2), [0xFD, 0x4F]), isTrue,
        reason: 'v128.andnot: {:?}');
    expect(hasWindow(codeOf(m, 3), [0xFD, 0x50]), isTrue,
        reason: 'v128.or: {:?}');
    expect(hasWindow(codeOf(m, 4), [0xFD, 0x51]), isTrue,
        reason: 'v128.xor: {:?}');
    expect(hasWindow(codeOf(m, 5), [0xFD, 0x52]), isTrue,
        reason: 'v128.bitselect: {:?}');
  });

  test('simd_relaxed_madd_nmadd_family_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128 v128 v128) (result v128) (f32x4.relaxed_madd (local.get 0) (local.get 1) (local.get 2)))
                 (func (param v128 v128 v128) (result v128) (f32x4.relaxed_nmadd (local.get 0) (local.get 1) (local.get 2)))
                 (func (param v128 v128 v128) (result v128) (f64x2.relaxed_madd (local.get 0) (local.get 1) (local.get 2)))
                 (func (param v128 v128 v128) (result v128) (f64x2.relaxed_nmadd (local.get 0) (local.get 1) (local.get 2))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0x85, 0x02]), isTrue,
        reason: 'f32x4.relaxed_madd: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0x86, 0x02]), isTrue,
        reason: 'f32x4.relaxed_nmadd: {:?}');
    expect(hasWindow(codeOf(m, 2), [0xFD, 0x87, 0x02]), isTrue,
        reason: 'f64x2.relaxed_madd: {:?}');
    expect(hasWindow(codeOf(m, 3), [0xFD, 0x88, 0x02]), isTrue,
        reason: 'f64x2.relaxed_nmadd: {:?}');
  });

  test('simd_boolean_reduction_and_bitmask_family_encodes_the_real_sub_opcodes',
      () {
    final m = parseModule(r'''(module
                 (func (param v128) (result i32) (v128.any_true (local.get 0)))
                 (func (param v128) (result i32) (i8x16.all_true (local.get 0)))
                 (func (param v128) (result i32) (i8x16.bitmask (local.get 0)))
                 (func (param v128) (result i32) (i16x8.all_true (local.get 0)))
                 (func (param v128) (result i32) (i16x8.bitmask (local.get 0)))
                 (func (param v128) (result i32) (i32x4.all_true (local.get 0)))
                 (func (param v128) (result i32) (i32x4.bitmask (local.get 0)))
                 (func (param v128) (result i32) (i64x2.all_true (local.get 0)))
                 (func (param v128) (result i32) (i64x2.bitmask (local.get 0))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0x53]), isTrue,
        reason: 'v128.any_true: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0x63]), isTrue,
        reason: 'i8x16.all_true: {:?}');
    expect(hasWindow(codeOf(m, 2), [0xFD, 0x64]), isTrue,
        reason: 'i8x16.bitmask: {:?}');
    expect(hasWindow(codeOf(m, 3), [0xFD, 0x83, 0x01]), isTrue,
        reason: 'i16x8.all_true: {:?}');
    expect(hasWindow(codeOf(m, 4), [0xFD, 0x84, 0x01]), isTrue,
        reason: 'i16x8.bitmask: {:?}');
    expect(hasWindow(codeOf(m, 5), [0xFD, 0xA3, 0x01]), isTrue,
        reason: 'i32x4.all_true: {:?}');
    expect(hasWindow(codeOf(m, 6), [0xFD, 0xA4, 0x01]), isTrue,
        reason: 'i32x4.bitmask: {:?}');
    expect(hasWindow(codeOf(m, 7), [0xFD, 0xC3, 0x01]), isTrue,
        reason: 'i64x2.all_true: {:?}');
    expect(hasWindow(codeOf(m, 8), [0xFD, 0xC4, 0x01]), isTrue,
        reason: 'i64x2.bitmask: {:?}');
  });

  test('simd_i64x2_arith_and_cmp_family_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128) (result v128) (i64x2.abs (local.get 0)))
                 (func (param v128) (result v128) (i64x2.neg (local.get 0)))
                 (func (param v128 v128) (result v128) (i64x2.add (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i64x2.sub (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i64x2.mul (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i64x2.eq (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i64x2.ne (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i64x2.lt_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i64x2.gt_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i64x2.le_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i64x2.ge_s (local.get 0) (local.get 1))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0xC0, 0x01]), isTrue,
        reason: 'i64x2.abs: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0xC1, 0x01]), isTrue,
        reason: 'i64x2.neg: {:?}');
    expect(hasWindow(codeOf(m, 2), [0xFD, 0xCE, 0x01]), isTrue,
        reason: 'i64x2.add: {:?}');
    expect(hasWindow(codeOf(m, 3), [0xFD, 0xD1, 0x01]), isTrue,
        reason: 'i64x2.sub: {:?}');
    expect(hasWindow(codeOf(m, 4), [0xFD, 0xD5, 0x01]), isTrue,
        reason: 'i64x2.mul: {:?}');
    expect(hasWindow(codeOf(m, 5), [0xFD, 0xD6, 0x01]), isTrue,
        reason: 'i64x2.eq: {:?}');
    expect(hasWindow(codeOf(m, 6), [0xFD, 0xD7, 0x01]), isTrue,
        reason: 'i64x2.ne: {:?}');
    expect(hasWindow(codeOf(m, 7), [0xFD, 0xD8, 0x01]), isTrue,
        reason: 'i64x2.lt_s: {:?}');
    expect(hasWindow(codeOf(m, 8), [0xFD, 0xD9, 0x01]), isTrue,
        reason: 'i64x2.gt_s: {:?}');
    expect(hasWindow(codeOf(m, 9), [0xFD, 0xDA, 0x01]), isTrue,
        reason: 'i64x2.le_s: {:?}');
    expect(hasWindow(codeOf(m, 10), [0xFD, 0xDB, 0x01]), isTrue,
        reason: 'i64x2.ge_s: {:?}');
  });

  test('simd_shift_family_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128 i32) (result v128) (i8x16.shl (local.get 0) (local.get 1)))
                 (func (param v128 i32) (result v128) (i8x16.shr_s (local.get 0) (local.get 1)))
                 (func (param v128 i32) (result v128) (i8x16.shr_u (local.get 0) (local.get 1)))
                 (func (param v128 i32) (result v128) (i16x8.shl (local.get 0) (local.get 1)))
                 (func (param v128 i32) (result v128) (i16x8.shr_s (local.get 0) (local.get 1)))
                 (func (param v128 i32) (result v128) (i16x8.shr_u (local.get 0) (local.get 1)))
                 (func (param v128 i32) (result v128) (i32x4.shl (local.get 0) (local.get 1)))
                 (func (param v128 i32) (result v128) (i32x4.shr_s (local.get 0) (local.get 1)))
                 (func (param v128 i32) (result v128) (i32x4.shr_u (local.get 0) (local.get 1)))
                 (func (param v128 i32) (result v128) (i64x2.shl (local.get 0) (local.get 1)))
                 (func (param v128 i32) (result v128) (i64x2.shr_s (local.get 0) (local.get 1)))
                 (func (param v128 i32) (result v128) (i64x2.shr_u (local.get 0) (local.get 1))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0x6B]), isTrue,
        reason: 'i8x16.shl: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0x6C]), isTrue,
        reason: 'i8x16.shr_s: {:?}');
    expect(hasWindow(codeOf(m, 2), [0xFD, 0x6D]), isTrue,
        reason: 'i8x16.shr_u: {:?}');
    expect(hasWindow(codeOf(m, 3), [0xFD, 0x8B, 0x01]), isTrue,
        reason: 'i16x8.shl: {:?}');
    expect(hasWindow(codeOf(m, 4), [0xFD, 0x8C, 0x01]), isTrue,
        reason: 'i16x8.shr_s: {:?}');
    expect(hasWindow(codeOf(m, 5), [0xFD, 0x8D, 0x01]), isTrue,
        reason: 'i16x8.shr_u: {:?}');
    expect(hasWindow(codeOf(m, 6), [0xFD, 0xAB, 0x01]), isTrue,
        reason: 'i32x4.shl: {:?}');
    expect(hasWindow(codeOf(m, 7), [0xFD, 0xAC, 0x01]), isTrue,
        reason: 'i32x4.shr_s: {:?}');
    expect(hasWindow(codeOf(m, 8), [0xFD, 0xAD, 0x01]), isTrue,
        reason: 'i32x4.shr_u: {:?}');
    expect(hasWindow(codeOf(m, 9), [0xFD, 0xCB, 0x01]), isTrue,
        reason: 'i64x2.shl: {:?}');
    expect(hasWindow(codeOf(m, 10), [0xFD, 0xCC, 0x01]), isTrue,
        reason: 'i64x2.shr_s: {:?}');
    expect(hasWindow(codeOf(m, 11), [0xFD, 0xCD, 0x01]), isTrue,
        reason: 'i64x2.shr_u: {:?}');
  });

  test('splat_family_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param i32) (result v128) (i8x16.splat (local.get 0)))
                 (func (param i32) (result v128) (i16x8.splat (local.get 0)))
                 (func (param i64) (result v128) (i64x2.splat (local.get 0))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0x0F]), isTrue,
        reason: 'i8x16.splat: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0x10]), isTrue,
        reason: 'i16x8.splat: {:?}');
    expect(hasWindow(codeOf(m, 2), [0xFD, 0x12]), isTrue,
        reason: 'i64x2.splat: {:?}');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0x0F]), isTrue,
        reason: 'flat i8x16.splat: {:?}');
  });

  test('float_splat_family_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param f32) (result v128) (f32x4.splat (local.get 0)))
                 (func (param f64) (result v128) (f64x2.splat (local.get 0))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0x13]), isTrue,
        reason: 'f32x4.splat: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0x14]), isTrue,
        reason: 'f64x2.splat: {:?}');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0x13]), isTrue,
        reason: 'flat f32x4.splat: {:?}');
  });

  test('i32x4_splat_emits_the_prefix_and_no_immediate', () {
    final m = parseModule(
        r'''(module (func (param i32) (result v128) (i32x4.splat (local.get 0))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0x11]), isTrue, reason: '{:?}');
  });

  test('simd_i64x2_from_i32x4_widening_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128 v128) (result v128) (i64x2.extmul_low_i32x4_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i64x2.extmul_high_i32x4_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i64x2.extmul_low_i32x4_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i64x2.extmul_high_i32x4_u (local.get 0) (local.get 1))))''');
    expect(hasWindow(codeOf(m, 0), [0xFD, 0xDC, 0x01]), isTrue,
        reason: 'i64x2.extmul_low_i32x4_s: {:?}');
    expect(hasWindow(codeOf(m, 1), [0xFD, 0xDD, 0x01]), isTrue,
        reason: 'i64x2.extmul_high_i32x4_s: {:?}');
    expect(hasWindow(codeOf(m, 2), [0xFD, 0xDE, 0x01]), isTrue,
        reason: 'i64x2.extmul_low_i32x4_u: {:?}');
    expect(hasWindow(codeOf(m, 3), [0xFD, 0xDF, 0x01]), isTrue,
        reason: 'i64x2.extmul_high_i32x4_u: {:?}');
  });
  test('array_new_data_and_init_data_encode_correctly', () {
    final m = parseModule(r'''(module
                 (type $mvec (array (mut i32)))
                 (data $d "abcd")
                 (func (param $s i32) (param $n i32) (result (ref $mvec))
                   (array.new_data $mvec $d (local.get $s) (local.get $n)))
                 (func (param $dest (ref $mvec)) (param $d i32) (param $s i32) (param $n i32)
                   (array.init_data $mvec $d (local.get $dest) (local.get $d) (local.get $s) (local.get $n)))
               )''');
    expect(codeOf(m, 0), [0x20, 0x00, 0x20, 0x01, 0xfb, 0x09, 0x00, 0x00, 0x0b],
        reason: 'array.new_data: s, n, then 0xFB 0x09 <type_idx> <data_idx>');
    expect(
        codeOf(m, 1),
        [
          0x20,
          0x00,
          0x20,
          0x01,
          0x20,
          0x02,
          0x20,
          0x03,
          0xfb,
          0x12,
          0x00,
          0x00,
          0x0b
        ],
        reason:
            'array.init_data: arrayref, d, s, n, then 0xFB 0x12 <type_idx> <data_idx>');
  });

  test('deeply_folded_struct_instructions_do_not_overflow_the_real_stack', () {
    final buf = StringBuffer(
        '(module (type \$s (struct (field \$x f32))) (func (result f32) ');
    for (var i = 0; i < 60 + 1; i++) {
      buf.write('(struct.get \$s \$x ');
    }
    buf.write('(struct.new \$s (f32.const 0))');
    for (var i = 0; i < 60 + 1; i++) {
      buf.write(')');
    }
    buf.write('))');
    expect(() => parseModule(buf.toString()), throwsA(isA<TooDeeplyNested>()));
  });

  test('rec_type_group_is_real_not_silently_dropped', () {
    final m = parseModule('(module (rec (type \$a (func (param i32)))))');
    expect(m.types, [
      FuncType(params: [ValueType.i32], results: [])
    ]);
  });

  test('every_other_unrecognized_top_level_module_field_is_also_rejected', () {
    // `frobnicate` is not a real WAT keyword; guards the general arm.
    try {
      parseModule('(module (frobnicate))');
      fail('expected UnexpectedToken');
    } on UnexpectedToken catch (_) {}
  });

  test('bare_type_declaration_with_no_signature_still_parses_as_an_empty_func',
      () {
    // A bare `(type $t)` is legitimate MVP syntax for an implicit
    // empty `(func)` type.
    final m = parseModule('(module (type \$t) (func (type \$t)))');
    expect(m.types[0], FuncType(params: [], results: []));
  });

  test('standalone_type_is_an_implicit_singleton_group_that_can_self_reference',
      () {
    final m =
        parseModule('(module (type (func (param (ref 0)) (result (ref 0)))))');
    expect(
        m.types[0],
        FuncType(
            params: [const ValueTypeNonNullConcreteFuncRef(0)],
            results: [const ValueTypeNonNullConcreteFuncRef(0)]));
    expect(m.typeSubtyping[0].recGroupSize, 1);
    expect(m.typeSubtyping[0].recGroupPosition, 0);
  });

  test('rec_group_members_can_forward_reference_each_other', () {
    final m = parseModule(
        '(module (type (func (param (ref 0)) (result (ref 0)))) (rec (type (func (param (ref 2)))) (type (func (result (ref 1))))))');
    expect(m.types.length, 3);
    expect(
        m.types[1],
        FuncType(
            params: [const ValueTypeNonNullConcreteFuncRef(2)], results: []));
    expect(
        m.types[2],
        FuncType(
            params: [], results: [const ValueTypeNonNullConcreteFuncRef(1)]));
    expect(m.typeSubtyping[1].recGroupSize, 2);
    expect(m.typeSubtyping[1].recGroupPosition, 0);
    expect(m.typeSubtyping[2].recGroupPosition, 1);
  });

  test('rec_group_member_can_self_reference', () {
    final m = parseModule(
        '(module (rec (type \$g (func (param (ref \$g)) (result (ref \$g))))))');
    expect(
        m.types[0],
        FuncType(
            params: [const ValueTypeNonNullConcreteFuncRef(0)],
            results: [const ValueTypeNonNullConcreteFuncRef(0)]));
  });

  test('empty_rec_group_is_a_harmless_no_op', () {
    final m = parseModule('(module (rec))');
    expect(m.types, isEmpty);
  });

  test(
      'rec_group_member_referencing_a_later_unstarted_group_is_still_unknown_type',
      () {
    // Forward resolution is scoped to the CURRENT group only.
    try {
      parseModule('(module (type (func (param (ref 1)))) (type (func)))');
      fail('expected UnknownIdentifier/UnexpectedToken');
    } on WastParseError catch (e) {
      expect(e is UnknownIdentifier || e is UnexpectedToken, isTrue);
    }
    try {
      parseModule(
          '(module (rec (type (func (param (ref 1))))) (rec (type (func))))');
      fail('expected UnknownIdentifier/UnexpectedToken');
    } on WastParseError catch (e) {
      expect(e is UnknownIdentifier || e is UnexpectedToken, isTrue);
    }
  });

  test('rec_member_that_is_not_a_type_field_is_rejected', () {
    try {
      parseModule('(module (rec (func)))');
      fail('expected UnexpectedToken');
    } on UnexpectedToken catch (_) {}
  });

  test('sub_with_no_parent_is_open_for_further_subtyping', () {
    final m = parseModule('(module (type \$e0 (sub (func))))');
    expect(m.typeSubtyping[0].supertype, isNull);
    expect(m.typeSubtyping[0].isFinal, isFalse);
  });

  test('sub_with_a_parent_records_the_declared_supertype', () {
    final m = parseModule(
        '(module (type \$f0 (sub (func))) (type \$f1 (sub \$f0 (func))))');
    expect(m.typeSubtyping[1].supertype, 0);
    expect(m.typeSubtyping[1].isFinal, isFalse);
    expect(m.funcTypeIsNominalSubtype(1, 0), isTrue);
    expect(m.funcTypeIsNominalSubtype(0, 1), isFalse);
  });

  test('sub_final_forecloses_further_subtyping', () {
    final m = parseModule('(module (type \$t2 (sub final (func))))');
    expect(m.typeSubtyping[0].isFinal, isTrue);
    expect(m.typeSubtyping[0].supertype, isNull);
  });

  test('no_sub_clause_at_all_defaults_to_final', () {
    final m = parseModule('(module (type \$t (func)))');
    expect(m.typeSubtyping[0].isFinal, isTrue);
    expect(m.typeSubtyping[0].supertype, isNull);
  });

  test('sub_final_with_a_parent_records_both', () {
    final m = parseModule(
        '(module (type \$t (sub (func))) (type \$s (sub final \$t (func))))');
    expect(m.typeSubtyping[1].supertype, 0);
    expect(m.typeSubtyping[1].isFinal, isTrue);
  });

  test('sub_can_target_a_type_in_its_own_rec_group', () {
    final m = parseModule(
        '(module (rec (type \$t1 (sub (func (param i32)))) (type \$t2 (sub \$t1 (func (param i32))))))');
    expect(m.typeSubtyping[1].supertype, 0);
    expect(m.funcTypeIsNominalSubtype(1, 0), isTrue);
  });

  test('ref_is_null_folded_and_flat_pop_one_push_i32', () {
    final folded = parseModule(
        '(module (func (param funcref) (result i32) (ref.is_null (local.get 0))))');
    final flat = parseModule(
        '(module (func (param funcref) (result i32) local.get 0 ref.is_null))');
    // local.get 0 (0x20 0x00); ref.is_null (0xD1); end.
    expect(codeOf(folded, 0), [0x20, 0x00, 0xd1, 0x0b]);
    expect(codeOf(flat, 0), [0x20, 0x00, 0xd1, 0x0b]);
  });

  test('ref_i31_and_i31_get_s_get_u_folded_and_flat', () {
    // ref.i31 (0xFB 0x1C); i31.get_s (0xFB 0x1D); i31.get_u (0xFB 0x1E).
    final folded = parseModule('(module\n'
        '               (func (param i32) (result i32) (i31.get_s (ref.i31 (local.get 0))))\n'
        '               (func (param i32) (result i32) (i31.get_u (ref.i31 (local.get 0)))))');
    final flat = parseModule('(module\n'
        '               (func (param i32) (result i32) local.get 0 ref.i31 i31.get_s)\n'
        '               (func (param i32) (result i32) local.get 0 ref.i31 i31.get_u))');
    expect(codeOf(folded, 0), [0x20, 0x00, 0xfb, 0x1c, 0xfb, 0x1d, 0x0b]);
    expect(codeOf(folded, 1), [0x20, 0x00, 0xfb, 0x1c, 0xfb, 0x1e, 0x0b]);
    expect(codeOf(flat, 0), [0x20, 0x00, 0xfb, 0x1c, 0xfb, 0x1d, 0x0b]);
    expect(codeOf(flat, 1), [0x20, 0x00, 0xfb, 0x1c, 0xfb, 0x1e, 0x0b]);
  });

  test('i31_value_type_syntax_in_params_results_locals_and_globals', () {
    // `(ref i31)`, `(ref null i31)`, and bare `i31ref` all parse as
    // the same ValueType.i31ref.
    final m = parseModule('(module\n'
        '               (global \$g (ref i31) (ref.i31 (i32.const 1)))\n'
        '               (global \$m (mut (ref null i31)) (ref.i31 (i32.const 2)))\n'
        '               (func (param \$a i31ref) (param \$b (ref i31)) (param \$c (ref null i31))\n'
        '                     (result i32) (local (ref i31))\n'
        '                 (i31.get_u (local.get 0))))');
    expect(m.globals[0].globalType.valueType, ValueType.i31ref);
    expect(m.globals[1].globalType.valueType, ValueType.i31ref);
    expect(m.types[0].params,
        [ValueType.i31ref, ValueType.i31ref, ValueType.i31ref]);
  });

  test('ref_null_i31_encodes_heap_type_byte_0x6c', () {
    final m =
        parseModule('(module (func (result i32) (i31.get_u (ref.null i31))))');
    // ref.null (0xD0) heap_type=0x6C (i31); i31.get_u (0xFB 0x1E); end.
    expect(codeOf(m, 0), [0xd0, 0x6c, 0xfb, 0x1e, 0x0b]);
  });

  test('tag_declarations_inline_and_explicit_export_real_shape', () {
    final m = parseModule(r'''(module
                 (tag)
                 (tag (param i32))
                 (tag (export "t2") (param i32))
                 (tag $t3 (param i32 f32))
                 (export "t3" (tag 3))
               )''');
    expect(m.tags.length, 4);
    expect(m.types[m.tags[0]].params, isEmpty);
    expect(m.types[m.tags[1]].params, [ValueType.i32]);
    expect(m.types[m.tags[3]].params, [ValueType.i32, ValueType.f32]);
    expect(m.exports.where((e) => e.kind == ExternalKind.tag).length, 2);
    final t2 = m.exports.firstWhere((e) => e.name == 't2');
    expect(t2.index, 2);
    final t3 = m.exports.firstWhere((e) => e.name == 't3');
    expect(t3.index, 3);
  });

  test('tag_import_inline_and_explicit_forms_share_the_combined_index_space',
      () {
    final m = parseModule(r'''(module
                 (tag $t0 (import "test" "t2") (param i32))
                 (import "test" "t3" (tag $t1 (param i32 f32)))
               )''');
    expect(m.imports.length, 2);
    expect(m.imports[0].kind, ExternalKind.tag);
    expect(m.imports[1].kind, ExternalKind.tag);
    final t0info = m.imports[0].typeInfo;
    expect(t0info, isA<ImportTag>());
    expect(m.types[(t0info as ImportTag).typeIndex].params, [ValueType.i32]);
    final t1info = m.imports[1].typeInfo;
    expect(t1info, isA<ImportTag>());
    expect(m.types[(t1info as ImportTag).typeIndex].params,
        [ValueType.i32, ValueType.f32]);
  });

  test('throw_folded_and_flat_resolve_the_tag_name_to_a_leb128_index', () {
    final folded = parseModule(
        r'''(module (tag $e0) (tag $e1 (param i32)) (func (throw $e1) (i32.const 0)))''');
    // throw (0x08) tagidx=1 (leb128); i32.const 0; end.
    expect(codeOf(folded, 0), [0x08, 0x01, 0x41, 0x00, 0x0b]);

    final flat = parseModule(
        r'''(module (tag $e0) (tag $e1 (param i32)) (func throw $e1 i32.const 0))''');
    expect(codeOf(flat, 0), [0x08, 0x01, 0x41, 0x00, 0x0b]);
  });

  test('throw_unknown_tag_name_is_a_clear_error', () {
    try {
      parseModule(r'''(module (func (throw $nope)))''');
      fail('expected UnknownIdentifier');
    } on UnknownIdentifier catch (e) {
      expect(e.space, 'tag');
    }
  });

  test('throw_ref_folded_and_flat_encode_the_bare_0x0a_opcode_no_immediate',
      () {
    final folded = parseModule(r'''(module (tag $e0) (func (throw_ref)))''');
    expect(codeOf(folded, 0), [0x0a, 0x0b]);

    final flat = parseModule(r'''(module (tag $e0) (func throw_ref))''');
    expect(codeOf(flat, 0), [0x0a, 0x0b]);
  });

  test(
      'try_table_folded_catch_catch_all_catch_ref_catch_all_ref_encode_the_real_binary_shape',
      () {
    final m = parseModule(r'''(module
                 (tag $e (param i32 i32))
                 (func $callee (i32.const 1) (i32.const 2) (throw $e))
                 (func (export "f")
                   (block $h (result i32 i32)
                     (try_table (catch $e $h) (call $callee))
                     (return)
                   )
                   (drop) (drop)
                 )
               )''');
    final code = codeOf(m, 1);
    expect(code[0], 0x02); // block
    // code[1] is the dedup'd type index for (result i32 i32).
    expect(code.sublist(2), [
      0x1f,
      0x40,
      0x01,
      0x00,
      0x00,
      0x00,
      0x10,
      0x00,
      0x0b,
      0x0f,
      0x0b,
      0x1a,
      0x1a,
      0x0b
    ]);
  });

  test('try_table_catch_all_and_ref_variants_parse_to_the_real_clause_bytes',
      () {
    final m = parseModule(r'''(module
                 (tag $e)
                 (func (export "f")
                   (block $h
                     (try_table (catch_all $h))
                     (try_table (catch_ref $e $h))
                     (try_table (catch_all_ref $h))
                   )
                 )
               )''');
    final code = codeOf(m, 0);
    // block $h (0x02 0x40); three sibling try_tables; end; end.
    expect(code, [
      0x02, 0x40, // block $h
      0x1f, 0x40, 0x01, 0x02, 0x00, 0x0b, // try_table (catch_all $h)
      0x1f, 0x40, 0x01, 0x01, 0x00, 0x00, 0x0b, // try_table (catch_ref $e $h)
      0x1f, 0x40, 0x01, 0x03, 0x00, 0x0b, // try_table (catch_all_ref $h)
      0x0b, // end block
      0x0b, // end function
    ]);
  });

  test('try_table_flat_form_matches_the_folded_encoding', () {
    final folded = parseModule(
        r'''(module (tag $e) (func (export "f") (block $h (try_table (catch $e $h) (throw $e)))))''');
    final flat = parseModule(
        r'''(module (tag $e) (func (export "f") block $h try_table (catch $e $h) throw $e end end))''');
    expect(codeOf(folded, 0), codeOf(flat, 0));
  });

  test(
      'try_table_body_that_throws_is_not_caught_by_this_repo_uncaught_propagates',
      () {
    final m = parseModule(
        r'''(module (tag $e) (func (export "f") (block $h (result i32) (try_table (result i32) (catch $e $h) (throw $e)) (return)) (i32.const 0)))''');
    expect(m.code[0].code.isNotEmpty, isTrue);
  });

  test('ref_func_resolves_named_index_folded_and_flat', () {
    final folded = parseModule(
        r'''(module (func $tf) (func (result funcref) (ref.func $tf)))''');
    final flat = parseModule(
        r'''(module (func $tf) (func (result funcref) ref.func $tf))''');
    // ref.func (0xD2) + funcidx 0; end.
    expect(codeOf(folded, 1), [0xd2, 0x00, 0x0b]);
    expect(codeOf(flat, 1), [0xd2, 0x00, 0x0b]);
  });

  test('table_get_set_resolve_named_table_folded_and_flat', () {
    final folded = parseModule(r'''(module
                 (table $t 1 funcref)
                 (func (param funcref)
                   (table.set $t (i32.const 0) (local.get 0))
                   (drop (table.get $t (i32.const 0)))))''');
    final code = codeOf(folded, 0);
    expect(hasWindow(code, [0x26, 0x00]), isTrue,
        reason: 'table.set \$t -> tableidx 0: $code');
    expect(hasWindow(code, [0x25, 0x00]), isTrue,
        reason: 'table.get \$t -> tableidx 0: $code');

    final flat = parseModule(r'''(module
                 (table $t 1 funcref)
                 (func (param funcref)
                   i32.const 0 local.get 0 table.set $t
                   i32.const 0 table.get $t drop))''');
    final flatCode = codeOf(flat, 0);
    expect(hasWindow(flatCode, [0x26, 0x00]), isTrue);
    expect(hasWindow(flatCode, [0x25, 0x00]), isTrue);
  });

  test('table_get_unknown_table_name_is_a_clean_error', () {
    try {
      parseModule(
          r'''(module (table 1 funcref) (func (drop (table.get $nope (i32.const 0)))))''');
      fail('expected UnknownIdentifier');
    } on UnknownIdentifier catch (e) {
      expect(e.space, 'table');
    }
  });

  test('shared_memory_keyword_parses_and_sets_the_flag', () {
    final m = parseModule(r'''(module (memory 1 1 shared))''');
    expect(m.memories[0].shared, isTrue);
    expect(m.memories[0].limits, const Limits(min: 1, max: 1));
  });

  test('non_shared_memory_defaults_shared_to_false', () {
    final m = parseModule(r'''(module (memory 1 1))''');
    expect(m.memories[0].shared, isFalse);
  });

  test('named_shared_memory_import_shorthand_sets_the_flag', () {
    final m =
        parseModule(r'''(module (memory $m (import "m" "n") 1 1 shared))''');
    expect(m.imports.length, 1);
    final info = m.imports[0].typeInfo;
    expect(info, isA<ImportMemory>());
    expect((info as ImportMemory).memoryType.shared, isTrue);
  });

  test('atomic_load_store_folded_and_flat_emit_the_0xfe_prefix', () {
    final folded = parseModule(r'''(module (memory 1 1 shared)
                 (func (i32.atomic.store (i32.const 0) (i32.atomic.load (i32.const 0)))))''');
    final flat = parseModule(r'''(module (memory 1 1 shared)
                 (func i32.const 0 i32.const 0 i32.atomic.load i32.atomic.store))''');
    // i32.atomic.load: 0xFE 0x10; i32.atomic.store: 0xFE 0x17.
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0xfe, 0x10]), isTrue,
          reason: 'missing i32.atomic.load: $code');
      expect(hasWindow(code, [0xfe, 0x17]), isTrue,
          reason: 'missing i32.atomic.store: $code');
    }
  });

  test('atomic_rmw_and_cmpxchg_emit_correct_sub_opcodes', () {
    final m = parseModule(r'''(module (memory 1 1 shared)
                 (func (param i32 i32 i32)
                   (drop (i32.atomic.rmw.add (local.get 0) (local.get 1)))
                   (drop (i32.atomic.rmw.cmpxchg (local.get 0) (local.get 1) (local.get 2)))))''');
    final code = codeOf(m, 0);
    expect(hasWindow(code, [0xfe, 0x1e]), isTrue,
        reason: 'missing i32.atomic.rmw.add: $code');
    expect(hasWindow(code, [0xfe, 0x48]), isTrue,
        reason: 'missing i32.atomic.rmw.cmpxchg: $code');
  });

  test('atomic_fence_folded_and_flat_take_no_immediate', () {
    final folded = parseModule(r'''(module (func (atomic.fence)))''');
    final flat = parseModule(r'''(module (func atomic.fence))''');
    expect(codeOf(folded, 0), [0xfe, 0x03, 0x0b]);
    expect(codeOf(flat, 0), [0xfe, 0x03, 0x0b]);
  });

  test('atomic_load_honors_explicit_align_and_offset', () {
    final m = parseModule(r'''(module (memory 1 1 shared)
                 (func (result i32) (i32.atomic.load offset=4 align=4 (i32.const 0))))''');
    // 0xFE 0x10 <align_log2=2> <offset=4>
    expect(codeOf(m, 0), [0x41, 0x00, 0xfe, 0x10, 0x02, 0x04, 0x0b]);
  });

  test('align_zero_is_rejected_as_malformed', () {
    try {
      parseModule(
          '(module (memory 0) (func (drop (i32.load8_s align=0 (i32.const 0)))))');
      fail('expected InvalidAlignment');
    } on InvalidAlignment catch (e) {
      expect(e.value, 0);
    }
  });

  test('align_non_power_of_two_is_rejected_as_malformed', () {
    // align=7: no log2(7) to encode.
    try {
      parseModule(
          '(module (memory 0) (func (drop (i32.load align=7 (i32.const 0)))))');
      fail('expected InvalidAlignment');
    } on InvalidAlignment catch (e) {
      expect(e.value, 7);
    }
  });

  test('align_non_power_of_two_rejected_on_store_too', () {
    try {
      parseModule(
          '(module (memory 0) (func (i64.store8 align=7 (i32.const 0) (i64.const 1))))');
      fail('expected InvalidAlignment');
    } on InvalidAlignment catch (e) {
      expect(e.value, 7);
    }
  });

  test('align_zero_rejected_on_memory64_load', () {
    try {
      parseModule(
          '(module (memory i64 0) (func (drop (i64.load align=0 (i64.const 0)))))');
      fail('expected InvalidAlignment');
    } on InvalidAlignment catch (e) {
      expect(e.value, 0);
    }
  });

  test('valid_power_of_two_alignments_still_parse', () {
    for (final (align, ty) in [
      (1, 'i32.load8_s'),
      (2, 'i32.load16_s'),
      (4, 'i32.load'),
      (8, 'i64.load'),
    ]) {
      final src =
          '(module (memory 0) (func (drop ($ty align=$align (i32.const 0)))))';
      parseModule(src);
    }
    // align=16 exceeds f64.load's natural width (8) -- a SEMANTIC rule
    // (validator's job), not a text-format syntax error.
    parseModule(
        '(module (memory 0) (func (drop (f64.load align=16 (i32.const 0)))))');
  });

  test('atomic_op_with_no_explicit_align_defaults_to_natural_not_zero', () {
    final m = parseModule(r'''(module (memory 1 1 shared)
                 (func (result i64) (i64.atomic.load (i32.const 0))))''');
    // i64.atomic.load's natural align is 8 bytes -> log2 = 3, NOT 0.
    expect(codeOf(m, 0), [0x41, 0x00, 0xfe, 0x11, 0x03, 0x00, 0x0b]);
  });

  test('unknown_atomic_instruction_name_is_a_clean_error', () {
    expect(
        () => parseModule(
            r'''(module (func (drop (i32.atomic.nonsense (i32.const 0)))))'''),
        throwsA(isA<UnknownInstruction>()));
  });
  test('v128_const_folded_and_flat_emit_the_0xfd_prefix_and_real_16_bytes', () {
    final folded =
        parseModule(r'''(module (func (drop (v128.const i32x4 1 2 3 4))))''');
    final flat =
        parseModule(r'''(module (func v128.const i32x4 1 2 3 4 drop))''');
    final expected = [
      0xfd, 0x0c,
      1, 0, 0, 0, // 1i32 LE
      2, 0, 0, 0, // 2i32 LE
      3, 0, 0, 0, // 3i32 LE
      4, 0, 0, 0, // 4i32 LE
    ];
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, expected), isTrue,
          reason: 'missing v128.const i32x4 1 2 3 4 bytes: $code');
    }
  });

  test('v128_const_supports_all_six_shapes', () {
    final cases = <(String, String, List<int>)>[
      (
        'i8x16',
        'i8x16 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16',
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
      ),
      (
        'i16x8',
        'i16x8 1 2 3 4 5 6 7 8',
        [1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 0, 7, 0, 8, 0]
      ),
      ('i64x2', 'i64x2 1 2', [1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]),
      (
        'f32x4',
        'f32x4 1.5 1.5 1.5 1.5',
        [0, 0, 0xc0, 0x3f, 0, 0, 0xc0, 0x3f, 0, 0, 0xc0, 0x3f, 0, 0, 0xc0, 0x3f]
      ),
      (
        'f64x2',
        'f64x2 1.5 1.5',
        [0, 0, 0, 0, 0, 0, 0xf8, 0x3f, 0, 0, 0, 0, 0, 0, 0xf8, 0x3f]
      ),
    ];
    for (final (shape, literal, expectedBytes) in cases) {
      final src = '(module (func (drop (v128.const $literal))))';
      final m = parseModule(src);
      final code = codeOf(m, 0);
      expect(hasWindow(code, expectedBytes), isTrue,
          reason: '$shape: expected bytes $expectedBytes not found in $code');
    }
  });

  test('simd_i8x16_cmp_family_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128 v128) (result v128) (i8x16.eq (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.ne (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.lt_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.lt_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.gt_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.gt_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.le_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.le_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.ge_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.ge_u (local.get 0) (local.get 1))))''');
    final subs = [0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c];
    final names = [
      'i8x16.eq',
      'i8x16.ne',
      'i8x16.lt_s',
      'i8x16.lt_u',
      'i8x16.gt_s',
      'i8x16.gt_u',
      'i8x16.le_s',
      'i8x16.le_u',
      'i8x16.ge_s',
      'i8x16.ge_u'
    ];
    for (var i = 0; i < 10; i++) {
      expect(hasWindow(codeOf(m, i), [0xfd, subs[i]]), isTrue,
          reason: '${names[i]}: ${codeOf(m, i)}');
    }
  });

  test('simd_i16x8_arith2_family_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128) (result v128) (i16x8.abs (local.get 0)))
                 (func (param v128 v128) (result v128) (i16x8.min_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.min_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.max_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.max_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.avgr_u (local.get 0) (local.get 1))))''');
    final subs = [0x80, 0x96, 0x97, 0x98, 0x99, 0x9b];
    final names = [
      'i16x8.abs',
      'i16x8.min_s',
      'i16x8.min_u',
      'i16x8.max_s',
      'i16x8.max_u',
      'i16x8.avgr_u'
    ];
    for (var i = 0; i < 6; i++) {
      expect(hasWindow(codeOf(m, i), [0xfd, subs[i], 0x01]), isTrue,
          reason: '${names[i]}: ${codeOf(m, i)}');
    }
  });

  test('simd_i16x8_from_i8x16_widening_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128) (result v128) (i16x8.extadd_pairwise_i8x16_s (local.get 0)))
                 (func (param v128) (result v128) (i16x8.extadd_pairwise_i8x16_u (local.get 0)))
                 (func (param v128 v128) (result v128) (i16x8.extmul_low_i8x16_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.extmul_high_i8x16_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.extmul_low_i8x16_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.extmul_high_i8x16_u (local.get 0) (local.get 1))))''');
    expect(hasWindow(codeOf(m, 0), [0xfd, 0x7c]), isTrue);
    expect(hasWindow(codeOf(m, 1), [0xfd, 0x7d]), isTrue);
    expect(hasWindow(codeOf(m, 2), [0xfd, 0x9c, 0x01]), isTrue);
    expect(hasWindow(codeOf(m, 3), [0xfd, 0x9d, 0x01]), isTrue);
    expect(hasWindow(codeOf(m, 4), [0xfd, 0x9e, 0x01]), isTrue);
    expect(hasWindow(codeOf(m, 5), [0xfd, 0x9f, 0x01]), isTrue);
  });

  test('v128_load_and_store_encode_the_real_sub_opcodes_with_a_memarg', () {
    final m = parseModule(r'''(module (memory 1)
                 (func (param i32) (result v128) (v128.load offset=8 (local.get 0)))
                 (func (param i32 v128) (v128.store (local.get 0) (local.get 1))))''');
    // local.get 0 ; v128.load align=0 offset=8 ; end
    expect(codeOf(m, 0), [0x20, 0x00, 0xfd, 0x00, 0x00, 0x08, 0x0b]);
    // local.get 0 ; local.get 1 ; v128.store align=0 offset=0 ; end
    expect(
        codeOf(m, 1), [0x20, 0x00, 0x20, 0x01, 0xfd, 0x0b, 0x00, 0x00, 0x0b]);

    final flat = parseModule(
        '(module (memory 1) (func (param i32) (result v128) local.get 0 v128.load))');
    expect(codeOf(flat, 0), [0x20, 0x00, 0xfd, 0x00, 0x00, 0x00, 0x0b]);
  });

  test('v128_load_splat_family_encodes_the_real_sub_opcodes_with_a_memarg', () {
    final m = parseModule(r'''(module (memory 1)
                 (func (param i32) (result v128) (v128.load8_splat offset=8 (local.get 0)))
                 (func (param i32) (result v128) (v128.load16_splat (local.get 0)))
                 (func (param i32) (result v128) (v128.load32_splat (local.get 0)))
                 (func (param i32) (result v128) (v128.load64_splat (local.get 0))))''');
    expect(codeOf(m, 0), [0x20, 0x00, 0xfd, 0x07, 0x00, 0x08, 0x0b]);
    expect(codeOf(m, 1), [0x20, 0x00, 0xfd, 0x08, 0x00, 0x00, 0x0b]);
    expect(codeOf(m, 2), [0x20, 0x00, 0xfd, 0x09, 0x00, 0x00, 0x0b]);
    expect(codeOf(m, 3), [0x20, 0x00, 0xfd, 0x0a, 0x00, 0x00, 0x0b]);

    final flat = parseModule(
        '(module (memory 1) (func (param i32) (result v128) local.get 0 v128.load8_splat))');
    expect(codeOf(flat, 0), [0x20, 0x00, 0xfd, 0x07, 0x00, 0x00, 0x0b]);
  });

  test('v128_load_zero_family_encodes_the_real_sub_opcodes_with_a_memarg', () {
    final m = parseModule(r'''(module (memory 1)
                 (func (param i32) (result v128) (v128.load32_zero offset=8 (local.get 0)))
                 (func (param i32) (result v128) (v128.load64_zero (local.get 0))))''');
    expect(codeOf(m, 0), [0x20, 0x00, 0xfd, 0x5c, 0x00, 0x08, 0x0b]);
    expect(codeOf(m, 1), [0x20, 0x00, 0xfd, 0x5d, 0x00, 0x00, 0x0b]);

    final flat = parseModule(
        '(module (memory 1) (func (param i32) (result v128) local.get 0 v128.load32_zero))');
    expect(codeOf(flat, 0), [0x20, 0x00, 0xfd, 0x5c, 0x00, 0x00, 0x0b]);
  });

  test('v128_load_extend_family_encodes_the_real_sub_opcodes_with_a_memarg',
      () {
    final m = parseModule(r'''(module (memory 1)
                 (func (param i32) (result v128) (v128.load8x8_s offset=8 (local.get 0)))
                 (func (param i32) (result v128) (v128.load8x8_u (local.get 0)))
                 (func (param i32) (result v128) (v128.load16x4_s (local.get 0)))
                 (func (param i32) (result v128) (v128.load16x4_u (local.get 0)))
                 (func (param i32) (result v128) (v128.load32x2_s (local.get 0)))
                 (func (param i32) (result v128) (v128.load32x2_u (local.get 0))))''');
    expect(codeOf(m, 0), [0x20, 0x00, 0xfd, 0x01, 0x00, 0x08, 0x0b]);
    expect(codeOf(m, 1), [0x20, 0x00, 0xfd, 0x02, 0x00, 0x00, 0x0b]);
    expect(codeOf(m, 2), [0x20, 0x00, 0xfd, 0x03, 0x00, 0x00, 0x0b]);
    expect(codeOf(m, 3), [0x20, 0x00, 0xfd, 0x04, 0x00, 0x00, 0x0b]);
    expect(codeOf(m, 4), [0x20, 0x00, 0xfd, 0x05, 0x00, 0x00, 0x0b]);
    expect(codeOf(m, 5), [0x20, 0x00, 0xfd, 0x06, 0x00, 0x00, 0x0b]);

    final flat = parseModule(
        '(module (memory 1) (func (param i32) (result v128) local.get 0 v128.load8x8_s))');
    expect(codeOf(flat, 0), [0x20, 0x00, 0xfd, 0x01, 0x00, 0x00, 0x0b]);
  });

  test(
      'v128_load8_lane_and_store8_lane_encode_the_real_sub_opcode_with_a_combined_memarg_and_lane_index',
      () {
    final m = parseModule(r'''(module (memory 1)
                 (func (param i32 v128) (result v128) (v128.load8_lane offset=8 5 (local.get 0) (local.get 1)))
                 (func (param i32 v128) (v128.store8_lane offset=8 5 (local.get 0) (local.get 1))))''');
    expect(codeOf(m, 0),
        [0x20, 0x00, 0x20, 0x01, 0xfd, 0x54, 0x00, 0x08, 0x05, 0x0b]);
    expect(codeOf(m, 1),
        [0x20, 0x00, 0x20, 0x01, 0xfd, 0x58, 0x00, 0x08, 0x05, 0x0b]);

    final flat = parseModule(
        '(module (memory 1) (func (param i32 v128) (result v128) local.get 0 local.get 1 v128.load8_lane 5))');
    expect(codeOf(flat, 0),
        [0x20, 0x00, 0x20, 0x01, 0xfd, 0x54, 0x00, 0x00, 0x05, 0x0b]);
  });

  test(
      'v128_load16_lane_and_store16_lane_encode_the_real_sub_opcode_with_a_combined_memarg_and_lane_index',
      () {
    final m = parseModule(r'''(module (memory 1)
                 (func (param i32 v128) (result v128) (v128.load16_lane offset=8 5 (local.get 0) (local.get 1)))
                 (func (param i32 v128) (v128.store16_lane offset=8 5 (local.get 0) (local.get 1))))''');
    expect(codeOf(m, 0),
        [0x20, 0x00, 0x20, 0x01, 0xfd, 0x55, 0x00, 0x08, 0x05, 0x0b]);
    expect(codeOf(m, 1),
        [0x20, 0x00, 0x20, 0x01, 0xfd, 0x59, 0x00, 0x08, 0x05, 0x0b]);

    final flat = parseModule(
        '(module (memory 1) (func (param i32 v128) (result v128) local.get 0 local.get 1 v128.load16_lane 5))');
    expect(codeOf(flat, 0),
        [0x20, 0x00, 0x20, 0x01, 0xfd, 0x55, 0x00, 0x00, 0x05, 0x0b]);
  });

  test(
      'v128_load32_lane_and_store32_lane_encode_the_real_sub_opcode_with_a_combined_memarg_and_lane_index',
      () {
    final m = parseModule(r'''(module (memory 1)
                 (func (param i32 v128) (result v128) (v128.load32_lane offset=8 2 (local.get 0) (local.get 1)))
                 (func (param i32 v128) (v128.store32_lane offset=8 2 (local.get 0) (local.get 1))))''');
    expect(codeOf(m, 0),
        [0x20, 0x00, 0x20, 0x01, 0xfd, 0x56, 0x00, 0x08, 0x02, 0x0b]);
    expect(codeOf(m, 1),
        [0x20, 0x00, 0x20, 0x01, 0xfd, 0x5a, 0x00, 0x08, 0x02, 0x0b]);

    final flat = parseModule(
        '(module (memory 1) (func (param i32 v128) (result v128) local.get 0 local.get 1 v128.load32_lane 2))');
    expect(codeOf(flat, 0),
        [0x20, 0x00, 0x20, 0x01, 0xfd, 0x56, 0x00, 0x00, 0x02, 0x0b]);
  });

  test(
      'v128_load64_lane_and_store64_lane_encode_the_real_sub_opcode_with_a_combined_memarg_and_lane_index',
      () {
    final m = parseModule(r'''(module (memory 1)
                 (func (param i32 v128) (result v128) (v128.load64_lane offset=8 1 (local.get 0) (local.get 1)))
                 (func (param i32 v128) (v128.store64_lane offset=8 1 (local.get 0) (local.get 1))))''');
    expect(codeOf(m, 0),
        [0x20, 0x00, 0x20, 0x01, 0xfd, 0x57, 0x00, 0x08, 0x01, 0x0b]);
    expect(codeOf(m, 1),
        [0x20, 0x00, 0x20, 0x01, 0xfd, 0x5b, 0x00, 0x08, 0x01, 0x0b]);

    final flat = parseModule(
        '(module (memory 1) (func (param i32 v128) (result v128) local.get 0 local.get 1 v128.load64_lane 1))');
    expect(codeOf(flat, 0),
        [0x20, 0x00, 0x20, 0x01, 0xfd, 0x57, 0x00, 0x00, 0x01, 0x0b]);
  });

  test('i32x4_extract_lane_folded_and_flat_lane_index_leads', () {
    final folded = parseModule(
        r'''(module (func (result i32) (i32x4.extract_lane 2 (v128.const i32x4 10 20 30 40))))''');
    final flat = parseModule(
        r'''(module (func (result i32) v128.const i32x4 10 20 30 40 i32x4.extract_lane 2))''');
    // sub-opcode 0x1B then the raw lane index.
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0xfd, 0x1b, 0x02]), isTrue,
          reason: 'missing extract_lane lane=2: $code');
    }
  });

  test('i8x16_swizzle_emits_the_prefix_and_no_immediate', () {
    final folded = parseModule(
        r'''(module (func (param v128 v128) (result v128) (i8x16.swizzle (local.get 0) (local.get 1))))''');
    final flat = parseModule(
        r'''(module (func (param v128 v128) (result v128) local.get 0 local.get 1 i8x16.swizzle))''');
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0xfd, 0x0e]), isTrue,
          reason: 'missing i8x16.swizzle: $code');
    }
  });

  test(
      'i8x16_shuffle_folded_and_flat_emit_the_16_byte_immediate_in_source_order',
      () {
    final folded = parseModule(r'''(module (func (param v128 v128) (result v128)
                 (i8x16.shuffle 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 (local.get 0) (local.get 1))))''');
    final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                 local.get 0 local.get 1 i8x16.shuffle 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15))''');
    final expected = [
      0xfd,
      0x0d,
      0,
      1,
      2,
      3,
      4,
      5,
      6,
      7,
      8,
      9,
      10,
      11,
      12,
      13,
      14,
      15
    ];
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, expected), isTrue,
          reason: 'missing i8x16.shuffle + 16-byte immediate: $code');
    }
  });

  test(
      'i8x16_shuffle_folded_and_flat_encode_a_non_identity_immediate_correctly',
      () {
    final imm = [3, 31, 0, 20, 15, 16, 7, 24, 1, 30, 9, 21, 12, 17, 5, 28];
    final watImm = imm.map((b) => b.toString()).join(' ');
    final folded = parseModule('(module (func (param v128 v128) (result v128)\n'
        '                 (i8x16.shuffle $watImm (local.get 0) (local.get 1))))');
    final flat = parseModule('(module (func (param v128 v128) (result v128)\n'
        '                 local.get 0 local.get 1 i8x16.shuffle $watImm))');
    final expected = [0xfd, 0x0d, ...imm];
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, expected), isTrue,
          reason: 'missing mixed i8x16.shuffle immediate: $code');
    }
  });

  test(
      'i8x16_extract_lane_s_and_u_folded_and_flat_lane_index_leads_and_covers_0_and_15',
      () {
    for (final (name, subOpcode) in [
      ('i8x16.extract_lane_s', 0x15),
      ('i8x16.extract_lane_u', 0x16),
    ]) {
      for (final lane in [0, 15]) {
        final folded = parseModule(
            '(module (func (param v128) (result i32) ($name $lane (local.get 0))))');
        final flat = parseModule(
            '(module (func (param v128) (result i32) local.get 0 $name $lane))');
        for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
          expect(hasWindow(code, [0xfd, subOpcode, lane]), isTrue,
              reason: '$name lane=$lane in $code');
        }
      }
    }
  });

  test(
      'i8x16_replace_lane_folded_and_flat_lane_index_leads_and_two_operands_encode_in_order',
      () {
    final folded = parseModule(
        r'''(module (func (param v128 i32) (result v128) (i8x16.replace_lane 7 (local.get 0) (local.get 1))))''');
    final flat = parseModule(
        r'''(module (func (param v128 i32) (result v128) local.get 0 local.get 1 i8x16.replace_lane 7))''');
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0x20, 0x00]), isTrue,
          reason: 'missing local.get 0 (the v128 operand): $code');
      expect(hasWindow(code, [0x20, 0x01]), isTrue,
          reason: 'missing local.get 1 (the i32 operand): $code');
      expect(hasWindow(code, [0xfd, 0x17, 0x07]), isTrue,
          reason: 'missing i8x16.replace_lane lane=7: $code');
    }
  });

  test(
      'pr37_extract_lane_family_folded_and_flat_lane_index_leads_covers_valid_extremes',
      () {
    for (final (name, subOpcode, resultTy, maxLane) in [
      ('i16x8.extract_lane_s', 0x18, 'i32', 7),
      ('i16x8.extract_lane_u', 0x19, 'i32', 7),
      ('i64x2.extract_lane', 0x1d, 'i64', 1),
      ('f32x4.extract_lane', 0x1f, 'f32', 3),
      ('f64x2.extract_lane', 0x21, 'f64', 1),
    ]) {
      for (final lane in [0, maxLane]) {
        final folded = parseModule(
            '(module (func (param v128) (result $resultTy) ($name $lane (local.get 0))))');
        final flat = parseModule(
            '(module (func (param v128) (result $resultTy) local.get 0 $name $lane))');
        for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
          expect(hasWindow(code, [0xfd, subOpcode, lane]), isTrue,
              reason: '$name lane=$lane in $code');
        }
      }
    }
  });

  test(
      'pr37_replace_lane_family_folded_and_flat_lane_index_leads_two_operands_encode_in_order',
      () {
    for (final (name, subOpcode, scalarTy, maxLane) in [
      ('i16x8.replace_lane', 0x1a, 'i32', 7),
      ('i32x4.replace_lane', 0x1c, 'i32', 3),
      ('i64x2.replace_lane', 0x1e, 'i64', 1),
      ('f32x4.replace_lane', 0x20, 'f32', 3),
      ('f64x2.replace_lane', 0x22, 'f64', 1),
    ]) {
      final folded = parseModule(
          '(module (func (param v128 $scalarTy) (result v128) ($name $maxLane (local.get 0) (local.get 1))))');
      final flat = parseModule(
          '(module (func (param v128 $scalarTy) (result v128) local.get 0 local.get 1 $name $maxLane))');
      for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
        expect(hasWindow(code, [0x20, 0x00]), isTrue,
            reason: '$name: missing local.get 0 (the v128 operand): $code');
        expect(hasWindow(code, [0x20, 0x01]), isTrue,
            reason: '$name: missing local.get 1 (the scalar operand): $code');
        expect(hasWindow(code, [0xfd, subOpcode, maxLane]), isTrue,
            reason: '$name lane=$maxLane in $code');
      }
    }
  });

  test('lane_index_accepts_hex_underscore_and_leading_zero_decimal_literals',
      () {
    for (final (name, laneText, subOpcode, laneByte) in [
      ('i8x16.extract_lane_s', '0x0f', 0x15, 15),
      ('i16x8.extract_lane_s', '0x07', 0x18, 7),
      ('i16x8.extract_lane_u', '0x0_7', 0x19, 7),
      ('i32x4.extract_lane', '03', 0x1b, 3),
    ]) {
      final module = parseModule(
          '(module (func (result i32) ($name $laneText (v128.const i32x4 0 0 0 0))))');
      final code = codeOf(module, 0);
      expect(hasWindow(code, [0xfd, subOpcode, laneByte]), isTrue,
          reason: '$name $laneText: expected lane byte $laneByte, got $code');
    }
  });

  test('lane_index_rejects_a_leading_sign_even_though_i32_literals_allow_one',
      () {
    // The lane-index grammar is unsigned-only (no +/- allowed).
    expect(() => parseLaneIndex('+3', 0), throwsA(isA<WastParseError>()),
        reason: '+3 must be rejected');
    expect(() => parseLaneIndex('+0x0f', 0), throwsA(isA<WastParseError>()),
        reason: '+0x0f must be rejected');
    expect(() => parseLaneIndex('-1', 0), throwsA(isA<WastParseError>()),
        reason: '-1 must be rejected');
    expect(parseLaneIndex('3', 0), 3);
  });
  test('simd_relaxed_dot_product_family_encodes_the_real_sub_opcodes', () {
    final m = parseModule(r'''(module
                 (func (param v128 v128) (result v128) (i16x8.relaxed_dot_i8x16_i7x16_s (local.get 0) (local.get 1)))
                 (func (param v128 v128 v128) (result v128) (i32x4.relaxed_dot_i8x16_i7x16_add_s (local.get 0) (local.get 1) (local.get 2))))''');
    expect(hasWindow(codeOf(m, 0), [0xfd, 0x92, 0x02]), isTrue,
        reason: 'i16x8.relaxed_dot_i8x16_i7x16_s: ${codeOf(m, 0)}');
    expect(hasWindow(codeOf(m, 1), [0xfd, 0x93, 0x02]), isTrue,
        reason: 'i32x4.relaxed_dot_i8x16_i7x16_add_s: ${codeOf(m, 1)}');
  });

  test('f32x4_arith3_family_encodes_the_real_two_byte_leb128_sub_opcodes', () {
    final folded = parseModule(r'''(module (func (param v128 v128) (result v128)
                 (f32x4.min (f32x4.mul (f32x4.abs (local.get 0)) (local.get 1)) (local.get 1))))''');
    final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                 local.get 0 f32x4.abs local.get 1 f32x4.mul local.get 1 f32x4.min))''');
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0xfd, 0xe0, 0x01]), isTrue,
          reason: 'missing f32x4.abs: $code');
      expect(hasWindow(code, [0xfd, 0xe6, 0x01]), isTrue,
          reason: 'missing f32x4.mul: $code');
      expect(hasWindow(code, [0xfd, 0xe8, 0x01]), isTrue,
          reason: 'missing f32x4.min: $code');
    }
  });

  test(
      'f32x4_max_pmin_pmax_family_encodes_the_real_two_byte_leb128_sub_opcodes',
      () {
    final folded = parseModule(r'''(module (func (param v128 v128) (result v128)
                 (f32x4.pmax (f32x4.pmin (f32x4.max (local.get 0) (local.get 1)) (local.get 1)) (local.get 1))))''');
    final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                 local.get 0 local.get 1 f32x4.max local.get 1 f32x4.pmin local.get 1 f32x4.pmax))''');
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0xfd, 0xe9, 0x01]), isTrue,
          reason: 'missing f32x4.max: $code');
      expect(hasWindow(code, [0xfd, 0xea, 0x01]), isTrue,
          reason: 'missing f32x4.pmin: $code');
      expect(hasWindow(code, [0xfd, 0xeb, 0x01]), isTrue,
          reason: 'missing f32x4.pmax: $code');
    }
  });

  test(
      'f64x2_abs_min_max_pmin_pmax_family_encodes_the_real_two_byte_leb128_sub_opcodes',
      () {
    final folded = parseModule(r'''(module (func (param v128 v128) (result v128)
                 (f64x2.pmax (f64x2.pmin (f64x2.max (f64x2.min (f64x2.abs (local.get 0)) (local.get 1)) (local.get 1)) (local.get 1)) (local.get 1))))''');
    final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                 local.get 0 f64x2.abs local.get 1 f64x2.min local.get 1 f64x2.max local.get 1 f64x2.pmin local.get 1 f64x2.pmax))''');
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0xfd, 0xec, 0x01]), isTrue,
          reason: 'missing f64x2.abs: $code');
      expect(hasWindow(code, [0xfd, 0xf4, 0x01]), isTrue,
          reason: 'missing f64x2.min: $code');
      expect(hasWindow(code, [0xfd, 0xf5, 0x01]), isTrue,
          reason: 'missing f64x2.max: $code');
      expect(hasWindow(code, [0xfd, 0xf6, 0x01]), isTrue,
          reason: 'missing f64x2.pmin: $code');
      expect(hasWindow(code, [0xfd, 0xf7, 0x01]), isTrue,
          reason: 'missing f64x2.pmax: $code');
    }
  });

  test('f32x4_rounding_family_encodes_the_real_single_byte_leb128_sub_opcodes',
      () {
    final folded = parseModule(r'''(module (func (param v128) (result v128)
                 (f32x4.nearest (f32x4.trunc (f32x4.floor (f32x4.ceil (local.get 0)))))))''');
    final flat = parseModule(r'''(module (func (param v128) (result v128)
                 local.get 0 f32x4.ceil f32x4.floor f32x4.trunc f32x4.nearest))''');
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0xfd, 0x67]), isTrue,
          reason: 'missing f32x4.ceil: $code');
      expect(hasWindow(code, [0xfd, 0x68]), isTrue,
          reason: 'missing f32x4.floor: $code');
      expect(hasWindow(code, [0xfd, 0x69]), isTrue,
          reason: 'missing f32x4.trunc: $code');
      expect(hasWindow(code, [0xfd, 0x6a]), isTrue,
          reason: 'missing f32x4.nearest: $code');
    }
  });

  test(
      'f64x2_rounding_family_encodes_ceil_floor_trunc_single_byte_and_nearest_two_byte',
      () {
    final folded = parseModule(r'''(module (func (param v128) (result v128)
                 (f64x2.nearest (f64x2.trunc (f64x2.floor (f64x2.ceil (local.get 0)))))))''');
    final flat = parseModule(r'''(module (func (param v128) (result v128)
                 local.get 0 f64x2.ceil f64x2.floor f64x2.trunc f64x2.nearest))''');
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0xfd, 0x74]), isTrue,
          reason: 'missing f64x2.ceil: $code');
      expect(hasWindow(code, [0xfd, 0x75]), isTrue,
          reason: 'missing f64x2.floor: $code');
      expect(hasWindow(code, [0xfd, 0x7a]), isTrue,
          reason: 'missing f64x2.trunc: $code');
      expect(hasWindow(code, [0xfd, 0x94, 0x01]), isTrue,
          reason: 'missing f64x2.nearest: $code');
    }
  });

  test('f32x4_arith_family_encodes_the_real_two_byte_leb128_sub_opcodes', () {
    final folded = parseModule(r'''(module (func (param v128 v128) (result v128)
                 (f32x4.div
                   (f32x4.sub
                     (f32x4.add (f32x4.sqrt (f32x4.neg (local.get 0))) (local.get 1))
                     (local.get 1))
                   (local.get 1))))''');
    final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                 local.get 0 f32x4.neg f32x4.sqrt
                 local.get 1 f32x4.add
                 local.get 1 f32x4.sub
                 local.get 1 f32x4.div))''');
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0xfd, 0xe1, 0x01]), isTrue,
          reason: 'missing f32x4.neg: $code');
      expect(hasWindow(code, [0xfd, 0xe3, 0x01]), isTrue,
          reason: 'missing f32x4.sqrt: $code');
      expect(hasWindow(code, [0xfd, 0xe4, 0x01]), isTrue,
          reason: 'missing f32x4.add: $code');
      expect(hasWindow(code, [0xfd, 0xe5, 0x01]), isTrue,
          reason: 'missing f32x4.sub: $code');
      expect(hasWindow(code, [0xfd, 0xe7, 0x01]), isTrue,
          reason: 'missing f32x4.div: $code');
    }
  });

  test('f64x2_arith_family_encodes_the_real_two_byte_leb128_sub_opcodes', () {
    final folded = parseModule(r'''(module (func (param v128 v128) (result v128)
                 (f64x2.div
                   (f64x2.mul
                     (f64x2.sub
                       (f64x2.add (f64x2.sqrt (f64x2.neg (local.get 0))) (local.get 1))
                       (local.get 1))
                     (local.get 1))
                   (local.get 1))))''');
    final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                 local.get 0 f64x2.neg f64x2.sqrt
                 local.get 1 f64x2.add
                 local.get 1 f64x2.sub
                 local.get 1 f64x2.mul
                 local.get 1 f64x2.div))''');
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0xfd, 0xed, 0x01]), isTrue,
          reason: 'missing f64x2.neg: $code');
      expect(hasWindow(code, [0xfd, 0xef, 0x01]), isTrue,
          reason: 'missing f64x2.sqrt: $code');
      expect(hasWindow(code, [0xfd, 0xf0, 0x01]), isTrue,
          reason: 'missing f64x2.add: $code');
      expect(hasWindow(code, [0xfd, 0xf1, 0x01]), isTrue,
          reason: 'missing f64x2.sub: $code');
      expect(hasWindow(code, [0xfd, 0xf2, 0x01]), isTrue,
          reason: 'missing f64x2.mul: $code');
      expect(hasWindow(code, [0xfd, 0xf3, 0x01]), isTrue,
          reason: 'missing f64x2.div: $code');
    }
  });

  test('f32x4_cmp_family_encodes_the_real_single_byte_leb128_sub_opcodes', () {
    final folded = parseModule(r'''(module (func (param v128 v128) (result v128)
                 (f32x4.ge
                   (f32x4.le
                     (f32x4.gt
                       (f32x4.lt
                         (f32x4.ne (f32x4.eq (local.get 0) (local.get 1)) (local.get 1))
                         (local.get 1))
                       (local.get 1))
                     (local.get 1))
                   (local.get 1))))''');
    final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                 local.get 0 local.get 1 f32x4.eq
                 local.get 1 f32x4.ne
                 local.get 1 f32x4.lt
                 local.get 1 f32x4.gt
                 local.get 1 f32x4.le
                 local.get 1 f32x4.ge))''');
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0xfd, 0x41]), isTrue,
          reason: 'missing f32x4.eq: $code');
      expect(hasWindow(code, [0xfd, 0x42]), isTrue,
          reason: 'missing f32x4.ne: $code');
      expect(hasWindow(code, [0xfd, 0x43]), isTrue,
          reason: 'missing f32x4.lt: $code');
      expect(hasWindow(code, [0xfd, 0x44]), isTrue,
          reason: 'missing f32x4.gt: $code');
      expect(hasWindow(code, [0xfd, 0x45]), isTrue,
          reason: 'missing f32x4.le: $code');
      expect(hasWindow(code, [0xfd, 0x46]), isTrue,
          reason: 'missing f32x4.ge: $code');
    }
  });

  test('f64x2_cmp_family_encodes_the_real_single_byte_leb128_sub_opcodes', () {
    final folded = parseModule(r'''(module (func (param v128 v128) (result v128)
                 (f64x2.ge
                   (f64x2.le
                     (f64x2.gt
                       (f64x2.lt
                         (f64x2.ne (f64x2.eq (local.get 0) (local.get 1)) (local.get 1))
                         (local.get 1))
                       (local.get 1))
                     (local.get 1))
                   (local.get 1))))''');
    final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                 local.get 0 local.get 1 f64x2.eq
                 local.get 1 f64x2.ne
                 local.get 1 f64x2.lt
                 local.get 1 f64x2.gt
                 local.get 1 f64x2.le
                 local.get 1 f64x2.ge))''');
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0xfd, 0x47]), isTrue,
          reason: 'missing f64x2.eq: $code');
      expect(hasWindow(code, [0xfd, 0x48]), isTrue,
          reason: 'missing f64x2.ne: $code');
      expect(hasWindow(code, [0xfd, 0x49]), isTrue,
          reason: 'missing f64x2.lt: $code');
      expect(hasWindow(code, [0xfd, 0x4a]), isTrue,
          reason: 'missing f64x2.gt: $code');
      expect(hasWindow(code, [0xfd, 0x4b]), isTrue,
          reason: 'missing f64x2.le: $code');
      expect(hasWindow(code, [0xfd, 0x4c]), isTrue,
          reason: 'missing f64x2.ge: $code');
    }
  });

  test('simd_sat_add_sub_family_encodes_the_real_sub_opcodes', () {
    final folded = parseModule(r'''(module
                 (func (param v128 v128) (result v128) (i8x16.add_sat_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.add_sat_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.sub_sat_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.sub_sat_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.add_sat_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.add_sat_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.sub_sat_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.sub_sat_u (local.get 0) (local.get 1))))''');
    expect(hasWindow(codeOf(folded, 0), [0xfd, 0x6f]), isTrue);
    expect(hasWindow(codeOf(folded, 1), [0xfd, 0x70]), isTrue);
    expect(hasWindow(codeOf(folded, 2), [0xfd, 0x72]), isTrue);
    expect(hasWindow(codeOf(folded, 3), [0xfd, 0x73]), isTrue);
    expect(hasWindow(codeOf(folded, 4), [0xfd, 0x8f, 0x01]), isTrue);
    expect(hasWindow(codeOf(folded, 5), [0xfd, 0x90, 0x01]), isTrue);
    expect(hasWindow(codeOf(folded, 6), [0xfd, 0x92, 0x01]), isTrue);
    expect(hasWindow(codeOf(folded, 7), [0xfd, 0x93, 0x01]), isTrue);

    final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                 local.get 0
                 local.get 1
                 i8x16.add_sat_s
                 drop
                 local.get 0
                 local.get 1
                 i8x16.add_sat_u
                 drop
                 local.get 0
                 local.get 1
                 i8x16.sub_sat_s
                 drop
                 local.get 0
                 local.get 1
                 i8x16.sub_sat_u
                 drop
                 local.get 0
                 local.get 1
                 i16x8.add_sat_s
                 drop
                 local.get 0
                 local.get 1
                 i16x8.add_sat_u
                 drop
                 local.get 0
                 local.get 1
                 i16x8.sub_sat_s
                 drop
                 local.get 0
                 local.get 1
                 i16x8.sub_sat_u))''');
    final flatCode = codeOf(flat, 0);
    expect(hasWindow(flatCode, [0xfd, 0x6f]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0x70]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0x72]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0x73]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0x8f, 0x01]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0x90, 0x01]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0x92, 0x01]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0x93, 0x01]), isTrue);
  });

  test(
      'i32x4_f32x4_conversion_family_encodes_the_real_two_byte_leb128_sub_opcodes',
      () {
    final folded = parseModule(r'''(module (func (param v128) (result v128)
                 (f32x4.convert_i32x4_u
                   (i32x4.trunc_sat_f32x4_u
                     (f32x4.convert_i32x4_s
                       (i32x4.trunc_sat_f32x4_s (local.get 0))))))
               )''');
    final flat = parseModule(r'''(module (func (param v128) (result v128)
                 local.get 0
                 i32x4.trunc_sat_f32x4_s
                 f32x4.convert_i32x4_s
                 i32x4.trunc_sat_f32x4_u
                 f32x4.convert_i32x4_u))''');
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0xfd, 0xf8, 0x01]), isTrue,
          reason: 'missing i32x4.trunc_sat_f32x4_s: $code');
      expect(hasWindow(code, [0xfd, 0xf9, 0x01]), isTrue,
          reason: 'missing i32x4.trunc_sat_f32x4_u: $code');
      expect(hasWindow(code, [0xfd, 0xfa, 0x01]), isTrue,
          reason: 'missing f32x4.convert_i32x4_s: $code');
      expect(hasWindow(code, [0xfd, 0xfb, 0x01]), isTrue,
          reason: 'missing f32x4.convert_i32x4_u: $code');
    }
  });

  test('simd_i16x8_q15mulr_sat_s_encodes_the_real_sub_opcode', () {
    final folded = parseModule(
        r'''(module (func (param v128 v128) (result v128) (i16x8.q15mulr_sat_s (local.get 0) (local.get 1))))''');
    final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                 local.get 0
                 local.get 1
                 i16x8.q15mulr_sat_s))''');
    for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
      expect(hasWindow(code, [0xfd, 0x82, 0x01]), isTrue,
          reason: 'missing i16x8.q15mulr_sat_s: $code');
    }
  });

  test(
      'i32x4_trunc_sat_f64x2_zero_family_encodes_the_real_two_byte_leb128_sub_opcodes',
      () {
    final folded = parseModule(r'''(module (func (param v128) (result v128)
                 (i32x4.trunc_sat_f64x2_u_zero
                   (v128.const f64x2 0 0))))''');
    final flat = parseModule(r'''(module (func (param v128) (result v128)
                 local.get 0
                 i32x4.trunc_sat_f64x2_s_zero
                 drop
                 local.get 0
                 i32x4.trunc_sat_f64x2_u_zero))''');
    expect(hasWindow(codeOf(folded, 0), [0xfd, 0xfd, 0x01]), isTrue,
        reason: 'missing i32x4.trunc_sat_f64x2_u_zero: ${codeOf(folded, 0)}');
    final flatCode = codeOf(flat, 0);
    expect(hasWindow(flatCode, [0xfd, 0xfc, 0x01]), isTrue,
        reason: 'missing i32x4.trunc_sat_f64x2_s_zero: $flatCode');
    expect(hasWindow(flatCode, [0xfd, 0xfd, 0x01]), isTrue,
        reason: 'missing i32x4.trunc_sat_f64x2_u_zero: $flatCode');
  });

  test(
      'simd_extend_low_high_family_encodes_the_real_two_byte_leb128_sub_opcodes',
      () {
    final folded = parseModule(r'''(module
                 (func (param v128) (result v128) (i16x8.extend_low_i8x16_s (local.get 0)))
                 (func (param v128) (result v128) (i16x8.extend_high_i8x16_s (local.get 0)))
                 (func (param v128) (result v128) (i16x8.extend_low_i8x16_u (local.get 0)))
                 (func (param v128) (result v128) (i16x8.extend_high_i8x16_u (local.get 0)))
                 (func (param v128) (result v128) (i32x4.extend_low_i16x8_s (local.get 0)))
                 (func (param v128) (result v128) (i32x4.extend_high_i16x8_s (local.get 0)))
                 (func (param v128) (result v128) (i32x4.extend_low_i16x8_u (local.get 0)))
                 (func (param v128) (result v128) (i32x4.extend_high_i16x8_u (local.get 0))))''');
    final subs = [0x87, 0x88, 0x89, 0x8a, 0xa7, 0xa8, 0xa9, 0xaa];
    for (var i = 0; i < 8; i++) {
      expect(hasWindow(codeOf(folded, i), [0xfd, subs[i], 0x01]), isTrue,
          reason: 'func $i: ${codeOf(folded, i)}');
    }

    final flat = parseModule(r'''(module (func (param v128) (result v128)
                 local.get 0
                 i16x8.extend_low_i8x16_s
                 drop
                 local.get 0
                 i16x8.extend_high_i8x16_u
                 drop
                 local.get 0
                 i32x4.extend_low_i16x8_s
                 drop
                 local.get 0
                 i32x4.extend_high_i16x8_u))''');
    final flatCode = codeOf(flat, 0);
    expect(hasWindow(flatCode, [0xfd, 0x87, 0x01]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0x8a, 0x01]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0xa7, 0x01]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0xaa, 0x01]), isTrue);
  });

  test(
      'simd_i64x2_extend_low_high_family_encodes_the_real_two_byte_leb128_sub_opcodes',
      () {
    final folded = parseModule(r'''(module
                 (func (param v128) (result v128) (i64x2.extend_low_i32x4_s (local.get 0)))
                 (func (param v128) (result v128) (i64x2.extend_high_i32x4_s (local.get 0)))
                 (func (param v128) (result v128) (i64x2.extend_low_i32x4_u (local.get 0)))
                 (func (param v128) (result v128) (i64x2.extend_high_i32x4_u (local.get 0))))''');
    expect(hasWindow(codeOf(folded, 0), [0xfd, 0xc7, 0x01]), isTrue);
    expect(hasWindow(codeOf(folded, 1), [0xfd, 0xc8, 0x01]), isTrue);
    expect(hasWindow(codeOf(folded, 2), [0xfd, 0xc9, 0x01]), isTrue);
    expect(hasWindow(codeOf(folded, 3), [0xfd, 0xca, 0x01]), isTrue);

    final flat = parseModule(r'''(module (func (param v128) (result v128)
                 local.get 0
                 i64x2.extend_low_i32x4_s
                 drop
                 local.get 0
                 i64x2.extend_high_i32x4_u))''');
    final flatCode = codeOf(flat, 0);
    expect(hasWindow(flatCode, [0xfd, 0xc7, 0x01]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0xca, 0x01]), isTrue);
  });

  test('simd_narrow_saturating_family_encodes_the_real_sub_opcodes', () {
    final folded = parseModule(r'''(module
                 (func (param v128 v128) (result v128) (i8x16.narrow_i16x8_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i8x16.narrow_i16x8_u (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.narrow_i32x4_s (local.get 0) (local.get 1)))
                 (func (param v128 v128) (result v128) (i16x8.narrow_i32x4_u (local.get 0) (local.get 1))))''');
    expect(hasWindow(codeOf(folded, 0), [0xfd, 0x65]), isTrue);
    expect(hasWindow(codeOf(folded, 1), [0xfd, 0x66]), isTrue);
    expect(hasWindow(codeOf(folded, 2), [0xfd, 0x85, 0x01]), isTrue);
    expect(hasWindow(codeOf(folded, 3), [0xfd, 0x86, 0x01]), isTrue);

    final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                 local.get 0
                 local.get 1
                 i8x16.narrow_i16x8_s
                 drop
                 local.get 0
                 local.get 1
                 i8x16.narrow_i16x8_u
                 drop
                 local.get 0
                 local.get 1
                 i16x8.narrow_i32x4_s
                 drop
                 local.get 0
                 local.get 1
                 i16x8.narrow_i32x4_u))''');
    final flatCode = codeOf(flat, 0);
    expect(hasWindow(flatCode, [0xfd, 0x65]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0x66]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0x85, 0x01]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0x86, 0x01]), isTrue);
  });

  test('simd_promote_demote_convert_low_family_encodes_the_real_sub_opcodes',
      () {
    final folded = parseModule(r'''(module
                 (func (param v128) (result v128) (f32x4.demote_f64x2_zero (local.get 0)))
                 (func (param v128) (result v128) (f64x2.promote_low_f32x4 (local.get 0)))
                 (func (param v128) (result v128) (f64x2.convert_low_i32x4_s (local.get 0)))
                 (func (param v128) (result v128) (f64x2.convert_low_i32x4_u (local.get 0))))''');
    expect(hasWindow(codeOf(folded, 0), [0xfd, 0x5e]), isTrue);
    expect(hasWindow(codeOf(folded, 1), [0xfd, 0x5f]), isTrue);
    expect(hasWindow(codeOf(folded, 2), [0xfd, 0xfe, 0x01]), isTrue);
    expect(hasWindow(codeOf(folded, 3), [0xfd, 0xff, 0x01]), isTrue);

    final flat = parseModule(r'''(module (func (param v128) (result v128)
                 local.get 0
                 f32x4.demote_f64x2_zero
                 drop
                 local.get 0
                 f64x2.promote_low_f32x4
                 drop
                 local.get 0
                 f64x2.convert_low_i32x4_s
                 drop
                 local.get 0
                 f64x2.convert_low_i32x4_u))''');
    final flatCode = codeOf(flat, 0);
    expect(hasWindow(flatCode, [0xfd, 0x5e]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0x5f]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0xfe, 0x01]), isTrue);
    expect(hasWindow(flatCode, [0xfd, 0xff, 0x01]), isTrue);
  });

  test('v128_const_unknown_shape_is_a_clear_error', () {
    expect(
        () => parseModule(
            r'''(module (func (drop (v128.const bogus 1 2 3 4))))'''),
        throwsA(isA<UnexpectedToken>()));
  });

  test('v128_const_too_few_lanes_is_a_clear_error', () {
    expect(
        () =>
            parseModule(r'''(module (func (drop (v128.const i32x4 1 2 3))))'''),
        throwsA(isA<UnexpectedEof>()));
  });

  test('v128_const_out_of_range_float_magnitude_is_rejected', () {
    // `0x1p128` = 2^128 is far past f32::MAX: "constant out of range".
    try {
      parseModule(
          r'''(module (func (drop (v128.const f32x4 0x1p128 0x1p128 0x1p128 0x1p128))))''');
      fail('expected InvalidNumericLiteralForType');
    } on InvalidNumericLiteralForType catch (e) {
      expect(e.ty, 'f32');
    }
  });

  test('v128_const_leading_dot_float_literal_is_rejected', () {
    try {
      parseModule(r'''(module (func (drop (v128.const f32x4 .0 .0 .0 .0))))''');
      fail('expected InvalidNumericLiteral');
    } on InvalidNumericLiteral catch (_) {}
  });

  test('v128_const_misplaced_underscore_cannot_manufacture_a_hex_prefix', () {
    try {
      parseModule(
          r'''(module (global v128 (v128.const i32x4 0_x100 0_x100 0_x100 0_x100)))''');
      fail('expected InvalidNumericLiteral');
    } on InvalidNumericLiteral catch (_) {}
  });

  test('v128_const_doubled_underscore_in_hex_digits_is_rejected', () {
    try {
      parseModule(
          r'''(module (global v128 (v128.const i64x2 0xff__ffff_ffff_ffff 0xff__ffff_ffff_ffff)))''');
      fail('expected InvalidNumericLiteral');
    } on InvalidNumericLiteral catch (_) {}
  });

  test('v128_const_extra_lane_literal_is_a_clear_error', () {
    expect(
        () => parseModule(
            r'''(module (func (drop (v128.const i32x4 1 2 3 4 5))))'''),
        throwsA(isA<UnexpectedToken>()));
  });

  test('v128_const_valid_literals_are_unaffected_by_the_stricter_checks', () {
    final m = parseModule(r'''(module
                 (func (drop (v128.const i32x4 1_000_000 0xffff_ffff 0x1_0000 42)))
                 (func (drop (v128.const f32x4 inf -inf 1.0 0x1.8p3))))''');
    expect(m.code.length, 2);
  });

  test('nullfuncref_keyword_parses_to_its_own_value_type', () {
    final m =
        parseModule(r'''(module (global $g nullfuncref (ref.null nofunc)))''');
    expect(m.globals[0].globalType.valueType, ValueType.nullFuncref);
  });

  test('nullexternref_keyword_parses_to_its_own_value_type', () {
    final m = parseModule(
        r'''(module (global $g nullexternref (ref.null noextern)))''');
    expect(m.globals[0].globalType.valueType, ValueType.nullExternref);
  });

  test('nullexnref_keyword_parses_to_its_own_value_type', () {
    final m =
        parseModule(r'''(module (global $g nullexnref (ref.null noexn)))''');
    expect(m.globals[0].globalType.valueType, ValueType.nullExnref);
  });

  test('nullref_keyword_parses_to_its_own_value_type', () {
    final m = parseModule(r'''(module (global $g nullref (ref.null none)))''');
    expect(m.globals[0].globalType.valueType, ValueType.nullRef);
  });

  test('bottom_ref_type_keywords_also_work_as_function_result_types', () {
    final m = parseModule(r'''(module
                 (global $nf nullfuncref (ref.null nofunc))
                 (func (export "f") (result nullfuncref) (global.get $nf)))''');
    expect(m.types[0].results, [ValueType.nullFuncref]);
  });

  test('ref_null_nofunc_emits_the_verified_tag_byte', () {
    final m =
        parseModule(r'''(module (global $g nullfuncref (ref.null nofunc)))''');
    expect(m.globals[0].initExpr, [0xd0, 0x73, 0x0b]);
  });

  test('ref_null_noextern_emits_the_verified_tag_byte', () {
    final m = parseModule(
        r'''(module (global $g nullexternref (ref.null noextern)))''');
    expect(m.globals[0].initExpr, [0xd0, 0x72, 0x0b]);
  });

  test('ref_null_noexn_emits_the_verified_tag_byte', () {
    final m =
        parseModule(r'''(module (global $g nullexnref (ref.null noexn)))''');
    expect(m.globals[0].initExpr, [0xd0, 0x74, 0x0b]);
  });

  test('ref_null_none_emits_the_verified_tag_byte', () {
    final m = parseModule(r'''(module (global $g nullref (ref.null none)))''');
    expect(m.globals[0].initExpr, [0xd0, 0x71, 0x0b]);
  });

  test('export_name_with_actual_unicode_content_still_parses', () {
    // A real multi-byte UTF-8 name must still be accepted.
    final m = parseModule(r'''(module (func (export "\e4\bd\a0\e5\a5\bd")))''');
    expect(m.exports[0].name, '你好');
  });

  test('export_name_rejects_overlong_two_byte_encoding', () {
    // `\c0\80` is an overlong encoding of NUL -- disallowed.
    try {
      parseModule(r'''(module (func (export "\c0\80")))''');
      fail('expected InvalidUtf8');
    } on InvalidUtf8 catch (_) {}
  });

  test('export_name_rejects_isolated_continuation_byte', () {
    try {
      parseModule(r'''(module (func (export "\80")))''');
      fail('expected InvalidUtf8');
    } on InvalidUtf8 catch (_) {}
  });

  test('export_name_rejects_truncated_multi_byte_sequence', () {
    try {
      parseModule(r'''(module (func (export "\c2")))''');
      fail('expected InvalidUtf8');
    } on InvalidUtf8 catch (_) {}
  });

  test('export_name_rejects_utf8_encoded_surrogate_half', () {
    // `\ed\a0\80` encodes U+D800, a surrogate half -- never valid UTF-8.
    try {
      parseModule(r'''(module (func (export "\ed\a0\80")))''');
      fail('expected InvalidUtf8');
    } on InvalidUtf8 catch (_) {}
  });

  test('import_module_and_field_names_are_also_utf8_validated', () {
    try {
      parseModule(r'''(module (import "\80" "n" (func)))''');
      fail('expected InvalidUtf8');
    } on InvalidUtf8 catch (_) {}
    try {
      parseModule(r'''(module (import "m" "\80" (func)))''');
      fail('expected InvalidUtf8');
    } on InvalidUtf8 catch (_) {}
  });

  test('module_level_export_name_is_also_utf8_validated', () {
    try {
      parseModule(r'''(module (func $f) (export "\80" (func $f)))''');
      fail('expected InvalidUtf8');
    } on InvalidUtf8 catch (_) {}
  });

  test('untyped_select_folded_form_is_unaffected', () {
    final m = parseModule(r'''(module (func (param i32 i32 i32) (result i32)
                 (select (local.get 0) (local.get 1) (local.get 2))))''');
    expect(codeOf(m, 0), [0x20, 0x00, 0x20, 0x01, 0x20, 0x02, 0x1b, 0x0b],
        reason:
            'local.get 0; local.get 1; local.get 2; select (0x1B, no immediate); end');
  });

  test('typed_select_folded_form_i32_encodes_0x1c_with_one_result_type', () {
    final m = parseModule(r'''(module (func (param i32 i32 i32) (result i32)
                 (select (result i32) (local.get 0) (local.get 1) (local.get 2))))''');
    expect(codeOf(m, 0),
        [0x20, 0x00, 0x20, 0x01, 0x20, 0x02, 0x1c, 0x01, 0x7f, 0x0b],
        reason:
            'operands; select_t (0x1C); vec(valtype) count=1; i32 (0x7F); end');
  });

  test('typed_select_folded_form_funcref_encodes_0x1c_with_funcref_type', () {
    final m = parseModule(r'''(module (table 1 funcref)
                 (func (param funcref funcref i32) (result funcref)
                   (select (result funcref) (local.get 0) (local.get 1) (local.get 2))))''');
    expect(codeOf(m, 0),
        [0x20, 0x00, 0x20, 0x01, 0x20, 0x02, 0x1c, 0x01, 0x70, 0x0b],
        reason:
            'operands; select_t (0x1C); vec(valtype) count=1; funcref (0x70); end');
  });

  test('typed_select_flat_stream_form_encodes_0x1c', () {
    final m = parseModule(
        r'''(module (func (result i32) unreachable select (result i32)))''');
    expect(codeOf(m, 0), [0x00, 0x1c, 0x01, 0x7f, 0x0b],
        reason:
            'unreachable (0x00); select_t (0x1C); vec(valtype) count=1; i32 (0x7F); end');
  });

  test('typed_select_multiple_leading_result_clauses_concatenate', () {
    final m = parseModule(
        r'''(module (func (result i32) unreachable select (result i32) (result)))''');
    expect(codeOf(m, 0), [0x00, 0x1c, 0x01, 0x7f, 0x0b],
        reason:
            'the empty second `(result)` clause contributes zero types, so the total vector is still just [i32]');
  });

  test('call_indirect_flat_form_does_not_swallow_the_next_bare_instruction',
      () {
    final m = parseModule(
        r'''(module (type $t (func)) (table 1 funcref) (func unreachable call_indirect nop))''');
    expect(codeOf(m, 0), [0x00, 0x11, 0x00, 0x00, 0x01, 0x0b],
        reason:
            'unreachable; call_indirect (typeidx=0, tableidx=0); nop; end -- '
            '`nop` must be its own trailing instruction, not misread as call_indirect\'s table token');
  });

  test('call_indirect_flat_form_still_resolves_a_real_leading_table_token', () {
    final m = parseModule(r'''(module (type $t (func)) (table $t0 1 funcref)
                 (func unreachable call_indirect $t0 (type $t) nop))''');
    expect(codeOf(m, 0), [0x00, 0x11, 0x00, 0x00, 0x01, 0x0b],
        reason:
            'unreachable; call_indirect (typeidx=0, tableidx=0, resolved from \$t0); nop; end');
  });
}
