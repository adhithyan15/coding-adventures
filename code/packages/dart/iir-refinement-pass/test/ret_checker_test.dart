/// Mirrors of the reference `ret_checker` tests.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_refinement_pass/iir_refinement_pass.dart';
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:test/test.dart';

/// `(Int 0 255)` — closed range [0, 255].
rlt.RefinedType _byteAnnotation() => rlt.RefinedType.refined(
      const rlt.KindInt(),
      rlt.Range(lo: BigInt.zero, hi: BigInt.from(255), inclusiveHi: true),
    );

iir.IIRFunction _funcReturningLiteral(
        int literal, rlt.RefinedType annotation) =>
    iir.IIRFunction(
      name: 'f',
      params: [],
      returnType: 'i64',
      returnRefinement: annotation,
      instructions: [
        iir.IIRInstr(op: 'ret', srcs: [iir.OpInt(literal)], typeHint: 'i64'),
      ],
    );

void main() {
  group('return checker', () {
    test('return literal in range produces no error', () {
      final func = _funcReturningLiteral(42, _byteAnnotation());
      final errors = <RefinementError>[];
      checkReturns(func, {}, RefinementMode.Lenient, errors);
      expect(errors, isEmpty);
    });

    test('return literal out of range produces an error', () {
      final func = _funcReturningLiteral(300, _byteAnnotation());
      final errors = <RefinementError>[];
      checkReturns(func, {}, RefinementMode.Lenient, errors);
      expect(errors, hasLength(1));
      expect(errors[0].counterExample, equals(BigInt.from(300)));
      expect(errors[0].site, equals('return site'));
    });

    test('const-tracked variable violation is caught', () {
      final func = iir.IIRFunction(
        name: 'f',
        params: [],
        returnType: 'i64',
        returnRefinement: _byteAnnotation(),
        instructions: [
          iir.IIRInstr(
              op: 'const', dest: 'v', srcs: [iir.OpInt(999)], typeHint: 'i64'),
          iir.IIRInstr(op: 'ret', srcs: [iir.OpVar('v')], typeHint: 'i64'),
        ],
      );
      final constMap = <String, BigInt>{'v': BigInt.from(999)};
      final errors = <RefinementError>[];
      checkReturns(func, constMap, RefinementMode.Lenient, errors);
      expect(errors, hasLength(1));
      expect(errors[0].counterExample, equals(BigInt.from(999)));
    });

    test('unconstrained return is silent in lenient mode', () {
      final func = iir.IIRFunction(
        name: 'f',
        params: [],
        returnType: 'i64',
        returnRefinement: _byteAnnotation(),
        instructions: [
          iir.IIRInstr(op: 'ret', srcs: [iir.OpVar('x')], typeHint: 'i64'),
        ],
      );
      final errors = <RefinementError>[];
      checkReturns(func, {}, RefinementMode.Lenient, errors);
      expect(errors, isEmpty);
    });

    test('unconstrained return errors in strict mode', () {
      final func = iir.IIRFunction(
        name: 'f',
        params: [],
        returnType: 'i64',
        returnRefinement: _byteAnnotation(),
        instructions: [
          iir.IIRInstr(op: 'ret', srcs: [iir.OpVar('x')], typeHint: 'i64'),
        ],
      );
      final errors = <RefinementError>[];
      checkReturns(func, {}, RefinementMode.Strict, errors);
      expect(errors, hasLength(1));
    });

    test('function without return annotation is skipped', () {
      final func = iir.IIRFunction(
        name: 'f',
        params: [],
        returnType: 'i64',
        returnRefinement: null,
        instructions: [
          iir.IIRInstr(op: 'ret', srcs: [iir.OpInt(99999)], typeHint: 'i64'),
        ],
      );
      final errors = <RefinementError>[];
      checkReturns(func, {}, RefinementMode.Strict, errors);
      expect(errors, isEmpty, reason: 'no annotation → nothing to check');
    });

    test('multiple return sites are all checked', () {
      final func = iir.IIRFunction(
        name: 'f',
        params: [],
        returnType: 'i64',
        returnRefinement: _byteAnnotation(),
        instructions: [
          iir.IIRInstr(op: 'ret', srcs: [iir.OpInt(42)], typeHint: 'i64'),
          iir.IIRInstr(op: 'ret', srcs: [iir.OpInt(300)], typeHint: 'i64'),
        ],
      );
      final errors = <RefinementError>[];
      checkReturns(func, {}, RefinementMode.Lenient, errors);
      // Only 300 violates the annotation.
      expect(errors, hasLength(1));
      expect(errors[0].counterExample, equals(BigInt.from(300)));
    });
  });
}
