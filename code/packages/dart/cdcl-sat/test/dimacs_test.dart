/// Port of the reference `cdcl-sat` DIMACS suite (10 tests).
library;

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';
import 'package:test/test.dart';

Lit lit(int d) => Lit.fromDimacs(d)!;

DimacsErrorKind kindOf(String text) {
  try {
    parseDimacs(text);
    fail('accepted $text');
  } on DimacsError catch (e) {
    return e.kind;
  }
}

void main() {
  test('reads the module example', () {
    const text = 'c comment\nc another\np cnf 3 2\n1 -3 0\n2 3 -1 0\n';
    final cnf = parseDimacs(text);
    expect(cnf.numVars, equals(3));
    expect(
        cnf.clauses,
        equals([
          [lit(1), lit(-3)],
          [lit(2), lit(3), lit(-1)]
        ]));
  });

  test('clauses may span and share lines', () {
    final cnf = parseDimacs('p cnf 3 3\n1 2\n -3 0 2 0\n\n  0\n');
    expect(
        cnf.clauses,
        equals([
          [lit(1), lit(2), lit(-3)],
          [lit(2)],
          <Lit>[]
        ]));
  });

  test('percent line ends input', () {
    final cnf = parseDimacs('p cnf 2 1\n1 2 0\n%\n0\ngarbage\n');
    expect(cnf.clauses.length, equals(1));
  });

  test('empty formula', () {
    final cnf = parseDimacs('p cnf 0 0\n');
    expect(cnf, equals(Cnf.empty(0)));
  });

  test('every error kind', () {
    expect(kindOf('1 2 0\n'), equals(const MissingHeader()));
    expect(kindOf(''), equals(const MissingHeader()));
    expect(kindOf('p cnf 1 0\np cnf 1 0\n'), equals(const DuplicateHeader()));
    expect(kindOf('p cnf 1\n'), isA<BadHeader>());
    expect(kindOf('p dnf 1 1\n'), isA<BadHeader>());
    expect(kindOf('p cnf x 1\n'), isA<BadHeader>());
    expect(kindOf('p cnf 1 -1\n'), isA<BadHeader>());
    expect(kindOf('p cnf 1 1\n1 x 0\n'), equals(const BadLiteral('x')));
    expect(kindOf('p cnf 2 1\n1 -3 0\n'),
        equals(const VarOutOfRange(literal: -3, numVars: 2)));
    expect(kindOf('p cnf 2 1\n-9223372036854775808 0\n'),
        equals(const VarOutOfRange(literal: -9223372036854775808, numVars: 2)));
    expect(kindOf('p cnf 2 1\n1 2\n'), equals(const UnterminatedClause()));
    expect(kindOf('p cnf 2 2\n1 2 0\n'),
        equals(ClauseCountMismatch(declared: BigInt.from(2), found: 1)));
  });

  test('variable limit guards allocation', () {
    DimacsError e;
    try {
      parseDimacsWithLimit('p cnf 11 0\n', 10);
      fail('accepted over-limit header');
    } on DimacsError catch (err) {
      e = err;
    }
    expect(e.kind, equals(TooManyVars(declared: BigInt.from(11), limit: 10)));
    expect(e.line, equals(1));
    expect(
        () => parseDimacs('p cnf 4000000000 0\n'), throwsA(isA<DimacsError>()));
    expect(() => parseDimacs('p cnf 1048577 0\n'), throwsA(isA<DimacsError>()));
    // A caller limit beyond the literal encoding is lowered, never
    // a panic.
    try {
      parseDimacsWithLimit(
          'p cnf 3000000000 1\n3000000000 0\n', 0x7FFFFFFFFFFFFFFF);
      fail('accepted over-ceiling header');
    } on DimacsError catch (err) {
      e = err;
    }
    expect(
        e.kind,
        isA<TooManyVars>()
            .having((k) => k.limit, 'limit', equals(maxVarsLimit)));
    final cnf = parseDimacsWithLimit(
        'p cnf 2147483648 1\n-2147483648 0\n', 0x7FFFFFFFFFFFFFFF);
    expect(cnf.clauses[0][0].toDimacs(), equals(-2147483648));
    expect(parseDimacsWithLimit('p cnf 10 0\n', 10).numVars, equals(10));
  });

  test('errors report their line', () {
    try {
      parseDimacs('c x\np cnf 2 1\n\n1 7 0\n');
      fail('accepted out-of-range literal');
    } on DimacsError catch (e) {
      expect(e.line, equals(4));
      final shown = '$e';
      expect(shown.startsWith('DIMACS line 4: '), isTrue, reason: shown);
    }
  });

  test('every error displays', () {
    const samples = [
      '1 0\n',
      'p cnf 1 0\np cnf 1 0\n',
      'p cnf\n',
      'p cnf 1 1\nq 0\n',
      'p cnf 1 1\n2 0\n',
      'p cnf 1 1\n1\n',
      'p cnf 1 2\n1 0\n',
    ];
    for (final s in samples) {
      try {
        parseDimacs(s);
        fail('accepted $s');
      } on DimacsError catch (e) {
        final msg = '$e';
        expect(msg.contains('DIMACS line'), isTrue, reason: msg);
      }
    }
    try {
      parseDimacsWithLimit('p cnf 5 0\n', 1);
      fail('accepted over-limit header');
    } on DimacsError catch (e) {
      expect('$e'.contains('limit is 1'), isTrue, reason: '$e');
    }
  });

  test('write then read round trips', () {
    final cnf = Cnf.empty(0);
    cnf.addClause([lit(1), lit(-4)]);
    cnf.addClause([]);
    cnf.addClause([lit(2)]);
    expect(cnf.numVars, equals(4));
    final text = writeDimacs(cnf);
    expect(text, equals('p cnf 4 3\n1 -4 0\n0\n2 0\n'));
    expect(parseDimacs(text), equals(cnf));
  });

  test('satisfaction check', () {
    final cnf = parseDimacs('p cnf 2 2\n1 2 0\n-1 0\n');
    expect(cnf.isSatisfiedBy([false, true]), isTrue);
    expect(cnf.isSatisfiedBy([true, true]), isFalse);
    expect(cnf.isSatisfiedBy([false]), isFalse,
        reason: 'missing variable counts as unsatisfied');
    final emptyClause = parseDimacs('p cnf 1 1\n0\n');
    expect(emptyClause.isSatisfiedBy([true]), isFalse);
  });
}
