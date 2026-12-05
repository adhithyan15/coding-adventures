/// Edge tests: branches and corners the reference mirrors do not reach.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_refinement_pass/iir_refinement_pass.dart';
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:test/test.dart';

rlt.RefinedType _range(int lo, int hi) => rlt.RefinedType.refined(
      const rlt.KindInt(),
      rlt.Range(lo: BigInt.from(lo), hi: BigInt.from(hi), inclusiveHi: true),
    );

iir.IIRFunction _func(List<iir.IIRInstr> instrs) => iir.IIRFunction(
      name: 'test',
      params: [],
      returnType: 'i64',
      instructions: instrs,
    );

iir.IIRInstr _const(String dest, int value) => iir.IIRInstr(
      op: 'const',
      dest: dest,
      srcs: [iir.OpInt(value)],
      typeHint: 'i64',
    );

/// Callee with [annotations] plus a caller holding [callerInstrs].
iir.IIRModule _moduleWithCallee(
    List<rlt.RefinedType?> annotations, List<iir.IIRInstr> callerInstrs) {
  final callee = iir.IIRFunction(
    name: 'callee',
    params: [for (var i = 0; i < annotations.length; i++) ('p$i', 'i64')],
    returnType: 'i64',
    paramRefinements: annotations,
    instructions: [],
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

List<RefinementError> _checkCallsOf(
  iir.IIRModule module, {
  ConstMap constMap = const {},
  RefinementMode mode = RefinementMode.Lenient,
}) {
  final errors = <RefinementError>[];
  checkCalls(module.getFunction('caller')!, module, constMap, mode, errors);
  return errors;
}

List<RefinementError> _checkReturnsOf(
  iir.IIRFunction func, {
  ConstMap constMap = const {},
  RefinementMode mode = RefinementMode.Lenient,
}) {
  final errors = <RefinementError>[];
  checkReturns(func, constMap, mode, errors);
  return errors;
}

void main() {
  group('const prop edges', () {
    test('third write to same dest stays evicted', () {
      final f = _func([
        _const('v', 1),
        _const('v', 2),
        _const('v', 3),
      ]);
      final map = buildConstMap(f);
      expect(map.containsKey('v'), isFalse);
    });

    test('const without dest is skipped', () {
      final f = _func([
        iir.IIRInstr(op: 'const', srcs: [iir.OpInt(7)], typeHint: 'i64'),
      ]);
      expect(buildConstMap(f), isEmpty);
    });

    test('const without sources is skipped', () {
      final f = _func([
        iir.IIRInstr(op: 'const', dest: 'v', srcs: [], typeHint: 'i64'),
      ]);
      expect(buildConstMap(f), isEmpty);
    });

    test('evicted name does not disturb siblings', () {
      final f = _func([
        _const('keep', 1),
        _const('v', 1),
        _const('v', 2),
      ]);
      final map = buildConstMap(f);
      expect(map, equals({'keep': BigInt.one}));
    });
  });

  group('call checker edges', () {
    test('call with no sources is skipped gracefully', () {
      final module = _moduleWithCallee([_range(0, 127)],
          [iir.IIRInstr(op: 'call', dest: 'r', srcs: [], typeHint: 'i64')]);
      expect(_checkCallsOf(module, mode: RefinementMode.Strict), isEmpty);
    });

    test('call with non-var callee is skipped gracefully', () {
      final module = _moduleWithCallee([
        _range(0, 127)
      ], [
        iir.IIRInstr(
            op: 'call',
            dest: 'r',
            srcs: [iir.OpInt(0), iir.OpInt(9999)],
            typeHint: 'i64')
      ]);
      expect(_checkCallsOf(module, mode: RefinementMode.Strict), isEmpty);
    });

    test('call to unknown function is skipped', () {
      final module = _moduleWithCallee([
        _range(0, 127)
      ], [
        iir.IIRInstr(
            op: 'call',
            dest: 'r',
            srcs: [iir.OpVar('extern'), iir.OpInt(9999)],
            typeHint: 'i64')
      ]);
      expect(_checkCallsOf(module, mode: RefinementMode.Strict), isEmpty);
    });

    test('extra arguments past the annotations are skipped', () {
      // One annotation, two arguments: the second is out of range of
      // paramRefinements and must not error even in strict mode.
      final module = _moduleWithCallee([
        _range(0, 127)
      ], [
        iir.IIRInstr(
            op: 'call',
            dest: 'r',
            srcs: [
              iir.OpVar('callee'),
              iir.OpInt(42),
              iir.OpVar('unknown_extra'),
            ],
            typeHint: 'i64')
      ]);
      expect(_checkCallsOf(module, mode: RefinementMode.Strict), isEmpty);
    });

    test('explicit null annotation is skipped', () {
      final module = _moduleWithCallee([
        null,
        _range(0, 127)
      ], [
        iir.IIRInstr(
            op: 'call',
            dest: 'r',
            srcs: [
              iir.OpVar('callee'),
              iir.OpInt(9999),
              iir.OpInt(42),
            ],
            typeHint: 'i64')
      ]);
      expect(_checkCallsOf(module, mode: RefinementMode.Strict), isEmpty);
    });

    test('non-integer argument is unconstrained', () {
      // A Bool argument resolves to Unconstrained: silent in lenient,
      // an error in strict.
      final module = _moduleWithCallee([
        _range(0, 127)
      ], [
        iir.IIRInstr(
            op: 'call',
            dest: 'r',
            srcs: [iir.OpVar('callee'), iir.OpBool(true)],
            typeHint: 'i64')
      ]);
      expect(_checkCallsOf(module), isEmpty);
      final strict = _checkCallsOf(module, mode: RefinementMode.Strict);
      expect(strict, hasLength(1));
      expect(strict[0].counterExample, equals(BigInt.zero));
      expect(strict[0].site, contains('UNKNOWN in strict mode'));
    });

    test('call-site error carries caller, site, and description', () {
      final module = _moduleWithCallee([
        _range(0, 127)
      ], [
        iir.IIRInstr(
            op: 'call',
            dest: 'r',
            srcs: [iir.OpVar('callee'), iir.OpInt(200)],
            typeHint: 'i64')
      ]);
      final errors = _checkCallsOf(module);
      expect(errors, hasLength(1));
      expect(errors[0].function, equals('caller'));
      expect(errors[0].site, equals('call to `callee`, argument 0'));
      expect(errors[0].description, isNotEmpty);
    });
  });

  group('return checker edges', () {
    iir.IIRFunction funcWithRet(List<iir.Operand> srcs) => iir.IIRFunction(
          name: 'f',
          params: [],
          returnType: 'i64',
          returnRefinement: _range(0, 255),
          instructions: [
            iir.IIRInstr(op: 'ret', srcs: srcs, typeHint: 'i64'),
          ],
        );

    test('return with no sources is unconstrained', () {
      final func = funcWithRet([]);
      expect(_checkReturnsOf(func), isEmpty);
      expect(_checkReturnsOf(func, mode: RefinementMode.Strict), hasLength(1));
    });

    test('return of non-integer is unconstrained', () {
      final func = funcWithRet([iir.OpBool(false)]);
      expect(_checkReturnsOf(func), isEmpty);
      final strict = _checkReturnsOf(func, mode: RefinementMode.Strict);
      expect(strict, hasLength(1));
      expect(strict[0].site, equals('return site (UNKNOWN in strict mode)'));
      expect(strict[0].counterExample, equals(BigInt.zero));
    });

    test('evicted variable returns to unconstrained', () {
      // `v` is written twice, so ConstMap drops it: the return is
      // Unconstrained (silent in lenient, error in strict).
      final func = iir.IIRFunction(
        name: 'f',
        params: [],
        returnType: 'i64',
        returnRefinement: _range(0, 255),
        instructions: [
          _const('v', 999),
          _const('v', 1),
          iir.IIRInstr(op: 'ret', srcs: [iir.OpVar('v')], typeHint: 'i64'),
        ],
      );
      final constMap = buildConstMap(func);
      expect(constMap.containsKey('v'), isFalse);
      expect(_checkReturnsOf(func, constMap: constMap), isEmpty);
      expect(
          _checkReturnsOf(func,
              constMap: constMap, mode: RefinementMode.Strict),
          hasLength(1));
    });
  });

  group('error display edges', () {
    test('toString matches the reference format exactly', () {
      final err = RefinementError(
        function: 'main',
        site: 'call to `ascii-info`, argument 0',
        counterExample: BigInt.from(200),
        description: 'value 200 is not in [0, 128)',
      );
      expect(
          err.toString(),
          equals('error[E0042]: refinement violation\n'
              '  → function `main`, call to `ascii-info`, argument 0\n'
              '  counter-example: 200\n'
              '  detail: value 200 is not in [0, 128)'));
    });

    test('negative counter-example renders with sign', () {
      final err = RefinementError(
        function: 'f',
        site: 'return site',
        counterExample: BigInt.from(-5),
        description: 'value -5 is not in [0, 255]',
      );
      expect(err.toString(), contains('counter-example: -5'));
    });
  });
}
