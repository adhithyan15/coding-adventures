/// Mirrors of the reference `call_checker` tests.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_refinement_pass/iir_refinement_pass.dart';
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:test/test.dart';

/// Build a module with two functions: caller and callee.
///
/// `callee` has `paramRefinements[0] = annotation`.
/// `caller` has the provided instruction list.
iir.IIRModule _makeModule(
    rlt.RefinedType annotation, List<iir.IIRInstr> callerInstrs) {
  final callee = iir.IIRFunction(
    name: 'callee',
    params: [('x', 'i64')],
    returnType: 'i64',
    paramRefinements: [annotation],
    instructions: [
      iir.IIRInstr(op: 'ret', srcs: [iir.OpVar('x')], typeHint: 'i64'),
    ],
  );
  final caller = iir.IIRFunction(
    name: 'caller',
    params: [],
    returnType: 'i64',
    instructions: callerInstrs,
  );
  return iir.IIRModule(name: 'test.twig', language: 'twig')
    ..functions.add(callee)
    ..functions.add(caller);
}

/// `(Int 0 128)` annotation: valid range [0, 128).
rlt.RefinedType _range0128() => rlt.RefinedType.refined(
      const rlt.KindInt(),
      rlt.Range(lo: BigInt.zero, hi: BigInt.from(127), inclusiveHi: true),
    );

iir.IIRInstr _call(List<iir.Operand> srcs) => iir.IIRInstr(
      op: 'call',
      dest: 'r',
      srcs: srcs,
      typeHint: 'i64',
    );

void main() {
  group('call checker', () {
    test('literal in range produces no error', () {
      final module = _makeModule(_range0128(), [
        _call([iir.OpVar('callee'), iir.OpInt(42)])
      ]);
      final caller = module.getFunction('caller')!;
      final errors = <RefinementError>[];
      checkCalls(caller, module, {}, RefinementMode.Lenient, errors);
      expect(errors, isEmpty,
          reason: 'no error expected for value 42 in [0,128)');
    });

    test('literal out of range produces an error', () {
      final module = _makeModule(_range0128(), [
        _call([iir.OpVar('callee'), iir.OpInt(200)])
      ]);
      final caller = module.getFunction('caller')!;
      final errors = <RefinementError>[];
      checkCalls(caller, module, {}, RefinementMode.Lenient, errors);
      expect(errors, hasLength(1));
      expect(errors[0].counterExample, equals(BigInt.from(200)));
    });

    test('const-tracked variable violation is caught', () {
      final constInstr = iir.IIRInstr(
          op: 'const', dest: 'arg0', srcs: [iir.OpInt(500)], typeHint: 'i64');
      final callInstr = _call([iir.OpVar('callee'), iir.OpVar('arg0')]);
      final module = _makeModule(_range0128(), [constInstr, callInstr]);
      final caller = module.getFunction('caller')!;
      // Build const_map manually (as checkModule would).
      final constMap = <String, BigInt>{'arg0': BigInt.from(500)};
      final errors = <RefinementError>[];
      checkCalls(caller, module, constMap, RefinementMode.Lenient, errors);
      expect(errors, hasLength(1), reason: '500 violates [0,128)');
      expect(errors[0].counterExample, equals(BigInt.from(500)));
    });

    test('unconstrained variable is silent in lenient mode', () {
      final module = _makeModule(_range0128(), [
        _call([iir.OpVar('callee'), iir.OpVar('unknown_var')])
      ]);
      final caller = module.getFunction('caller')!;
      final errors = <RefinementError>[];
      checkCalls(caller, module, {}, RefinementMode.Lenient, errors);
      expect(errors, isEmpty,
          reason: 'unconstrained should be silent in Lenient mode');
    });

    test('unconstrained variable errors in strict mode', () {
      final module = _makeModule(_range0128(), [
        _call([iir.OpVar('callee'), iir.OpVar('unknown_var')])
      ]);
      final caller = module.getFunction('caller')!;
      final errors = <RefinementError>[];
      checkCalls(caller, module, {}, RefinementMode.Strict, errors);
      expect(errors, hasLength(1),
          reason: 'UNKNOWN should be an error in Strict mode');
    });

    test('unannotated callee is skipped', () {
      final unannotatedCallee = iir.IIRFunction(
        name: 'unann',
        params: [('x', 'i64')],
        returnType: 'i64',
        paramRefinements: [],
        instructions: [],
      );
      final caller = iir.IIRFunction(
        name: 'caller',
        params: [],
        returnType: 'i64',
        instructions: [
          _call([iir.OpVar('unann'), iir.OpInt(9999)])
        ],
      );
      final module = iir.IIRModule(name: 'test.twig', language: 'twig')
        ..functions.add(unannotatedCallee)
        ..functions.add(caller);
      final callerFn = module.getFunction('caller')!;
      final errors = <RefinementError>[];
      checkCalls(callerFn, module, {}, RefinementMode.Strict, errors);
      expect(errors, isEmpty,
          reason: 'unannotated callee must be skipped entirely');
    });

    test('multiple violations are all reported', () {
      final callee = iir.IIRFunction(
        name: 'two_params',
        params: [('a', 'i64'), ('b', 'i64')],
        returnType: 'i64',
        paramRefinements: [_range0128(), _range0128()],
        instructions: [],
      );
      final caller = iir.IIRFunction(
        name: 'caller',
        params: [],
        returnType: 'i64',
        instructions: [
          _call([
            iir.OpVar('two_params'),
            iir.OpInt(200),
            iir.OpInt(300),
          ])
        ],
      );
      final module = iir.IIRModule(name: 'test.twig', language: 'twig')
        ..functions.add(callee)
        ..functions.add(caller);
      final callerFn = module.getFunction('caller')!;
      final errors = <RefinementError>[];
      checkCalls(callerFn, module, {}, RefinementMode.Lenient, errors);
      expect(errors, hasLength(2),
          reason: 'both violations should be reported');
    });
  });
}
