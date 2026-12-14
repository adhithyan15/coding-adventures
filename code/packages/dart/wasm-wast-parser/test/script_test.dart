import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_wasm_wast_parser/src/errors.dart';
import 'package:coding_adventures_wasm_wast_parser/src/module.dart';
import 'package:coding_adventures_wasm_wast_parser/src/script.dart';

Uint8List v128OfI32(int n) {
  final bytes = Uint8List(16);
  final bd = ByteData.sublistView(bytes);
  for (var lane = 0; lane < 4; lane++) {
    bd.setInt32(lane * 4, n, Endian.little);
  }
  return bytes;
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('script/parses_bare_module_directive', (_) {
      final dirs = parseScript('(module (func (result i32) (i32.const 42)))');
      expect(dirs.length).toEqual(1);
      expect(dirs[0] is DirectiveModule).toBeTruthy();
      expect((dirs[0] as DirectiveModule).id).toBeNull();

      return const Pass();
    })
    ..add('script/a_whole_script_of_bare_module_fields_is_one_implicit_module',
        (_) {
      final dirs = parseScript(r'''(func) (memory 0) (func (export "f"))''');
      expect(dirs.length).toEqual(1);
      final d = dirs[0];
      expect(d is DirectiveModule).toBeTruthy();
      expect((d as DirectiveModule).id).toBeNull();
      final result = d.result;
      expect(result is ModuleBuildOk).toBeTruthy();
      final module = (result as ModuleBuildOk).module;
      expect(module.functions.length).toEqual(2);
      expect(module.memories.length).toEqual(1);
      expect(module.exports.length).toEqual(1);
      expect(module.exports[0].name).toEqual('f');

      return const Pass();
    })
    ..add(
        'script/a_script_with_a_real_module_directive_is_not_treated_as_inline_fields',
        (_) {
      final dirs = parseScript(
          r'''(module (func $f (export "f") (result i32) (i32.const 1))) (assert_return (invoke "f") (i32.const 1))''');
      expect(dirs.length).toEqual(2);
      expect(dirs[0] is DirectiveModule).toBeTruthy();
      expect(dirs[1] is DirectiveAssertReturn).toBeTruthy();

      return const Pass();
    })
    ..add('script/an_empty_script_parses_to_zero_directives', (_) {
      expect(parseScript('')).toHaveLength(0);
      expect(parseScript('   ;; just a comment\n')).toHaveLength(0);

      return const Pass();
    })
    ..add('script/a_bare_annotation_at_top_level_is_silently_skipped', (_) {
      final dirs = parseScript(r'''(@a) (module (func))''');
      expect(dirs.length).toEqual(1);
      expect(dirs[0] is DirectiveModule).toBeTruthy();

      return const Pass();
    })
    ..add(
        'script/annotations_interspersed_through_a_whole_module_do_not_break_parsing',
        (_) {
      final src = r'''
              ((@a) module (@a) $m (@a)
                ((@a) import (@a) "spectest" (@a) "global_i32" (@a)
                  ((@a) global (@a) $g (@a) i32 (@a)) (@a)
                ) (@a)
                ((@a) func (@a) $f (@a)
                  ((@a) export (@a) "f" (@a)) (@a)
                  ((@a) param (@a) i32 (@a)) (@a)
                  ((@a) result (@a) i32 (@a)) (@a)
                  ((@a) i32.add (@a)
                    ((@a) local.get (@a) 0 (@a)) (@a)
                    ((@a) i32.const (@a) 1 (@a))
                  )
                ) (@a)
              )
          ''';
      final dirs = parseScript(src);
      expect(dirs.length).toEqual(1);
      final d = dirs[0];
      expect(d is DirectiveModule).toBeTruthy();
      final result = (d as DirectiveModule).result;
      expect(result is ModuleBuildOk).toBeTruthy();
      final module = (result as ModuleBuildOk).module;
      expect(module.imports.length).toEqual(1);
      expect(module.functions.length).toEqual(1);
      expect(module.exports.length).toEqual(1);
      expect(module.exports[0].name).toEqual('f');

      return const Pass();
    })
    ..add('script/annotation_with_an_adjacent_quoted_id_is_accepted', (_) {
      final dirs = parseScript(r'''(module (@"a") (func))''');
      expect(dirs.length).toEqual(1);
      expect(dirs[0] is DirectiveModule).toBeTruthy();

      return const Pass();
    })
    ..add('script/bare_at_sign_with_no_id_is_malformed', (_) {
      try {
        (() => parseModule('(@)'))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }

      return const Pass();
    })
    ..add('script/at_sign_followed_by_whitespace_then_an_id_is_malformed', (_) {
      try {
        (() => parseModule('(@ x)'))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }

      return const Pass();
    })
    ..add('script/empty_quoted_annotation_id_is_malformed', (_) {
      try {
        (() => parseModule(r'''(@"")'''))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }

      return const Pass();
    })
    ..add('script/nested_annotation_forms_are_dropped_as_a_unit', (_) {
      final dirs = parseScript(
          r'''(module (@a x-y $yz "aa" -2 0.3 0x3 (bla) () ("aa" a)) (func))''');
      expect(dirs.length).toEqual(1);
      expect(dirs[0] is DirectiveModule).toBeTruthy();

      return const Pass();
    })
    ..add('script/module_directive_captures_its_own_name', (_) {
      final dirs =
          parseScript('(module \$Mf (func (result i32) (i32.const 42)))');
      expect(dirs.length).toEqual(1);
      final d = dirs[0];
      expect(d is DirectiveModule).toBeTruthy();
      expect((d as DirectiveModule).id).toEqual('\$Mf');

      return const Pass();
    })
    ..add('script/parses_assert_return_with_exact_values', (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f" (i32.const 1) (i64.const 2)) (i32.const 3))''');
      final d = dirs[0];
      expect(d is DirectiveAssertReturn).toBeTruthy();
      final ar = d as DirectiveAssertReturn;
      final a = ar.action;
      expect(a is ActionInvoke).toBeTruthy();
      final inv = a as ActionInvoke;
      expect(inv.name).toEqual('f');
      expect(inv.module).toBeNull();
      expect(inv.args)
          .toEqual([const ConstValueI32(1), const ConstValueI64(2)]);
      expect(ar.expected).toEqual([const ExpectedValue(ConstValueI32(3))]);

      return const Pass();
    })
    ..add('script/parses_assert_return_nan_classes', (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f") (f32.const nan:canonical) (f64.const nan:arithmetic))''');
      final d = dirs[0] as DirectiveAssertReturn;
      expect(d.expected).toEqual(
          [const ExpectedNanCanonicalF32(), const ExpectedNanArithmeticF64()]);

      return const Pass();
    })
    ..add('script/parses_assert_trap_with_message', (_) {
      final dirs = parseScript(
          r'''(assert_trap (invoke "div0" (i32.const 1) (i32.const 0)) "integer divide by zero")''');
      final d = dirs[0] as DirectiveAssertTrap;
      final a = d.action as ActionInvoke;
      expect(a.name).toEqual('div0');
      expect(d.message).toEqual('integer divide by zero');

      return const Pass();
    })
    ..add('script/parses_assert_exception_no_message_real_corpus_shape', (_) {
      final dirs = parseScript(
          r'''(assert_exception (invoke "throw-if" (i32.const 10)))''');
      final d = dirs[0] as DirectiveAssertException;
      expect((d.action as ActionInvoke).name).toEqual('throw-if');

      return const Pass();
    })
    ..add('script/parses_register_directive', (_) {
      final dirs = parseScript(r'''(register "test-module" $M)''');
      expect(dirs[0] ==
              const DirectiveRegister(name: 'test-module', moduleName: '\$M'))
          .toBeTruthy();

      return const Pass();
    })
    ..add('script/parses_get_action', (_) {
      final dirs = parseScript(r'''(assert_return (get "g") (i32.const 42))''');
      final d = dirs[0] as DirectiveAssertReturn;
      expect((d.action as ActionGet).name).toEqual('g');

      return const Pass();
    })
    ..add('script/assert_invalid_captures_raw_module_without_building_it', (_) {
      final dirs = parseScript(
          r'''(assert_invalid (module (func (result i32) (i64.const 1))) "type mismatch")''');
      final d = dirs[0] as DirectiveAssertInvalid;
      expect(d.module is ModuleSourceText).toBeTruthy();
      expect(d.message).toEqual('type mismatch');

      return const Pass();
    })
    ..add('script/assert_malformed_binary_variant_concatenates_string_bytes',
        (_) {
      final dirs = parseScript(
          r'''(assert_malformed (module binary "\00\61\73\6d" "\01\00\00\00") "bad")''');
      final d = dirs[0] as DirectiveAssertMalformed;
      final mod = d.module as ModuleSourceBinary;
      expect(mod.bytes.toList())
          .toEqual([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

      return const Pass();
    })
    ..add(
        'script/module_quote_directive_builds_a_real_module_from_the_abbreviated_form',
        (_) {
      final dirs = parseScript(
          r'''(module quote "(func (export \"f\") (result i32) (i32.const 42))")''');
      final d = dirs[0] as DirectiveModule;
      final result = d.result;
      expect(result is ModuleBuildOk).toBeTruthy();
      final m = (result as ModuleBuildOk).module;
      expect(m.functions.length).toEqual(1);
      expect(m.exports[0].name).toEqual('f');

      return const Pass();
    })
    ..add(
        'script/module_binary_directive_builds_a_real_module_from_decoded_bytes',
        (_) {
      final dirs =
          parseScript(r'''(module binary "\00\61\73\6d\01\00\00\00")''');
      final d = dirs[0] as DirectiveModule;
      final result = d.result as ModuleBuildOk;
      // A binary module with no data count section genuinely has none.
      expect(result.module.missingDataCountSection).toBeTruthy();
      expect(result.module.functions).toHaveLength(0);

      return const Pass();
    })
    ..add('script/multi_directive_script_parses_in_order', (_) {
      final dirs = parseScript(
          r'''(module $m (func (export "f") (result i32) (i32.const 42)))
                 (assert_return (invoke $m "f") (i32.const 42))''');
      expect(dirs.length).toEqual(2);
      expect(dirs[0] is DirectiveModule).toBeTruthy();
      final d = dirs[1] as DirectiveAssertReturn;
      expect((d.action as ActionInvoke).module).toEqual('\$m');

      return const Pass();
    })
    ..add(
        'script/a_module_using_an_unbuildable_instruction_does_not_abort_parsing_the_rest_of_the_script',
        (_) {
      final dirs = parseScript(
          r'''(module $good1 (func (export "f") (result i32) (i32.const 1)))
                 (module $bad (func (export "g") (result i32) (this.is.not.a.real.opcode)))
                 (module $good2 (func (export "h") (result i32) (i32.const 2)))
                 (assert_return (invoke $good1 "f") (i32.const 1))
                 (assert_return (invoke $good2 "h") (i32.const 2))''');
      expect(dirs.length).toEqual(5);
      expect((dirs[0] as DirectiveModule).result.isOk).toBeTruthy();
      final bad = (dirs[1] as DirectiveModule).result;
      expect(bad is ModuleBuildErr).toBeTruthy();
      expect((bad as ModuleBuildErr).message)
          .toContain('this.is.not.a.real.opcode');
      expect((dirs[2] as DirectiveModule).result.isOk).toBeTruthy();
      expect(dirs[3] is DirectiveAssertReturn).toBeTruthy();
      expect(dirs[4] is DirectiveAssertReturn).toBeTruthy();

      return const Pass();
    })
    ..add('script/a_genuine_syntax_error_still_aborts_the_whole_script', (_) {
      try {
        (() => parseScript(r'''(module (func (result i32) i32.const 1)'''))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(e is WastParseError).toBeTruthy();
      }

      return const Pass();
    })
    ..add('script/register_missing_name_errors_cleanly_not_panics', (_) {
      try {
        parseScript('(register)');
        throw BootstrapAssertionError('expected UnexpectedEof');
      } on UnexpectedEof catch (_) {}

      return const Pass();
    })
    ..add('script/assert_return_missing_action_errors_cleanly_not_panics', (_) {
      try {
        parseScript('(assert_return)');
        throw BootstrapAssertionError('expected UnexpectedEof');
      } on UnexpectedEof catch (_) {}

      return const Pass();
    })
    ..add('script/assert_exhaustion_missing_message_errors_cleanly_not_panics',
        (_) {
      try {
        parseScript(r'''(assert_exhaustion (invoke "f"))''');
        throw BootstrapAssertionError('expected UnexpectedEof');
      } on UnexpectedEof catch (_) {}

      return const Pass();
    })
    ..add('script/assert_trap_missing_message_errors_cleanly_not_panics', (_) {
      try {
        parseScript(r'''(assert_trap (invoke "f" (i32.const 1)))''');
        throw BootstrapAssertionError('expected UnexpectedEof');
      } on UnexpectedEof catch (_) {}

      return const Pass();
    })
    ..add('script/assert_malformed_missing_message_errors_cleanly_not_panics',
        (_) {
      try {
        parseScript(r'''(assert_malformed (module binary "\00"))''');
        throw BootstrapAssertionError('expected UnexpectedEof');
      } on UnexpectedEof catch (_) {}

      return const Pass();
    })
    ..add('script/invoke_with_empty_list_argument_errors_cleanly_not_panics',
        (_) {
      try {
        parseScript(r'''(assert_return (invoke "f" ()) (i32.const 1))''');
        throw BootstrapAssertionError('expected UnexpectedEof');
      } on UnexpectedEof catch (_) {}

      return const Pass();
    })
    ..add('script/action_with_no_kind_errors_cleanly_not_panics', (_) {
      try {
        parseScript(r'''(assert_return () (i32.const 1))''');
        throw BootstrapAssertionError('expected error');
      } on WastParseError catch (e) {
        expect(e is UnexpectedToken || e is UnexpectedEof).toBeTruthy();
      }

      return const Pass();
    })
    ..add('script/v128_const_literal_as_assert_return_expected_value', (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f" (i32.const 5)) (v128.const i32x4 5 5 5 5))''');
      final d = dirs[0] as DirectiveAssertReturn;
      expect(d.expected).toEqual([ExpectedValue(ConstValueV128(v128OfI32(5)))]);

      return const Pass();
    })
    ..add(
        'script/v128_const_f32x4_with_nan_class_lanes_as_assert_return_expected_value',
        (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f") (v128.const f32x4 nan:canonical nan:arithmetic 0 0))''');
      final d = dirs[0] as DirectiveAssertReturn;
      expect(d.expected).toEqual([
        const ExpectedV128F32x4([
          F32LaneNanCanonical(),
          F32LaneNanArithmetic(),
          F32LaneExact(0),
          F32LaneExact(0),
        ])
      ]);

      return const Pass();
    })
    ..add(
        'script/v128_const_f64x2_with_nan_class_lanes_as_assert_return_expected_value',
        (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f") (v128.const f64x2 nan:canonical nan:arithmetic))''');
      final d = dirs[0] as DirectiveAssertReturn;
      expect(d.expected).toEqual([
        const ExpectedV128F64x2([F64LaneNanCanonical(), F64LaneNanArithmetic()])
      ]);

      return const Pass();
    })
    ..add(
        'script/v128_const_f32x4_with_no_nan_class_lanes_still_uses_the_plain_byte_exact_path',
        (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f") (v128.const f32x4 1.5 2.5 3.5 4.5))''');
      final d = dirs[0] as DirectiveAssertReturn;
      expect(d.expected[0] is ExpectedValue &&
              ((e) => e.value)((d.expected[0]) as ExpectedValue)
                  is ConstValueV128)
          .toBeTruthy();

      return const Pass();
    })
    ..add('script/either_of_two_v128_const_values_parses_as_expected_either',
        (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f") (either (v128.const i32x4 0 0 0 0) (v128.const i32x4 1 1 1 1)))''');
      final d = dirs[0] as DirectiveAssertReturn;
      expect(d.expected[0] ==
              ExpectedEither(ExpectedValue(ConstValueV128(v128OfI32(0))),
                  ExpectedValue(ConstValueV128(v128OfI32(1)))))
          .toBeTruthy();

      return const Pass();
    })
    ..add('script/either_recurses_through_parse_expected_for_non_v128_children',
        (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f") (either (f32.const nan:canonical) (f32.const 0)))''');
      final d = dirs[0] as DirectiveAssertReturn;
      expect(d.expected[0] ==
              const ExpectedEither(ExpectedNanCanonicalF32(),
                  ExpectedValue(ConstValueF32Bits(0))))
          .toBeTruthy();

      return const Pass();
    })
    ..add(
        'script/either_with_four_alternatives_folds_into_nested_binary_either',
        (_) {
      final dirs = parseScript(r'''(assert_return (invoke "f")
                     (either (v128.const i32x4 0 0 0 0)
                             (v128.const i32x4 1 1 1 1)
                             (v128.const i32x4 2 2 2 2)
                             (v128.const i32x4 3 3 3 3)))''');
      Expected v128Of(int n) => ExpectedValue(ConstValueV128(v128OfI32(n)));
      final d = dirs[0] as DirectiveAssertReturn;
      expect(d.expected[0] ==
              ExpectedEither(
                  ExpectedEither(
                      ExpectedEither(v128Of(0), v128Of(1)), v128Of(2)),
                  v128Of(3)))
          .toBeTruthy();

      return const Pass();
    })
    ..add('script/either_with_four_alternatives_on_scalar_i32_expected_values',
        (_) {
      final dirs = parseScript(
          r'''(module (func (export "f") (param i32) (result i32) (local.get 0)))
                 (assert_return (invoke "f" (i32.const 3)) (either (i32.const 0) (i32.const 1) (i32.const 2) (i32.const 3)))''');
      const v0 = ExpectedValue(ConstValueI32(0));
      const v1 = ExpectedValue(ConstValueI32(1));
      const v2 = ExpectedValue(ConstValueI32(2));
      const v3 = ExpectedValue(ConstValueI32(3));
      final d = dirs[1] as DirectiveAssertReturn;
      expect(d.expected[0] ==
              const ExpectedEither(
                  ExpectedEither(ExpectedEither(v0, v1), v2), v3))
          .toBeTruthy();

      return const Pass();
    })
    ..add('script/ref_extern_literal_as_invoke_arg_and_exact_expected_value',
        (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f" (ref.extern 1) (ref.extern 2)) (ref.extern 1))''');
      final d = dirs[0] as DirectiveAssertReturn;
      final inv = d.action as ActionInvoke;
      expect(inv.args)
          .toEqual([const ConstValueRef(1), const ConstValueRef(2)]);
      expect(d.expected).toEqual([const ExpectedValue(ConstValueRef(1))]);

      return const Pass();
    })
    ..add('script/ref_null_func_and_extern_literals_are_exact_null', (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f" (ref.null func)) (ref.null extern))''');
      final d = dirs[0] as DirectiveAssertReturn;
      final inv = d.action as ActionInvoke;
      expect(inv.args).toEqual([const ConstValueRef(null)]);
      expect(d.expected).toEqual([const ExpectedValue(ConstValueRef(null))]);

      return const Pass();
    })
    ..add('script/bare_ref_null_and_ref_func_are_wildcard_expectations', (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f") (ref.null) (ref.func))''');
      final d = dirs[0] as DirectiveAssertReturn;
      expect(d.expected)
          .toEqual([const ExpectedRefNullAny(), const ExpectedRefFuncAny()]);

      return const Pass();
    })
    ..add('script/bare_ref_i31_is_a_wildcard_expectation', (_) {
      final dirs = parseScript(r'''(assert_return (invoke "f") (ref.i31))''');
      final d = dirs[0] as DirectiveAssertReturn;
      expect(d.expected).toEqual([const ExpectedRefI31Any()]);

      return const Pass();
    })
    ..add('script/bare_ref_array_struct_eq_are_wildcard_expectations', (_) {
      final dirs = parseScript(
          r'''(assert_return (invoke "f") (ref.array) (ref.struct) (ref.eq))''');
      final d = dirs[0] as DirectiveAssertReturn;
      expect(d.expected).toEqual([
        const ExpectedRefArrayAny(),
        const ExpectedRefStructAny(),
        const ExpectedRefEqAny()
      ]);

      return const Pass();
    })
    ..add(
        'script/module_definition_with_a_name_builds_but_is_not_a_plain_module',
        (_) {
      final dirs = parseScript(r'''(module definition $M (memory 1))''');
      final d = dirs[0] as DirectiveModuleDefinition;
      expect(d.id).toEqual('\$M');
      expect(d.result.isOk).toBeTruthy();

      return const Pass();
    })
    ..add('script/module_definition_without_a_name_is_anonymous', (_) {
      final dirs = parseScript(r'''(module definition (memory 65536))''');
      final d = dirs[0] as DirectiveModuleDefinition;
      expect(d.id).toBeNull();
      expect(d.result.isOk).toBeTruthy();

      return const Pass();
    })
    ..add(
        'script/module_instance_with_both_names_resolves_instance_and_definition_ids',
        (_) {
      final dirs = parseScript(r'''(module instance $I1 $M)''');
      final d = dirs[0] as DirectiveModuleInstance;
      expect(d.id).toEqual('\$I1');
      expect(d.definitionId).toEqual('\$M');

      return const Pass();
    })
    ..add('script/module_instance_with_only_a_definition_name_is_anonymous',
        (_) {
      final dirs = parseScript(r'''(module instance $M)''');
      final d = dirs[0] as DirectiveModuleInstance;
      expect(d.id).toBeNull();
      expect(d.definitionId).toEqual('\$M');

      return const Pass();
    })
    ..add(
        'script/module_definition_and_instance_do_not_abort_the_rest_of_the_script',
        (_) {
      final dirs = parseScript(r'''
              (module definition $M (memory (export "mem") 1))
              (module instance $I $M)
              (register "I" $I)
              ''');
      expect(dirs.length).toEqual(3);
      expect(dirs[0] is DirectiveModuleDefinition).toBeTruthy();
      expect(dirs[1] is DirectiveModuleInstance).toBeTruthy();
      final reg = dirs[2] as DirectiveRegister;
      expect(reg.name).toEqual('I');
      expect(reg.moduleName).toEqual('\$I');

      return const Pass();
    })
    ..add('script/ref_extern_non_integer_literal_errors_cleanly_not_panics',
        (_) {
      try {
        parseScript(r'''(assert_return (invoke "f") (ref.extern nope))''');
        throw BootstrapAssertionError('expected UnexpectedToken');
      } on UnexpectedToken catch (_) {}

      return const Pass();
    })
    ..add('script/register_name_rejects_invalid_utf8_instead_of_replacing_it',
        (_) {
      try {
        parseScript(r'''(register "\80" $M)''');
        throw BootstrapAssertionError('expected InvalidUtf8');
      } on InvalidUtf8 catch (_) {}

      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
