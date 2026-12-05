/// Mirrors of the reference `value` tests.
///
/// Skipped (unrepresentable — Rust memory layout has no Dart
/// meaning): `symbol_id_is_repr_transparent_size_4`,
/// `boxed_repr_token_size_is_small`.
library;

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

void main() {
  group('value', () {
    test('symbol id empty is zero', () {
      expect(SymbolId.empty.value, equals(0));
    });

    test('symbol id none is distinct from empty', () {
      // The two reserved values must not collide; conflating them
      // would cause obj[""] lookups to behave like missing-property
      // errors in any binding that uses none as its absent-symbol
      // sentinel.
      expect(SymbolId.none == SymbolId.empty, isFalse);
      expect(SymbolId.none.value, equals(0xFFFFFFFF));
      expect(SymbolId.none.isNone(), isTrue);
      expect(SymbolId.empty.isNone(), isFalse);
    });

    test('symbol id equality', () {
      expect(const SymbolId(7) == const SymbolId(7), isTrue);
      expect(const SymbolId(7) == const SymbolId(8), isFalse);
    });

    test('symbol id display includes value', () {
      expect(const SymbolId(42).toString(), equals('sym#42'));
    });

    test('boxed repr token variants are reusable values', () {
      // The reference checks `Copy` (ownership); the Dart port
      // checks canonical const reuse instead.
      const a = BoxedRef();
      const b = BoxedRef();
      expect(identical(a, b), isTrue);
      expect(a, equals(b));
    });

    test('boxed repr token derived ptr carries payload', () {
      const t = DerivedPtr(baseRegister: 7, offset: 16);
      expect(t, isA<DerivedPtr>());
      expect(t.baseRegister, equals(7));
      expect(t.offset, equals(16));
    });
  });
}
