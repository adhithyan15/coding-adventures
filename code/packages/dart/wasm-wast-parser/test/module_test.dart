import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_wasm_types/wasm_types.dart';
import 'package:coding_adventures_wasm_wast_parser/src/errors.dart';
import 'package:coding_adventures_wasm_wast_parser/src/module.dart';
import 'package:coding_adventures_wasm_wast_parser/src/numeric.dart';
import 'package:coding_adventures_wasm_wast_parser/src/sexpr.dart';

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

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('module/empty_module_parses', (_) {
      final m = parseModule('(module)');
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
    ..add('module/func_inline_import_shorthand_desugars_to_a_real_import', (_) {
      // `(func $f (import "m" "n") (type $t))` means EXACTLY
      // `(import "m" "n" (func $f (type $t)))`.
      final m = parseModule(r'''(module
                   (type $t (func (param i32)))
                   (func $print (import "spectest" "print_i32") (type $t)))''');
      expect(m.functions.length).toEqual(0);
      expect(m.code.length).toEqual(0);
      expect(m.imports.length).toEqual(1);
      expect(m.imports[0].moduleName).toEqual('spectest');
      expect(m.imports[0].name).toEqual('print_i32');
      expect(m.imports[0].kind == ExternalKind.function).toBeTruthy();
      expect(m.imports[0].typeInfo == const ImportFunction(0)).toBeTruthy();

      return const Pass();
    })
    ..add('module/func_import_followed_by_a_real_func_resolves_both_correctly',
        (_) {
      final m = parseModule(r'''(module
                   (func $print (import "spectest" "print_i32") (param i32))
                   (func $real (export "real") (result i32) (i32.const 7))
                   (func (export "call_print") (call $print (i32.const 1))))''');
      expect(m.imports.length).toEqual(1);
      expect(m.functions.length).toEqual(2);
      expect(m.code.length).toEqual(2);
      expect(codeOf(m, 0).toList())
          .toEqual([0x41, 0x07, 0x0b]); // $real: i32.const 7; end
      // `call $print` must resolve to func-space index 0 (the import).
      expect(codeOf(m, 1).toList()).toEqual([0x41, 0x01, 0x10, 0x00, 0x0b]);
      final realExport = m.exports.firstWhere((e) => e.name == 'real');
      expect(realExport.index).toEqual(1);

      return const Pass();
    })
    ..add(
        'module/global_inline_import_shorthand_followed_by_a_real_global_resolves_both_correctly',
        (_) {
      final m = parseModule(r'''(module
                   (global (import "spectest" "global_i32") i32)
                   (global $g (export "g") i32 (i32.const 42)))''');
      expect(m.imports.length).toEqual(1);
      expect(m.imports[0].typeInfo ==
              const ImportGlobal(
                  GlobalType(valueType: ValueType.i32, mutable: false)))
          .toBeTruthy();
      expect(m.globals.length).toEqual(1);
      expect(m.globals[0].initExpr.toList())
          .toEqual([0x41, 0x2a, 0x0b]); // i32.const 42; end
      final export = m.exports.firstWhere((e) => e.name == 'g');
      expect(export.index).toEqual(1);

      return const Pass();
    })
    ..add(
        'module/named_global_inline_import_shorthand_resolves_its_type_and_index',
        (_) {
      final m = parseModule(r'''(module
                   (global $g0 (import "m" "n") i32)
                   (func (export "get") (result i32) (global.get $g0)))''');
      expect(m.imports.length).toEqual(1);
      expect(m.imports[0].typeInfo ==
              const ImportGlobal(
                  GlobalType(valueType: ValueType.i32, mutable: false)))
          .toBeTruthy();
      // `$g0` must resolve to the import's own index (0).
      expect(codeOf(m, 0).toList())
          .toEqual([0x23, 0x00, 0x0b]); // global.get 0; end

      return const Pass();
    })
    ..add(
        'module/i32_load_without_a_leading_memidx_token_keeps_the_plain_mvp_encoding',
        (_) {
      final m = parseModule(
          r'''(module (memory 1) (func (i32.load (i32.const 0))))''');
      expect(codeOf(m, 0).toList()).toEqual(
          [0x41, 0x00, 0x28, 0x00, 0x00, 0x0b]); // i32.const 0; load; end

      return const Pass();
    })
    ..add(
        'module/i32_load_with_a_leading_memidx_token_encodes_the_multi_memory_flag_and_index',
        (_) {
      final m = parseModule(r'''(module
                   (memory $mem0 1)
                   (memory $mem1 1)
                   (func (i32.load $mem1 (i32.const 0))))''');
      // i32.const 0; i32.load align=(0x40|0) offset=0 memidx=1; end
      expect(codeOf(m, 0).toList())
          .toEqual([0x41, 0x00, 0x28, 0x40, 0x00, 0x01, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/i32_store_with_offset_and_a_leading_memidx_token_orders_flag_offset_then_memidx',
        (_) {
      final m = parseModule(r'''(module
                   (memory $mem0 1)
                   (memory $mem1 1)
                   (func (i32.store $mem1 offset=8 (i32.const 0) (i32.const 1))))''');
      expect(codeOf(m, 0).toList())
          .toEqual([0x41, 0x00, 0x41, 0x01, 0x36, 0x40, 0x08, 0x01, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/memory_fill_without_a_leading_memidx_token_keeps_the_plain_mvp_encoding',
        (_) {
      final m = parseModule(
          r'''(module (memory 1) (func (memory.fill (i32.const 0) (i32.const 7) (i32.const 4))))''');
      expect(codeOf(m, 0).toList()).toEqual(
          [0x41, 0x00, 0x41, 0x07, 0x41, 0x04, 0xfc, 0x0b, 0x00, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/memory_fill_with_a_leading_memidx_token_encodes_the_real_index',
        (_) {
      final m = parseModule(r'''(module
                   (memory $mem0 1)
                   (memory $mem1 1)
                   (func (memory.fill $mem1 (i32.const 0) (i32.const 7) (i32.const 4))))''');
      expect(codeOf(m, 0).toList()).toEqual(
          [0x41, 0x00, 0x41, 0x07, 0x41, 0x04, 0xfc, 0x0b, 0x01, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/memory_init_without_a_leading_memidx_token_keeps_the_plain_mvp_encoding',
        (_) {
      final m = parseModule(r'''(module (memory 1) (data $d "hi")
                   (func (memory.init $d (i32.const 0) (i32.const 0) (i32.const 2))))''');
      expect(codeOf(m, 0).toList()).toEqual(
          [0x41, 0x00, 0x41, 0x00, 0x41, 0x02, 0xfc, 0x08, 0x00, 0x00, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/memory_init_with_a_leading_memidx_token_encodes_memidx_then_dataidx',
        (_) {
      final m = parseModule(r'''(module
                   (memory $mem0 1)
                   (memory $mem1 1)
                   (data $d "hi")
                   (func (memory.init $mem1 $d (i32.const 0) (i32.const 0) (i32.const 2))))''');
      // Binary order is dataidx THEN memidx (not text order).
      expect(codeOf(m, 0).toList()).toEqual(
          [0x41, 0x00, 0x41, 0x00, 0x41, 0x02, 0xfc, 0x08, 0x00, 0x01, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/named_mutable_global_inline_import_shorthand_resolves_correctly',
        (_) {
      final m =
          parseModule(r'''(module (global $mg (import "m" "n") (mut f64)))''');
      expect(m.imports[0].typeInfo ==
              const ImportGlobal(
                  GlobalType(valueType: ValueType.f64, mutable: true)))
          .toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/table_import_followed_by_a_real_table_resolves_both_correctly',
        (_) {
      final m = parseModule(r'''(module
                   (table (import "spectest" "table") 1 funcref)
                   (table $t 2 funcref))''');
      expect(m.imports.length).toEqual(1);
      expect(m.tables.length).toEqual(1);
      expect(m.tables[0].limits.min).toEqual(2);

      return const Pass();
    })
    ..add(
        'module/abbreviated_module_form_with_no_wrapper_parses_its_bare_fields',
        (_) {
      final m =
          parseModule(r'''(func (export "f") (result i32) (i32.const 42))''');
      expect(m.functions.length).toEqual(1);
      expect(m.exports[0].name).toEqual('f');

      return const Pass();
    })
    ..add('module/abbreviated_module_form_with_multiple_top_level_funcs', (_) {
      final m = parseModule(
          r'''(func (export "a") (result i32) (i32.const 1))(func (export "b") (result i32) (i32.const 2))''');
      expect(m.functions.length).toEqual(2);
      expect([for (final e in m.exports) e.name]).toEqual(['a', 'b']);

      return const Pass();
    })
    ..add('module/simple_add_function_encodes_expected_bytes', (_) {
      final m = parseModule(
          '(module (func (param \$a i32) (param \$b i32) (result i32) local.get \$a local.get \$b i32.add))');
      expect(m.functions.length).toEqual(1);
      expect(m.types[0] ==
              FuncType(
                  params: [ValueType.i32, ValueType.i32],
                  results: [ValueType.i32]))
          .toBeTruthy();
      expect(codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0x20, 0x01, 0x6a, 0x0b]);

      return const Pass();
    })
    ..add('module/folded_instruction_flattens_to_postfix', (_) {
      final m = parseModule(
          '(module (func (result i32) (i32.add (i32.const 1) (i32.const 2))))');
      // i32.const 1; i32.const 2; i32.add; end
      expect(codeOf(m, 0).toList())
          .toEqual([0x41, 0x01, 0x41, 0x02, 0x6a, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/declared_table_reads_its_own_reftype_not_a_hardcoded_funcref_default',
        (_) {
      final m = parseModule(
          '(module (table \$t2 2 externref) (table \$t3 3 funcref))');
      expect(m.tables[0].elementType == externRef).toBeTruthy();
      expect(m.tables[1].elementType == funcRef).toBeTruthy();

      return const Pass();
    })
    ..add('module/declared_table_accepts_each_bare_gc_reftype_atom', (_) {
      final m = parseModule('(module\n'
          '               (table \$eq 1 eqref)\n'
          '               (table \$any 1 anyref)\n'
          '               (table \$i31 1 i31ref)\n'
          '               (table \$struct 1 structref))');
      expect(m.tableConcreteElementTypes[0] == ValueType.eqref).toBeTruthy();
      expect(m.tableConcreteElementTypes[1] == ValueType.anyref).toBeTruthy();
      expect(m.tableConcreteElementTypes[2] == ValueType.i31ref).toBeTruthy();
      expect(m.tableConcreteElementTypes[3] == ValueType.structRefAny)
          .toBeTruthy();
      // None are funcref-family, so the legacy byte lands on EXTERNREF.
      for (final t in m.tables) {
        expect(t.elementType == externRef).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/declared_table_accepts_compound_ref_null_eq_and_ref_null_struct',
        (_) {
      final m = parseModule(
          '(module (table \$eq 20 (ref null eq)) (table \$struct 20 (ref null struct)))');
      expect(m.tableConcreteElementTypes[0] == ValueType.eqref).toBeTruthy();
      expect(m.tableConcreteElementTypes[1] == ValueType.structRefAny)
          .toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/declared_table_still_accepts_a_concrete_function_reference_type',
        (_) {
      final m = parseModule(
          '(module (type \$t (func)) (table \$ct 10 (ref null \$t)))');
      expect(m.tableConcreteElementTypes[0] ==
              const ValueTypeConcreteFuncRef(0))
          .toBeTruthy();
      // Funcref-family concrete types keep the FUNCREF fast-path byte.
      expect(m.tables[0].elementType == funcRef).toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/declared_funcref_and_externref_tables_are_completely_unaffected',
        (_) {
      final m = parseModule(
          '(module (table \$tf 1 funcref) (table \$te 1 externref))');
      expect(m.tables[0].elementType == funcRef).toBeTruthy();
      expect(m.tables[1].elementType == externRef).toBeTruthy();
      expect(m.tableConcreteElementTypes[0]).toBeNull();
      expect(m.tableConcreteElementTypes[1]).toBeNull();

      return const Pass();
    })
    ..add(
        'module/ref_null_eq_and_ref_null_struct_parse_as_instruction_immediates',
        (_) {
      final m = parseModule('(module\n'
          '               (func (drop (ref.null eq)))\n'
          '               (func (drop (ref.null struct))))');
      // `ref.null <heap type>` = 0xD0 + heap-type byte (0x6D/0x6B).
      expect(hasWindow(m.code[0].code, [0xd0, 0x6d])).toBeTruthy();
      expect(hasWindow(m.code[1].code, [0xd0, 0x6b])).toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/imported_table_reads_its_own_limits_and_reftype_not_a_zero_funcref_placeholder',
        (_) {
      final m =
          parseModule(r'''(module (import "m" "t" (table 3 10 externref)))''');
      final info = m.imports[0].typeInfo;
      expect(info is ImportTable).toBeTruthy();
      final tt = (info as ImportTable).tableType;
      expect(tt.elementType == externRef).toBeTruthy();
      expect(tt.limits == const Limits(min: 3, max: 10)).toBeTruthy();

      return const Pass();
    })
    ..add('module/table_limits_accept_hex_literals_with_underscore_separators',
        (_) {
      final m = parseModule('(module (table 0x10 0xffff_ffff funcref))');
      expect(m.tables[0].limits == const Limits(min: 0x10, max: 0xffffffff))
          .toBeTruthy();

      return const Pass();
    })
    ..add('module/table_i64_sets_is64', (_) {
      final m = parseModule('(module (table i64 1 funcref))');
      expect(m.tables[0].is64).toBeTruthy();
      expect(m.tables[0].limits == const Limits(min: 1)).toBeTruthy();

      return const Pass();
    })
    ..add('module/table_i64_with_max_sets_is64_and_both_limits', (_) {
      final m = parseModule('(module (table i64 1 2 funcref))');
      expect(m.tables[0].is64).toBeTruthy();
      expect(m.tables[0].limits == const Limits(min: 1, max: 2)).toBeTruthy();

      return const Pass();
    })
    ..add('module/named_table_i64_sets_is64', (_) {
      final m = parseModule('(module (table \$t i64 1 funcref))');
      expect(m.tables[0].is64).toBeTruthy();

      return const Pass();
    })
    ..add('module/plain_table_stays_is64_false', (_) {
      final m = parseModule('(module (table 1 funcref))');
      expect(m.tables[0].is64).toBeFalsy();

      return const Pass();
    })
    ..add('module/table_i64_accepts_a_value_past_u32_max', (_) {
      // Platform divergence: u64::MAX saturates to i64.max (no Dart int
      // spelling); the value stays astronomically huge either way.
      final m =
          parseModule('(module (table i64 0xffff_ffff_ffff_ffff funcref))');
      expect(m.tables[0].is64).toBeTruthy();
      expect(m.tables[0].limits.min).toEqual(0x7fffffffffffffff);

      return const Pass();
    })
    ..add('module/imported_table_i64_sets_is64', (_) {
      final m = parseModule(
          r'''(module (import "m" "t" (table i64 3 10 funcref)))''');
      final info = m.imports[0].typeInfo;
      expect(info is ImportTable).toBeTruthy();
      final tt = (info as ImportTable).tableType;
      expect(tt.is64).toBeTruthy();
      expect(tt.limits == const Limits(min: 3, max: 10)).toBeTruthy();

      return const Pass();
    })
    ..add('module/inline_import_table_i64_sets_is64', (_) {
      final m = parseModule(
          r'''(module (table $t (import "m" "t") i64 10 funcref))''');
      final info = m.imports[0].typeInfo;
      expect(info is ImportTable).toBeTruthy();
      final tt = (info as ImportTable).tableType;
      expect(tt.is64).toBeTruthy();
      expect(tt.limits == const Limits(min: 10)).toBeTruthy();

      return const Pass();
    })
    ..add('module/memory_limits_accept_hex_literals', (_) {
      final m = parseModule('(module (memory 0x1 0x2))');
      expect(m.memories[0].limits == const Limits(min: 1, max: 2)).toBeTruthy();

      return const Pass();
    })
    ..add('module/imported_table_limits_accept_hex_literals', (_) {
      final m =
          parseModule(r'''(module (import "m" "t" (table 0x10 funcref)))''');
      final info = m.imports[0].typeInfo;
      expect(info is ImportTable).toBeTruthy();
      final tt = (info as ImportTable).tableType;
      expect(tt.limits == const Limits(min: 0x10)).toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/memory_size_and_grow_default_to_memory_zero_when_no_index_is_given',
        (_) {
      final m =
          parseModule('(module (memory 1) (func (result i32) (memory.size)))');
      expect(codeOf(m, 0).toList())
          .toEqual([0x3f, 0x00, 0x0b]); // memory.size memidx=0; end

      return const Pass();
    })
    ..add('module/memory_grow_resolves_a_named_memory_index_in_folded_form',
        (_) {
      final m = parseModule('(module (memory \$mem0 1) (memory \$mem1 1) '
          '(func (param i32) (result i32) (memory.grow \$mem1 (local.get 0))))');
      // local.get 0; memory.grow memidx=1; end
      expect(codeOf(m, 0).toList()).toEqual([0x20, 0x00, 0x40, 0x01, 0x0b]);

      return const Pass();
    })
    ..add('module/memory_size_resolves_a_numeric_memory_index_in_folded_form',
        (_) {
      final m = parseModule(
          '(module (memory 1) (memory 1) (func (result i32) (memory.size 1)))');
      expect(codeOf(m, 0).toList())
          .toEqual([0x3f, 0x01, 0x0b]); // memory.size memidx=1; end

      return const Pass();
    })
    ..add('module/empty_and_single_result_blocktypes_are_unchanged', (_) {
      final empty = parseModule('(module (func (block (nop))))');
      // block 0x40; nop; end (block); end (func)
      expect(codeOf(empty, 0).toList()).toEqual([0x02, 0x40, 0x01, 0x0b, 0x0b]);

      final singleResult = parseModule(
          '(module (func (result i32) (block (result i32) (i32.const 1))))');
      // block 0x7F (single i32 result); i32.const 1; end; end
      expect(codeOf(singleResult, 0).toList())
          .toEqual([0x02, 0x7f, 0x41, 0x01, 0x0b, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/param_only_block_encodes_a_deduped_type_index_and_body_position_is_correct',
        (_) {
      final m = parseModule(
          '(module (func (param i32) (result i32) (local.get 0) (block (param i32) (drop))))');
      expect(m.types.length).toEqual(2);
      expect(m.types[1] == FuncType(params: [ValueType.i32], results: []))
          .toBeTruthy();
      // local.get 0; block <type_idx=1 as SLEB128>; drop; end; end
      expect(codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0x02, 0x01, 0x1a, 0x0b, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/param_and_multi_result_block_dedupes_against_an_identical_later_block',
        (_) {
      final m = parseModule('(module (func (param f32) (result i32 i64)\n'
          '                 (block (param) (result i32 i64) (i32.const 1) (i64.const 2))\n'
          '                 (drop) (drop)\n'
          '                 (block (result i32 i64) (i32.const 3) (i64.const 4))))');
      expect(m.types.length).toEqual(2);
      expect(m.types[1] ==
              FuncType(params: [], results: [ValueType.i32, ValueType.i64]))
          .toBeTruthy();

      return const Pass();
    })
    ..add('module/flat_form_multi_value_loop_header_encodes_correctly', (_) {
      final m = parseModule('(module (func (param i64 i32) (result i64)\n'
          '                 local.get 0\n'
          '                 loop (param i64) (result i64)\n'
          '                   drop\n'
          '                   i64.const 42\n'
          '                 end))');
      expect(m.types.length).toEqual(2);
      expect(m.types[1] ==
              FuncType(params: [ValueType.i64], results: [ValueType.i64]))
          .toBeTruthy();
      // local.get 0; loop <type_idx=1>; drop; i64.const 42; end; end
      expect(codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0x03, 0x01, 0x1a, 0x42, 0x2a, 0x0b, 0x0b]);

      return const Pass();
    })
    ..add('module/if_with_multi_value_blocktype_encodes_correctly', (_) {
      final m = parseModule('(module (func (param i32 i64) (result i32)\n'
          '                 (i32.const 1)\n'
          '                 (if (param i32) (result i32) (local.get 0)\n'
          '                   (then (i32.const 2) (i32.add))\n'
          '                   (else (i32.const -2) (i32.add)))))');
      expect(m.types.length).toEqual(2);
      expect(m.types[1] ==
              FuncType(params: [ValueType.i32], results: [ValueType.i32]))
          .toBeTruthy();

      return const Pass();
    })
    ..add('module/explicit_type_reference_blocktype_resolves_via_type_names',
        (_) {
      final m = parseModule('(module\n'
          '               (type \$t (func (param i32) (result i32)))\n'
          '               (func (param i32) (result i32)\n'
          '                 (local.get 0)\n'
          '                 (block (type \$t) (drop) (i32.const 9))))');
      // No NEW type: resolves to the declared $t (index 0).
      expect(m.types.length).toEqual(1);
      expect(codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0x02, 0x00, 0x1a, 0x41, 0x09, 0x0b, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/sign_extension_opcodes_encode_flat_and_folded_the_same_as_any_other_no_immediate_instruction',
        (_) {
      final flat = parseModule(
          '(module (func (param i32) (result i32) local.get 0 i32.extend8_s))');
      expect(codeOf(flat, 0).toList()).toEqual([0x20, 0x00, 0xc0, 0x0b]);

      final folded = parseModule(
          '(module (func (param i64) (result i64) (i64.extend32_s (local.get 0))))');
      expect(codeOf(folded, 0).toList()).toEqual([0x20, 0x00, 0xc4, 0x0b]);

      return const Pass();
    })
    ..add('module/trunc_sat_opcodes_encode_as_the_0xfc_prefixed_two_byte_form',
        (_) {
      final flat = parseModule(
          '(module (func (param f32) (result i32) local.get 0 i32.trunc_sat_f32_s))');
      expect(codeOf(flat, 0).toList()).toEqual([0x20, 0x00, 0xfc, 0x00, 0x0b]);

      final folded = parseModule(
          '(module (func (param f64) (result i64) (i64.trunc_sat_f64_u (local.get 0))))');
      expect(codeOf(folded, 0).toList())
          .toEqual([0x20, 0x00, 0xfc, 0x07, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/memory_copy_and_memory_fill_encode_as_the_0xfc_prefixed_form_with_memidx_bytes',
        (_) {
      final flat = parseModule(
          '(module (memory 1) (func i32.const 0 i32.const 1 i32.const 2 memory.copy))');
      expect(codeOf(flat, 0).toList()).toEqual(
          [0x41, 0x00, 0x41, 0x01, 0x41, 0x02, 0xfc, 0x0a, 0x00, 0x00, 0x0b]);

      final folded = parseModule(
          '(module (memory 1) (func (memory.copy (i32.const 0) (i32.const 1) (i32.const 2))))');
      expect(codeOf(folded, 0).toList()).toEqual(
          [0x41, 0x00, 0x41, 0x01, 0x41, 0x02, 0xfc, 0x0a, 0x00, 0x00, 0x0b]);

      final flatFill = parseModule(
          '(module (memory 1) (func i32.const 0 i32.const 0xAA i32.const 5 memory.fill))');
      expect(codeOf(flatFill, 0).toList()).toEqual(
          [0x41, 0x00, 0x41, 0xaa, 0x01, 0x41, 0x05, 0xfc, 0x0b, 0x00, 0x0b]);

      final foldedFill = parseModule(
          '(module (memory 1) (func (memory.fill (i32.const 0) (i32.const 0xAA) (i32.const 5))))');
      expect(codeOf(foldedFill, 0).toList()).toEqual(
          [0x41, 0x00, 0x41, 0xaa, 0x01, 0x41, 0x05, 0xfc, 0x0b, 0x00, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/memory_init_and_data_drop_encode_as_the_0xfc_prefixed_form_with_a_real_dataidx',
        (_) {
      final flat = parseModule(
          r'''(module (memory 1) (data $d "hi") (func i32.const 0 i32.const 0 i32.const 2 memory.init $d))''');
      expect(codeOf(flat, 0).toList()).toEqual(
          [0x41, 0x00, 0x41, 0x00, 0x41, 0x02, 0xfc, 0x08, 0x00, 0x00, 0x0b]);

      final folded = parseModule(
          r'''(module (memory 1) (data $d "hi") (func (memory.init $d (i32.const 0) (i32.const 0) (i32.const 2))))''');
      expect(codeOf(folded, 0).toList()).toEqual(
          [0x41, 0x00, 0x41, 0x00, 0x41, 0x02, 0xfc, 0x08, 0x00, 0x00, 0x0b]);

      final flatDrop =
          parseModule(r'''(module (data $d "hi") (func data.drop $d))''');
      expect(codeOf(flatDrop, 0).toList()).toEqual([0xfc, 0x09, 0x00, 0x0b]);

      final foldedDrop =
          parseModule(r'''(module (data $d "hi") (func (data.drop $d)))''');
      expect(codeOf(foldedDrop, 0).toList()).toEqual([0xfc, 0x09, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('module/active_element_segment_explicit_table_funcidx_list', (_) {
      final m = parseModule(r'''(module
                   (func) (func) (func) (func) (func)
                   (table $t0 30 30 funcref)
                   (elem (table $t0) (i32.const 2) func 3 1 4 1))''');
      expect(m.elements.length).toEqual(1);
      expect(m.elements[0].isPassive).toBeFalsy();
      expect(m.elements[0].tableIndex).toEqual(0);
      expect(m.elements[0].functionIndices).toEqual([3, 1, 4, 1]);

      return const Pass();
    })
    ..add(
        'module/passive_element_segment_exprs_list_with_ref_func_and_ref_null',
        (_) {
      final m = parseModule(r'''(module
                   (func) (func) (func)
                   (elem funcref (ref.func 0) (ref.null func) (ref.func 2)))''');
      expect(m.elements.length).toEqual(1);
      expect(m.elements[0].isPassive).toBeTruthy();
      expect(m.elements[0].offsetExpr.toList()).toHaveLength(0);
      expect(m.elements[0].functionIndices).toEqual([0, null, 2]);

      return const Pass();
    })
    ..add('module/active_element_segment_using_exprs_list_form_is_accepted',
        (_) {
      final m = parseModule(r'''(module
                   (func) (table $t 30 30 funcref)
                   (elem (table $t) (i32.const 0) funcref (ref.func 0) (ref.null func)))''');
      expect(m.elements.length).toEqual(1);
      expect(m.elements[0].isPassive).toBeFalsy();
      expect(m.elements[0].tableIndex).toEqual(0);
      expect(m.elements[0].functionIndices).toEqual([0, null]);

      return const Pass();
    })
    ..add(
        'module/active_element_segment_using_exprs_list_form_with_externref_null_only',
        (_) {
      final m = parseModule(r'''(module
                   (table $t 2 externref)
                   (elem (i32.const 0) externref (ref.null extern)))''');
      expect(m.elements.length).toEqual(1);
      expect(m.elements[0].isPassive).toBeFalsy();
      expect(m.elements[0].tableIndex).toEqual(0);
      expect(m.elements[0].functionIndices).toEqual([null]);

      return const Pass();
    })
    ..add('module/table_init_copy_elem_drop_folded_form_encode_correctly', (_) {
      final init = parseModule(r'''(module
                   (func) (table $t 30 30 funcref) (elem $e (table $t) (i32.const 0) func 0)
                   (func (table.init $t $e (i32.const 1) (i32.const 0) (i32.const 4))))''');
      expect(codeOf(init, 1).toList()).toEqual([
        0x41, 0x01, // i32.const 1 (dest)
        0x41, 0x00, // i32.const 0 (src)
        0x41, 0x04, // i32.const 4 (len)
        0xfc, 0x0c, 0x00, 0x00, // table.init elemidx=0 tableidx=0
        0x0b,
      ]);

      final copy = parseModule(r'''(module
                   (table $t0 30 30 funcref) (table $t1 30 30 funcref)
                   (func (table.copy $t1 $t0 (i32.const 20) (i32.const 15) (i32.const 5))))''');
      expect(codeOf(copy, 0).toList()).toEqual([
        0x41, 20, // i32.const 20 (dest)
        0x41, 15, // i32.const 15 (src)
        0x41, 5, // i32.const 5 (len)
        0xfc, 0x0e, 0x01, 0x00, // table.copy dst=1 src=0
        0x0b,
      ]);

      final drop = parseModule(
          r'''(module (func) (elem $e (i32.const 0) func 0) (func (elem.drop $e)))''');
      expect(codeOf(drop, 1).toList()).toEqual([0xfc, 0x0d, 0x00, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/table_copy_folded_form_with_zero_leading_indices_defaults_both_tables_to_zero',
        (_) {
      final m = parseModule(r'''(module (table $t 30 30 funcref)
                   (func (param $a i32) (param $b i32) (param $c i32)
                     (table.copy (local.get $a) (local.get $b) (local.get $c))))''');
      expect(codeOf(m, 0).toList()).toEqual([
        0x20, 0x00, // local.get $a
        0x20, 0x01, // local.get $b
        0x20, 0x02, // local.get $c
        0xfc, 0x0e, 0x00, 0x00, // table.copy dst=0 src=0
        0x0b,
      ]);

      return const Pass();
    })
    ..add('module/table_copy_folded_form_with_two_leading_indices_is_unchanged',
        (_) {
      final m = parseModule(r'''(module
                   (table $t0 30 30 funcref) (table $t1 30 30 funcref)
                   (func (table.copy $t1 $t0 (i32.const 20) (i32.const 15) (i32.const 5))))''');
      expect(codeOf(m, 0).toList()).toEqual([
        0x41, 20, // i32.const 20 (dest)
        0x41, 15, // i32.const 15 (src)
        0x41, 5, // i32.const 5 (len)
        0xfc, 0x0e, 0x01, 0x00, // table.copy dst=1 src=0
        0x0b,
      ]);

      return const Pass();
    })
    ..add(
        'module/table_init_folded_form_with_one_leading_atom_resolves_it_as_the_elem_index',
        (_) {
      final m = parseModule(r'''(module
                   (func) (table $t 30 30 funcref) (elem $e (table $t) (i32.const 0) func 0)
                   (func (table.init $e (i32.const 1) (i32.const 0) (i32.const 4))))''');
      expect(codeOf(m, 1).toList()).toEqual([
        0x41, 0x01, // i32.const 1 (dest)
        0x41, 0x00, // i32.const 0 (src)
        0x41, 0x04, // i32.const 4 (len)
        0xfc, 0x0c, 0x00, 0x00, // table.init elemidx=0 tableidx=0
        0x0b,
      ]);

      return const Pass();
    })
    ..add('module/table_init_folded_form_with_two_leading_indices_is_unchanged',
        (_) {
      final m = parseModule(r'''(module
                   (func) (table $t 30 30 funcref) (elem $e (table $t) (i32.const 0) func 0)
                   (func (table.init $t $e (i32.const 1) (i32.const 0) (i32.const 4))))''');
      expect(codeOf(m, 1).toList()).toEqual([
        0x41, 0x01, // i32.const 1 (dest)
        0x41, 0x00, // i32.const 0 (src)
        0x41, 0x04, // i32.const 4 (len)
        0xfc, 0x0c, 0x00, 0x00, // table.init elemidx=0 tableidx=0
        0x0b,
      ]);

      return const Pass();
    })
    ..add(
        'module/table_size_folded_form_resolves_a_named_table_index_or_defaults_to_zero',
        (_) {
      final defaultIdx = parseModule(
          r'''(module (table $t 1 funcref) (func (result i32) (table.size)))''');
      expect(codeOf(defaultIdx, 0).toList()).toEqual([0xfc, 0x10, 0x00, 0x0b]);

      final explicitIdx = parseModule(
          r'''(module (table $t0 1 funcref) (table $t1 1 funcref) (func (result i32) (table.size $t1)))''');
      expect(codeOf(explicitIdx, 0).toList()).toEqual([0xfc, 0x10, 0x01, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/table_grow_folded_form_encodes_operands_then_the_real_table_index',
        (_) {
      final m =
          parseModule(r'''(module (table $t0 1 funcref) (table $t1 1 funcref)
                   (func (result i32) (table.grow $t1 (ref.null func) (i32.const 2))))''');
      expect(codeOf(m, 0).toList()).toEqual([
        0xd0, 0x70, // ref.null func
        0x41, 0x02, // i32.const 2
        0xfc, 0x0f, 0x01, 0x0b
      ]);

      return const Pass();
    })
    ..add(
        'module/table_fill_folded_form_encodes_operands_then_the_real_table_index',
        (_) {
      final m = parseModule(r'''(module (table $t 5 funcref)
                   (func (table.fill $t (i32.const 1) (ref.null func) (i32.const 2))))''');
      expect(codeOf(m, 0).toList()).toEqual([
        0x41, 0x01, // i32.const 1
        0xd0, 0x70, // ref.null func
        0x41, 0x02, // i32.const 2
        0xfc, 0x11, 0x00, 0x0b
      ]);

      return const Pass();
    })
    ..add('module/table_grow_size_fill_flat_form_always_defaults_to_table_zero',
        (_) {
      final m = parseModule(
          r'''(module (table $t 1 funcref) (func (result i32) table.size))''');
      expect(codeOf(m, 0).toList()).toEqual([0xfc, 0x10, 0x00, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/all_eight_trunc_sat_names_map_to_the_spec_assigned_sub_opcode',
        (_) {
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
        expect(codeOf(m, 0).toList()).toEqual([0x20, 0x00, 0xfc, sub, 0x0b]);
      }
      // The TRAPPING variant must not match the mapping: it encodes as
      // its own single-byte opcode (0xA8), never 0xFC-prefixed.
      final trapping = parseModule(
          '(module (func (param f32) (result i32) (i32.trunc_f32_s (local.get 0))))');
      expect(codeOf(trapping, 0).toList()).toEqual([0x20, 0x00, 0xa8, 0x0b]);

      return const Pass();
    })
    ..add('module/positional_and_named_locals_share_one_index_space', (_) {
      final m = parseModule(
          '(module (func (param i32) (local \$x i32) local.get 0 local.get \$x drop))');
      // param is local 0, $x is local 1.
      expect(codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0x20, 0x01, 0x1a, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/local_declared_after_a_type_only_referenced_param_gets_the_next_free_index',
        (_) {
      final m = parseModule('(module\n'
          '               (type \$sig (func (param i32) (result i32)))\n'
          '               (func (export "f") (type \$sig) (local \$var i32) (local.get \$var)))');
      // The param occupies local 0 (from $sig); $var must be local 1.
      expect(codeOf(m, 0).toList()).toEqual([0x20, 0x01, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/func_rejects_type_reference_disagreeing_with_its_own_literal_params',
        (_) {
      try {
        parseModule('(module\n'
            '               (type \$sig (func (param i32) (result i32)))\n'
            '               (func (export "f") (type \$sig) (param i32) (param i32) (local \$x i32)\n'
            '                 (local.get \$x)))');
        throw BootstrapAssertionError('expected TypeUseParamCountMismatch');
      } on TypeUseParamCountMismatch catch (e) {
        expect(e.declared).toEqual(2);
        expect(e.referenced).toEqual(1);
      }

      return const Pass();
    })
    ..add(
        'module/func_accepts_type_reference_agreeing_with_its_own_literal_params',
        (_) {
      final m = parseModule('(module\n'
          '               (type \$sig (func (param i32) (result i32)))\n'
          '               (func (export "f") (type \$sig) (param \$x i32) (local \$y i32)\n'
          '                 local.get \$x local.get \$y drop))');
      // $x (from the matching literal param) is local 0, $y is local 1.
      expect(codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0x20, 0x01, 0x1a, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/func_rejects_type_reference_disagreeing_even_with_a_local_field_reordered_before_the_extra_params',
        (_) {
      try {
        parseModule('(module\n'
            '               (type \$sig (func (param i32)))\n'
            '               (func (export "f") (type \$sig)\n'
            '                 (local \$a i32)\n'
            '                 (param \$b i32) (param \$c i32) (param \$d i32)\n'
            '                 (local.get \$d)))');
        throw BootstrapAssertionError('expected TypeUseParamCountMismatch');
      } on TypeUseParamCountMismatch catch (e) {
        expect(e.declared).toEqual(3);
        expect(e.referenced).toEqual(1);
      }

      return const Pass();
    })
    ..add(
        'module/out_of_range_type_reference_with_ordinary_literal_params_still_does_not_panic_or_reject',
        (_) {
      final m = parseModule('(module (func (type 0) (param i32)))');
      expect(m.functions).toEqual([0]);

      return const Pass();
    })
    ..add('module/call_resolves_forward_reference_by_name', (_) {
      // `main` calls `helper`, declared AFTER it -- proves pass 1 runs
      // before pass 2.
      final m = parseModule(
          '(module (func \$main (result i32) (call \$helper)) (func \$helper (result i32) (i32.const 5)))');
      expect(codeOf(m, 0).toList())
          .toEqual([0x10, 0x01, 0x0b]); // call func index 1
      expect(codeOf(m, 1).toList()).toEqual([0x41, 0x05, 0x0b]);

      return const Pass();
    })
    ..add('module/named_labels_resolve_to_correct_branch_depth', (_) {
      final m = parseModule(
          '(module (func (result i32) (block \$outer (result i32) (block \$inner (result i32) (br \$outer (i32.const 1))) (i32.const 2))))');
      final code = codeOf(m, 0);
      // Find the br opcode (0x0C); its depth must be 1 (outer).
      final brPos = code.indexOf(0x0c);
      expect(brPos == -1).toBeFalsy();
      expect(code[brPos + 1]).toEqual(1);

      return const Pass();
    })
    ..add('module/if_then_else_folded_form_encodes_condition_before_if_opcode',
        (_) {
      final m = parseModule(
          '(module (func (result i32) (if (result i32) (i32.const 1) (then (i32.const 2)) (else (i32.const 3)))))');
      // i32.const 1 ; if (result i32) ; i32.const 2 ; else ; i32.const 3 ; end ; end
      expect(codeOf(m, 0).toList()).toEqual(
          [0x41, 0x01, 0x04, 0x7f, 0x41, 0x02, 0x05, 0x41, 0x03, 0x0b, 0x0b]);

      return const Pass();
    })
    ..add('module/memory_load_with_offset_attribute', (_) {
      final m = parseModule(
          '(module (memory 1) (func (result i32) (i32.load offset=8 (i32.const 0))))');
      // i32.const 0 ; i32.load align=0 offset=8 ; end
      expect(codeOf(m, 0).toList())
          .toEqual([0x41, 0x00, 0x28, 0x00, 0x08, 0x0b]);

      return const Pass();
    })
    ..add('module/global_get_and_module_scoped_global', (_) {
      final m = parseModule(
          '(module (global \$g (mut i32) (i32.const 42)) (func (result i32) global.get \$g))');
      expect(m.globals[0].globalType ==
              const GlobalType(valueType: ValueType.i32, mutable: true))
          .toBeTruthy();
      expect(m.globals[0].initExpr.toList()).toEqual([0x41, 0x2a, 0x0b]);
      expect(codeOf(m, 0).toList()).toEqual([0x23, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('module/inline_export_shorthand_and_top_level_export_both_work', (_) {
      final m = parseModule(
          '(module (func \$f (export "a") (result i32) (i32.const 1)) (export "b" (func \$f)))');
      expect(m.exports.length).toEqual(2);
      expect(m.exports.every((e) => e.index == 0)).toBeTruthy();
      expect(m.exports[0].name).toEqual('a');
      expect(m.exports[1].name).toEqual('b');

      return const Pass();
    })
    ..add('module/implicit_type_dedup_reuses_structurally_equal_signature',
        (_) {
      final m = parseModule(
          '(module (func (param i32) (result i32) (local.get 0)) (func (param i32) (result i32) (local.get 0)))');
      expect(m.types.length).toEqual(1);
      expect(m.functions).toEqual([0, 0]);

      return const Pass();
    })
    ..add('module/explicit_type_declaration_is_not_deduped_against_inline',
        (_) {
      final m = parseModule(
          '(module (type \$t (func (param i32) (result i32))) (func (type \$t) (param i32) (result i32) (local.get 0)))');
      expect(m.types.length).toEqual(1);
      expect(m.functions).toEqual([0]);

      return const Pass();
    })
    ..add('module/data_segment_with_string_literal', (_) {
      final m =
          parseModule(r'''(module (memory 1) (data (i32.const 0) "hi"))''');
      expect(m.data.length).toEqual(1);
      expect(m.data[0].data.toList()).toEqual([0x68, 0x69]);
      expect(m.data[0].offsetExpr.toList()).toEqual([0x41, 0x00, 0x0b]);
      expect(m.data[0].isPassive).toBeFalsy();

      return const Pass();
    })
    ..add('module/passive_data_segment_has_no_offset_and_registers_its_id',
        (_) {
      final m = parseModule(r'''(module (data $d "hello passive"))''');
      expect(m.data.length).toEqual(1);
      expect(m.data[0].isPassive).toBeTruthy();
      expect(m.data[0].offsetExpr.toList()).toHaveLength(0);
      expect(m.data[0].data.toList()).toEqual('hello passive'.codeUnits);

      return const Pass();
    })
    ..add(
        'module/mixed_passive_and_active_data_segments_keep_consistent_indices',
        (_) {
      final m = parseModule(
          r'''(module (memory 1) (data $passive "one") (data (i32.const 0) "two"))''');
      expect(m.data.length).toEqual(2);
      expect(m.data[0].isPassive).toBeTruthy();
      expect(m.data[0].data.toList()).toEqual('one'.codeUnits);
      expect(m.data[1].isPassive).toBeFalsy();
      expect(m.data[1].data.toList()).toEqual('two'.codeUnits);

      return const Pass();
    })
    ..add('module/unknown_instruction_is_a_clear_error', (_) {
      expect(() => parseModule('(module (func (nonexistent.op)))'))
          .toThrow(UnknownInstruction);

      return const Pass();
    })
    ..add('module/unknown_local_identifier_is_a_clear_error', (_) {
      expect(() => parseModule('(module (func (result i32) local.get \$nope))'))
          .toThrow(UnknownIdentifier);

      return const Pass();
    })
    ..add('module/select_with_explicit_result_type_annotation_is_now_supported',
        (_) {
      final m = parseModule(
          r'''(module (func (param funcref funcref i32) (result funcref)
                   (select (result funcref) (local.get 0) (local.get 1) (local.get 2))))''');
      expect(codeOf(m, 0).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0x20, 0x02, 0x1c, 0x01, 0x70, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/memory_limit_number_out_of_u32_range_errors_cleanly_not_panics',
        (_) {
      // 2^32 -- an all-digit atom (passes the filter) that doesn't fit u32.
      expect(() => parseModule('(module (memory 4294967296))'))
          .toThrow(InvalidNumericLiteralForType);

      return const Pass();
    })
    ..add('module/folded_br_table_with_no_labels_errors_cleanly_not_panics',
        (_) {
      expect(() => parseModule('(module (func (br_table)))'))
          .toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add(
        'module/folded_br_table_with_multiple_labels_and_trailing_folded_operand',
        (_) {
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
      expect(hasWindow(code, [0x0e, 0x01, 0x01, 0x00])).toBeTruthy();

      return const Pass();
    })
    ..add('module/table_with_size_implied_by_inline_elem_list', (_) {
      final m = parseModule('(module\n'
          '               (func \$a (result i32) i32.const 1)\n'
          '               (func \$b (result i32) i32.const 2)\n'
          '               (table funcref (elem \$a \$b))\n'
          '             )');
      expect(m.tables.length).toEqual(1);
      expect(m.tables[0].limits == const Limits(min: 2, max: 2)).toBeTruthy();
      expect(m.elements.length).toEqual(1);
      expect(m.elements[0].tableIndex).toEqual(0);
      expect(m.elements[0].functionIndices).toEqual([0, 1]);
      expect(m.elements[0].offsetExpr.toList()).toEqual([0x41, 0x00, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/is64_table_with_size_implied_by_inline_elem_list_emits_an_i64_offset',
        (_) {
      final m = parseModule('(module\n'
          '               (func \$a (result i32) i32.const 1)\n'
          '               (table i64 funcref (elem \$a))\n'
          '             )');
      expect(m.tables.length).toEqual(1);
      expect(m.tables[0].is64).toBeTruthy();
      expect(m.elements.length).toEqual(1);
      expect(m.elements[0].offsetExpr.toList()).toEqual([0x42, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('module/table_with_empty_inline_list_errors_cleanly_not_panics', (_) {
      expect(() => parseModule('(module (table funcref ()))'))
          .toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add(
        'module/table_with_wrong_keyword_in_inline_list_errors_cleanly_not_panics',
        (_) {
      expect(() => parseModule('(module (table funcref (notelem)))'))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('module/export_missing_target_errors_cleanly_not_panics', (_) {
      expect(() => parseModule(r'''(module (export "e"))'''))
          .toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add(
        'module/global_with_only_inline_export_and_no_type_errors_cleanly_not_panics',
        (_) {
      expect(() => parseModule(r'''(module (global (export "g")))'''))
          .toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add('module/empty_elem_segment_errors_cleanly_not_panic', (_) {
      expect(() => parseModule('(module (elem))')).toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add('module/empty_data_segment_is_a_valid_empty_passive_segment', (_) {
      final module = parseModule('(module (data))');
      expect(module.data.length).toEqual(1);
      expect(module.data[0].isPassive).toBeTruthy();
      expect(module.data[0].data.toList()).toHaveLength(0);

      return const Pass();
    })
    ..add('module/deeply_nested_parens_error_cleanly_not_stack_overflow', (_) {
      // maxNestingDepth levels' worth of opens, deliberately unclosed.
      final src = '('.padLeft(maxNestingDepth + 1, '(');
      expect(() => parseModule(src)).toThrow(TooDeeplyNested);

      return const Pass();
    })
    ..add('module/import_with_empty_description_errors_cleanly_not_panics',
        (_) {
      expect(() => parseModule(r'''(module (import "m" "n" ()))'''))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('module/global_mut_with_no_value_type_errors_cleanly_not_panics',
        (_) {
      expect(() => parseModule('(module (global (mut)))'))
          .toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add(
        'module/import_global_mut_with_no_value_type_errors_cleanly_not_panics',
        (_) {
      expect(() => parseModule(r'''(module (import "m" "g" (global (mut))))'''))
          .toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add('module/start_with_no_function_reference_errors_cleanly_not_panics',
        (_) {
      expect(() => parseModule('(module (start))')).toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add('module/inline_export_with_no_name_errors_cleanly_not_panics', (_) {
      expect(() =>
              parseModule('(module (func (export) (result i32) i32.const 1))'))
          .toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add('module/bare_type_reference_with_no_index_errors_cleanly_not_panics',
        (_) {
      // Import func description: `(type)` with no trailing index/name.
      expect(() => parseModule(r'''(module (import "m" "f" (func (type))))'''))
          .toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add(
        'module/flat_call_indirect_with_bare_type_reference_errors_cleanly_not_panics',
        (_) {
      expect(() => parseModule(
              '(module (table 1 funcref) (func call_indirect (type)))'))
          .toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add(
        'module/folded_call_indirect_with_bare_type_reference_errors_cleanly_not_panics',
        (_) {
      expect(() => parseModule(
              '(module (table 1 funcref) (func (call_indirect (type))))'))
          .toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add('module/func_with_out_of_range_numeric_type_reference_does_not_panic',
        (_) {
      // Bounds-checking a type index is the validator's job, not the
      // parser's -- this still parses to a (structurally invalid) module.
      final result = parseModule('(module (func (type 0)))');
      expect(result.functions).toEqual([0]);

      return const Pass();
    })
    ..add('module/deeply_nested_flat_blocks_error_cleanly_not_stack_overflow',
        (_) {
      // 61 flat `block`s (one past the 60-deep instruction guard).
      final body = List.filled(60 + 1, 'block ').join();
      final src = '(module (func $body))';
      expect(() => parseModule(src)).toThrow(TooDeeplyNested);

      return const Pass();
    })
    ..add(
        'module/deeply_nested_folded_arithmetic_errors_cleanly_not_stack_overflow',
        (_) {
      final buf = StringBuffer('(module (func (result i32) ');
      for (var i = 0; i < 60 + 1; i++) {
        buf.write('(i32.add (i32.const 1) ');
      }
      buf.write('(i32.const 1)');
      for (var i = 0; i < 60 + 1; i++) {
        buf.write(')');
      }
      buf.write('))');
      expect(() => parseModule(buf.toString())).toThrow(TooDeeplyNested);

      return const Pass();
    })
    ..add(
        'module/long_flat_non_nested_instruction_sequence_does_not_trip_depth_guard',
        (_) {
      // The guard tracks NESTING, not total count: 180 flat additions
      // must still parse.
      final buf = StringBuffer('(module (func (result i32) i32.const 0');
      for (var i = 0; i < 60 * 3; i++) {
        buf.write(' i32.const 1 i32.add');
      }
      buf.write('))');
      final m = parseModule(buf.toString());
      expect(m.functions.length).toEqual(1);

      return const Pass();
    })
    ..add(
        'module/folded_call_with_arguments_encodes_index_first_then_argument_operands',
        (_) {
      final m = parseModule(
          '(module (func \$add (param i32 i32) (result i32) (i32.add (local.get 0) (local.get 1))) '
          '(func (result i32) (call \$add (i32.const 3) (i32.const 4))))');
      // i32.const 3 ; i32.const 4 ; call 0 ; end
      expect(codeOf(m, 1).toList())
          .toEqual([0x41, 0x03, 0x41, 0x04, 0x10, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('module/folded_br_with_value_encodes_label_first_then_value_operand',
        (_) {
      final m = parseModule(
          '(module (func (result i32) (block \$b (result i32) (br \$b (i32.const 9)) (i32.const 0))))');
      // block(result i32) ; i32.const 9 ; br 0 ; i32.const 0 ; end ; end
      expect(codeOf(m, 0).toList()).toEqual(
          [0x02, 0x7f, 0x41, 0x09, 0x0c, 0x00, 0x41, 0x00, 0x0b, 0x0b]);

      return const Pass();
    })
    ..add('module/flat_call_with_preceding_argument_operands', (_) {
      final m = parseModule(
          '(module (func \$add (param i32 i32) (result i32) local.get 0 local.get 1 i32.add) '
          '(func (result i32) i32.const 3 i32.const 4 call \$add))');
      expect(codeOf(m, 1).toList())
          .toEqual([0x41, 0x03, 0x41, 0x04, 0x10, 0x00, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/folded_return_call_encodes_index_first_then_argument_operands',
        (_) {
      final m = parseModule(
          '(module (func \$add (param i32 i32) (result i32) (i32.add (local.get 0) (local.get 1))) '
          '(func (result i32) (return_call \$add (i32.const 3) (i32.const 4))))');
      // i32.const 3 ; i32.const 4 ; return_call 0 ; end
      expect(codeOf(m, 1).toList())
          .toEqual([0x41, 0x03, 0x41, 0x04, 0x12, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('module/flat_return_call_with_preceding_argument_operands', (_) {
      final m = parseModule(
          '(module (func \$add (param i32 i32) (result i32) local.get 0 local.get 1 i32.add) '
          '(func (result i32) i32.const 3 i32.const 4 return_call \$add))');
      expect(codeOf(m, 1).toList())
          .toEqual([0x41, 0x03, 0x41, 0x04, 0x12, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('module/folded_return_call_indirect_encodes_type_and_table_index',
        (_) {
      final m = parseModule(
          '(module (type \$t (func (param i32) (result i32))) '
          '(table 1 funcref) '
          '(func (result i32) (return_call_indirect (type \$t) (i32.const 5) (i32.const 0))))');
      // i32.const 5 ; i32.const 0 ; return_call_indirect type=0 table=0 ; end
      expect(codeOf(m, 0).toList())
          .toEqual([0x41, 0x05, 0x41, 0x00, 0x13, 0x00, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('module/folded_call_indirect_with_explicit_nonzero_table_index', (_) {
      final m = parseModule(
          '(module (type \$t (func (param i32) (result i32))) '
          '(table \$t0 1 funcref) (table \$t1 1 funcref) '
          '(func (result i32) (call_indirect \$t1 (type \$t) (i32.const 5) (i32.const 0))))');
      // i32.const 5 ; i32.const 0 ; call_indirect type=0 table=1 ; end
      expect(codeOf(m, 0).toList())
          .toEqual([0x41, 0x05, 0x41, 0x00, 0x11, 0x00, 0x01, 0x0b]);

      return const Pass();
    })
    ..add('module/flat_return_call_indirect_with_explicit_nonzero_table_index',
        (_) {
      final m = parseModule(
          '(module (type \$t (func (param i32) (result i32))) '
          '(table \$t0 1 funcref) (table \$t1 1 funcref) '
          '(func (result i32) i32.const 5 i32.const 0 return_call_indirect \$t1 (type \$t)))');
      expect(codeOf(m, 0).toList())
          .toEqual([0x41, 0x05, 0x41, 0x00, 0x13, 0x00, 0x01, 0x0b]);

      return const Pass();
    })
    ..add('module/flat_return_call_indirect_with_preceding_argument_operands',
        (_) {
      final m = parseModule(
          '(module (type \$t (func (param i32) (result i32))) '
          '(table 1 funcref) '
          '(func (result i32) i32.const 5 i32.const 0 return_call_indirect (type \$t)))');
      expect(codeOf(m, 0).toList())
          .toEqual([0x41, 0x05, 0x41, 0x00, 0x13, 0x00, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('module/flat_nested_blocks_each_consume_their_own_end', (_) {
      final m = parseModule('(module (func (result i32) '
          'block \$outer (result i32) '
          'block \$inner (result i32) i32.const 1 br \$outer end '
          'i32.const 9 '
          'end))');
      final code = codeOf(m, 0);
      // Two block opcodes, two block ends plus the func end = three 0x0B.
      expect(code.where((b) => b == 0x02).length).toEqual(2);
      expect(code.where((b) => b == 0x0b).length).toEqual(3);
      // br's depth must resolve to 1 (outer), not 0 (inner).
      final brPos = code.indexOf(0x0c);
      expect(code[brPos + 1]).toEqual(1);

      return const Pass();
    })
    ..add('module/flat_if_else_end', (_) {
      final m = parseModule(
          '(module (func (result i32) i32.const 1 if (result i32) i32.const 2 else i32.const 3 end))');
      expect(codeOf(m, 0).toList()).toEqual(
          [0x41, 0x01, 0x04, 0x7f, 0x41, 0x02, 0x05, 0x41, 0x03, 0x0b, 0x0b]);

      return const Pass();
    })
    ..add('module/funcref_externref_recognized_as_value_types', (_) {
      final m = parseModule(r'''(module
                   (func $f (param $p funcref) (result externref)
                     (local $l externref)
                     unreachable))''');
      expect(m.types[0].params).toEqual([ValueType.funcref]);
      expect(m.types[0].results).toEqual([ValueType.externref]);

      return const Pass();
    })
    ..add('module/verbose_ref_null_func_extern_form_matches_bare_keyword', (_) {
      final m = parseModule(
          r'''(module (func (param $p (ref null func)) (result (ref null extern))
                   unreachable))''');
      expect(m.types[0].params).toEqual([ValueType.funcref]);
      expect(m.types[0].results).toEqual([ValueType.externref]);

      return const Pass();
    })
    ..add('module/ref_null_func_folded_and_flat_emit_same_bytes', (_) {
      final folded =
          parseModule('(module (func (result funcref) (ref.null func)))');
      final flat =
          parseModule('(module (func (result funcref) ref.null func))');
      // ref.null (0xD0) + heap-type byte 0x70 (func); end (0x0B).
      expect(codeOf(folded, 0).toList()).toEqual([0xd0, 0x70, 0x0b]);
      expect(codeOf(flat, 0).toList()).toEqual([0xd0, 0x70, 0x0b]);

      return const Pass();
    })
    ..add('module/ref_null_extern_emits_heap_type_byte_0x6f', (_) {
      final m =
          parseModule('(module (func (result externref) (ref.null extern)))');
      expect(codeOf(m, 0).toList()).toEqual([0xd0, 0x6f, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/ref_null_undeclared_concrete_heap_type_is_a_clean_error_not_a_panic',
        (_) {
      expect(() =>
              parseModule('(module (func (result funcref) (ref.null \$t)))'))
          .toThrow(UnknownIdentifier);

      return const Pass();
    })
    ..add('module/ref_null_concrete_type_emits_0x63_tag_and_leb128_index', (_) {
      final m = parseModule(
          '(module (type \$t (func)) (func (result (ref null \$t)) (ref.null \$t)))');
      expect(codeOf(m, 0).toList()).toEqual([0xd0, 0x63, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('module/ref_null_concrete_type_by_numeric_index_also_resolves', (_) {
      final m = parseModule(
          '(module (type (func)) (func (result (ref null 0)) (ref.null 0)))');
      expect(codeOf(m, 0).toList()).toEqual([0xd0, 0x63, 0x00, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/concrete_func_ref_result_type_is_subtype_stand_in_for_funcref_return_call',
        (_) {
      final m = parseModule('(module '
          '(type \$t (func)) '
          '(func \$f (result (ref null \$t)) (ref.null \$t)) '
          '(func (export "type-funcref") (result funcref) (return_call \$f)))');
      expect(m.types[0] == FuncType(params: [], results: [])).toBeTruthy();
      expect(m.types[1] ==
              FuncType(
                  params: [], results: [const ValueTypeConcreteFuncRef(0)]))
          .toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/ref_non_null_concrete_type_parses_to_non_null_concrete_func_ref',
        (_) {
      final m = parseModule(
          '(module (type \$t (func)) (func (param \$f (ref \$t)) (drop (local.get \$f))))');
      expect(m.types[1] ==
              FuncType(
                  params: [const ValueTypeNonNullConcreteFuncRef(0)],
                  results: []))
          .toBeTruthy();

      return const Pass();
    })
    ..add('module/ref_non_null_concrete_type_by_numeric_index_also_resolves',
        (_) {
      final m = parseModule(
          '(module (type (func)) (func (param (ref 0)) (drop (local.get 0))))');
      expect(m.types[1].params)
          .toEqual([const ValueTypeNonNullConcreteFuncRef(0)]);

      return const Pass();
    })
    ..add('module/ref_non_null_undeclared_type_is_a_clean_error_not_a_panic',
        (_) {
      expect(() => parseModule('(module (func (param (ref \$nope))))'))
          .toThrow(UnknownIdentifier);

      return const Pass();
    })
    ..add('module/ref_non_null_abstract_heap_types_stay_unrecognized', (_) {
      // `(ref func)` (non-null ABSTRACT) stays deliberately out of scope.
      try {
        parseModule('(module (func (param (ref func))))');
        throw BootstrapAssertionError('expected UnexpectedToken');
      } on UnexpectedToken catch (_) {}

      return const Pass();
    })
    ..add('module/ref_non_null_produces_the_real_value_type_variant', (_) {
      final m =
          parseModule('(module (type \$t (func)) (func (param (ref \$t))))');
      expect(m.types[1].params)
          .toEqual([const ValueTypeNonNullConcreteFuncRef(0)]);
      expect(m.types[1].params[0].encode()).toEqual([0x64, 0x00]);

      return const Pass();
    })
    ..add('module/call_ref_folded_form_encodes_typeidx_immediate', (_) {
      final m = parseModule('(module '
          '(type \$t (func (param i32) (result i32))) '
          '(func \$f (type \$t) (local.get 0)) '
          '(func (param \$x i32) (result i32) (call_ref \$t (local.get \$x) (ref.func \$f))))');
      // local.get $x; ref.func $f; call_ref $t; end.
      expect(codeOf(m, 1).toList())
          .toEqual([0x20, 0x00, 0xd2, 0x00, 0x14, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('module/return_call_ref_folded_form_encodes_typeidx_immediate', (_) {
      final m = parseModule('(module '
          '(type \$t (func (result i32))) '
          '(func \$f (type \$t) (i32.const 1)) '
          '(func (result i32) (return_call_ref \$t (ref.func \$f))))');
      expect(codeOf(m, 1).toList()).toEqual([0xd2, 0x00, 0x15, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('module/call_ref_flat_form_matches_folded_form', (_) {
      final folded = parseModule(
          '(module (type \$t (func)) (func \$f (type \$t)) (func (call_ref \$t (ref.func \$f))))');
      final flat = parseModule(
          '(module (type \$t (func)) (func \$f (type \$t)) (func ref.func \$f call_ref \$t))');
      expect(codeOf(folded, 1).toList()).toEqual(codeOf(flat, 1).toList());

      return const Pass();
    })
    ..add('module/elem_declare_func_parses_as_a_passive_segment', (_) {
      final m = parseModule('(module (func \$f) (elem declare func \$f))');
      expect(m.elements.length).toEqual(1);
      expect(m.elements[0].isPassive).toBeTruthy();
      expect(m.elements[0].functionIndices).toEqual([0]);

      return const Pass();
    })
    ..add('module/elem_declare_multiple_funcs_parses', (_) {
      final m = parseModule(
          '(module (func \$f) (func \$g) (elem declare func \$f \$g))');
      expect(m.elements[0].functionIndices).toEqual([0, 1]);

      return const Pass();
    })
    ..add(
        'module/struct_type_declaration_is_a_real_struct_not_a_fabricated_empty_func',
        (_) {
      final m = parseModule('(module (type \$s (struct)))');
      expect(m.structTypes.length).toEqual(1);
      expect(m.structTypes[0].fields).toHaveLength(0);
      expect(m.typeKinds).toEqual([const TypeKindStruct(0)]);

      return const Pass();
    })
    ..add('module/array_type_declaration_is_a_real_array', (_) {
      final m = parseModule('(module (type \$a (array i32)))');
      expect(m.arrayTypes.length).toEqual(1);
      expect(m.arrayTypes[0].element.storage ==
              const StorageTypeVal(ValueType.i32))
          .toBeTruthy();
      expect(m.arrayTypes[0].element.mutable).toBeFalsy();
      expect(m.typeKinds).toEqual([const TypeKindArray(0)]);

      return const Pass();
    })
    ..add('module/array_element_naming_bare_arrayref_keyword_is_array_ref_any',
        (_) {
      final m = parseModule('(module (type \$a (array (mut arrayref))))');
      expect(m.arrayTypes.length).toEqual(1);
      expect(m.arrayTypes[0].element.storage ==
              const StorageTypeVal(ValueType.arrayRefAny))
          .toBeTruthy();
      expect(m.arrayTypes[0].element.mutable).toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/sub_wrapped_struct_type_parses_as_a_real_struct_with_its_declared_supertype',
        (_) {
      final m = parseModule(
          '(module (type \$s0 (sub (struct))) (type \$s1 (sub \$s0 (struct (field i32)))))');
      expect(m.structTypes.length).toEqual(2);
      expect(m.structTypes[0].fields).toHaveLength(0);
      expect(m.structTypes[1].fields.length).toEqual(1);
      expect(m.typeKinds)
          .toEqual([const TypeKindStruct(0), const TypeKindStruct(1)]);
      expect(m.typeSubtyping[0].supertype).toBeNull();
      expect(m.typeSubtyping[0].isFinal).toBeFalsy();
      expect(m.typeSubtyping[1].supertype).toEqual(0);

      return const Pass();
    })
    ..add(
        'module/sub_wrapped_array_type_parses_as_a_real_array_with_its_declared_supertype',
        (_) {
      final m = parseModule(
          '(module (type \$a0 (sub (array i32))) (type \$a1 (sub \$a0 (array i32))))');
      expect(m.arrayTypes.length).toEqual(2);
      expect(m.arrayTypes[0].element.storage ==
              const StorageTypeVal(ValueType.i32))
          .toBeTruthy();
      expect(m.typeKinds)
          .toEqual([const TypeKindArray(0), const TypeKindArray(1)]);
      expect(m.typeSubtyping[1].supertype).toEqual(0);

      return const Pass();
    })
    ..add('module/sub_wrapped_final_struct_type_is_marked_final', (_) {
      final m = parseModule('(module (type \$s0 (sub final (struct))))');
      expect(m.typeSubtyping[0].isFinal).toBeTruthy();

      return const Pass();
    })
    ..add('module/struct_wast_type_syntax_module_parses_every_field_shape',
        (_) {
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
      expect(m.structTypes.length).toEqual(8);
      expect(m.structTypes[0].fields).toHaveLength(0);
      expect(m.structTypes[1].fields).toHaveLength(0);
      expect(m.structTypes[2].fields.length).toEqual(1);
      expect(m.structTypes[2].fields[0].storage == const StorageTypeI8())
          .toBeTruthy();
      expect(m.structTypes[3].fields.length).toEqual(4);
      expect(m.structTypes[4].fields.length).toEqual(2);
      // Field 5 exercises every scalar + a self/forward numeric type ref.
      expect(m.structTypes[5].fields.length).toEqual(10);
      expect(m.structTypes[5].fields[0].storage == const StorageTypeI8())
          .toBeTruthy();
      expect(m.structTypes[5].fields[1].storage == const StorageTypeI16())
          .toBeTruthy();
      // Field 6 mixes a genuinely empty '(field)' clause between real ones.
      expect(m.structTypes[6].fields.length).toEqual(5);

      return const Pass();
    })
    ..add('module/struct_wast_duplicate_field_name_is_malformed', (_) {
      try {
        parseModule('(module (type (struct (field \$x i32) (field \$x i32))))');
        throw BootstrapAssertionError('expected DuplicateIdentifier');
      } on DuplicateIdentifier catch (_) {}

      return const Pass();
    })
    ..add(
        'module/struct_wast_binding_structure_module_self_and_forward_references_resolve',
        (_) {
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
      expect(m.structTypes.length).toEqual(3);
      final f = m.structTypes[0].fields;
      expect(f.length).toEqual(4);
      // `(ref $t)` with no `null` is NON-NULL: numeric and named
      // spellings of the same target agree exactly.
      expect(f[0].storage == const StorageTypeVal(ValueTypeNonNullStructRef(0)))
          .toBeTruthy();
      expect(f[1].storage == const StorageTypeVal(ValueTypeNonNullStructRef(1)))
          .toBeTruthy();
      expect(f[2].storage == const StorageTypeVal(ValueTypeNonNullStructRef(0)))
          .toBeTruthy();
      expect(f[3].storage == const StorageTypeVal(ValueTypeNonNullStructRef(1)))
          .toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/struct_wast_forward_ref_to_a_not_yet_started_group_is_unknown_type',
        (_) {
      try {
        parseModule('(module (type (struct (field (ref 1)))))');
        throw BootstrapAssertionError('expected UnknownIdentifier');
      } on UnknownIdentifier catch (_) {}

      return const Pass();
    })
    ..add('module/array_wast_type_syntax_module_parses_every_element_shape',
        (_) {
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
      expect(m.arrayTypes.length).toEqual(15);
      expect(m.arrayTypes[0].element.storage == const StorageTypeI8())
          .toBeTruthy();
      expect(m.arrayTypes[0].element.mutable).toBeFalsy();
      expect(m.arrayTypes[9].element.storage == const StorageTypeI8())
          .toBeTruthy();
      expect(m.arrayTypes[9].element.mutable).toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/array_element_naming_an_abstract_non_null_heap_type_is_a_clean_error',
        (_) {
      // `(ref struct)` (non-null, unparameterized) is out of scope, same
      // as `(ref func)`/`(ref extern)`: a clean error, never a panic.
      try {
        parseModule('(module (type (array (ref struct))))');
        throw BootstrapAssertionError('expected UnexpectedToken');
      } on UnexpectedToken catch (_) {}

      return const Pass();
    })
    ..add(
        'module/array_wast_binding_structure_module_mutual_forward_reference_resolves',
        (_) {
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
      expect(m.arrayTypes.length).toEqual(3);
      expect(m.arrayTypes[0].element.storage ==
              const StorageTypeVal(ValueTypeNonNullArrayRef(1)))
          .toBeTruthy();
      expect(m.arrayTypes[1].element.storage ==
              const StorageTypeVal(ValueTypeNonNullArrayRef(0)))
          .toBeTruthy();

      return const Pass();
    })
    ..add('module/struct_new_and_new_default_encode_the_type_index_immediate',
        (_) {
      final m = parseModule(r'''(module
                   (type $vec (struct (field f32) (field $y (mut f32)) (field f32)))
                   (func (export "new") (result anyref) (struct.new_default $vec))
                   (func (export "mk") (result anyref) (struct.new $vec (f32.const 1) (f32.const 2) (f32.const 3)))
                 )''');
      expect(codeOf(m, 0).toList()).toEqual([0xfb, 0x01, 0x00, 0x0b]);
      expect(codeOf(m, 1).toList()).toEqual([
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
      ]);

      return const Pass();
    })
    ..add(
        'module/struct_get_get_s_get_u_set_resolve_field_by_name_and_by_number',
        (_) {
      final m = parseModule(r'''(module
                   (type $vec (struct (field f32) (field $y (mut f32))))
                   (func (param $v (ref $vec)) (result f32) (struct.get 0 0 (local.get $v)))
                   (func (param $v (ref $vec)) (result f32) (struct.get $vec $y (local.get $v)))
                   (func (param $v (ref $vec)) (result f32) (struct.get_s $vec 0 (local.get $v)))
                   (func (param $v (ref $vec)) (result f32) (struct.get_u $vec 0 (local.get $v)))
                   (func (param $v (ref $vec)) (param $y f32) (struct.set $vec $y (local.get $v) (local.get $y)))
                 )''');
      expect(codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x02, 0x00, 0x00, 0x0b]);
      expect(codeOf(m, 1).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x02, 0x00, 0x01, 0x0b]);
      expect(codeOf(m, 2).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x03, 0x00, 0x00, 0x0b]);
      expect(codeOf(m, 3).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x05, 0x00, 0x00, 0x0b]);
      expect(codeOf(m, 4).toList())
          .toEqual([0x20, 0x00, 0x20, 0x01, 0xfb, 0x04, 0x00, 0x01, 0x0b]);

      return const Pass();
    })
    ..add('module/struct_get_unknown_field_name_is_a_clean_error', (_) {
      try {
        parseModule(r'''(module
                   (type $vec (struct (field $x f32)))
                   (func (param $v (ref $vec)) (result f32) (struct.get $vec $bogus (local.get $v)))
                 )''');
        throw BootstrapAssertionError('expected UnknownIdentifier');
      } on UnknownIdentifier catch (_) {}

      return const Pass();
    })
    ..add('module/array_new_new_default_new_fixed_encode_correctly', (_) {
      final m = parseModule(r'''(module
                   (type $vec (array f32))
                   (func (result anyref) (array.new $vec (f32.const 1) (i32.const 3)))
                   (func (result anyref) (array.new_default $vec (i32.const 3)))
                   (func (result anyref) (array.new_fixed $vec 2 (f32.const 1) (f32.const 2)))
                 )''');
      expect(codeOf(m, 0).toList())
          .toEqual([0x43, 0, 0, 128, 63, 0x41, 3, 0xfb, 0x06, 0x00, 0x0b]);
      expect(codeOf(m, 1).toList()).toEqual([0x41, 3, 0xfb, 0x07, 0x00, 0x0b]);
      expect(codeOf(m, 2).toList()).toEqual([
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
        0xfb,
        0x08,
        0x00,
        0x02,
        0x0b
      ]);

      return const Pass();
    })
    ..add('module/array_get_get_s_get_u_set_len_encode_correctly', (_) {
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
      expect(codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0x20, 0x01, 0xfb, 0x0b, 0x00, 0x0b]);
      expect(codeOf(m, 1).toList())
          .toEqual([0x20, 0x00, 0x20, 0x01, 0xfb, 0x0c, 0x01, 0x0b]);
      expect(codeOf(m, 2).toList())
          .toEqual([0x20, 0x00, 0x20, 0x01, 0xfb, 0x0d, 0x01, 0x0b]);
      expect(codeOf(m, 3).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0x20, 0x02, 0xfb, 0x0e, 0x02, 0x0b]);
      expect(codeOf(m, 4).toList()).toEqual([0x20, 0x00, 0xfb, 0x0f, 0x0b]);

      return const Pass();
    })
    ..add('module/array_fill_and_copy_encode_correctly', (_) {
      final m = parseModule(r'''(module
                   (type $mvec (array (mut f32)))
                   (type $svec (array f32))
                   (func (param $v (ref $mvec)) (param $d i32) (param $y f32) (param $n i32)
                     (array.fill $mvec (local.get $v) (local.get $d) (local.get $y) (local.get $n)))
                   (func (param $dest (ref $mvec)) (param $d i32) (param $src (ref $svec)) (param $s i32) (param $n i32)
                     (array.copy $mvec $svec (local.get $dest) (local.get $d) (local.get $src) (local.get $s) (local.get $n)))
                 )''');
      expect(codeOf(m, 0).toList()).toEqual([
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
      ]);
      expect(codeOf(m, 1).toList()).toEqual([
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
      ]);

      return const Pass();
    })
    ..add('module/atomic_notify_and_wait_parse_and_emit_correct_sub_opcodes',
        (_) {
      final m = parseModule(r'''(module
                   (func (drop (memory.atomic.notify (i32.const 0) (i32.const 0))))
                   (func (drop (memory.atomic.wait32 (i32.const 0) (i32.const 0) (i64.const 0))))
                   (func (drop (memory.atomic.wait64 (i32.const 0) (i64.const 0) (i64.const 0)))))''');
      expect(hasWindow(codeOf(m, 0), [0xFE, 0x00])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFE, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFE, 0x02])).toBeTruthy();

      return const Pass();
    })
    ..add('module/simd_binops_use_the_real_sub_opcode_leb128_encoding', (_) {
      final m = parseModule(r'''(module
                   (func (param v128 v128) (result v128) (i32x4.add (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i32x4.eq (local.get 0) (local.get 1))))''');
      expect(hasWindow(codeOf(m, 0), [0xFD, 0xAE, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0x37])).toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/simd_i32x4_arith_and_cmp_widening_encodes_the_real_sub_opcodes',
        (_) {
      final m = parseModule(r'''(module
                   (func (param v128 v128) (result v128) (i32x4.sub (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i32x4.mul (local.get 0) (local.get 1)))
                   (func (param v128) (result v128) (i32x4.neg (local.get 0)))
                   (func (param v128 v128) (result v128) (i32x4.lt_u (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i32x4.ge_s (local.get 0) (local.get 1))))''');
      expect(hasWindow(codeOf(m, 0), [0xFD, 0xB1, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0xB5, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFD, 0xA1, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 3), [0xFD, 0x3A])).toBeTruthy();
      expect(hasWindow(codeOf(m, 4), [0xFD, 0x3F])).toBeTruthy();

      return const Pass();
    })
    ..add('module/simd_i32x4_arith2_widening_encodes_the_real_sub_opcodes',
        (_) {
      final m = parseModule(r'''(module
                   (func (param v128) (result v128) (i32x4.abs (local.get 0)))
                   (func (param v128 v128) (result v128) (i32x4.min_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i32x4.min_u (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i32x4.max_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i32x4.max_u (local.get 0) (local.get 1))))''');
      expect(hasWindow(codeOf(m, 0), [0xFD, 0xA0, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0xB6, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFD, 0xB7, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 3), [0xFD, 0xB8, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 4), [0xFD, 0xB9, 0x01])).toBeTruthy();

      return const Pass();
    })
    ..add('module/simd_i32x4_from_i16x8_widening_encodes_the_real_sub_opcodes',
        (_) {
      final m = parseModule(r'''(module
                   (func (param v128) (result v128) (i32x4.extadd_pairwise_i16x8_s (local.get 0)))
                   (func (param v128) (result v128) (i32x4.extadd_pairwise_i16x8_u (local.get 0)))
                   (func (param v128 v128) (result v128) (i32x4.dot_i16x8_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i32x4.extmul_low_i16x8_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i32x4.extmul_high_i16x8_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i32x4.extmul_low_i16x8_u (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i32x4.extmul_high_i16x8_u (local.get 0) (local.get 1))))''');
      expect(hasWindow(codeOf(m, 0), [0xFD, 0x7E])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0x7F])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFD, 0xBA, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 3), [0xFD, 0xBC, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 4), [0xFD, 0xBD, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 5), [0xFD, 0xBE, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 6), [0xFD, 0xBF, 0x01])).toBeTruthy();

      return const Pass();
    })
    ..add('module/simd_i8x16_first_slice_encodes_the_real_sub_opcodes', (_) {
      final m = parseModule(r'''(module
                   (func (param v128 v128) (result v128) (i8x16.add (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i8x16.sub (local.get 0) (local.get 1)))
                   (func (param v128) (result v128) (i8x16.neg (local.get 0))))''');
      expect(hasWindow(codeOf(m, 0), [0xFD, 0x6E])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0x71])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFD, 0x61])).toBeTruthy();

      return const Pass();
    })
    ..add('module/simd_i16x8_first_slice_encodes_the_real_sub_opcodes', (_) {
      final m = parseModule(r'''(module
                   (func (param v128 v128) (result v128) (i16x8.add (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.sub (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.mul (local.get 0) (local.get 1)))
                   (func (param v128) (result v128) (i16x8.neg (local.get 0))))''');
      expect(hasWindow(codeOf(m, 0), [0xFD, 0x8E, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0x91, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFD, 0x95, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 3), [0xFD, 0x81, 0x01])).toBeTruthy();

      return const Pass();
    })
    ..add('module/simd_i16x8_cmp_family_encodes_the_real_sub_opcodes', (_) {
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
      expect(hasWindow(codeOf(m, 0), [0xFD, 0x2D])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0x2E])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFD, 0x2F])).toBeTruthy();
      expect(hasWindow(codeOf(m, 3), [0xFD, 0x30])).toBeTruthy();
      expect(hasWindow(codeOf(m, 4), [0xFD, 0x31])).toBeTruthy();
      expect(hasWindow(codeOf(m, 5), [0xFD, 0x32])).toBeTruthy();
      expect(hasWindow(codeOf(m, 6), [0xFD, 0x33])).toBeTruthy();
      expect(hasWindow(codeOf(m, 7), [0xFD, 0x34])).toBeTruthy();
      expect(hasWindow(codeOf(m, 8), [0xFD, 0x35])).toBeTruthy();
      expect(hasWindow(codeOf(m, 9), [0xFD, 0x36])).toBeTruthy();

      return const Pass();
    })
    ..add('module/simd_i8x16_arith2_family_encodes_the_real_sub_opcodes', (_) {
      final m = parseModule(r'''(module
                   (func (param v128) (result v128) (i8x16.abs (local.get 0)))
                   (func (param v128) (result v128) (i8x16.popcnt (local.get 0)))
                   (func (param v128 v128) (result v128) (i8x16.min_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i8x16.min_u (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i8x16.max_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i8x16.max_u (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i8x16.avgr_u (local.get 0) (local.get 1))))''');
      expect(hasWindow(codeOf(m, 0), [0xFD, 0x60])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0x62])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFD, 0x76])).toBeTruthy();
      expect(hasWindow(codeOf(m, 3), [0xFD, 0x77])).toBeTruthy();
      expect(hasWindow(codeOf(m, 4), [0xFD, 0x78])).toBeTruthy();
      expect(hasWindow(codeOf(m, 5), [0xFD, 0x79])).toBeTruthy();
      expect(hasWindow(codeOf(m, 6), [0xFD, 0x7B])).toBeTruthy();

      return const Pass();
    })
    ..add('module/simd_bitwise_family_encodes_the_real_sub_opcodes', (_) {
      final m = parseModule(r'''(module
                   (func (param v128) (result v128) (v128.not (local.get 0)))
                   (func (param v128 v128) (result v128) (v128.and (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (v128.andnot (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (v128.or (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (v128.xor (local.get 0) (local.get 1)))
                   (func (param v128 v128 v128) (result v128) (v128.bitselect (local.get 0) (local.get 1) (local.get 2))))''');
      expect(hasWindow(codeOf(m, 0), [0xFD, 0x4D])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0x4E])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFD, 0x4F])).toBeTruthy();
      expect(hasWindow(codeOf(m, 3), [0xFD, 0x50])).toBeTruthy();
      expect(hasWindow(codeOf(m, 4), [0xFD, 0x51])).toBeTruthy();
      expect(hasWindow(codeOf(m, 5), [0xFD, 0x52])).toBeTruthy();

      return const Pass();
    })
    ..add('module/simd_relaxed_madd_nmadd_family_encodes_the_real_sub_opcodes',
        (_) {
      final m = parseModule(r'''(module
                   (func (param v128 v128 v128) (result v128) (f32x4.relaxed_madd (local.get 0) (local.get 1) (local.get 2)))
                   (func (param v128 v128 v128) (result v128) (f32x4.relaxed_nmadd (local.get 0) (local.get 1) (local.get 2)))
                   (func (param v128 v128 v128) (result v128) (f64x2.relaxed_madd (local.get 0) (local.get 1) (local.get 2)))
                   (func (param v128 v128 v128) (result v128) (f64x2.relaxed_nmadd (local.get 0) (local.get 1) (local.get 2))))''');
      expect(hasWindow(codeOf(m, 0), [0xFD, 0x85, 0x02])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0x86, 0x02])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFD, 0x87, 0x02])).toBeTruthy();
      expect(hasWindow(codeOf(m, 3), [0xFD, 0x88, 0x02])).toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/simd_boolean_reduction_and_bitmask_family_encodes_the_real_sub_opcodes',
        (_) {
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
      expect(hasWindow(codeOf(m, 0), [0xFD, 0x53])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0x63])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFD, 0x64])).toBeTruthy();
      expect(hasWindow(codeOf(m, 3), [0xFD, 0x83, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 4), [0xFD, 0x84, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 5), [0xFD, 0xA3, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 6), [0xFD, 0xA4, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 7), [0xFD, 0xC3, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 8), [0xFD, 0xC4, 0x01])).toBeTruthy();

      return const Pass();
    })
    ..add('module/simd_i64x2_arith_and_cmp_family_encodes_the_real_sub_opcodes',
        (_) {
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
      expect(hasWindow(codeOf(m, 0), [0xFD, 0xC0, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0xC1, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFD, 0xCE, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 3), [0xFD, 0xD1, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 4), [0xFD, 0xD5, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 5), [0xFD, 0xD6, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 6), [0xFD, 0xD7, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 7), [0xFD, 0xD8, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 8), [0xFD, 0xD9, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 9), [0xFD, 0xDA, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 10), [0xFD, 0xDB, 0x01])).toBeTruthy();

      return const Pass();
    })
    ..add('module/simd_shift_family_encodes_the_real_sub_opcodes', (_) {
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
      expect(hasWindow(codeOf(m, 0), [0xFD, 0x6B])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0x6C])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFD, 0x6D])).toBeTruthy();
      expect(hasWindow(codeOf(m, 3), [0xFD, 0x8B, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 4), [0xFD, 0x8C, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 5), [0xFD, 0x8D, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 6), [0xFD, 0xAB, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 7), [0xFD, 0xAC, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 8), [0xFD, 0xAD, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 9), [0xFD, 0xCB, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 10), [0xFD, 0xCC, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 11), [0xFD, 0xCD, 0x01])).toBeTruthy();

      return const Pass();
    })
    ..add('module/splat_family_encodes_the_real_sub_opcodes', (_) {
      final m = parseModule(r'''(module
                   (func (param i32) (result v128) (i8x16.splat (local.get 0)))
                   (func (param i32) (result v128) (i16x8.splat (local.get 0)))
                   (func (param i64) (result v128) (i64x2.splat (local.get 0))))''');
      expect(hasWindow(codeOf(m, 0), [0xFD, 0x0F])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0x10])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFD, 0x12])).toBeTruthy();
      expect(hasWindow(codeOf(m, 0), [0xFD, 0x0F])).toBeTruthy();

      return const Pass();
    })
    ..add('module/float_splat_family_encodes_the_real_sub_opcodes', (_) {
      final m = parseModule(r'''(module
                   (func (param f32) (result v128) (f32x4.splat (local.get 0)))
                   (func (param f64) (result v128) (f64x2.splat (local.get 0))))''');
      expect(hasWindow(codeOf(m, 0), [0xFD, 0x13])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0x14])).toBeTruthy();
      expect(hasWindow(codeOf(m, 0), [0xFD, 0x13])).toBeTruthy();

      return const Pass();
    })
    ..add('module/i32x4_splat_emits_the_prefix_and_no_immediate', (_) {
      final m = parseModule(
          r'''(module (func (param i32) (result v128) (i32x4.splat (local.get 0))))''');
      expect(hasWindow(codeOf(m, 0), [0xFD, 0x11])).toBeTruthy();

      return const Pass();
    })
    ..add('module/simd_i64x2_from_i32x4_widening_encodes_the_real_sub_opcodes',
        (_) {
      final m = parseModule(r'''(module
                   (func (param v128 v128) (result v128) (i64x2.extmul_low_i32x4_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i64x2.extmul_high_i32x4_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i64x2.extmul_low_i32x4_u (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i64x2.extmul_high_i32x4_u (local.get 0) (local.get 1))))''');
      expect(hasWindow(codeOf(m, 0), [0xFD, 0xDC, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xFD, 0xDD, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xFD, 0xDE, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 3), [0xFD, 0xDF, 0x01])).toBeTruthy();

      return const Pass();
    })
    ..add('module/array_new_data_and_init_data_encode_correctly', (_) {
      final m = parseModule(r'''(module
                   (type $mvec (array (mut i32)))
                   (data $d "abcd")
                   (func (param $s i32) (param $n i32) (result (ref $mvec))
                     (array.new_data $mvec $d (local.get $s) (local.get $n)))
                   (func (param $dest (ref $mvec)) (param $d i32) (param $s i32) (param $n i32)
                     (array.init_data $mvec $d (local.get $dest) (local.get $d) (local.get $s) (local.get $n)))
                 )''');
      expect(codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0x20, 0x01, 0xfb, 0x09, 0x00, 0x00, 0x0b]);
      expect(codeOf(m, 1).toList()).toEqual([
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
      ]);

      return const Pass();
    })
    ..add(
        'module/deeply_folded_struct_instructions_do_not_overflow_the_real_stack',
        (_) {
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
      expect(() => parseModule(buf.toString())).toThrow(TooDeeplyNested);

      return const Pass();
    })
    ..add('module/rec_type_group_is_real_not_silently_dropped', (_) {
      final m = parseModule('(module (rec (type \$a (func (param i32)))))');
      expect(m.types).toEqual([
        FuncType(params: [ValueType.i32], results: [])
      ]);

      return const Pass();
    })
    ..add(
        'module/every_other_unrecognized_top_level_module_field_is_also_rejected',
        (_) {
      // `frobnicate` is not a real WAT keyword; guards the general arm.
      try {
        parseModule('(module (frobnicate))');
        throw BootstrapAssertionError('expected UnexpectedToken');
      } on UnexpectedToken catch (_) {}

      return const Pass();
    })
    ..add(
        'module/bare_type_declaration_with_no_signature_still_parses_as_an_empty_func',
        (_) {
      // A bare `(type $t)` is legitimate MVP syntax for an implicit
      // empty `(func)` type.
      final m = parseModule('(module (type \$t) (func (type \$t)))');
      expect(m.types[0] == FuncType(params: [], results: [])).toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/standalone_type_is_an_implicit_singleton_group_that_can_self_reference',
        (_) {
      final m = parseModule(
          '(module (type (func (param (ref 0)) (result (ref 0)))))');
      expect(m.types[0] ==
              FuncType(
                  params: [const ValueTypeNonNullConcreteFuncRef(0)],
                  results: [const ValueTypeNonNullConcreteFuncRef(0)]))
          .toBeTruthy();
      expect(m.typeSubtyping[0].recGroupSize).toEqual(1);
      expect(m.typeSubtyping[0].recGroupPosition).toEqual(0);

      return const Pass();
    })
    ..add('module/rec_group_members_can_forward_reference_each_other', (_) {
      final m = parseModule(
          '(module (type (func (param (ref 0)) (result (ref 0)))) (rec (type (func (param (ref 2)))) (type (func (result (ref 1))))))');
      expect(m.types.length).toEqual(3);
      expect(m.types[1] ==
              FuncType(
                  params: [const ValueTypeNonNullConcreteFuncRef(2)],
                  results: []))
          .toBeTruthy();
      expect(m.types[2] ==
              FuncType(
                  params: [],
                  results: [const ValueTypeNonNullConcreteFuncRef(1)]))
          .toBeTruthy();
      expect(m.typeSubtyping[1].recGroupSize).toEqual(2);
      expect(m.typeSubtyping[1].recGroupPosition).toEqual(0);
      expect(m.typeSubtyping[2].recGroupPosition).toEqual(1);

      return const Pass();
    })
    ..add('module/rec_group_member_can_self_reference', (_) {
      final m = parseModule(
          '(module (rec (type \$g (func (param (ref \$g)) (result (ref \$g))))))');
      expect(m.types[0] ==
              FuncType(
                  params: [const ValueTypeNonNullConcreteFuncRef(0)],
                  results: [const ValueTypeNonNullConcreteFuncRef(0)]))
          .toBeTruthy();

      return const Pass();
    })
    ..add('module/empty_rec_group_is_a_harmless_no_op', (_) {
      final m = parseModule('(module (rec))');
      expect(m.types).toHaveLength(0);

      return const Pass();
    })
    ..add(
        'module/rec_group_member_referencing_a_later_unstarted_group_is_still_unknown_type',
        (_) {
      // Forward resolution is scoped to the CURRENT group only.
      try {
        parseModule('(module (type (func (param (ref 1)))) (type (func)))');
        throw BootstrapAssertionError(
            'expected UnknownIdentifier/UnexpectedToken');
      } on WastParseError catch (e) {
        expect(e is UnknownIdentifier || e is UnexpectedToken).toBeTruthy();
      }
      try {
        parseModule(
            '(module (rec (type (func (param (ref 1))))) (rec (type (func))))');
        throw BootstrapAssertionError(
            'expected UnknownIdentifier/UnexpectedToken');
      } on WastParseError catch (e) {
        expect(e is UnknownIdentifier || e is UnexpectedToken).toBeTruthy();
      }

      return const Pass();
    })
    ..add('module/rec_member_that_is_not_a_type_field_is_rejected', (_) {
      try {
        parseModule('(module (rec (func)))');
        throw BootstrapAssertionError('expected UnexpectedToken');
      } on UnexpectedToken catch (_) {}

      return const Pass();
    })
    ..add('module/sub_with_no_parent_is_open_for_further_subtyping', (_) {
      final m = parseModule('(module (type \$e0 (sub (func))))');
      expect(m.typeSubtyping[0].supertype).toBeNull();
      expect(m.typeSubtyping[0].isFinal).toBeFalsy();

      return const Pass();
    })
    ..add('module/sub_with_a_parent_records_the_declared_supertype', (_) {
      final m = parseModule(
          '(module (type \$f0 (sub (func))) (type \$f1 (sub \$f0 (func))))');
      expect(m.typeSubtyping[1].supertype).toEqual(0);
      expect(m.typeSubtyping[1].isFinal).toBeFalsy();
      expect(m.funcTypeIsNominalSubtype(1, 0)).toBeTruthy();
      expect(m.funcTypeIsNominalSubtype(0, 1)).toBeFalsy();

      return const Pass();
    })
    ..add('module/sub_final_forecloses_further_subtyping', (_) {
      final m = parseModule('(module (type \$t2 (sub final (func))))');
      expect(m.typeSubtyping[0].isFinal).toBeTruthy();
      expect(m.typeSubtyping[0].supertype).toBeNull();

      return const Pass();
    })
    ..add('module/no_sub_clause_at_all_defaults_to_final', (_) {
      final m = parseModule('(module (type \$t (func)))');
      expect(m.typeSubtyping[0].isFinal).toBeTruthy();
      expect(m.typeSubtyping[0].supertype).toBeNull();

      return const Pass();
    })
    ..add('module/sub_final_with_a_parent_records_both', (_) {
      final m = parseModule(
          '(module (type \$t (sub (func))) (type \$s (sub final \$t (func))))');
      expect(m.typeSubtyping[1].supertype).toEqual(0);
      expect(m.typeSubtyping[1].isFinal).toBeTruthy();

      return const Pass();
    })
    ..add('module/sub_can_target_a_type_in_its_own_rec_group', (_) {
      final m = parseModule(
          '(module (rec (type \$t1 (sub (func (param i32)))) (type \$t2 (sub \$t1 (func (param i32))))))');
      expect(m.typeSubtyping[1].supertype).toEqual(0);
      expect(m.funcTypeIsNominalSubtype(1, 0)).toBeTruthy();

      return const Pass();
    })
    ..add('module/ref_is_null_folded_and_flat_pop_one_push_i32', (_) {
      final folded = parseModule(
          '(module (func (param funcref) (result i32) (ref.is_null (local.get 0))))');
      final flat = parseModule(
          '(module (func (param funcref) (result i32) local.get 0 ref.is_null))');
      // local.get 0 (0x20 0x00); ref.is_null (0xD1); end.
      expect(codeOf(folded, 0).toList()).toEqual([0x20, 0x00, 0xd1, 0x0b]);
      expect(codeOf(flat, 0).toList()).toEqual([0x20, 0x00, 0xd1, 0x0b]);

      return const Pass();
    })
    ..add('module/ref_i31_and_i31_get_s_get_u_folded_and_flat', (_) {
      // ref.i31 (0xFB 0x1C); i31.get_s (0xFB 0x1D); i31.get_u (0xFB 0x1E).
      final folded = parseModule('(module\n'
          '               (func (param i32) (result i32) (i31.get_s (ref.i31 (local.get 0))))\n'
          '               (func (param i32) (result i32) (i31.get_u (ref.i31 (local.get 0)))))');
      final flat = parseModule('(module\n'
          '               (func (param i32) (result i32) local.get 0 ref.i31 i31.get_s)\n'
          '               (func (param i32) (result i32) local.get 0 ref.i31 i31.get_u))');
      expect(codeOf(folded, 0).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x1c, 0xfb, 0x1d, 0x0b]);
      expect(codeOf(folded, 1).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x1c, 0xfb, 0x1e, 0x0b]);
      expect(codeOf(flat, 0).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x1c, 0xfb, 0x1d, 0x0b]);
      expect(codeOf(flat, 1).toList())
          .toEqual([0x20, 0x00, 0xfb, 0x1c, 0xfb, 0x1e, 0x0b]);

      return const Pass();
    })
    ..add('module/i31_value_type_syntax_in_params_results_locals_and_globals',
        (_) {
      // `(ref i31)`, `(ref null i31)`, and bare `i31ref` all parse as
      // the same ValueType.i31ref.
      final m = parseModule('(module\n'
          '               (global \$g (ref i31) (ref.i31 (i32.const 1)))\n'
          '               (global \$m (mut (ref null i31)) (ref.i31 (i32.const 2)))\n'
          '               (func (param \$a i31ref) (param \$b (ref i31)) (param \$c (ref null i31))\n'
          '                     (result i32) (local (ref i31))\n'
          '                 (i31.get_u (local.get 0))))');
      expect(m.globals[0].globalType.valueType == ValueType.i31ref)
          .toBeTruthy();
      expect(m.globals[1].globalType.valueType == ValueType.i31ref)
          .toBeTruthy();
      expect(m.types[0].params)
          .toEqual([ValueType.i31ref, ValueType.i31ref, ValueType.i31ref]);

      return const Pass();
    })
    ..add('module/ref_null_i31_encodes_heap_type_byte_0x6c', (_) {
      final m = parseModule(
          '(module (func (result i32) (i31.get_u (ref.null i31))))');
      // ref.null (0xD0) heap_type=0x6C (i31); i31.get_u (0xFB 0x1E); end.
      expect(codeOf(m, 0).toList()).toEqual([0xd0, 0x6c, 0xfb, 0x1e, 0x0b]);

      return const Pass();
    })
    ..add('module/tag_declarations_inline_and_explicit_export_real_shape', (_) {
      final m = parseModule(r'''(module
                   (tag)
                   (tag (param i32))
                   (tag (export "t2") (param i32))
                   (tag $t3 (param i32 f32))
                   (export "t3" (tag 3))
                 )''');
      expect(m.tags.length).toEqual(4);
      expect(m.types[m.tags[0]].params).toHaveLength(0);
      expect(m.types[m.tags[1]].params).toEqual([ValueType.i32]);
      expect(m.types[m.tags[3]].params).toEqual([ValueType.i32, ValueType.f32]);
      expect(m.exports.where((e) => e.kind == ExternalKind.tag).length)
          .toEqual(2);
      final t2 = m.exports.firstWhere((e) => e.name == 't2');
      expect(t2.index).toEqual(2);
      final t3 = m.exports.firstWhere((e) => e.name == 't3');
      expect(t3.index).toEqual(3);

      return const Pass();
    })
    ..add(
        'module/tag_import_inline_and_explicit_forms_share_the_combined_index_space',
        (_) {
      final m = parseModule(r'''(module
                   (tag $t0 (import "test" "t2") (param i32))
                   (import "test" "t3" (tag $t1 (param i32 f32)))
                 )''');
      expect(m.imports.length).toEqual(2);
      expect(m.imports[0].kind == ExternalKind.tag).toBeTruthy();
      expect(m.imports[1].kind == ExternalKind.tag).toBeTruthy();
      final t0info = m.imports[0].typeInfo;
      expect(t0info is ImportTag).toBeTruthy();
      expect(m.types[(t0info as ImportTag).typeIndex].params)
          .toEqual([ValueType.i32]);
      final t1info = m.imports[1].typeInfo;
      expect(t1info is ImportTag).toBeTruthy();
      expect(m.types[(t1info as ImportTag).typeIndex].params)
          .toEqual([ValueType.i32, ValueType.f32]);

      return const Pass();
    })
    ..add('module/throw_folded_and_flat_resolve_the_tag_name_to_a_leb128_index',
        (_) {
      final folded = parseModule(
          r'''(module (tag $e0) (tag $e1 (param i32)) (func (throw $e1) (i32.const 0)))''');
      // throw (0x08) tagidx=1 (leb128); i32.const 0; end.
      expect(codeOf(folded, 0).toList())
          .toEqual([0x08, 0x01, 0x41, 0x00, 0x0b]);

      final flat = parseModule(
          r'''(module (tag $e0) (tag $e1 (param i32)) (func throw $e1 i32.const 0))''');
      expect(codeOf(flat, 0).toList()).toEqual([0x08, 0x01, 0x41, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('module/throw_unknown_tag_name_is_a_clear_error', (_) {
      try {
        parseModule(r'''(module (func (throw $nope)))''');
        throw BootstrapAssertionError('expected UnknownIdentifier');
      } on UnknownIdentifier catch (e) {
        expect(e.space).toEqual('tag');
      }

      return const Pass();
    })
    ..add(
        'module/throw_ref_folded_and_flat_encode_the_bare_0x0a_opcode_no_immediate',
        (_) {
      final folded = parseModule(r'''(module (tag $e0) (func (throw_ref)))''');
      expect(codeOf(folded, 0).toList()).toEqual([0x0a, 0x0b]);

      final flat = parseModule(r'''(module (tag $e0) (func throw_ref))''');
      expect(codeOf(flat, 0).toList()).toEqual([0x0a, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/try_table_folded_catch_catch_all_catch_ref_catch_all_ref_encode_the_real_binary_shape',
        (_) {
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
      expect(code[0]).toEqual(0x02); // block
      // code[1] is the dedup'd type index for (result i32 i32).
      expect(code.sublist(2).toList()).toEqual([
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

      return const Pass();
    })
    ..add(
        'module/try_table_catch_all_and_ref_variants_parse_to_the_real_clause_bytes',
        (_) {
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
      // NOTE: `code` is Uint8List at runtime; TFV needs .toList() where
      // package:test deep-compared (hand-fixed: aliases defeat the migrator).
      expect(code.toList()).toEqual([
        0x02, 0x40, // block $h
        0x1f, 0x40, 0x01, 0x02, 0x00, 0x0b, // try_table (catch_all $h)
        0x1f, 0x40, 0x01, 0x01, 0x00, 0x00, 0x0b, // try_table (catch_ref $e $h)
        0x1f, 0x40, 0x01, 0x03, 0x00, 0x0b, // try_table (catch_all_ref $h)
        0x0b, // end block
        0x0b, // end function
      ]);

      return const Pass();
    })
    ..add('module/try_table_flat_form_matches_the_folded_encoding', (_) {
      final folded = parseModule(
          r'''(module (tag $e) (func (export "f") (block $h (try_table (catch $e $h) (throw $e)))))''');
      final flat = parseModule(
          r'''(module (tag $e) (func (export "f") block $h try_table (catch $e $h) throw $e end end))''');
      expect(codeOf(folded, 0).toList()).toEqual(codeOf(flat, 0).toList());

      return const Pass();
    })
    ..add(
        'module/try_table_body_that_throws_is_not_caught_by_this_repo_uncaught_propagates',
        (_) {
      final m = parseModule(
          r'''(module (tag $e) (func (export "f") (block $h (result i32) (try_table (result i32) (catch $e $h) (throw $e)) (return)) (i32.const 0)))''');
      expect(m.code[0].code.isNotEmpty).toBeTruthy();

      return const Pass();
    })
    ..add('module/ref_func_resolves_named_index_folded_and_flat', (_) {
      final folded = parseModule(
          r'''(module (func $tf) (func (result funcref) (ref.func $tf)))''');
      final flat = parseModule(
          r'''(module (func $tf) (func (result funcref) ref.func $tf))''');
      // ref.func (0xD2) + funcidx 0; end.
      expect(codeOf(folded, 1).toList()).toEqual([0xd2, 0x00, 0x0b]);
      expect(codeOf(flat, 1).toList()).toEqual([0xd2, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('module/table_get_set_resolve_named_table_folded_and_flat', (_) {
      final folded = parseModule(r'''(module
                   (table $t 1 funcref)
                   (func (param funcref)
                     (table.set $t (i32.const 0) (local.get 0))
                     (drop (table.get $t (i32.const 0)))))''');
      final code = codeOf(folded, 0);
      expect(hasWindow(code, [0x26, 0x00])).toBeTruthy();
      expect(hasWindow(code, [0x25, 0x00])).toBeTruthy();

      final flat = parseModule(r'''(module
                   (table $t 1 funcref)
                   (func (param funcref)
                     i32.const 0 local.get 0 table.set $t
                     i32.const 0 table.get $t drop))''');
      final flatCode = codeOf(flat, 0);
      expect(hasWindow(flatCode, [0x26, 0x00])).toBeTruthy();
      expect(hasWindow(flatCode, [0x25, 0x00])).toBeTruthy();

      return const Pass();
    })
    ..add('module/table_get_unknown_table_name_is_a_clean_error', (_) {
      try {
        parseModule(
            r'''(module (table 1 funcref) (func (drop (table.get $nope (i32.const 0)))))''');
        throw BootstrapAssertionError('expected UnknownIdentifier');
      } on UnknownIdentifier catch (e) {
        expect(e.space).toEqual('table');
      }

      return const Pass();
    })
    ..add('module/shared_memory_keyword_parses_and_sets_the_flag', (_) {
      final m = parseModule(r'''(module (memory 1 1 shared))''');
      expect(m.memories[0].shared).toBeTruthy();
      expect(m.memories[0].limits == const Limits(min: 1, max: 1)).toBeTruthy();

      return const Pass();
    })
    ..add('module/non_shared_memory_defaults_shared_to_false', (_) {
      final m = parseModule(r'''(module (memory 1 1))''');
      expect(m.memories[0].shared).toBeFalsy();

      return const Pass();
    })
    ..add('module/named_shared_memory_import_shorthand_sets_the_flag', (_) {
      final m =
          parseModule(r'''(module (memory $m (import "m" "n") 1 1 shared))''');
      expect(m.imports.length).toEqual(1);
      final info = m.imports[0].typeInfo;
      expect(info is ImportMemory).toBeTruthy();
      expect((info as ImportMemory).memoryType.shared).toBeTruthy();

      return const Pass();
    })
    ..add('module/atomic_load_store_folded_and_flat_emit_the_0xfe_prefix', (_) {
      final folded = parseModule(r'''(module (memory 1 1 shared)
                   (func (i32.atomic.store (i32.const 0) (i32.atomic.load (i32.const 0)))))''');
      final flat = parseModule(r'''(module (memory 1 1 shared)
                   (func i32.const 0 i32.const 0 i32.atomic.load i32.atomic.store))''');
      // i32.atomic.load: 0xFE 0x10; i32.atomic.store: 0xFE 0x17.
      for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
        expect(hasWindow(code, [0xfe, 0x10])).toBeTruthy();
        expect(hasWindow(code, [0xfe, 0x17])).toBeTruthy();
      }

      return const Pass();
    })
    ..add('module/atomic_rmw_and_cmpxchg_emit_correct_sub_opcodes', (_) {
      final m = parseModule(r'''(module (memory 1 1 shared)
                   (func (param i32 i32 i32)
                     (drop (i32.atomic.rmw.add (local.get 0) (local.get 1)))
                     (drop (i32.atomic.rmw.cmpxchg (local.get 0) (local.get 1) (local.get 2)))))''');
      final code = codeOf(m, 0);
      expect(hasWindow(code, [0xfe, 0x1e])).toBeTruthy();
      expect(hasWindow(code, [0xfe, 0x48])).toBeTruthy();

      return const Pass();
    })
    ..add('module/atomic_fence_folded_and_flat_take_no_immediate', (_) {
      final folded = parseModule(r'''(module (func (atomic.fence)))''');
      final flat = parseModule(r'''(module (func atomic.fence))''');
      expect(codeOf(folded, 0).toList()).toEqual([0xfe, 0x03, 0x0b]);
      expect(codeOf(flat, 0).toList()).toEqual([0xfe, 0x03, 0x0b]);

      return const Pass();
    })
    ..add('module/atomic_load_honors_explicit_align_and_offset', (_) {
      final m = parseModule(r'''(module (memory 1 1 shared)
                   (func (result i32) (i32.atomic.load offset=4 align=4 (i32.const 0))))''');
      // 0xFE 0x10 <align_log2=2> <offset=4>
      expect(codeOf(m, 0).toList())
          .toEqual([0x41, 0x00, 0xfe, 0x10, 0x02, 0x04, 0x0b]);

      return const Pass();
    })
    ..add('module/align_zero_is_rejected_as_malformed', (_) {
      try {
        parseModule(
            '(module (memory 0) (func (drop (i32.load8_s align=0 (i32.const 0)))))');
        throw BootstrapAssertionError('expected InvalidAlignment');
      } on InvalidAlignment catch (e) {
        expect(e.value).toEqual(0);
      }

      return const Pass();
    })
    ..add('module/align_non_power_of_two_is_rejected_as_malformed', (_) {
      // align=7: no log2(7) to encode.
      try {
        parseModule(
            '(module (memory 0) (func (drop (i32.load align=7 (i32.const 0)))))');
        throw BootstrapAssertionError('expected InvalidAlignment');
      } on InvalidAlignment catch (e) {
        expect(e.value).toEqual(7);
      }

      return const Pass();
    })
    ..add('module/align_non_power_of_two_rejected_on_store_too', (_) {
      try {
        parseModule(
            '(module (memory 0) (func (i64.store8 align=7 (i32.const 0) (i64.const 1))))');
        throw BootstrapAssertionError('expected InvalidAlignment');
      } on InvalidAlignment catch (e) {
        expect(e.value).toEqual(7);
      }

      return const Pass();
    })
    ..add('module/align_zero_rejected_on_memory64_load', (_) {
      try {
        parseModule(
            '(module (memory i64 0) (func (drop (i64.load align=0 (i64.const 0)))))');
        throw BootstrapAssertionError('expected InvalidAlignment');
      } on InvalidAlignment catch (e) {
        expect(e.value).toEqual(0);
      }

      return const Pass();
    })
    ..add('module/valid_power_of_two_alignments_still_parse', (_) {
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

      return const Pass();
    })
    ..add(
        'module/atomic_op_with_no_explicit_align_defaults_to_natural_not_zero',
        (_) {
      final m = parseModule(r'''(module (memory 1 1 shared)
                   (func (result i64) (i64.atomic.load (i32.const 0))))''');
      // i64.atomic.load's natural align is 8 bytes -> log2 = 3, NOT 0.
      expect(codeOf(m, 0).toList())
          .toEqual([0x41, 0x00, 0xfe, 0x11, 0x03, 0x00, 0x0b]);

      return const Pass();
    })
    ..add('module/unknown_atomic_instruction_name_is_a_clean_error', (_) {
      expect(() => parseModule(
              r'''(module (func (drop (i32.atomic.nonsense (i32.const 0)))))'''))
          .toThrow(UnknownInstruction);

      return const Pass();
    })
    ..add(
        'module/v128_const_folded_and_flat_emit_the_0xfd_prefix_and_real_16_bytes',
        (_) {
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
        expect(hasWindow(code, expected)).toBeTruthy();
      }

      return const Pass();
    })
    ..add('module/v128_const_supports_all_six_shapes', (_) {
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
        (
          'i64x2',
          'i64x2 1 2',
          [1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]
        ),
        (
          'f32x4',
          'f32x4 1.5 1.5 1.5 1.5',
          [
            0,
            0,
            0xc0,
            0x3f,
            0,
            0,
            0xc0,
            0x3f,
            0,
            0,
            0xc0,
            0x3f,
            0,
            0,
            0xc0,
            0x3f
          ]
        ),
        (
          'f64x2',
          'f64x2 1.5 1.5',
          [0, 0, 0, 0, 0, 0, 0xf8, 0x3f, 0, 0, 0, 0, 0, 0, 0xf8, 0x3f]
        ),
      ];
      for (final (_, literal, expectedBytes) in cases) {
        final src = '(module (func (drop (v128.const $literal))))';
        final m = parseModule(src);
        final code = codeOf(m, 0);
        expect(hasWindow(code, expectedBytes)).toBeTruthy();
      }

      return const Pass();
    })
    ..add('module/simd_i8x16_cmp_family_encodes_the_real_sub_opcodes', (_) {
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
      for (var i = 0; i < 10; i++) {
        expect(hasWindow(codeOf(m, i), [0xfd, subs[i]])).toBeTruthy();
      }

      return const Pass();
    })
    ..add('module/simd_i16x8_arith2_family_encodes_the_real_sub_opcodes', (_) {
      final m = parseModule(r'''(module
                   (func (param v128) (result v128) (i16x8.abs (local.get 0)))
                   (func (param v128 v128) (result v128) (i16x8.min_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.min_u (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.max_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.max_u (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.avgr_u (local.get 0) (local.get 1))))''');
      final subs = [0x80, 0x96, 0x97, 0x98, 0x99, 0x9b];
      for (var i = 0; i < 6; i++) {
        expect(hasWindow(codeOf(m, i), [0xfd, subs[i], 0x01])).toBeTruthy();
      }

      return const Pass();
    })
    ..add('module/simd_i16x8_from_i8x16_widening_encodes_the_real_sub_opcodes',
        (_) {
      final m = parseModule(r'''(module
                   (func (param v128) (result v128) (i16x8.extadd_pairwise_i8x16_s (local.get 0)))
                   (func (param v128) (result v128) (i16x8.extadd_pairwise_i8x16_u (local.get 0)))
                   (func (param v128 v128) (result v128) (i16x8.extmul_low_i8x16_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.extmul_high_i8x16_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.extmul_low_i8x16_u (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.extmul_high_i8x16_u (local.get 0) (local.get 1))))''');
      expect(hasWindow(codeOf(m, 0), [0xfd, 0x7c])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xfd, 0x7d])).toBeTruthy();
      expect(hasWindow(codeOf(m, 2), [0xfd, 0x9c, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 3), [0xfd, 0x9d, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 4), [0xfd, 0x9e, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(m, 5), [0xfd, 0x9f, 0x01])).toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/v128_load_and_store_encode_the_real_sub_opcodes_with_a_memarg',
        (_) {
      final m = parseModule(r'''(module (memory 1)
                   (func (param i32) (result v128) (v128.load offset=8 (local.get 0)))
                   (func (param i32 v128) (v128.store (local.get 0) (local.get 1))))''');
      // local.get 0 ; v128.load align=0 offset=8 ; end
      expect(codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x00, 0x00, 0x08, 0x0b]);
      // local.get 0 ; local.get 1 ; v128.store align=0 offset=0 ; end
      expect(codeOf(m, 1).toList())
          .toEqual([0x20, 0x00, 0x20, 0x01, 0xfd, 0x0b, 0x00, 0x00, 0x0b]);

      final flat = parseModule(
          '(module (memory 1) (func (param i32) (result v128) local.get 0 v128.load))');
      expect(codeOf(flat, 0).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x00, 0x00, 0x00, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/v128_load_splat_family_encodes_the_real_sub_opcodes_with_a_memarg',
        (_) {
      final m = parseModule(r'''(module (memory 1)
                   (func (param i32) (result v128) (v128.load8_splat offset=8 (local.get 0)))
                   (func (param i32) (result v128) (v128.load16_splat (local.get 0)))
                   (func (param i32) (result v128) (v128.load32_splat (local.get 0)))
                   (func (param i32) (result v128) (v128.load64_splat (local.get 0))))''');
      expect(codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x07, 0x00, 0x08, 0x0b]);
      expect(codeOf(m, 1).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x08, 0x00, 0x00, 0x0b]);
      expect(codeOf(m, 2).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x09, 0x00, 0x00, 0x0b]);
      expect(codeOf(m, 3).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x0a, 0x00, 0x00, 0x0b]);

      final flat = parseModule(
          '(module (memory 1) (func (param i32) (result v128) local.get 0 v128.load8_splat))');
      expect(codeOf(flat, 0).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x07, 0x00, 0x00, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/v128_load_zero_family_encodes_the_real_sub_opcodes_with_a_memarg',
        (_) {
      final m = parseModule(r'''(module (memory 1)
                   (func (param i32) (result v128) (v128.load32_zero offset=8 (local.get 0)))
                   (func (param i32) (result v128) (v128.load64_zero (local.get 0))))''');
      expect(codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x5c, 0x00, 0x08, 0x0b]);
      expect(codeOf(m, 1).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x5d, 0x00, 0x00, 0x0b]);

      final flat = parseModule(
          '(module (memory 1) (func (param i32) (result v128) local.get 0 v128.load32_zero))');
      expect(codeOf(flat, 0).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x5c, 0x00, 0x00, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/v128_load_extend_family_encodes_the_real_sub_opcodes_with_a_memarg',
        (_) {
      final m = parseModule(r'''(module (memory 1)
                   (func (param i32) (result v128) (v128.load8x8_s offset=8 (local.get 0)))
                   (func (param i32) (result v128) (v128.load8x8_u (local.get 0)))
                   (func (param i32) (result v128) (v128.load16x4_s (local.get 0)))
                   (func (param i32) (result v128) (v128.load16x4_u (local.get 0)))
                   (func (param i32) (result v128) (v128.load32x2_s (local.get 0)))
                   (func (param i32) (result v128) (v128.load32x2_u (local.get 0))))''');
      expect(codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x01, 0x00, 0x08, 0x0b]);
      expect(codeOf(m, 1).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x02, 0x00, 0x00, 0x0b]);
      expect(codeOf(m, 2).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x03, 0x00, 0x00, 0x0b]);
      expect(codeOf(m, 3).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x04, 0x00, 0x00, 0x0b]);
      expect(codeOf(m, 4).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x05, 0x00, 0x00, 0x0b]);
      expect(codeOf(m, 5).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x06, 0x00, 0x00, 0x0b]);

      final flat = parseModule(
          '(module (memory 1) (func (param i32) (result v128) local.get 0 v128.load8x8_s))');
      expect(codeOf(flat, 0).toList())
          .toEqual([0x20, 0x00, 0xfd, 0x01, 0x00, 0x00, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/v128_load8_lane_and_store8_lane_encode_the_real_sub_opcode_with_a_combined_memarg_and_lane_index',
        (_) {
      final m = parseModule(r'''(module (memory 1)
                   (func (param i32 v128) (result v128) (v128.load8_lane offset=8 5 (local.get 0) (local.get 1)))
                   (func (param i32 v128) (v128.store8_lane offset=8 5 (local.get 0) (local.get 1))))''');
      expect(codeOf(m, 0).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0xfd, 0x54, 0x00, 0x08, 0x05, 0x0b]);
      expect(codeOf(m, 1).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0xfd, 0x58, 0x00, 0x08, 0x05, 0x0b]);

      final flat = parseModule(
          '(module (memory 1) (func (param i32 v128) (result v128) local.get 0 local.get 1 v128.load8_lane 5))');
      expect(codeOf(flat, 0).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0xfd, 0x54, 0x00, 0x00, 0x05, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/v128_load16_lane_and_store16_lane_encode_the_real_sub_opcode_with_a_combined_memarg_and_lane_index',
        (_) {
      final m = parseModule(r'''(module (memory 1)
                   (func (param i32 v128) (result v128) (v128.load16_lane offset=8 5 (local.get 0) (local.get 1)))
                   (func (param i32 v128) (v128.store16_lane offset=8 5 (local.get 0) (local.get 1))))''');
      expect(codeOf(m, 0).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0xfd, 0x55, 0x00, 0x08, 0x05, 0x0b]);
      expect(codeOf(m, 1).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0xfd, 0x59, 0x00, 0x08, 0x05, 0x0b]);

      final flat = parseModule(
          '(module (memory 1) (func (param i32 v128) (result v128) local.get 0 local.get 1 v128.load16_lane 5))');
      expect(codeOf(flat, 0).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0xfd, 0x55, 0x00, 0x00, 0x05, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/v128_load32_lane_and_store32_lane_encode_the_real_sub_opcode_with_a_combined_memarg_and_lane_index',
        (_) {
      final m = parseModule(r'''(module (memory 1)
                   (func (param i32 v128) (result v128) (v128.load32_lane offset=8 2 (local.get 0) (local.get 1)))
                   (func (param i32 v128) (v128.store32_lane offset=8 2 (local.get 0) (local.get 1))))''');
      expect(codeOf(m, 0).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0xfd, 0x56, 0x00, 0x08, 0x02, 0x0b]);
      expect(codeOf(m, 1).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0xfd, 0x5a, 0x00, 0x08, 0x02, 0x0b]);

      final flat = parseModule(
          '(module (memory 1) (func (param i32 v128) (result v128) local.get 0 local.get 1 v128.load32_lane 2))');
      expect(codeOf(flat, 0).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0xfd, 0x56, 0x00, 0x00, 0x02, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/v128_load64_lane_and_store64_lane_encode_the_real_sub_opcode_with_a_combined_memarg_and_lane_index',
        (_) {
      final m = parseModule(r'''(module (memory 1)
                   (func (param i32 v128) (result v128) (v128.load64_lane offset=8 1 (local.get 0) (local.get 1)))
                   (func (param i32 v128) (v128.store64_lane offset=8 1 (local.get 0) (local.get 1))))''');
      expect(codeOf(m, 0).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0xfd, 0x57, 0x00, 0x08, 0x01, 0x0b]);
      expect(codeOf(m, 1).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0xfd, 0x5b, 0x00, 0x08, 0x01, 0x0b]);

      final flat = parseModule(
          '(module (memory 1) (func (param i32 v128) (result v128) local.get 0 local.get 1 v128.load64_lane 1))');
      expect(codeOf(flat, 0).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0xfd, 0x57, 0x00, 0x00, 0x01, 0x0b]);

      return const Pass();
    })
    ..add('module/i32x4_extract_lane_folded_and_flat_lane_index_leads', (_) {
      final folded = parseModule(
          r'''(module (func (result i32) (i32x4.extract_lane 2 (v128.const i32x4 10 20 30 40))))''');
      final flat = parseModule(
          r'''(module (func (result i32) v128.const i32x4 10 20 30 40 i32x4.extract_lane 2))''');
      // sub-opcode 0x1B then the raw lane index.
      for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
        expect(hasWindow(code, [0xfd, 0x1b, 0x02])).toBeTruthy();
      }

      return const Pass();
    })
    ..add('module/i8x16_swizzle_emits_the_prefix_and_no_immediate', (_) {
      final folded = parseModule(
          r'''(module (func (param v128 v128) (result v128) (i8x16.swizzle (local.get 0) (local.get 1))))''');
      final flat = parseModule(
          r'''(module (func (param v128 v128) (result v128) local.get 0 local.get 1 i8x16.swizzle))''');
      for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
        expect(hasWindow(code, [0xfd, 0x0e])).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/i8x16_shuffle_folded_and_flat_emit_the_16_byte_immediate_in_source_order',
        (_) {
      final folded =
          parseModule(r'''(module (func (param v128 v128) (result v128)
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
        expect(hasWindow(code, expected)).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/i8x16_shuffle_folded_and_flat_encode_a_non_identity_immediate_correctly',
        (_) {
      final imm = [3, 31, 0, 20, 15, 16, 7, 24, 1, 30, 9, 21, 12, 17, 5, 28];
      final watImm = imm.map((b) => b.toString()).join(' ');
      final folded = parseModule(
          '(module (func (param v128 v128) (result v128)\n'
          '                 (i8x16.shuffle $watImm (local.get 0) (local.get 1))))');
      final flat = parseModule('(module (func (param v128 v128) (result v128)\n'
          '                 local.get 0 local.get 1 i8x16.shuffle $watImm))');
      final expected = [0xfd, 0x0d, ...imm];
      for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
        expect(hasWindow(code, expected)).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/i8x16_extract_lane_s_and_u_folded_and_flat_lane_index_leads_and_covers_0_and_15',
        (_) {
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
            expect(hasWindow(code, [0xfd, subOpcode, lane])).toBeTruthy();
          }
        }
      }

      return const Pass();
    })
    ..add(
        'module/i8x16_replace_lane_folded_and_flat_lane_index_leads_and_two_operands_encode_in_order',
        (_) {
      final folded = parseModule(
          r'''(module (func (param v128 i32) (result v128) (i8x16.replace_lane 7 (local.get 0) (local.get 1))))''');
      final flat = parseModule(
          r'''(module (func (param v128 i32) (result v128) local.get 0 local.get 1 i8x16.replace_lane 7))''');
      for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
        expect(hasWindow(code, [0x20, 0x00])).toBeTruthy();
        expect(hasWindow(code, [0x20, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x17, 0x07])).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/pr37_extract_lane_family_folded_and_flat_lane_index_leads_covers_valid_extremes',
        (_) {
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
            expect(hasWindow(code, [0xfd, subOpcode, lane])).toBeTruthy();
          }
        }
      }

      return const Pass();
    })
    ..add(
        'module/pr37_replace_lane_family_folded_and_flat_lane_index_leads_two_operands_encode_in_order',
        (_) {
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
          expect(hasWindow(code, [0x20, 0x00])).toBeTruthy();
          expect(hasWindow(code, [0x20, 0x01])).toBeTruthy();
          expect(hasWindow(code, [0xfd, subOpcode, maxLane])).toBeTruthy();
        }
      }

      return const Pass();
    })
    ..add(
        'module/lane_index_accepts_hex_underscore_and_leading_zero_decimal_literals',
        (_) {
      for (final (name, laneText, subOpcode, laneByte) in [
        ('i8x16.extract_lane_s', '0x0f', 0x15, 15),
        ('i16x8.extract_lane_s', '0x07', 0x18, 7),
        ('i16x8.extract_lane_u', '0x0_7', 0x19, 7),
        ('i32x4.extract_lane', '03', 0x1b, 3),
      ]) {
        final module = parseModule(
            '(module (func (result i32) ($name $laneText (v128.const i32x4 0 0 0 0))))');
        final code = codeOf(module, 0);
        expect(hasWindow(code, [0xfd, subOpcode, laneByte])).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/lane_index_rejects_a_leading_sign_even_though_i32_literals_allow_one',
        (_) {
      // The lane-index grammar is unsigned-only (no +/- allowed).
      try {
        (() => parseLaneIndex('+3', 0))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }
      try {
        (() => parseLaneIndex('+0x0f', 0))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }
      try {
        (() => parseLaneIndex('-1', 0))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }
      expect(parseLaneIndex('3', 0)).toEqual(3);

      return const Pass();
    })
    ..add('module/simd_relaxed_dot_product_family_encodes_the_real_sub_opcodes',
        (_) {
      final m = parseModule(r'''(module
                   (func (param v128 v128) (result v128) (i16x8.relaxed_dot_i8x16_i7x16_s (local.get 0) (local.get 1)))
                   (func (param v128 v128 v128) (result v128) (i32x4.relaxed_dot_i8x16_i7x16_add_s (local.get 0) (local.get 1) (local.get 2))))''');
      expect(hasWindow(codeOf(m, 0), [0xfd, 0x92, 0x02])).toBeTruthy();
      expect(hasWindow(codeOf(m, 1), [0xfd, 0x93, 0x02])).toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/f32x4_arith3_family_encodes_the_real_two_byte_leb128_sub_opcodes',
        (_) {
      final folded =
          parseModule(r'''(module (func (param v128 v128) (result v128)
                   (f32x4.min (f32x4.mul (f32x4.abs (local.get 0)) (local.get 1)) (local.get 1))))''');
      final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                   local.get 0 f32x4.abs local.get 1 f32x4.mul local.get 1 f32x4.min))''');
      for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
        expect(hasWindow(code, [0xfd, 0xe0, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xe6, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xe8, 0x01])).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/f32x4_max_pmin_pmax_family_encodes_the_real_two_byte_leb128_sub_opcodes',
        (_) {
      final folded =
          parseModule(r'''(module (func (param v128 v128) (result v128)
                   (f32x4.pmax (f32x4.pmin (f32x4.max (local.get 0) (local.get 1)) (local.get 1)) (local.get 1))))''');
      final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                   local.get 0 local.get 1 f32x4.max local.get 1 f32x4.pmin local.get 1 f32x4.pmax))''');
      for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
        expect(hasWindow(code, [0xfd, 0xe9, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xea, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xeb, 0x01])).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/f64x2_abs_min_max_pmin_pmax_family_encodes_the_real_two_byte_leb128_sub_opcodes',
        (_) {
      final folded =
          parseModule(r'''(module (func (param v128 v128) (result v128)
                   (f64x2.pmax (f64x2.pmin (f64x2.max (f64x2.min (f64x2.abs (local.get 0)) (local.get 1)) (local.get 1)) (local.get 1)) (local.get 1))))''');
      final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                   local.get 0 f64x2.abs local.get 1 f64x2.min local.get 1 f64x2.max local.get 1 f64x2.pmin local.get 1 f64x2.pmax))''');
      for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
        expect(hasWindow(code, [0xfd, 0xec, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xf4, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xf5, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xf6, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xf7, 0x01])).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/f32x4_rounding_family_encodes_the_real_single_byte_leb128_sub_opcodes',
        (_) {
      final folded = parseModule(r'''(module (func (param v128) (result v128)
                   (f32x4.nearest (f32x4.trunc (f32x4.floor (f32x4.ceil (local.get 0)))))))''');
      final flat = parseModule(r'''(module (func (param v128) (result v128)
                   local.get 0 f32x4.ceil f32x4.floor f32x4.trunc f32x4.nearest))''');
      for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
        expect(hasWindow(code, [0xfd, 0x67])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x68])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x69])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x6a])).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/f64x2_rounding_family_encodes_ceil_floor_trunc_single_byte_and_nearest_two_byte',
        (_) {
      final folded = parseModule(r'''(module (func (param v128) (result v128)
                   (f64x2.nearest (f64x2.trunc (f64x2.floor (f64x2.ceil (local.get 0)))))))''');
      final flat = parseModule(r'''(module (func (param v128) (result v128)
                   local.get 0 f64x2.ceil f64x2.floor f64x2.trunc f64x2.nearest))''');
      for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
        expect(hasWindow(code, [0xfd, 0x74])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x75])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x7a])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x94, 0x01])).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/f32x4_arith_family_encodes_the_real_two_byte_leb128_sub_opcodes',
        (_) {
      final folded =
          parseModule(r'''(module (func (param v128 v128) (result v128)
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
        expect(hasWindow(code, [0xfd, 0xe1, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xe3, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xe4, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xe5, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xe7, 0x01])).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/f64x2_arith_family_encodes_the_real_two_byte_leb128_sub_opcodes',
        (_) {
      final folded =
          parseModule(r'''(module (func (param v128 v128) (result v128)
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
        expect(hasWindow(code, [0xfd, 0xed, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xef, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xf0, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xf1, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xf2, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xf3, 0x01])).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/f32x4_cmp_family_encodes_the_real_single_byte_leb128_sub_opcodes',
        (_) {
      final folded =
          parseModule(r'''(module (func (param v128 v128) (result v128)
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
        expect(hasWindow(code, [0xfd, 0x41])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x42])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x43])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x44])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x45])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x46])).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/f64x2_cmp_family_encodes_the_real_single_byte_leb128_sub_opcodes',
        (_) {
      final folded =
          parseModule(r'''(module (func (param v128 v128) (result v128)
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
        expect(hasWindow(code, [0xfd, 0x47])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x48])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x49])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x4a])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x4b])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0x4c])).toBeTruthy();
      }

      return const Pass();
    })
    ..add('module/simd_sat_add_sub_family_encodes_the_real_sub_opcodes', (_) {
      final folded = parseModule(r'''(module
                   (func (param v128 v128) (result v128) (i8x16.add_sat_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i8x16.add_sat_u (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i8x16.sub_sat_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i8x16.sub_sat_u (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.add_sat_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.add_sat_u (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.sub_sat_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.sub_sat_u (local.get 0) (local.get 1))))''');
      expect(hasWindow(codeOf(folded, 0), [0xfd, 0x6f])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 1), [0xfd, 0x70])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 2), [0xfd, 0x72])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 3), [0xfd, 0x73])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 4), [0xfd, 0x8f, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 5), [0xfd, 0x90, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 6), [0xfd, 0x92, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 7), [0xfd, 0x93, 0x01])).toBeTruthy();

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
      expect(hasWindow(flatCode, [0xfd, 0x6f])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0x70])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0x72])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0x73])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0x8f, 0x01])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0x90, 0x01])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0x92, 0x01])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0x93, 0x01])).toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/i32x4_f32x4_conversion_family_encodes_the_real_two_byte_leb128_sub_opcodes',
        (_) {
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
        expect(hasWindow(code, [0xfd, 0xf8, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xf9, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xfa, 0x01])).toBeTruthy();
        expect(hasWindow(code, [0xfd, 0xfb, 0x01])).toBeTruthy();
      }

      return const Pass();
    })
    ..add('module/simd_i16x8_q15mulr_sat_s_encodes_the_real_sub_opcode', (_) {
      final folded = parseModule(
          r'''(module (func (param v128 v128) (result v128) (i16x8.q15mulr_sat_s (local.get 0) (local.get 1))))''');
      final flat = parseModule(r'''(module (func (param v128 v128) (result v128)
                   local.get 0
                   local.get 1
                   i16x8.q15mulr_sat_s))''');
      for (final code in [codeOf(folded, 0), codeOf(flat, 0)]) {
        expect(hasWindow(code, [0xfd, 0x82, 0x01])).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'module/i32x4_trunc_sat_f64x2_zero_family_encodes_the_real_two_byte_leb128_sub_opcodes',
        (_) {
      final folded = parseModule(r'''(module (func (param v128) (result v128)
                   (i32x4.trunc_sat_f64x2_u_zero
                     (v128.const f64x2 0 0))))''');
      final flat = parseModule(r'''(module (func (param v128) (result v128)
                   local.get 0
                   i32x4.trunc_sat_f64x2_s_zero
                   drop
                   local.get 0
                   i32x4.trunc_sat_f64x2_u_zero))''');
      expect(hasWindow(codeOf(folded, 0), [0xfd, 0xfd, 0x01])).toBeTruthy();
      final flatCode = codeOf(flat, 0);
      expect(hasWindow(flatCode, [0xfd, 0xfc, 0x01])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0xfd, 0x01])).toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/simd_extend_low_high_family_encodes_the_real_two_byte_leb128_sub_opcodes',
        (_) {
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
        expect(hasWindow(codeOf(folded, i), [0xfd, subs[i], 0x01]))
            .toBeTruthy();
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
      expect(hasWindow(flatCode, [0xfd, 0x87, 0x01])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0x8a, 0x01])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0xa7, 0x01])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0xaa, 0x01])).toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/simd_i64x2_extend_low_high_family_encodes_the_real_two_byte_leb128_sub_opcodes',
        (_) {
      final folded = parseModule(r'''(module
                   (func (param v128) (result v128) (i64x2.extend_low_i32x4_s (local.get 0)))
                   (func (param v128) (result v128) (i64x2.extend_high_i32x4_s (local.get 0)))
                   (func (param v128) (result v128) (i64x2.extend_low_i32x4_u (local.get 0)))
                   (func (param v128) (result v128) (i64x2.extend_high_i32x4_u (local.get 0))))''');
      expect(hasWindow(codeOf(folded, 0), [0xfd, 0xc7, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 1), [0xfd, 0xc8, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 2), [0xfd, 0xc9, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 3), [0xfd, 0xca, 0x01])).toBeTruthy();

      final flat = parseModule(r'''(module (func (param v128) (result v128)
                   local.get 0
                   i64x2.extend_low_i32x4_s
                   drop
                   local.get 0
                   i64x2.extend_high_i32x4_u))''');
      final flatCode = codeOf(flat, 0);
      expect(hasWindow(flatCode, [0xfd, 0xc7, 0x01])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0xca, 0x01])).toBeTruthy();

      return const Pass();
    })
    ..add('module/simd_narrow_saturating_family_encodes_the_real_sub_opcodes',
        (_) {
      final folded = parseModule(r'''(module
                   (func (param v128 v128) (result v128) (i8x16.narrow_i16x8_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i8x16.narrow_i16x8_u (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.narrow_i32x4_s (local.get 0) (local.get 1)))
                   (func (param v128 v128) (result v128) (i16x8.narrow_i32x4_u (local.get 0) (local.get 1))))''');
      expect(hasWindow(codeOf(folded, 0), [0xfd, 0x65])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 1), [0xfd, 0x66])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 2), [0xfd, 0x85, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 3), [0xfd, 0x86, 0x01])).toBeTruthy();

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
      expect(hasWindow(flatCode, [0xfd, 0x65])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0x66])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0x85, 0x01])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0x86, 0x01])).toBeTruthy();

      return const Pass();
    })
    ..add(
        'module/simd_promote_demote_convert_low_family_encodes_the_real_sub_opcodes',
        (_) {
      final folded = parseModule(r'''(module
                   (func (param v128) (result v128) (f32x4.demote_f64x2_zero (local.get 0)))
                   (func (param v128) (result v128) (f64x2.promote_low_f32x4 (local.get 0)))
                   (func (param v128) (result v128) (f64x2.convert_low_i32x4_s (local.get 0)))
                   (func (param v128) (result v128) (f64x2.convert_low_i32x4_u (local.get 0))))''');
      expect(hasWindow(codeOf(folded, 0), [0xfd, 0x5e])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 1), [0xfd, 0x5f])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 2), [0xfd, 0xfe, 0x01])).toBeTruthy();
      expect(hasWindow(codeOf(folded, 3), [0xfd, 0xff, 0x01])).toBeTruthy();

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
      expect(hasWindow(flatCode, [0xfd, 0x5e])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0x5f])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0xfe, 0x01])).toBeTruthy();
      expect(hasWindow(flatCode, [0xfd, 0xff, 0x01])).toBeTruthy();

      return const Pass();
    })
    ..add('module/v128_const_unknown_shape_is_a_clear_error', (_) {
      expect(() => parseModule(
              r'''(module (func (drop (v128.const bogus 1 2 3 4))))'''))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add('module/v128_const_too_few_lanes_is_a_clear_error', (_) {
      expect(() => parseModule(
              r'''(module (func (drop (v128.const i32x4 1 2 3))))'''))
          .toThrow(UnexpectedEof);

      return const Pass();
    })
    ..add('module/v128_const_out_of_range_float_magnitude_is_rejected', (_) {
      // `0x1p128` = 2^128 is far past f32::MAX: "constant out of range".
      try {
        parseModule(
            r'''(module (func (drop (v128.const f32x4 0x1p128 0x1p128 0x1p128 0x1p128))))''');
        throw BootstrapAssertionError('expected InvalidNumericLiteralForType');
      } on InvalidNumericLiteralForType catch (e) {
        expect(e.ty).toEqual('f32');
      }

      return const Pass();
    })
    ..add('module/v128_const_leading_dot_float_literal_is_rejected', (_) {
      try {
        parseModule(
            r'''(module (func (drop (v128.const f32x4 .0 .0 .0 .0))))''');
        throw BootstrapAssertionError('expected InvalidNumericLiteral');
      } on InvalidNumericLiteral catch (_) {}

      return const Pass();
    })
    ..add(
        'module/v128_const_misplaced_underscore_cannot_manufacture_a_hex_prefix',
        (_) {
      try {
        parseModule(
            r'''(module (global v128 (v128.const i32x4 0_x100 0_x100 0_x100 0_x100)))''');
        throw BootstrapAssertionError('expected InvalidNumericLiteral');
      } on InvalidNumericLiteral catch (_) {}

      return const Pass();
    })
    ..add('module/v128_const_doubled_underscore_in_hex_digits_is_rejected',
        (_) {
      try {
        parseModule(
            r'''(module (global v128 (v128.const i64x2 0xff__ffff_ffff_ffff 0xff__ffff_ffff_ffff)))''');
        throw BootstrapAssertionError('expected InvalidNumericLiteral');
      } on InvalidNumericLiteral catch (_) {}

      return const Pass();
    })
    ..add('module/v128_const_extra_lane_literal_is_a_clear_error', (_) {
      expect(() => parseModule(
              r'''(module (func (drop (v128.const i32x4 1 2 3 4 5))))'''))
          .toThrow(UnexpectedToken);

      return const Pass();
    })
    ..add(
        'module/v128_const_valid_literals_are_unaffected_by_the_stricter_checks',
        (_) {
      final m = parseModule(r'''(module
                   (func (drop (v128.const i32x4 1_000_000 0xffff_ffff 0x1_0000 42)))
                   (func (drop (v128.const f32x4 inf -inf 1.0 0x1.8p3))))''');
      expect(m.code.length).toEqual(2);

      return const Pass();
    })
    ..add('module/nullfuncref_keyword_parses_to_its_own_value_type', (_) {
      final m = parseModule(
          r'''(module (global $g nullfuncref (ref.null nofunc)))''');
      expect(m.globals[0].globalType.valueType == ValueType.nullFuncref)
          .toBeTruthy();

      return const Pass();
    })
    ..add('module/nullexternref_keyword_parses_to_its_own_value_type', (_) {
      final m = parseModule(
          r'''(module (global $g nullexternref (ref.null noextern)))''');
      expect(m.globals[0].globalType.valueType == ValueType.nullExternref)
          .toBeTruthy();

      return const Pass();
    })
    ..add('module/nullexnref_keyword_parses_to_its_own_value_type', (_) {
      final m =
          parseModule(r'''(module (global $g nullexnref (ref.null noexn)))''');
      expect(m.globals[0].globalType.valueType == ValueType.nullExnref)
          .toBeTruthy();

      return const Pass();
    })
    ..add('module/nullref_keyword_parses_to_its_own_value_type', (_) {
      final m =
          parseModule(r'''(module (global $g nullref (ref.null none)))''');
      expect(m.globals[0].globalType.valueType == ValueType.nullRef)
          .toBeTruthy();

      return const Pass();
    })
    ..add('module/bottom_ref_type_keywords_also_work_as_function_result_types',
        (_) {
      final m = parseModule(r'''(module
                   (global $nf nullfuncref (ref.null nofunc))
                   (func (export "f") (result nullfuncref) (global.get $nf)))''');
      expect(m.types[0].results).toEqual([ValueType.nullFuncref]);

      return const Pass();
    })
    ..add('module/ref_null_nofunc_emits_the_verified_tag_byte', (_) {
      final m = parseModule(
          r'''(module (global $g nullfuncref (ref.null nofunc)))''');
      expect(m.globals[0].initExpr.toList()).toEqual([0xd0, 0x73, 0x0b]);

      return const Pass();
    })
    ..add('module/ref_null_noextern_emits_the_verified_tag_byte', (_) {
      final m = parseModule(
          r'''(module (global $g nullexternref (ref.null noextern)))''');
      expect(m.globals[0].initExpr.toList()).toEqual([0xd0, 0x72, 0x0b]);

      return const Pass();
    })
    ..add('module/ref_null_noexn_emits_the_verified_tag_byte', (_) {
      final m =
          parseModule(r'''(module (global $g nullexnref (ref.null noexn)))''');
      expect(m.globals[0].initExpr.toList()).toEqual([0xd0, 0x74, 0x0b]);

      return const Pass();
    })
    ..add('module/ref_null_none_emits_the_verified_tag_byte', (_) {
      final m =
          parseModule(r'''(module (global $g nullref (ref.null none)))''');
      expect(m.globals[0].initExpr.toList()).toEqual([0xd0, 0x71, 0x0b]);

      return const Pass();
    })
    ..add('module/export_name_with_actual_unicode_content_still_parses', (_) {
      // A real multi-byte UTF-8 name must still be accepted.
      final m =
          parseModule(r'''(module (func (export "\e4\bd\a0\e5\a5\bd")))''');
      expect(m.exports[0].name).toEqual('你好');

      return const Pass();
    })
    ..add('module/export_name_rejects_overlong_two_byte_encoding', (_) {
      // `\c0\80` is an overlong encoding of NUL -- disallowed.
      try {
        parseModule(r'''(module (func (export "\c0\80")))''');
        throw BootstrapAssertionError('expected InvalidUtf8');
      } on InvalidUtf8 catch (_) {}

      return const Pass();
    })
    ..add('module/export_name_rejects_isolated_continuation_byte', (_) {
      try {
        parseModule(r'''(module (func (export "\80")))''');
        throw BootstrapAssertionError('expected InvalidUtf8');
      } on InvalidUtf8 catch (_) {}

      return const Pass();
    })
    ..add('module/export_name_rejects_truncated_multi_byte_sequence', (_) {
      try {
        parseModule(r'''(module (func (export "\c2")))''');
        throw BootstrapAssertionError('expected InvalidUtf8');
      } on InvalidUtf8 catch (_) {}

      return const Pass();
    })
    ..add('module/export_name_rejects_utf8_encoded_surrogate_half', (_) {
      // `\ed\a0\80` encodes U+D800, a surrogate half -- never valid UTF-8.
      try {
        parseModule(r'''(module (func (export "\ed\a0\80")))''');
        throw BootstrapAssertionError('expected InvalidUtf8');
      } on InvalidUtf8 catch (_) {}

      return const Pass();
    })
    ..add('module/import_module_and_field_names_are_also_utf8_validated', (_) {
      try {
        parseModule(r'''(module (import "\80" "n" (func)))''');
        throw BootstrapAssertionError('expected InvalidUtf8');
      } on InvalidUtf8 catch (_) {}
      try {
        parseModule(r'''(module (import "m" "\80" (func)))''');
        throw BootstrapAssertionError('expected InvalidUtf8');
      } on InvalidUtf8 catch (_) {}

      return const Pass();
    })
    ..add('module/module_level_export_name_is_also_utf8_validated', (_) {
      try {
        parseModule(r'''(module (func $f) (export "\80" (func $f)))''');
        throw BootstrapAssertionError('expected InvalidUtf8');
      } on InvalidUtf8 catch (_) {}

      return const Pass();
    })
    ..add('module/untyped_select_folded_form_is_unaffected', (_) {
      final m = parseModule(r'''(module (func (param i32 i32 i32) (result i32)
                   (select (local.get 0) (local.get 1) (local.get 2))))''');
      expect(codeOf(m, 0).toList())
          .toEqual([0x20, 0x00, 0x20, 0x01, 0x20, 0x02, 0x1b, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/typed_select_folded_form_i32_encodes_0x1c_with_one_result_type',
        (_) {
      final m = parseModule(r'''(module (func (param i32 i32 i32) (result i32)
                   (select (result i32) (local.get 0) (local.get 1) (local.get 2))))''');
      expect(codeOf(m, 0).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0x20, 0x02, 0x1c, 0x01, 0x7f, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/typed_select_folded_form_funcref_encodes_0x1c_with_funcref_type',
        (_) {
      final m = parseModule(r'''(module (table 1 funcref)
                   (func (param funcref funcref i32) (result funcref)
                     (select (result funcref) (local.get 0) (local.get 1) (local.get 2))))''');
      expect(codeOf(m, 0).toList()).toEqual(
          [0x20, 0x00, 0x20, 0x01, 0x20, 0x02, 0x1c, 0x01, 0x70, 0x0b]);

      return const Pass();
    })
    ..add('module/typed_select_flat_stream_form_encodes_0x1c', (_) {
      final m = parseModule(
          r'''(module (func (result i32) unreachable select (result i32)))''');
      expect(codeOf(m, 0).toList()).toEqual([0x00, 0x1c, 0x01, 0x7f, 0x0b]);

      return const Pass();
    })
    ..add('module/typed_select_multiple_leading_result_clauses_concatenate',
        (_) {
      final m = parseModule(
          r'''(module (func (result i32) unreachable select (result i32) (result)))''');
      expect(codeOf(m, 0).toList()).toEqual([0x00, 0x1c, 0x01, 0x7f, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/call_indirect_flat_form_does_not_swallow_the_next_bare_instruction',
        (_) {
      final m = parseModule(
          r'''(module (type $t (func)) (table 1 funcref) (func unreachable call_indirect nop))''');
      expect(codeOf(m, 0).toList())
          .toEqual([0x00, 0x11, 0x00, 0x00, 0x01, 0x0b]);

      return const Pass();
    })
    ..add(
        'module/call_indirect_flat_form_still_resolves_a_real_leading_table_token',
        (_) {
      final m = parseModule(r'''(module (type $t (func)) (table $t0 1 funcref)
                   (func unreachable call_indirect $t0 (type $t) nop))''');
      expect(codeOf(m, 0).toList())
          .toEqual([0x00, 0x11, 0x00, 0x00, 0x01, 0x0b]);

      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
