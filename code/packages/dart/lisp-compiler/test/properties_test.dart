/// Property tests: closed failure vocabulary, determinism, and
/// valid-program compilation, all with fixed seeds.
library;

import 'package:coding_adventures_lisp_compiler/lisp_compiler.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<String> hostileLisp(int minLen, int maxLen) {
  const pieces = [
    '(',
    ')',
    'define',
    'lambda',
    'cond',
    'quote',
    'cons',
    'car',
    'cdr',
    'atom',
    'eq',
    'print',
    'is-nil',
    '+',
    '-',
    '*',
    '/',
    '=',
    '<',
    '>',
    'nil',
    't',
    'x',
    'foo',
    '0',
    '1',
    '42',
    '-7',
    '"str"',
    "'",
    '.',
    ' ',
    '\n',
    ';',
    '[',
    ']',
    '{',
    '}',
    'é',
  ];
  return Gen.list(
          minLen, maxLen, Gen.oneOf([for (final p in pieces) Gen.constant(p)]))
      .map((parts) => parts.join(' '));
}

void main() {
  group('properties', () {
    test('compile fails closed with engine errors only', () {
      check(
        'closed-vocabulary',
        checkProperty<String>(
          BigInt.from(31111),
          PbtOptions(numTests: 400, seed: BigInt.from(31111)),
          (rng) => hostileLisp(0, 40).sample(rng),
          (input) {
            try {
              compile(input);
            } on CompileError {
              return true;
            }
            return true;
          },
        ),
      );
    });

    test('compilation is deterministic', () {
      check(
        'deterministic',
        checkProperty<String>(
          BigInt.from(31112),
          PbtOptions(numTests: 200, seed: BigInt.from(31112)),
          (rng) => hostileLisp(0, 40).sample(rng),
          (input) {
            String? first;
            String? second;
            try {
              compile(input);
              first = null;
            } on CompileError catch (e) {
              first = e.message;
            }
            try {
              compile(input);
              second = null;
            } on CompileError catch (e) {
              second = e.message;
            }
            return first == second;
          },
        ),
      );
    });

    test('valid programs compile', () {
      const programs = [
        '',
        '42',
        '(+ 1 2)',
        '(define fact (lambda (n) (cond ((eq n 0) 1) (t (* n (fact (- n 1)))))))',
        '(quote (1 2 3))',
        "'foo",
        '(car (cons 1 2))',
        '(lambda (x) x)',
        '(print 42)',
      ];
      for (final src in programs) {
        try {
          compile(src);
        } on CompileError catch (e) {
          fail('valid program failed to compile: $src: $e');
        }
      }
    });
  });
}
