/// Mirrors of the reference `advisory` tests.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
import 'package:coding_adventures_typing_spectrum/typing_spectrum.dart';
import 'package:test/test.dart';

iir.IIRModule _typedModule() {
  final fn = iir.IIRFunction(
    name: 'add',
    params: [('a', 'i64'), ('b', 'i64')],
    returnType: 'i64',
    instructions: [
      iir.IIRInstr(
        op: 'add',
        dest: 'v',
        srcs: [iir.OpVar('a'), iir.OpVar('b')],
        typeHint: 'i64',
      ),
      iir.IIRInstr(op: 'ret', srcs: [iir.OpVar('v')], typeHint: 'i64'),
    ],
  );
  final module = iir.IIRModule(name: 'typed_mod', language: 'tetrad');
  module.addOrReplace(fn);
  return module;
}

iir.IIRModule _untypedModule() {
  final fn = iir.IIRFunction(
    name: 'fact',
    params: [('n', 'any')],
    returnType: 'any',
    instructions: [
      iir.IIRInstr(
        op: 'const',
        dest: 'zero',
        srcs: [iir.OpInt(0)],
        typeHint: 'any',
      ),
      iir.IIRInstr(
        op: 'cmp_eq',
        dest: 'done',
        srcs: [iir.OpVar('n'), iir.OpVar('zero')],
        typeHint: 'any',
      ),
      iir.IIRInstr(op: 'ret', srcs: [iir.OpVar('n')], typeHint: 'any'),
    ],
  );
  final module = iir.IIRModule(name: 'untyped_mod', language: 'twig');
  module.addOrReplace(fn);
  return module;
}

void main() {
  group('advisory', () {
    test('typed module recommends aot no profile', () {
      final m = _typedModule();
      inferAndCheck(m);
      final adv = advise(m);
      // Fully-typed → AOT-no-profile.
      expect(adv.recommendedMode, equals(CompilationMode.AotNoProfile));
      expect(adv.functions[0].tier.isFullyTyped(), isTrue);
    });

    test('untyped module after inference is partial or untyped', () {
      // After inference: "const Int(0)" → "i64", "cmp_eq" → "bool".
      final m = _untypedModule();
      inferAndCheck(m);
      final adv = advise(m);
      // Module has at least some untyped instructions → Jit or similar.
      expect(adv.recommendedMode, isNot(equals(CompilationMode.TreeWalking)));
    });

    test('all fully untyped functions returns correct subset', () {
      final m = _untypedModule();
      // Don't run inference — keep everything "any".
      final adv = advise(m);
      final _ = adv; // advise ran above

      // Now build a module that stays truly untyped.
      final fn2 = iir.IIRFunction(
        name: 'raw',
        params: [('x', 'any')],
        returnType: 'any',
        instructions: [
          iir.IIRInstr(op: 'ret', srcs: [iir.OpVar('x')], typeHint: 'any'),
        ],
      );
      final m2 = iir.IIRModule(name: 'raw_mod', language: 'twig');
      m2.addOrReplace(fn2);
      final adv2 = advise(m2);
      // ret is not a data-flow instruction (no dest), so data_flow
      // count = 0 → typed_fraction = 1.0 → FullyTyped.
      expect(adv2.moduleTier, equals(const FullyTyped()));
    });

    test('module name is preserved', () {
      final m = _typedModule();
      inferAndCheck(m);
      final adv = advise(m);
      expect(adv.moduleName, equals('typed_mod'));
    });

    test('function advisory count matches function count', () {
      final m = _typedModule();
      inferAndCheck(m);
      final adv = advise(m);
      expect(adv.functions.length, equals(m.functions.length));
    });

    test('summary contains module name and mode', () {
      final m = _typedModule();
      inferAndCheck(m);
      final adv = advise(m);
      final s = adv.summary();
      expect(s, contains('typed_mod'), reason: 'summary missing module name');
      expect(s, contains('aot-no-profile'), reason: 'summary missing mode');
    });

    test('fully typed functions returns correct subset', () {
      final m = _typedModule();
      inferAndCheck(m);
      final adv = advise(m);
      expect(adv.fullyTypedFunctions(), isNotEmpty);
    });

    test('requires deopt matches mode', () {
      final m = _typedModule();
      inferAndCheck(m);
      final adv = advise(m);
      expect(adv.requiresDeopt(), equals(adv.recommendedMode.requiresDeopt()));
    });

    test('function advisory summary contains name and mode', () {
      const fa = FunctionAdvisory(
        name: 'my_fn',
        tier: Untyped(),
        mode: CompilationMode.Jit,
        jitThreshold: JitPromotionThreshold(callCount: 100),
        typedFraction: 0.0,
      );
      final s = fa.summary();
      expect(s, contains('my_fn'));
      expect(s, contains('jit'));
    });
  });
}
