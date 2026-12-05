/// Mirrors of the reference crate-level integration tests.
///
/// Skipped (unrepresentable — Rust memory layout has no Dart
/// meaning): `dyn_binding_value_is_8_bytes`.
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:test/test.dart';

void main() {
  group('surface', () {
    test('build and introspect a cons value', () {
      final v = allocCons(LispyValue.fromInt(41), LispyValue.fromInt(1));
      expect(isCons(v), isTrue);
      expect(car(v)!.asInt(), equals(41));
      expect(cdr(v)!.asInt(), equals(1));
    });

    test('resolve and call the plus builtin', () {
      const binding = LispyBinding();
      final plus = binding.resolveBuiltin('+')!;
      final result = plus([LispyValue.fromInt(40), LispyValue.fromInt(2)]);
      expect(result.asInt(), equals(42));
    });

    test('language name is lispy', () {
      const binding = LispyBinding();
      expect(binding.languageName, equals('lispy'));
    });
  });
}
