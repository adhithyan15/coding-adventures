/// Mirrors of the reference `derive-iir-compiler` unit tests
/// (`src/lib.rs` `mod tests`): end-to-end through `compileSource`
/// and `derive_vm`'s `run`. Names and sources match the reference
/// test-for-test.
library;

import 'package:coding_adventures_derive_iir_compiler/derive_iir_compiler.dart';
import 'package:coding_adventures_derive_vm/derive_vm.dart';
import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:test/test.dart';

int evalInt(String source) {
  final module = compileSource(source, 't');
  return run(module).asInt()!;
}

String evalSymbol(String source) {
  final module = compileSource(source, 't');
  final v = run(module);
  return nameOf(v.asSymbol()!)!;
}

void main() {
  group('compile', () {
    // ---- accepted: literal arithmetic ----

    test('integer literal', () {
      expect(evalInt('42\n'), equals(42));
    });

    test('simple addition', () {
      expect(evalInt('2 + 3\n'), equals(5));
    });

    test('precedence', () {
      expect(evalInt('2 + 3 * 4\n'), equals(14));
    });

    test('chain', () {
      expect(evalInt('1 + 2 + 3 + 4\n'), equals(10));
    });

    test('unary neg leaf', () {
      expect(evalInt('-5 + 3\n'), equals(-2));
    });

    test('unary neg compound', () {
      expect(evalInt('-(5 + 3)\n'), equals(-8));
    });

    test('grouping', () {
      expect(evalInt('(2 + 3) * 4\n'), equals(20));
    });

    test('exact division', () {
      expect(evalInt('20 / 4\n'), equals(5));
    });

    test('negative literal exact division', () {
      expect(evalInt('-4 / 2\n'), equals(-2));
    });

    // ---- accepted: assignment ----

    test('assignment and reference', () {
      expect(evalInt('x := 3\nx + 1\n'), equals(4));
    });

    test('reassignment threading', () {
      expect(evalInt('x := 3\nx := x + 1\nx\n'), equals(4));
    });

    test('two variables', () {
      expect(evalInt('a := 2\nb := 3\na * b\n'), equals(6));
    });

    // ---- accepted: unevaluated symbolic expressions ----

    test('free symbol addition is symbolic', () {
      final module = compileSource('x + y\n', 't');
      final v = run(module);
      expect(v.asInt(), isNull);
    });

    test('free symbol addition head is add', () {
      final module = compileSource('x + y\n', 't');
      final v = run(module);
      final head = builtins.car([v]);
      expect(nameOf(head.asSymbol()!), equals('Add'));
    });

    test('mixed concrete and symbolic operand', () {
      final module = compileSource('2 * x\n', 't');
      final v = run(module);
      final head = builtins.car([v]);
      expect(nameOf(head.asSymbol()!), equals('Mul'));
    });

    test('free symbol alone', () {
      expect(evalSymbol('x\n'), equals('x'));
    });

    // ---- rejected: explicit-error paths ----

    test('float literal rejected', () {
      expect(() => compileSource('1.5\n', 't'), throwsA(isA<DeriveIirError>()));
    });

    test('non exact division rejected', () {
      try {
        compileSource('7 / 2\n', 't');
        fail('expected rejection');
      } on DeriveIirError catch (e) {
        expect(e.message.contains('rational'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('division of non literal concrete rejected', () {
      expect(() => compileSource('x := 6\nx / 2\n', 't'),
          throwsA(isA<DeriveIirError>()));
    });

    test('division by literal zero rejected', () {
      expect(
          () => compileSource('1 / 0\n', 't'), throwsA(isA<DeriveIirError>()));
    });

    test('i64 min divided by neg one rejected not panicking', () {
      expect(() => compileSource('(-9223372036854775807 - 1) / -1\n', 't'),
          throwsA(isA<DeriveIirError>()));
    });

    test('function definition rejected', () {
      try {
        compileSource('F(x) := x + 1\n', 't');
        fail('expected rejection');
      } on DeriveIirError catch (e) {
        expect(e.message.contains('function definition'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('function call rejected', () {
      expect(
          () => compileSource('SIN(x)\n', 't'), throwsA(isA<DeriveIirError>()));
    });

    test('comparison rejected', () {
      expect(
          () => compileSource('x = y\n', 't'), throwsA(isA<DeriveIirError>()));
    });

    test('logical and rejected', () {
      expect(() => compileSource('x AND y\n', 't'),
          throwsA(isA<DeriveIirError>()));
    });

    test('power rejected', () {
      expect(() => compileSource('x^2\n', 't'), throwsA(isA<DeriveIirError>()));
    });

    test('vector literal rejected', () {
      expect(() => compileSource('[1, 2, 3]\n', 't'),
          throwsA(isA<DeriveIirError>()));
    });
  });
}
