/// Mirrors of the reference `error` tests.
library;

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

void main() {
  group('error', () {
    test('not callable displays cleanly', () {
      expect(const NotCallable().toString(), equals('value is not callable'));
    });

    test('no such method includes selector', () {
      const e = NoSuchMethod(selector: SymbolId(7));
      expect(e.toString(), contains('sym#7'));
    });

    test('no such property includes key', () {
      const e = NoSuchProperty(key: SymbolId(42));
      expect(e.toString(), contains('sym#42'));
    });

    test('type error includes message', () {
      const e = TypeError('expected number, got string');
      expect(e.toString(), contains('expected number'));
    });

    test('custom passes through message', () {
      const e = Custom('anything');
      expect(e.toString(), equals('anything'));
    });

    test('trap displays like the vms traps', () {
      const e = Trap(kind: 'Trap.Bounds');
      expect(e.toString(), equals('trap: Trap.Bounds'));
      expect(e == const Trap(kind: 'Trap.Overflow'), isFalse);
      expect(e == const Trap(kind: 'Trap.Bounds'), isTrue);
    });

    test('implements Exception', () {
      // The reference checks the std::error::Error trait object;
      // the Dart port checks the Exception interface.
      const RuntimeError e = NotCallable();
      expect(e, isA<Exception>());
      expect(e.toString().isNotEmpty, isTrue);
    });
  });
}
