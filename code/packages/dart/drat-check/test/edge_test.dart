/// Edge cases the reference suite does not pin: hostile headers,
/// line plumbing, budget monotonicity, and determinism.
library;

import 'package:coding_adventures_drat_check/drat_check.dart';
import 'package:test/test.dart';

const _xor = 'p cnf 2 4\n1 2 0\n1 -2 0\n-1 2 0\n-1 -2 0\n';

void main() {
  group('hostile headers', () {
    test('absurd declared clause count prints exactly', () {
      try {
        parseFormula('p cnf 1 18446744073709551615\n1 0\n', 10);
        fail('expected FormulaError');
      } on FormulaError catch (e) {
        expect(e.message,
            equals('header declares 18446744073709551615 clauses, found 1'));
      }
      // Past u64 the header itself is malformed.
      try {
        parseFormula('p cnf 1 18446744073709551616\n', 10);
        fail('expected FormulaError');
      } on FormulaError catch (e) {
        expect(e.message, contains('malformed header'));
      }
    });

    test('negative variable cap fails closed', () {
      expect(() => checkDratWithLimit(_xor, '1 0\n0\n', -1),
          throwsA(isA<ParseRejection>()));
      expect(
          () =>
              checkDratWithLimits(_xor, '1 0\n0\n', const Limits(maxVars: -5)),
          throwsA(isA<ParseRejection>()));
    });

    test('header token shapes', () {
      for (final bad in [
        'p cnf 1',
        'p cnf 1 1 extra',
        'p cnf',
        'p',
      ]) {
        try {
          parseFormula('$bad\n', 10);
          fail('accepted `$bad`');
        } on FormulaError catch (e) {
          expect(e.message, contains('malformed header'), reason: bad);
        }
      }
      // Trailing whitespace is harmless.
      expect(parseFormula('p cnf 0 0  \n', 10).clauses, equals([]));
      // Uppercase P is a clause line before any header, not a header.
      try {
        parseFormula('P cnf 1 0\n', 10);
        fail('expected FormulaError');
      } on FormulaError catch (e) {
        expect(e.message, contains('before the'));
      }
    });
  });

  group('line plumbing', () {
    test('percent ends the formula only', () {
      final f = parseFormula('p cnf 1 1\n1 0\n%\nq 0\np cnf 9 9\n', 10);
      expect(
          f.clauses,
          equals([
            [0]
          ]));
      // In a proof `%` is just a bad token.
      expect(() => parseProof('%\n', 5), throwsA(isA<BadProofTokenError>()));
    });

    test('crlf and trailing-newline line numbers', () {
      final steps = parseProof('1 0\r\nd 1 0\r\n', 5);
      expect(
          steps,
          equals([
            Step(kind: StepKind.add, lits: [0], line: 1),
            Step(kind: StepKind.delete, lits: [0], line: 2),
          ]));
      try {
        parseFormula('p cnf 1 1\r\n1\r\n', 10);
        fail('expected FormulaError');
      } on FormulaError catch (e) {
        expect(e.line, equals(2));
        expect(e.message, contains('terminating'));
      }
    });

    test('comments need no space; blank tail is not a line', () {
      final steps = parseProof('c\nc x\n0\n\n\n', 5);
      expect(steps.length, equals(1));
      expect(steps[0].line, equals(3));
      try {
        parseProof('c\n1', 5);
        fail('expected TruncatedError');
      } on TruncatedError catch (e) {
        expect(e.line, equals(2));
      }
    });

    test('rust-only whitespace splits tokens', () {
      // LINE SEPARATOR (U+2028), NBSP (U+00A0) and the narrow
      // no-break space (U+202F) below split like Rust; Dart's own
      // trim/split disagree on some of these. (Literal characters,
      // byte-verified: 31 E2 80 A8 32 C2 A0 30 E2 80 AF.)
      final steps = parseProof('1 2 0 \n', 5);
      expect(steps.length, equals(1));
      expect(steps[0].lits, equals([0, 2]));
    });

    test('a step may span lines; the end line is reported', () {
      final steps = parseProof('d 1\n2 0\n', 5);
      expect(
          steps,
          equals([
            Step(kind: StepKind.delete, lits: [0, 2], line: 2)
          ]));
    });
  });

  group('checker edges', () {
    test('formula with an empty clause refutes at once', () {
      final ok = checkDrat('p cnf 1 1\n0\n', '0\n');
      expect(ok.lemmas, equals(1));
      expect(ok.emptyClauseLine, equals(1));
    });

    test('deleting a formula clause can break the proof', () {
      expect(checkDrat(_xor, '1 0\n0\n'), isA<Accepted>());
      // Without both (x1 ∨ ±x2) clauses, (x1) is neither RUP nor RAT.
      expect(() => checkDrat(_xor, 'd 1 2 0\nd 1 -2 0\n1 0\n0\n'),
          throwsA(equals(const NotImplied(step: 2, line: 3))));
    });

    test('tautology lemma is free, then the proof continues', () {
      final ok = checkDrat(_xor, '1 -1 0\n1 0\n0\n');
      expect(ok.lemmas, equals(3));
      expect(ok.ratLemmas, equals(0));
    });

    test('u32-boundary codes round-trip', () {
      // Variable 2^30 - 1: the largest code the encoding holds.
      // (Parsed only: checking would size the tables at 2^30, the
      // documented 60·n trade-off, in either language.)
      const maxVar = (1 << 30) - 1;
      final steps = parseProof('$maxVar 0\n', maxVar);
      expect(steps[0].lits, equals([(maxVar - 1) << 1]));
      expect(litToDimacs(steps[0].lits[0]), equals(maxVar));
      expect(() => parseProof('$maxVar 0\n', maxVar - 1),
          throwsA(isA<ProofVarOverLimitError>()));
    });

    test('proof-only variables size the tables', () {
      // x3 never appears in the formula; the tables still cover it
      // (no range error) and the refutation goes through.
      final ok = checkDrat('p cnf 1 2\n1 0\n-1 0\n', '3 1 0\n-3 -1 0\n0\n');
      expect(ok.lemmas, equals(3));
      expect(ok.emptyClauseLine, equals(3));
    });

    test('same input, same work, every time', () {
      final proof = 'c proof\n1 0\nd 1 2 0\n0\n';
      final a = checkDrat(_xor, proof);
      final b = checkDrat(_xor, proof);
      expect(a, equals(b));
      // The check mirror pins work 16 for these same three steps; the
      // facade adds none of its own.
      expect(a.work, equals(16));
    });

    test('value semantics: every == and hashCode', () {
      // Limits.
      expect(const Limits(), equals(const Limits()));
      expect(const Limits(), isNot(equals(const Limits(maxWork: 1))));
      expect(const Limits().hashCode, equals(const Limits().hashCode));
      // Formula (parses twice to equal values).
      final f1 = parseFormula('p cnf 2 2\n1 0\n-2 0\n', 10);
      final f2 = parseFormula('p cnf 2 2\n1 0\n-2 0\n', 10);
      expect(f1, equals(f2));
      expect(f1.hashCode, equals(f2.hashCode));
      expect(f1, isNot(equals(parseFormula('p cnf 3 2\n1 0\n-2 0\n', 10))));
      expect(f1, isNot(equals(parseFormula('p cnf 2 2\n2 0\n-2 0\n', 10))));
      expect(f1, isNot(equals(parseFormula('p cnf 2 1\n1 0\n', 10))));
      expect(f1 == 'not a formula', isFalse);
      // Steps and their hash.
      final s = parseProof('d 1 -2 0\n', 5)[0];
      expect(s.hashCode, equals(s.hashCode));
      expect(s == 'not a step', isFalse);
      // Every error kind, equal and unequal.
      final errs = [
        const FormulaError(line: 1, message: 'm'),
        const BadProofTokenError(line: 1, token: 'd'),
        const TruncatedError(line: 2),
        const ProofVarOverLimitError(line: 3, literal: -9, limit: 5),
      ];
      for (final e in errs) {
        expect(e, equals(e));
        expect(e.hashCode, equals(e.hashCode));
      }
      expect(const BadProofTokenError(line: 1, token: 'd'),
          isNot(equals(const BadProofTokenError(line: 1, token: 'x'))));
      expect(const BadProofTokenError(line: 1, token: 'd'),
          isNot(equals(const BadProofTokenError(line: 2, token: 'd'))));
      expect(
          const ProofVarOverLimitError(line: 3, literal: -9, limit: 5),
          isNot(equals(
              const ProofVarOverLimitError(line: 3, literal: 9, limit: 5))));
      expect(const TruncatedError(line: 1),
          isNot(equals(const TruncatedError(line: 2))));
      // Every outcome and verdict kind.
      final outcomes = [
        const OutcomeRefuted(
            step: 0, lemmas: 1, ratLemmas: 0, deletions: 0, work: 3),
        const OutcomeResourceLimit(step: 1),
        const OutcomeNotImplied(step: 2),
        const OutcomeDeleteAbsent(step: 3),
        const OutcomeNoEmptyClause(),
      ];
      for (final o in outcomes) {
        expect(o, equals(o));
        expect(o.hashCode, equals(o.hashCode));
      }
      final verdicts = [
        const Accepted(
            lemmas: 2,
            ratLemmas: 0,
            deletions: 1,
            emptyClauseLine: 4,
            work: 16),
        const ParseRejection(TruncatedError(line: 2)),
        const NotImplied(step: 0, line: 1),
        const DeleteAbsent(step: 2, line: 3),
        const NoEmptyClause(),
        const ResourceLimit(step: 2, line: 4),
      ];
      for (final v in verdicts) {
        expect(v, equals(v));
        expect(v.hashCode, equals(v.hashCode));
      }
      // Hash-consistency: equal values deduplicate in a set.
      // (Built with adds: a literal with equal elements is a lint.)
      final dedup = <Object>{
        const Limits(),
        parseProof('0\n', 5)[0],
      };
      dedup.add(const Limits());
      dedup.add(parseProof('0\n', 5)[0]);
      expect(dedup.length, equals(2));
    });

    test('work saturates at int64 max like saturating_add', () {
      const max = 0x7FFFFFFFFFFFFFFF;
      final db = Database(1, max);
      db.work = max - 2;
      expect(db.spend(2), isTrue);
      expect(db.isExhausted, isFalse);
      expect(db.spend(1), isTrue); // pinned at max, still within budget
      expect(db.work, equals(max));
      expect(db.spend(max), isTrue); // huge charge, still pinned
      expect(db.work, equals(max));
      final tight = Database(1, 10);
      tight.work = max - 1;
      expect(tight.spend(5), isFalse); // saturates past the budget
      expect(tight.work, equals(max));
      expect(tight.isExhausted, isTrue);
    });

    test('watches move along long clauses', () {
      List<int> c(List<int> dimacs) => [
            for (final x in dimacs) ((x.abs() - 1) << 1) | (x < 0 ? 1 : 0),
          ];
      final db = Database(3, 0x7FFFFFFFFFFFFFFF);
      db.add(c([1, 2, 3]));
      // (x1) is not RUP, but checking it visits (x1 ∨ x2 ∨ x3)
      // with x1 false and moves the watch from x2 to x3.
      expect(db.isRup(c([1])), isFalse);
      expect(
          db.clauses[0],
          equals([
            c([2])[0],
            c([3])[0],
            c([1])[0]
          ]));
      // A longer clause can still conflict once pinned down.
      final db2 = Database(3, 0x7FFFFFFFFFFFFFFF);
      db2.add(c([1, 2, 3]));
      db2.add(c([-2]));
      db2.add(c([-3]));
      expect(db2.isRup(c([1])), isTrue);
    });

    test('budget monotonicity: room never turns accept into reject', () {
      const proof = '5 0\n1 0\n0\n';
      final full = checkDrat(_xor, proof);
      for (var w = 0; w <= full.work + 2; w++) {
        final tight = Limits(maxWork: w);
        if (w >= full.work) {
          expect(checkDratWithLimits(_xor, proof, tight), equals(full),
              reason: 'work $w');
        } else {
          expect(() => checkDratWithLimits(_xor, proof, tight),
              throwsA(isA<ResourceLimit>()),
              reason: 'work $w');
        }
      }
    });
  });
}
