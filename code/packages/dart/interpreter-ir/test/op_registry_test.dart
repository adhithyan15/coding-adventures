/// Mirrors of the reference `op_registry` tests (18 tests).
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:test/test.dart';

void main() {
  group('op registry', () {
    test('names are unique', () {
      final seen = <String>{};
      for (final spec in standardOps) {
        expect(
          seen.add(spec.name),
          isTrue,
          reason: 'duplicate registry name ${spec.name}',
        );
      }
    });

    test('names avoid dispatch prefixes', () {
      for (final spec in standardOps) {
        expect(
          nameRuleViolation(spec.name),
          isNull,
          reason: '${spec.name}: ${nameRuleViolation(spec.name)}',
        );
      }
      for (final bad in [
        'div_floor',
        'mod_floor',
        'add_ovf',
        'neg_ovf',
        'or_else',
        'dyn_new',
      ]) {
        expect(
          nameRuleViolation(bad),
          isNotNull,
          reason: '$bad should violate the rule',
        );
      }
      for (final ok in [
        'div',
        'mod',
        'or',
        'i64_div_floor',
        'i64_add_ovf',
        'i64_neg_ovf',
        'f64_sin',
        'str_len',
      ]) {
        expect(nameRuleViolation(ok), isNull, reason: '$ok should be accepted');
      }
    });

    test('no registry name or trap kind names a language', () {
      for (final name in [
        for (final s in standardOps) s.name,
        ...allTrapKinds,
      ]) {
        expect(
          languageNameViolation(name),
          isNull,
          reason: '$name: ${languageNameViolation(name)}',
        );
      }
    });

    test('the language name rule rejects the retired names', () {
      for (final old in [
        'write_f64_py',
        'write_f64_js',
        'write_f64_rb',
        'f64_to_str_pl',
        'py_print_float',
        'py_name_error',
        'Trap.ReferenceError',
        'Ruby.ZeroDivisionError',
        'NameError',
        'lisp_truthy',
        'JS.TypeError',
      ]) {
        expect(
          languageNameViolation(old),
          isNotNull,
          reason: '$old names a language',
        );
        expect(lookup(old), isNull, reason: '$old must not be registered');
        expect(
          isTrapKind(old),
          isFalse,
          reason: '$old must not be a trap kind',
        );
      }
      expect(languageNameViolation('Write_F64_PY'), isNotNull);
      expect(languageNameViolation('__python_helper'), isNotNull);
      for (final bad in [
        'py-print',
        'writeF64Py',
        'toJSString',
        'JSONtoRuby',
        'TypeScript.cast',
        'f64_to_str_js2',
        'ruby3_hash',
        'node_write',
        'ts_number',
        'php_echo',
        'ocaml_compare',
        'clojure_seq',
        'scala_match',
        'cpython_repr',
        'CPythonRepr',
      ]) {
        expect(
          languageNameViolation(bad),
          isNotNull,
          reason: '$bad names a language',
        );
      }
      for (final ok in [
        'f64_digits',
        'i64_div_floor',
        'putchar',
        'print_str',
        'Trap.Unbound',
        'Trap.DivZero',
        'Trap.ConvRange',
        'equal?',
        'adjust_plus',
        '+',
        'list-nodes',
        'toString',
        'u8_to_f64',
        'PutChar',
      ]) {
        expect(languageNameViolation(ok), isNull, reason: '$ok is neutral');
      }
    });

    test(
      'grandfathered names are registered comparisons or dynamic values',
      () {
        for (final name in grandfatheredPrefixedNames) {
          final spec = lookup(name);
          expect(
            spec,
            isNotNull,
            reason: 'grandfathered name must be registered',
          );
          if (spec!.family == OpFamily.comparison) {
            expect(name.startsWith('cmp_'), isTrue, reason: name);
          } else if (spec.family == OpFamily.dynamic) {
            expect(name.startsWith('dyn_'), isTrue, reason: name);
            expect(spec.kind, equals(OpKind.builtin), reason: name);
          } else {
            fail('$name is grandfathered but is in family ${spec.family}');
          }
        }
        for (final spec in standardOps.where(
          (s) => s.family == OpFamily.dynamic,
        )) {
          expect(
            grandfatheredPrefixedNames.contains(spec.name),
            isTrue,
            reason: spec.name,
          );
        }
      },
    );

    test('builtins never shadow an iir mnemonic', () {
      for (final spec in standardOps.where((s) => s.kind == OpKind.builtin)) {
        expect(
          isKnownOp(spec.name),
          isFalse,
          reason: 'builtin ${spec.name} collides with an IIR mnemonic',
        );
      }
    });

    test('trap kinds are registered', () {
      for (final spec in standardOps) {
        for (final kind in spec.mayTrap) {
          expect(
            kind == catchAny || isTrapKind(kind),
            isTrue,
            reason: '${spec.name} lists unregistered trap kind $kind',
          );
        }
      }
    });

    test('terminators have no dest and operand types match arity', () {
      for (final spec in standardOps) {
        expect(spec.operandTypes.length, equals(spec.arity), reason: spec.name);
        if (spec.terminator) {
          expect(
            spec.dest,
            isFalse,
            reason: 'terminator ${spec.name} must not write a dest',
          );
        }
      }
      expect(lookup('trap')!.terminator, isTrue);
      expect(standardOps.where((s) => s.terminator).length, equals(1));
    });

    test('pr1b set is exactly the four new ops', () {
      final pr1b = [
        for (final s in standardOps)
          if (s.isPr1b()) s.name,
      ]..sort();
      expect(
        pr1b,
        equals(['i64_div_floor', 'i64_mod_floor', 'trap', 'write_i64']),
      );
    });

    test('pr4 set is exactly the overflow family', () {
      final pr4 = [
        for (final s in standardOps)
          if (s.isPr4()) s.name,
      ]..sort();
      expect(
        pr4,
        equals(['i64_add_ovf', 'i64_mul_ovf', 'i64_neg_ovf', 'i64_sub_ovf']),
      );
      for (final name in pr4) {
        final spec = lookup(name)!;
        expect(spec.kind, equals(OpKind.op));
        expect(spec.dest, isTrue, reason: '$name writes its result');
        expect(
          spec.mayTrap,
          equals([trapOverflow]),
          reason: '$name traps only on overflow',
        );
        expect(
          spec.operandTypes.every((t) => t == 'i64'),
          isTrue,
          reason: '$name is defined on i64',
        );
      }
      expect(lookup('i64_neg_ovf')!.arity, equals(1));
    });

    test('pr6c set is exactly the ieee f64 family', () {
      final pr6c = [
        for (final s in standardOps)
          if (s.isPr6c()) s.name,
      ]..sort();
      expect(
        pr6c,
        equals([
          'f64_add',
          'f64_div',
          'f64_mul',
          'f64_neg',
          'f64_signbit',
          'f64_sub',
        ]),
      );
      for (final name in pr6c) {
        final spec = lookup(name)!;
        expect(spec.kind, equals(OpKind.op), reason: name);
        expect(spec.dest, isTrue, reason: '$name writes a dest');
        expect(spec.mayTrap.isEmpty, isTrue, reason: '$name never traps');
        expect(
          spec.operandTypes.every((t) => t == 'f64'),
          isTrue,
          reason: '$name takes f64 operands',
        );
        final unary = name == 'f64_neg' || name == 'f64_signbit';
        expect(spec.arity, equals(unary ? 1 : 2), reason: name);
      }
    });

    test('pr7b set is exactly the neutral float primitives', () {
      final pr7b = [
        for (final s in standardOps)
          if (s.isPr7b()) s.name,
      ]..sort();
      expect(pr7b, equals(['f64_class', 'f64_digits', 'f64_exp10']));
      for (final name in pr7b) {
        final spec = lookup(name)!;
        expect(spec.kind, equals(OpKind.op), reason: name);
        expect(spec.family, equals(OpFamily.float), reason: name);
        expect(spec.dest, isTrue, reason: '$name writes a dest');
        expect(spec.operandTypes, equals(['f64']), reason: name);
        expect(spec.mayTrap.isEmpty, isTrue, reason: '$name never traps');
        expect(hasSideEffects(name), isFalse, reason: '$name is pure');
      }
    });

    test('pr7f set is exactly the dynamic value primitives', () {
      final pr7f = [
        for (final s in standardOps)
          if (s.isPr7f()) s.name,
      ]..sort();
      expect(
        pr7f,
        equals([
          'dyn_box_int',
          'dyn_is_nil',
          'dyn_is_pair',
          'dyn_nil',
          'dyn_pair_first',
          'dyn_pair_new',
          'dyn_pair_rest',
          'dyn_symbol',
          'dyn_tag',
          'dyn_unbox_int',
        ]),
      );
      for (final name in pr7f) {
        final spec = lookup(name)!;
        expect(spec.kind, equals(OpKind.builtin), reason: name);
        expect(spec.family, equals(OpFamily.dynamic), reason: name);
        expect(spec.dest, isTrue, reason: '$name writes a dest');
        expect(
          spec.mayTrap.isEmpty,
          isTrue,
          reason: '$name names no trap kind',
        );
        expect(languageNameViolation(name), isNull, reason: name);
      }
      for (final old in [
        'dyn_cons',
        'dyn_car',
        'dyn_cdr',
        'dyn_pair_p',
        'dyn_null_p',
        'make_nil',
        'make_symbol',
      ]) {
        expect(lookup(old), isNull, reason: '$old is the pre-PR7f name');
      }
      for (final semantic in [
        'dyn_truthy',
        'dyn_equal',
        'dyn_not',
        'dyn_to_exit_code',
      ]) {
        expect(
          lookup(semantic),
          isNull,
          reason: '$semantic is a language\'s rule, not an op',
        );
      }
      expect(lookup('dyn_nil')!.arity, equals(0));
      expect(lookup('dyn_pair_new')!.operandTypes, equals(['dyn', 'dyn']));
      expect(lookup('dyn_box_int')!.operandTypes, equals(['i64']));
      expect(lookup('dyn_symbol')!.operandTypes, equals(['literal']));
    });

    test('every trapping lang83 op has side effects', () {
      for (final spec in standardOps.where(
        (s) =>
            s.kind == OpKind.op &&
            s.introducedBy.startsWith('LANG83') &&
            s.mayTrap.isNotEmpty,
      )) {
        expect(
          hasSideEffects(spec.name),
          isTrue,
          reason: '${spec.name} must survive DCE',
        );
        expect(mayTrap(spec.name), isTrue, reason: spec.name);
      }
    });

    test('every trapping string op has side effects', () {
      final trapping = [
        for (final s in standardOps)
          if (s.kind == OpKind.op &&
              s.family == OpFamily.string &&
              s.mayTrap.isNotEmpty)
            s.name,
      ];
      expect(trapping, equals(['str_index', 'str_slice', 'str_concat']));
      for (final name in trapping) {
        expect(hasSideEffects(name), isTrue, reason: '$name must survive DCE');
      }
      expect(lookup('str_concat')!.mayTrap, equals([trapOverflow]));
    });

    test('registry entry distinguishes op and builtin shapes', () {
      final asBuiltin = IIRInstr(
        op: 'call_builtin',
        dest: null,
        srcs: [OpVar('str_len'), OpVar('s')],
        typeHint: 'i64',
      );
      expect(registryEntry(asBuiltin), isNull);
      final asOp = IIRInstr(
        op: 'print_i64',
        dest: null,
        srcs: [OpVar('x')],
        typeHint: 'void',
      );
      expect(registryEntry(asOp), isNull);
      final odd = IIRInstr(
        op: 'call_builtin',
        dest: null,
        srcs: [OpInt(1)],
        typeHint: 'void',
      );
      expect(registryEntry(odd), isNull);
      final noSrcs = IIRInstr(
        op: 'call_builtin',
        dest: null,
        srcs: [],
        typeHint: 'void',
      );
      expect(registryName(noSrcs), isNull);
      expect(isStandardOpMnemonic('f64_sin'), isTrue);
      expect(isStandardOpMnemonic('print_i64'), isFalse);
    });

    test('check op support table reports every problem', () {
      final table = [
        for (final s in standardOps) (s.name, const Lowered()),
        ('add', const Lowered()),
        ('not_an_op', const Refused('x')),
      ];
      try {
        checkOpSupportTable(table);
        fail('expected a FormatException');
      } on FormatException catch (e) {
        expect(e.message, contains('"add" declared 2 times'));
        expect(
          e.message,
          contains('"not_an_op" is declared but is not a standard op'),
        );
      }
    });

    test('support from table refuses undeclared names', () {
      const table = [('add', Lowered())];
      expect(supportFromTable(table, 'add'), equals(const Lowered()));
      expect(supportFromTable(table, 'sub').isLowered(), isFalse);
    });
  });
}
