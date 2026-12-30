/// Mirrors of the reference `check` tests.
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
  group('check', () {
    test('empty module is untyped', () {
      final module = iir.IIRModule(name: 'empty', language: 'tetrad');
      final report = checkModule(module);
      expect(report.tier, equals(const Untyped()));
      expect(report.ok(), isTrue);
    });

    test('ret void only module is untyped', () {
      // ret_void has no dest; it should not count in the denominator.
      final module = _makeModule([_instr('ret_void', typeHint: 'void')]);
      final report = checkModule(module);
      expect(report.tier, equals(const Untyped()));
      expect(report.ok(), isTrue);
    });

    test('single typed const is fully typed', () {
      final module = _makeModule([
        _instr('const', dest: 'x', srcs: [iir.OpInt(1)], typeHint: 'u8'),
        _instr('ret_void', typeHint: 'void'),
      ]);
      final report = checkModule(module);
      expect(report.tier, equals(const FullyTyped()));
      expect(report.ok(), isTrue);
    });

    test('mix of typed and untyped is partial', () {
      final module = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(1)], typeHint: 'u8'),
        _instr('const', dest: 'b', srcs: [iir.OpInt(2)], typeHint: 'any'),
        _instr('ret_void', typeHint: 'void'),
      ]);
      final report = checkModule(module);
      expect(report.tier, isA<Partial>());
    });

    test('invalid type hint produces error', () {
      final module = _makeModule([
        _instr('const', dest: 'x', srcs: [iir.OpInt(1)], typeHint: 'integer'),
      ]);
      final report = checkModule(module);
      expect(report.ok(), isFalse);
      expect(report.errors[0].kind, equals(ErrorKind.InvalidType));
    });

    test('mismatched binary op types produce error', () {
      // a: u8, b: f64 — add requires same types.
      final module = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(1)], typeHint: 'u8'),
        _instr('const', dest: 'b', srcs: [iir.OpFloat(1.0)], typeHint: 'f64'),
        _instr(
          'add',
          dest: 'c',
          srcs: [iir.OpVar('a'), iir.OpVar('b')],
          typeHint: 'u8',
        ),
        _instr('ret_void', typeHint: 'void'),
      ]);
      final report = checkModule(module);
      expect(report.ok(), isFalse);
      expect(report.errors[0].kind, equals(ErrorKind.TypeMismatch));
    });

    test('matching binary op types are ok', () {
      final module = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(1)], typeHint: 'u8'),
        _instr('const', dest: 'b', srcs: [iir.OpInt(2)], typeHint: 'u8'),
        _instr(
          'add',
          dest: 'c',
          srcs: [iir.OpVar('a'), iir.OpVar('b')],
          typeHint: 'u8',
        ),
        _instr('ret_void', typeHint: 'void'),
      ]);
      final report = checkModule(module);
      expect(report.ok(), isTrue, reason: report.errors.join('\n'));
    });

    test('conditional branch on non-bool produces error', () {
      final module = _makeModule([
        _instr('const', dest: 'x', srcs: [iir.OpInt(1)], typeHint: 'i64'),
        _instr(
          'jmp_if_true',
          srcs: [iir.OpVar('x'), iir.OpVar('L')],
          typeHint: 'any',
        ),
        _instr('label', srcs: [iir.OpVar('L')], typeHint: 'void'),
        _instr('ret_void', typeHint: 'void'),
      ]);
      final report = checkModule(module);
      expect(report.ok(), isFalse);
      expect(report.errors[0].kind, equals(ErrorKind.ConditionNotBool));
    });

    test('conditional branch on bool is ok', () {
      final module = _makeModule([
        _instr(
          'const',
          dest: 'cond',
          srcs: [iir.OpBool(true)],
          typeHint: 'bool',
        ),
        _instr(
          'jmp_if_true',
          srcs: [iir.OpVar('cond'), iir.OpVar('L')],
          typeHint: 'any',
        ),
        _instr('label', srcs: [iir.OpVar('L')], typeHint: 'void'),
        _instr('ret_void', typeHint: 'void'),
      ]);
      final report = checkModule(module);
      expect(report.ok(), isTrue, reason: report.errors.join('\n'));
    });

    test('untyped binary op is not an error', () {
      // When all srcs are "any", we can't validate — that's fine.
      final module = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(1)], typeHint: 'any'),
        _instr('const', dest: 'b', srcs: [iir.OpInt(2)], typeHint: 'any'),
        _instr(
          'add',
          dest: 'c',
          srcs: [iir.OpVar('a'), iir.OpVar('b')],
          typeHint: 'any',
        ),
        _instr('ret_void', typeHint: 'void'),
      ]);
      final report = checkModule(module);
      expect(report.ok(), isTrue);
    });
  });
}
