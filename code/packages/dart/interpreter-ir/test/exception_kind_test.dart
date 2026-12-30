/// Mirrors of the reference `exception_kind` tests (13 tests).
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:test/test.dart';

void main() {
  group('exception kind', () {
    test('exact match', () {
      for (final k in allTrapKinds) {
        expect(kindMatches(k, k), isTrue, reason: '$k should match itself');
      }
    });

    test('ancestor match', () {
      for (final k in allTrapKinds) {
        expect(
          kindMatches(trapKind, k),
          isTrue,
          reason: '"Trap" should catch $k',
        );
      }
    });

    test('catch any matches everything', () {
      expect(kindMatches(catchAny, trapBounds), isTrue);
      expect(kindMatches(catchAny, trapKind), isTrue);
      expect(kindMatches(catchAny, 'totally.unregistered.kind'), isTrue);
      expect(kindMatches(catchAny, catchAny), isTrue);
    });

    test('siblings do not match', () {
      expect(kindMatches(trapBounds, trapNull), isFalse);
      expect(kindMatches(trapNull, trapDivZero), isFalse);
      expect(kindMatches(trapConvRange, trapBounds), isFalse);
    });

    test('descendant does not catch ancestor', () {
      expect(kindMatches(trapBounds, trapKind), isFalse);
    });

    test('bare prefix without separator does not match', () {
      expect(kindMatches('Bounds', trapBounds), isFalse);
      expect(kindMatches('Trap.Boun', trapBounds), isFalse);
    });

    test('frontend defined kinds use the same rules', () {
      expect(
        kindMatches('lisp.condition', 'lisp.condition.arithmetic-error'),
        isTrue,
      );
      expect(
        kindMatches('lisp.condition.arithmetic-error', 'lisp.condition'),
        isFalse,
      );
      expect(kindMatches(catchAny, 'lisp.condition.arithmetic-error'), isTrue);
    });

    test('lang83 kinds are built in leaves', () {
      expect(isTrapKind(trapOverflow), isTrue);
      expect(isTrapKind(trapUser), isTrue);
      expect(kindMatches(trapKind, trapOverflow), isTrue);
      expect(kindMatches(trapOverflow, trapDivZero), isFalse);
      expect(isTrapKind(trapUnbound), isTrue);
      expect(kindMatches(trapKind, trapUnbound), isTrue);
      expect(allTrapKinds.length, equals(7));
    });

    test('trap kind ids are stable and round trip', () {
      const pinned = [
        ('Trap.Bounds', 1),
        ('Trap.Null', 2),
        ('Trap.DivZero', 3),
        ('Trap.ConvRange', 4),
        ('Trap.Overflow', 5),
        ('Trap.User', 6),
        ('Trap.Unbound', 7),
      ];
      for (final (kind, id) in pinned) {
        expect(trapKindId(kind), equals(id), reason: kind);
        expect(trapKindName(id), equals(kind));
      }
      expect(trapKindName(0), isNull);
      expect(trapKindName(8), isNull);
      expect(trapKindName(1000), isNull);
      expect(trapKindId(trapKind), isNull);
      expect(trapKindId(catchAny), isNull);
    });

    test('unbound is id seven and its old name is not a kind', () {
      expect(trapUnbound, equals('Trap.Unbound'));
      expect(trapKindId(trapUnbound), equals(7));
      expect(isTrapKind('Trap.ReferenceError'), isFalse);
      expect(trapKindId('Trap.ReferenceError'), isNull);
    });

    test('language namespaced kinds are refused', () {
      for (final kind in [
        'Ruby.ZeroDivisionError',
        'JavaScript.ReferenceError',
        'Python.NameError',
      ]) {
        expect(isTrapKind(kind), isFalse, reason: kind);
        expect(trapKindId(kind), isNull, reason: kind);
      }
      for (final id in [1000, 1001, 0xFFFFFFFF]) {
        expect(trapKindName(id), isNull, reason: 'id $id');
      }
    });

    test('is trap kind covers exactly the built in leaves', () {
      for (final k in allTrapKinds) {
        expect(isTrapKind(k), isTrue);
      }
      expect(isTrapKind(trapKind), isFalse);
      expect(isTrapKind(catchAny), isFalse);
      expect(isTrapKind('app.UserDefinedError'), isFalse);
    });

    test('all trap kinds are under the trap namespace', () {
      for (final k in allTrapKinds) {
        expect(
          k.startsWith('Trap.'),
          isTrue,
          reason: '$k should be under the Trap. namespace',
        );
      }
    });
  });
}
