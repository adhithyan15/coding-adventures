/// Mirrors of the reference crate-root (`lib.rs`) integration tests.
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
  group('infer and check', () {
    test('empty module', () {
      final m = iir.IIRModule(name: 'empty', language: 'tetrad');
      final report = inferAndCheck(m);
      expect(report.ok(), isTrue);
      expect(report.tier, equals(const Untyped()));
      expect(report.inferredTypes, isEmpty);
    });

    test('populates inferred types', () {
      final m = _makeModule([
        _instr('const', dest: 'x', srcs: [iir.OpInt(42)], typeHint: 'any'),
        _instr('ret_void', typeHint: 'void'),
      ]);
      final report = inferAndCheck(m);
      expect(report.ok(), isTrue);
      expect(report.inferredTypes.containsKey('x'), isTrue);
      expect(report.inferredTypes['x'], equals('i64'));
    });

    test('mutates module', () {
      final m = _makeModule([
        _instr('const', dest: 'x', srcs: [iir.OpFloat(1.0)], typeHint: 'any'),
        _instr('ret_void', typeHint: 'void'),
      ]);
      inferAndCheck(m);
      expect(m.functions[0].instructions[0].typeHint, equals('f64'));
    });

    test('full pipeline', () {
      final m = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(3)], typeHint: 'any'),
        _instr('const', dest: 'b', srcs: [iir.OpInt(4)], typeHint: 'any'),
        _instr(
          'add',
          dest: 'c',
          srcs: [iir.OpVar('a'), iir.OpVar('b')],
          typeHint: 'any',
        ),
        _instr(
          'cmp_gt',
          dest: 'd',
          srcs: [iir.OpVar('c'), iir.OpInt(5)],
          typeHint: 'any',
        ),
        _instr('ret_void', typeHint: 'void'),
      ]);
      final report = inferAndCheck(m);
      expect(report.ok(), isTrue, reason: report.errors.join('\n'));
      expect(report.tier, equals(const FullyTyped()));
      // a, b → i64; c → i64 (arith same); d → bool (cmp).
      expect(m.functions[0].instructions[2].typeHint, equals('i64'));
      expect(m.functions[0].instructions[3].typeHint, equals('bool'));
    });

    test('detects invalid type after inference', () {
      // Inject a bogus type that inference would not produce.
      final m = _makeModule([
        _instr('const', dest: 'x', srcs: [iir.OpInt(1)], typeHint: 'notatype'),
      ]);
      final report = inferAndCheck(m);
      expect(report.ok(), isFalse);
      expect(report.errors[0].kind, equals(ErrorKind.InvalidType));
    });

    test('partially typed module', () {
      // One typed, one unresolvable-any instruction.
      final m = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(1)], typeHint: 'u8'),
        // "load_mem" with a symbolic var src — can't infer.
        _instr(
          'load_mem',
          dest: 'b',
          srcs: [iir.OpVar('ptr')],
          typeHint: 'any',
        ),
        _instr('ret_void', typeHint: 'void'),
      ]);
      final report = inferAndCheck(m);
      expect(report.ok(), isTrue);
      expect(report.tier, isA<Partial>());
    });
  });
}
