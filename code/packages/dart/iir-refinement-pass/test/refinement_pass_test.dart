/// Mirrors of the reference crate-root (`lib.rs`) integration tests.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_refinement_pass/iir_refinement_pass.dart';
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:test/test.dart';

/// Closed range annotation [lo, hi].
rlt.RefinedType _range(int lo, int hi) => rlt.RefinedType.refined(
      const rlt.KindInt(),
      rlt.Range(lo: BigInt.from(lo), hi: BigInt.from(hi), inclusiveHi: true),
    );

/// Membership annotation `{values...}`.
rlt.RefinedType _membership(List<int> values) => rlt.RefinedType.refined(
      const rlt.KindInt(),
      rlt.Membership(values: [for (final v in values) BigInt.from(v)]),
    );

/// Build a module with a callee (annotated param) and a caller (single call).
iir.IIRModule _moduleWithCall(rlt.RefinedType annotation, iir.Operand arg) {
  final callee = iir.IIRFunction(
    name: 'callee',
    params: [('x', 'i64')],
    returnType: 'i64',
    paramRefinements: [annotation],
    instructions: [
      iir.IIRInstr(op: 'ret', srcs: [iir.OpVar('x')], typeHint: 'i64'),
    ],
  );
  final callInstr = iir.IIRInstr(
    op: 'call',
    dest: 'r',
    srcs: [iir.OpVar('callee'), arg],
    typeHint: 'i64',
  );
  final caller = iir.IIRFunction(
    name: 'main',
    params: [],
    returnType: 'i64',
    instructions: [callInstr],
  );
  return iir.IIRModule(name: 'test.twig', language: 'twig')
    ..functions.add(callee)
    ..functions.add(caller);
}

void main() {
  group('check module', () {
    test('concrete literal violating range produces one error', () {
      final m = _moduleWithCall(_range(0, 127), iir.OpInt(200));
      final errs = checkModule(m, RefinementMode.Lenient);
      expect(errs, hasLength(1));
      expect(errs[0].counterExample, equals(BigInt.from(200)));
    });

    test('concrete literal in range produces no errors', () {
      final m = _moduleWithCall(_range(0, 127), iir.OpInt(42));
      final errs = checkModule(m, RefinementMode.Lenient);
      expect(errs, isEmpty);
    });

    test('const-tracked variable violation is caught', () {
      final ann = _range(0, 127);
      final callee = iir.IIRFunction(
        name: 'callee',
        params: [('x', 'i64')],
        returnType: 'i64',
        paramRefinements: [ann],
        instructions: [],
      );
      final caller = iir.IIRFunction(
        name: 'main',
        params: [],
        returnType: 'i64',
        instructions: [
          iir.IIRInstr(
              op: 'const',
              dest: 'arg0',
              srcs: [iir.OpInt(500)],
              typeHint: 'i64'),
          iir.IIRInstr(
              op: 'call',
              dest: 'r',
              srcs: [iir.OpVar('callee'), iir.OpVar('arg0')],
              typeHint: 'i64'),
        ],
      );
      final m = iir.IIRModule(name: 'test.twig', language: 'twig')
        ..functions.add(callee)
        ..functions.add(caller);
      final errs = checkModule(m, RefinementMode.Lenient);
      expect(errs, hasLength(1), reason: '500 should be caught via ConstMap');
    });

    test('unconstrained variable is silent in lenient mode', () {
      final m = _moduleWithCall(_range(0, 127), iir.OpVar('unknown'));
      final errs = checkModule(m, RefinementMode.Lenient);
      expect(errs, isEmpty);
    });

    test('unconstrained variable errors in strict mode', () {
      final m = _moduleWithCall(_range(0, 127), iir.OpVar('unknown'));
      final errs = checkModule(m, RefinementMode.Strict);
      expect(errs, hasLength(1));
    });

    test('return literal violating return type produces an error', () {
      final func = iir.IIRFunction(
        name: 'f',
        params: [],
        returnType: 'i64',
        returnRefinement: _range(0, 255),
        instructions: [
          iir.IIRInstr(op: 'ret', srcs: [iir.OpInt(300)], typeHint: 'i64'),
        ],
      );
      final m = iir.IIRModule(name: 'test.twig', language: 'twig')
        ..functions.add(func);
      final errs = checkModule(m, RefinementMode.Lenient);
      expect(errs, hasLength(1));
      expect(errs[0].counterExample, equals(BigInt.from(300)));
    });

    test('return literal satisfying return type produces no error', () {
      final func = iir.IIRFunction(
        name: 'f',
        params: [],
        returnType: 'i64',
        returnRefinement: _range(0, 255),
        instructions: [
          iir.IIRInstr(op: 'ret', srcs: [iir.OpInt(42)], typeHint: 'i64'),
        ],
      );
      final m = iir.IIRModule(name: 'test.twig', language: 'twig')
        ..functions.add(func);
      final errs = checkModule(m, RefinementMode.Lenient);
      expect(errs, isEmpty);
    });

    test('unannotated function is skipped', () {
      final callee = iir.IIRFunction(
        name: 'callee',
        params: [('x', 'i64')],
        returnType: 'i64',
        paramRefinements: [],
        instructions: [],
      );
      final callInstr = iir.IIRInstr(
        op: 'call',
        dest: 'r',
        srcs: [iir.OpVar('callee'), iir.OpInt(9999)],
        typeHint: 'i64',
      );
      final caller = iir.IIRFunction(
        name: 'main',
        params: [],
        returnType: 'i64',
        instructions: [callInstr],
      );
      final m = iir.IIRModule(name: 'test.twig', language: 'twig')
        ..functions.add(callee)
        ..functions.add(caller);
      final errs = checkModule(m, RefinementMode.Strict);
      expect(errs, isEmpty);
    });

    test('membership predicate violation produces an error', () {
      final m = _moduleWithCall(_membership([1, 2, 5]), iir.OpInt(3));
      final errs = checkModule(m, RefinementMode.Lenient);
      expect(errs, hasLength(1), reason: '3 ∉ {1,2,5} should be an error');
    });

    test('multiple violations are all reported', () {
      final callee = iir.IIRFunction(
        name: 'callee',
        params: [('a', 'i64'), ('b', 'i64')],
        returnType: 'i64',
        paramRefinements: [_range(0, 127), _range(0, 127)],
        instructions: [],
      );
      final callInstr = iir.IIRInstr(
        op: 'call',
        dest: 'r',
        srcs: [
          iir.OpVar('callee'),
          iir.OpInt(200), // violates [0,127]
          iir.OpInt(300), // violates [0,127]
        ],
        typeHint: 'i64',
      );
      final caller = iir.IIRFunction(
        name: 'main',
        params: [],
        returnType: 'i64',
        instructions: [callInstr],
      );
      final m = iir.IIRModule(name: 'test.twig', language: 'twig')
        ..functions.add(callee)
        ..functions.add(caller);
      final errs = checkModule(m, RefinementMode.Lenient);
      expect(errs, hasLength(2), reason: 'both violations should be reported');
    });

    test('empty module has no errors', () {
      final m = iir.IIRModule(name: 'empty.twig', language: 'twig');
      final errs = checkModule(m, RefinementMode.Strict);
      expect(errs, isEmpty);
    });

    test('error display format', () {
      final err = RefinementError(
        function: 'main',
        site: 'call to `ascii-info`, argument 0',
        counterExample: BigInt.from(200),
        description: 'value 200 is not in [0, 128)',
      );
      final s = err.toString();
      expect(s, contains('E0042'));
      expect(s, contains('main'));
      expect(s, contains('200'));
    });
  });
}
