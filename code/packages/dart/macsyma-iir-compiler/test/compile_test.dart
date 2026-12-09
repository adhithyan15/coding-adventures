/// Mirrors of the reference `macsyma-iir-compiler` unit tests
/// (`src/lib.rs` `mod tests`): end-to-end through `compileSource` and
/// `macsyma_vm`'s `run`. Names and sources match the reference
/// test-for-test.
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_macsyma_iir_compiler/macsyma_iir_compiler.dart';
import 'package:coding_adventures_macsyma_vm/macsyma_vm.dart';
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
      expect(evalInt('42\$'), equals(42));
    });

    test('simple addition', () {
      expect(evalInt('2 + 3\$'), equals(5));
    });

    test('precedence', () {
      expect(evalInt('2 + 3 * 4\$'), equals(14));
    });

    test('chain', () {
      expect(evalInt('1 + 2 + 3 + 4\$'), equals(10));
    });

    test('unary neg leaf', () {
      expect(evalInt('-5 + 3\$'), equals(-2));
    });

    test('unary neg compound', () {
      expect(evalInt('-(5 + 3)\$'), equals(-8));
    });

    test('unary plus is noop', () {
      expect(evalInt('+5\$'), equals(5));
    });

    test('grouping', () {
      expect(evalInt('(2 + 3) * 4\$'), equals(20));
    });

    test('exact division', () {
      expect(evalInt('20 / 4\$'), equals(5));
    });

    test('negative literal exact division', () {
      expect(evalInt('-4 / 2\$'), equals(-2));
    });

    // ---- accepted: assignment ----

    test('assignment and reference', () {
      expect(evalInt('x: 3\$ x + 1\$'), equals(4));
    });

    test('reassignment threading', () {
      expect(evalInt('x: 3\$ x: x + 1\$ x\$'), equals(4));
    });

    test('two variables', () {
      expect(evalInt('a: 2\$ b: 3\$ a * b\$'), equals(6));
    });

    // ---- accepted: unevaluated symbolic expressions ----

    test('free symbol addition is symbolic', () {
      final module = compileSource('x + y\$', 't');
      final v = run(module);
      expect(v.asInt(), isNull);
    });

    test('free symbol addition head is add', () {
      final module = compileSource('x + y\$', 't');
      final v = run(module);
      final head = builtins.car([v]);
      expect(nameOf(head.asSymbol()!), equals('Add'));
    });

    test('mixed concrete and symbolic operand', () {
      final module = compileSource('2 * x\$', 't');
      final v = run(module);
      final head = builtins.car([v]);
      expect(nameOf(head.asSymbol()!), equals('Mul'));
    });

    test('free symbol alone', () {
      expect(evalSymbol('x\$'), equals('x'));
    });

    // ---- rejected: explicit-error paths ----

    test('float literal rejected', () {
      expect(
          () => compileSource('1.5\$', 't'), throwsA(isA<MacsymaIirError>()));
    });

    test('non exact division rejected', () {
      try {
        compileSource('7 / 2\$', 't');
        fail('expected rejection');
      } on MacsymaIirError catch (e) {
        expect(e.message.contains('Rational'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('division of non literal concrete rejected', () {
      // `x: 6$ x/2` — `x` is concrete but not a *direct* literal
      // at this node, so exactness cannot be verified at compile
      // time.
      expect(() => compileSource('x: 6\$ x / 2\$', 't'),
          throwsA(isA<MacsymaIirError>()));
    });

    test('division by literal zero rejected', () {
      expect(
          () => compileSource('1 / 0\$', 't'), throwsA(isA<MacsymaIirError>()));
    });

    test('i64 min divided by neg one rejected not panicking', () {
      expect(() => compileSource('(-9223372036854775807 - 1) / -1\$', 't'),
          throwsA(isA<MacsymaIirError>()));
    });

    test('function definition rejected', () {
      expect(() => compileSource('f(x) := x + 1\$', 't'),
          throwsA(isA<MacsymaIirError>()));
    });

    test('if rejected', () {
      expect(() => compileSource('if x > 0 then 1 else 0\$', 't'),
          throwsA(isA<MacsymaIirError>()));
    });

    test('while rejected', () {
      expect(() => compileSource('while x < 5 do x\$', 't'),
          throwsA(isA<MacsymaIirError>()));
    });

    test('list literal rejected', () {
      expect(() => compileSource('[1, 2, 3]\$', 't'),
          throwsA(isA<MacsymaIirError>()));
    });

    test('function call rejected', () {
      expect(() => compileSource('sin(x)\$', 't'),
          throwsA(isA<MacsymaIirError>()));
    });

    test('comparison rejected', () {
      expect(
          () => compileSource('x = y\$', 't'), throwsA(isA<MacsymaIirError>()));
    });

    test('logical and rejected', () {
      expect(() => compileSource('x and y\$', 't'),
          throwsA(isA<MacsymaIirError>()));
    });

    test('power rejected', () {
      expect(
          () => compileSource('x^2\$', 't'), throwsA(isA<MacsymaIirError>()));
    });

    test('string literal rejected', () {
      expect(
          () => compileSource('"hi"\$', 't'), throwsA(isA<MacsymaIirError>()));
    });
  });
}
