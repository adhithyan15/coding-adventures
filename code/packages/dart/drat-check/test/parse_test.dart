/// Port of the reference `drat-check` parse suite (6 tests).
library;

import 'package:coding_adventures_drat_check/drat_check.dart';
import 'package:test/test.dart';

void main() {
  group('literals', () {
    test('codes', () {
      expect(negLit(4), equals(5));
      expect(litVar(5), equals(2));
      expect(litToDimacs(5), equals(-3));
      expect(litToDimacs(4), equals(3));
      // lit_from_dimacs is private: pinned through clause codes.
      expect(parseFormula('p cnf 3 1\n1 -1 3 -3 0', 100).clauses[0],
          equals([0, 1, 4, 5]));
    });

    test('integer tokens are strict', () {
      FormulaError formulaErr(String src, [int maxVars = 100]) {
        try {
          parseFormula(src, maxVars);
          fail('accepted $src');
        } on FormulaError catch (e) {
          return e;
        }
      }

      // OK tokens parse as integers.
      expect(parseFormula('p cnf 1 1\n0', 100).clauses, equals([[]]));
      expect(parseFormula('p cnf 7 1\n7 0', 100).clauses[0], equals([12]));
      expect(parseFormula('p cnf 7 1\n-7 0', 100).clauses[0], equals([13]));
      expect(formulaErr('p cnf 1 1\n9223372036854775807 0').message,
          contains('outside'));
      expect(formulaErr('p cnf 1 1\n-9223372036854775808 0').message,
          contains('outside'));
      // Bad tokens are lexical failures. (`''`, `' 12'`, `'12 '`
      // cannot reach the integer parser: whitespace splitting
      // normalizes them away first, so they have no pin here.)
      for (final token in [
        '-',
        '+',
        '+1',
        '+0',
        '-0',
        '-00',
        '00',
        '01',
        '007',
        '-01',
        '--1',
        '1-',
        '1.0',
        '1e3',
        '0x1',
        '١',
        '9223372036854775808',
        '-9223372036854775809',
        '99999999999999999999',
        '-99999999999999999999'
      ]) {
        expect(formulaErr('p cnf 9 1\n$token 0').message,
            contains('not an integer'),
            reason: 'token `$token`');
      }
      // Header counts.
      expect(parseFormula('p cnf 12 0\n', 100).numVars, equals(12));
      expect(parseFormula('p cnf 0 0\n', 100).numVars, equals(0));
      for (final header in [
        'p cnf 012 0',
        'p cnf 00 0',
        'p cnf +1 0',
        'p cnf -1 0',
        'p cnf 1.0 0',
        'p cnf x 0',
        'p cnf 99999999999999999999 0'
      ]) {
        try {
          parseFormula('$header\n', 100);
          fail('accepted $header');
        } on FormulaError catch (e) {
          expect(e.message, contains('malformed header'), reason: header);
        }
      }
      // End to end: `-0` must not split a clause or end one.
      expect(() => parseFormula('p cnf 1 1\n-0 1 0\n', 10),
          throwsA(isA<FormulaError>()));
      expect(
          () => parseProof('1 -0\n', 10), throwsA(isA<BadProofTokenError>()));
    });
  });

  group('formula', () {
    test('ok', () {
      final f = parseFormula('c x\np cnf 3 2\n1 -3 0 2\n3 -1 0\n%\njunk\n', 10);
      expect(f.numVars, equals(3));
      expect(
          f.clauses,
          equals([
            [0, 5],
            [2, 4, 1]
          ]));
    });

    test('errors', () {
      String msg(String src) {
        try {
          parseFormula(src, 10);
          fail('accepted $src');
        } on FormulaError catch (e) {
          return e.message;
        }
      }

      expect(msg('p cnf 1 0\np cnf 1 0\n'), contains('second'));
      expect(msg('p cnf 11 0\n'), contains('limit'));
      expect(msg('p cnf x 0\n'), contains('malformed'));
      expect(msg('p dnf 1 0\n'), contains('malformed'));
      expect(msg('1 0\n'), contains('before'));
      expect(msg('p cnf 1 1\nq 0\n'), contains('not an integer'));
      expect(msg('p cnf 1 1\n2 0\n'), contains('outside'));
      expect(msg('p cnf 1 1\n-9223372036854775808 0\n'), contains('outside'));
      expect(msg(''), contains('no `p cnf`'));
      expect(msg('p cnf 1 1\n1\n'), contains('terminating'));
      expect(msg('p cnf 1 2\n1 0\n'), contains('declares 2'));
      try {
        parseFormula('p cnf 1 1\n\n2 0\n', 10);
        fail('expected FormulaError');
      } on FormulaError catch (e) {
        expect(e.toString(),
            equals('formula line 3: literal 2 is outside 1 variables'));
      }
    });
  });

  group('proof', () {
    test('ok', () {
      final steps = parseProof('c hi\n1 -2 0 d 1\n 3 0\n0\n', 5);
      expect(steps.length, equals(3));
      expect(steps[0], equals(Step(kind: StepKind.add, lits: [0, 3], line: 2)));
      expect(
          steps[1], equals(Step(kind: StepKind.delete, lits: [0, 4], line: 3)));
      expect(steps[2], equals(Step(kind: StepKind.add, lits: [], line: 4)));
      expect(parseProof('', 5), equals([]));
    });

    test('errors', () {
      expect(
          () => parseProof('1 d 0\n', 5),
          throwsA(isA<BadProofTokenError>()
              .having((e) => e.line, 'line', equals(1))
              .having((e) => e.token, 'token', equals('d'))));
      expect(
          () => parseProof('d d 1 0\n', 5),
          throwsA(isA<BadProofTokenError>()
              .having((e) => e.line, 'line', equals(1))
              .having((e) => e.token, 'token', equals('d'))));
      try {
        parseProof('1 2 0\n3', 5);
        fail('expected TruncatedError');
      } on TruncatedError catch (e) {
        expect(e.line, equals(2));
      }
      try {
        parseProof('0\nd\n', 5);
        fail('expected TruncatedError');
      } on TruncatedError catch (e) {
        expect(e.line, equals(2));
      }
      try {
        parseProof('6 0\n', 5);
        fail('expected ProofVarOverLimitError');
      } on ProofVarOverLimitError catch (e) {
        expect(e.line, equals(1));
        expect(e.literal, equals(6));
        expect(e.limit, equals(5));
      }
      for (final e in [
        const BadProofTokenError(line: 1, token: 'x'),
        const TruncatedError(line: 2),
        const ProofVarOverLimitError(line: 3, literal: -9, limit: 5),
      ]) {
        expect(e.toString(), startsWith('proof line'), reason: '$e');
      }
    });
  });
}
