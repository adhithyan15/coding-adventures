/// Mirrors of the reference `intern` tests.
///
/// Tests share isolate-global state; deterministic prefixes keep
/// them collision-free, mirroring the reference strategy.
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

void main() {
  group('intern', () {
    test('empty string is symbol id zero', () {
      expect(intern(''), equals(SymbolId.empty));
      expect(intern(''), equals(const SymbolId(0)));
    });

    test('name of empty returns empty string', () {
      expect(nameOf(SymbolId.empty), equals(''));
    });

    test('intern is idempotent', () {
      final a = intern('__intern_test_idempotent');
      final b = intern('__intern_test_idempotent');
      expect(a, equals(b));
    });

    test('distinct names get distinct ids', () {
      final a = intern('__intern_test_distinct_a');
      final b = intern('__intern_test_distinct_b');
      expect(a == b, isFalse);
    });

    test('name of round trips', () {
      final id = intern('__intern_test_roundtrip');
      expect(nameOf(id), equals('__intern_test_roundtrip'));
    });

    test('name of none returns none', () {
      expect(nameOf(SymbolId.none), isNull);
    });

    test('len reflects at least the empty string', () {
      intern('');
      expect(len() >= 1, isTrue,
          reason: 'empty string should always be interned');
    });
  });
}
