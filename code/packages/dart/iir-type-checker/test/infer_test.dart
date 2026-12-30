/// Mirrors of the reference `infer` tests.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
import 'package:test/test.dart';

iir.IIRModule _makeModule(List<iir.IIRInstr> instrs) {
  final fn_ = iir.IIRFunction(
    name: 'main',
    params: [],
    returnType: 'void',
    instructions: instrs,
  );
  return iir.IIRModule(name: 'test', language: 'tetrad')..functions.add(fn_);
}

iir.IIRInstr _instr(
  String op, {
  String? dest,
  List<iir.Operand> srcs = const [],
  required String typeHint,
}) =>
    iir.IIRInstr(op: op, dest: dest, srcs: srcs, typeHint: typeHint);

void main() {
  group('infer', () {
    test('infer const int', () {
      final m = _makeModule([
        _instr('const', dest: 'x', srcs: [iir.OpInt(42)], typeHint: 'any'),
      ]);
      final inf = inferTypesMut(m);
      expect(inf['x'], equals('i64'));
      expect(m.functions[0].instructions[0].typeHint, equals('i64'));
    });

    test('infer const float', () {
      final m = _makeModule([
        _instr('const', dest: 'f', srcs: [iir.OpFloat(3.14)], typeHint: 'any'),
      ]);
      inferTypesMut(m);
      expect(m.functions[0].instructions[0].typeHint, equals('f64'));
    });

    test('infer const bool', () {
      final m = _makeModule([
        _instr('const', dest: 'b', srcs: [iir.OpBool(false)], typeHint: 'any'),
      ]);
      inferTypesMut(m);
      expect(m.functions[0].instructions[0].typeHint, equals('bool'));
    });

    test('infer cmp eq produces bool', () {
      final m = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(1)], typeHint: 'any'),
        _instr('const', dest: 'b', srcs: [iir.OpInt(2)], typeHint: 'any'),
        _instr(
          'cmp_eq',
          dest: 'c',
          srcs: [iir.OpVar('a'), iir.OpVar('b')],
          typeHint: 'any',
        ),
      ]);
      inferTypesMut(m);
      expect(m.functions[0].instructions[2].typeHint, equals('bool'));
    });

    test('infer add from same typed srcs', () {
      final m = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(3)], typeHint: 'any'),
        _instr('const', dest: 'b', srcs: [iir.OpInt(4)], typeHint: 'any'),
        _instr(
          'add',
          dest: 'c',
          srcs: [iir.OpVar('a'), iir.OpVar('b')],
          typeHint: 'any',
        ),
      ]);
      inferTypesMut(m);
      // a and b both infer as i64, so c should also be i64.
      expect(m.functions[0].instructions[2].typeHint, equals('i64'));
    });

    test('infer does not change already typed', () {
      final m = _makeModule([
        _instr('const', dest: 'x', srcs: [iir.OpInt(1)], typeHint: 'u8'),
      ]);
      inferTypesMut(m);
      // Should not override explicitly-set u8.
      expect(m.functions[0].instructions[0].typeHint, equals('u8'));
    });

    test('infer mismatched arith stays any', () {
      final m = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(1)], typeHint: 'any'),
        _instr('const', dest: 'b', srcs: [iir.OpFloat(1.0)], typeHint: 'any'),
        _instr(
          'add',
          dest: 'c',
          srcs: [iir.OpVar('a'), iir.OpVar('b')],
          typeHint: 'any',
        ),
      ]);
      inferTypesMut(m);
      // a infers i64, b infers f64 — they differ, so c stays "any".
      expect(m.functions[0].instructions[2].typeHint, equals('any'));
    });

    test('infer neg from src type', () {
      final m = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(5)], typeHint: 'any'),
        _instr('neg', dest: 'b', srcs: [iir.OpVar('a')], typeHint: 'any'),
      ]);
      inferTypesMut(m);
      expect(m.functions[0].instructions[1].typeHint, equals('i64'));
    });

    test('infer chain two levels deep', () {
      // a → b → c: only const a is typed directly from literal.
      final m = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(1)], typeHint: 'any'),
        _instr('neg', dest: 'b', srcs: [iir.OpVar('a')], typeHint: 'any'),
        _instr('neg', dest: 'c', srcs: [iir.OpVar('b')], typeHint: 'any'),
      ]);
      inferTypesMut(m);
      expect(m.functions[0].instructions[0].typeHint, equals('i64'));
      expect(m.functions[0].instructions[1].typeHint, equals('i64'));
      expect(m.functions[0].instructions[2].typeHint, equals('i64'));
    });
  });
}
