/// Mirrors of the reference `function` tests (5 tests).
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:test/test.dart';

IIRFunction _makeTypedFn() => IIRFunction(
      name: 'add',
      params: [('a', 'u8'), ('b', 'u8')],
      returnType: 'u8',
      instructions: [
        IIRInstr(
            op: 'add',
            dest: 'v0',
            srcs: [OpVar('a'), OpVar('b')],
            typeHint: 'u8'),
        IIRInstr(op: 'ret', dest: null, srcs: [OpVar('v0')], typeHint: 'u8'),
      ],
    );

IIRFunction _makeUntypedFn() => IIRFunction(
      name: 'sum_pair',
      params: [('a', 'any'), ('b', 'any')],
      returnType: 'any',
      instructions: [
        IIRInstr(
            op: 'add',
            dest: 'v0',
            srcs: [OpVar('a'), OpVar('b')],
            typeHint: 'any'),
        IIRInstr(op: 'ret', dest: null, srcs: [OpVar('v0')], typeHint: 'any'),
      ],
    );

void main() {
  group('function', () {
    test('infer fully typed', () {
      final fn = _makeTypedFn();
      expect(fn.typeStatus, equals(FunctionTypeStatus.FullyTyped));
    });

    test('infer untyped', () {
      final fn = _makeUntypedFn();
      expect(fn.typeStatus, equals(FunctionTypeStatus.Untyped));
    });

    test('param names', () {
      final fn = _makeTypedFn();
      expect(fn.paramNames(), equals(['a', 'b']));
    });

    test('label index', () {
      final fn = _makeTypedFn();
      fn.instructions.insert(
        0,
        IIRInstr(
            op: 'label',
            dest: null,
            srcs: [OpVar('loop_start')],
            typeHint: 'void'),
      );
      expect(fn.labelIndex('loop_start'), equals(0));
      expect(fn.labelIndex('nonexistent'), isNull);
    });

    test('call count increments', () {
      final fn = _makeTypedFn();
      fn.callCount += 1;
      expect(fn.callCount, equals(1));
    });
  });
}
