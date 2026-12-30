/// Mirrors of the reference `instr` tests (7 tests).
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:test/test.dart';

IIRInstr _addInstr(String typeHint) => IIRInstr(
  op: 'add',
  dest: 'v0',
  srcs: [OpVar('a'), OpVar('b')],
  typeHint: typeHint,
);

void main() {
  group('instr', () {
    test('typed instruction', () {
      final instr = _addInstr('u8');
      expect(instr.isTyped(), isTrue);
      expect(instr.effectiveType(), equals('u8'));
    });

    test('untyped instruction', () {
      final instr = _addInstr('any');
      expect(instr.isTyped(), isFalse);
      expect(instr.effectiveType(), equals('any'));
      expect(instr.hasObservation(), isFalse);
    });

    test('record observation updates legacy fields', () {
      final instr = _addInstr('any');
      instr.recordObservation('u8');
      expect(instr.observationCount, equals(1));
      expect(instr.observedType, equals('u8'));
      expect(instr.isPolymorphic(), isFalse);
      expect(instr.effectiveType(), equals('u8'));
    });

    test('polymorphic after two types', () {
      final instr = _addInstr('any');
      instr.recordObservation('u8');
      instr.recordObservation('u16');
      expect(instr.isPolymorphic(), isTrue);
      expect(instr.effectiveType(), equals('any'));
    });

    test('operand display', () {
      expect(OpVar('x').toString(), equals('x'));
      expect(OpInt(42).toString(), equals('42'));
      expect(OpBool(true).toString(), equals('true'));
    });

    test('a raw byte literal displays with hex escapes', () {
      final op = OpBytes([
        0x41,
        0x22,
        0x5C,
        0x0A,
        0x00,
        0x7F,
        0xA9,
        0xFF,
        0x20,
      ]);
      expect(op.toString(), equals('b"A\\"\\\\\\x0a\\x00\\x7f\\xa9\\xff "'));
      expect(OpBytes([]).toString(), equals('b""'));
    });

    test('literal accessors distinguish names from byte strings', () {
      final s = OpStr('é');
      final b = OpBytes([0xC3, 0xA9]);
      expect(s.asLitBytes(), equals(b.asLitBytes()));
      expect(s.asStrLit(), equals('é'));
      expect(b.asStrLit(), isNull);
      expect(b.asVar(), isNull);
      expect(s, isNot(equals(b)));
      for (final other in [OpVar('x'), OpInt(1), OpFloat(1.0), OpBool(true)]) {
        expect(other.asLitBytes(), isNull);
      }
    });
  });
}
