/// Mirrors of the reference `axiom-iir-compiler` unit tests:
/// end-to-end through `compileSource` and `axiom_vm`'s `run`.
library;

import 'package:coding_adventures_axiom_iir_compiler/axiom_iir_compiler.dart';
import 'package:coding_adventures_axiom_vm/axiom_vm.dart';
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
    test('integer literal', () {
      expect(evalInt('42'), equals(42));
    });

    test('simple addition', () {
      expect(evalInt('2 + 3'), equals(5));
    });

    test('precedence', () {
      expect(evalInt('2 + 3 * 4'), equals(14));
    });

    test('chain', () {
      expect(evalInt('1 + 2 + 3 + 4'), equals(10));
    });

    test('unary neg leaf', () {
      expect(evalInt('-5 + 3'), equals(-2));
    });

    test('unary neg compound', () {
      expect(evalInt('-(5 + 3)'), equals(-8));
    });

    test('grouping', () {
      expect(evalInt('(2 + 3) * 4'), equals(20));
    });

    test('exact division', () {
      expect(evalInt('20 / 4'), equals(5));
    });

    test('negative literal exact division', () {
      expect(evalInt('-4 / 2'), equals(-2));
    });

    test('assignment returns the assigned value', () {
      expect(evalInt('x := 3'), equals(3));
    });

    test('assignment with an arithmetic rhs', () {
      expect(evalInt('x := 2 + 3'), equals(5));
    });

    test('free symbol addition is symbolic', () {
      final module = compileSource('x + y', 't');
      final v = run(module);
      expect(v.asInt(), isNull);
    });

    test('free symbol addition head is add', () {
      final module = compileSource('x + y', 't');
      final v = run(module);
      final head = builtins.car([v]);
      expect(nameOf(head.asSymbol()!), equals('Add'));
    });

    test('mixed concrete and symbolic operand', () {
      final module = compileSource('2 * x', 't');
      final v = run(module);
      final head = builtins.car([v]);
      expect(nameOf(head.asSymbol()!), equals('Mul'));
    });

    test('free symbol alone', () {
      expect(evalSymbol('x'), equals('x'));
    });

    test('float literal rejected', () {
      expect(() => compileSource('1.5', 't'), throwsA(isA<AxiomIirError>()));
    });

    test('string literal rejected', () {
      expect(() => compileSource('"hi"', 't'), throwsA(isA<AxiomIirError>()));
    });

    test('non exact division rejected', () {
      try {
        compileSource('7 / 2', 't');
        fail('expected rejection');
      } on AxiomIirError catch (e) {
        expect(e.message.contains('rational'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('division of a concrete but non literal value rejected', () {
      // Axiom's single-expression v0 has no `env`, so there is no
      // `x := 6 / x / 2`-style test available the way sibling crates
      // have. `9223372036854775807 + 1` overflows `checked_add`, so
      // `combine`'s literal-tracking degrades to `concrete: true,
      // literal: null` (the real `call_builtin "+"` is still emitted
      // for the VM to execute) -- dividing that by a literal
      // exercises the "concrete but not a direct literal" rejection
      // path, the one shape of this case reachable without
      // assignment threading.
      expect(() => compileSource('(9223372036854775807 + 1) / 2', 't'),
          throwsA(isA<AxiomIirError>()));
    });

    test('division by literal zero rejected', () {
      expect(() => compileSource('1 / 0', 't'), throwsA(isA<AxiomIirError>()));
    });

    test('i64 min divided by neg one rejected not panicking', () {
      expect(() => compileSource('(-9223372036854775807 - 1) / -1', 't'),
          throwsA(isA<AxiomIirError>()));
    });

    test('function definition rejected', () {
      expect(() => compileSource('f(x: Integer): Integer == x + 1', 't'),
          throwsA(isA<AxiomIirError>()));
    });

    test('function call rejected', () {
      expect(() => compileSource('f(x)', 't'), throwsA(isA<AxiomIirError>()));
    });

    test('comparison rejected', () {
      expect(() => compileSource('x = y', 't'), throwsA(isA<AxiomIirError>()));
    });

    test('power rejected', () {
      expect(() => compileSource('x^2', 't'), throwsA(isA<AxiomIirError>()));
    });

    test('list literal rejected', () {
      expect(
          () => compileSource('[1, 2, 3]', 't'), throwsA(isA<AxiomIirError>()));
    });

    test('declaration rejected', () {
      expect(() => compileSource('x : Integer', 't'),
          throwsA(isA<AxiomIirError>()));
    });

    test('coercion rejected', () {
      expect(() => compileSource('x :: Float', 't'),
          throwsA(isA<AxiomIirError>()));
    });

    test('has query rejected', () {
      expect(() => compileSource('Integer has Ring', 't'),
          throwsA(isA<AxiomIirError>()));
    });

    test('if expr rejected', () {
      expect(() => compileSource('if x > 0 then 1 else 0', 't'),
          throwsA(isA<AxiomIirError>()));
    });
  });
}
