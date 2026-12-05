/// Mirrors of the reference `slot_state` tests (7 tests).
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:test/test.dart';

void main() {
  group('slot state', () {
    test('new slot is uninitialized', () {
      final slot = SlotState();
      expect(slot.kind, equals(SlotKind.Uninitialized));
      expect(slot.count, equals(0));
      expect(slot.observations.isEmpty, isTrue);
    });

    test('first observation goes monomorphic', () {
      final slot = SlotState();
      slot.record('u8');
      expect(slot.kind, equals(SlotKind.Monomorphic));
      expect(slot.count, equals(1));
      expect(slot.dominantType(), equals('u8'));
    });

    test('repeated same type stays monomorphic', () {
      final slot = SlotState();
      for (var i = 0; i < 10; i++) {
        slot.record('u8');
      }
      expect(slot.kind, equals(SlotKind.Monomorphic));
      expect(slot.count, equals(10));
    });

    test('second distinct type goes polymorphic', () {
      final slot = SlotState();
      slot.record('u8');
      slot.record('u16');
      expect(slot.kind, equals(SlotKind.Polymorphic));
      expect(slot.observations.length, equals(2));
      expect(slot.dominantType(), isNull);
    });

    test('fifth distinct type goes megamorphic', () {
      final slot = SlotState();
      for (final t in ['u8', 'u16', 'u32', 'u64', 'bool']) {
        slot.record(t);
      }
      expect(slot.kind, equals(SlotKind.Megamorphic));
      expect(slot.observations.isEmpty, isTrue);
      expect(slot.count, equals(5));
    });

    test('megamorphic is terminal', () {
      final slot = SlotState();
      for (final t in ['u8', 'u16', 'u32', 'u64', 'bool']) {
        slot.record(t);
      }
      slot.record('str');
      expect(slot.kind, equals(SlotKind.Megamorphic));
      expect(slot.count, equals(6));
    });

    test('is specialisable only for mono', () {
      final slot = SlotState();
      expect(slot.isSpecialisable(), isFalse);
      slot.record('u8');
      expect(slot.isSpecialisable(), isTrue);
      slot.record('u16');
      expect(slot.isSpecialisable(), isFalse);
    });
  });
}
