/// Port of the reference `drat-check` facade suite (4 tests).
library;

import 'package:coding_adventures_drat_check/drat_check.dart';
import 'package:test/test.dart';

const _xorUnsat = 'p cnf 2 4\n1 2 0\n1 -2 0\n-1 2 0\n-1 -2 0\n';

void main() {
  test('accepts and reports', () {
    final ok = checkDrat(_xorUnsat, 'c proof\n1 0\nd 1 2 0\n0\n');
    expect(
        ok,
        equals(Accepted(
            lemmas: 2,
            ratLemmas: 0,
            deletions: 1,
            emptyClauseLine: 4,
            work: ok.work)));
    expect(ok.work > 0, isTrue);
    final tight = Limits(maxVars: defaultMaxVars, maxWork: ok.work - 1);
    expect(
        () =>
            checkDratWithLimits(_xorUnsat, 'c proof\n1 0\nd 1 2 0\n0\n', tight),
        throwsA(equals(const ResourceLimit(step: 2, line: 4))));
  });

  test('every rejection kind', () {
    expect(
        () => checkDrat('p cnf 1 1\n', '0\n'), throwsA(isA<ParseRejection>()));
    expect(checkDrat(_xorUnsat, '1 0\n0'), isA<Accepted>());
    expect(() => checkDrat(_xorUnsat, '1 0\n1'),
        throwsA(equals(const ParseRejection(TruncatedError(line: 2)))));
    expect(() => checkDrat(_xorUnsat, '0\n'),
        throwsA(equals(const NotImplied(step: 0, line: 1))));
    expect(() => checkDrat(_xorUnsat, '1 0\nd 1 0\nd 1 0\n'),
        throwsA(equals(const DeleteAbsent(step: 2, line: 3))));
    expect(() => checkDrat(_xorUnsat, '1 0\n'),
        throwsA(equals(const NoEmptyClause())));
    expect(
        () => checkDrat(_xorUnsat, ''), throwsA(equals(const NoEmptyClause())));
  });

  test('proof variables beyond the formula and the limit', () {
    // x5 does not occur in the formula; a RAT lemma may introduce it.
    final ok = checkDrat(_xorUnsat, '5 0\n1 0\n0\n');
    expect(ok.ratLemmas, equals(1));
    expect(() => checkDratWithLimit(_xorUnsat, '5 0\n', 4),
        throwsA(isA<ParseRejection>()));
    // The limit itself is capped so codes fit in u32.
    expect(checkDratWithLimit(_xorUnsat, '1 0\n0\n', 0x7FFFFFFFFFFFFFFF),
        isA<Accepted>());
  });

  test('rejections display', () {
    final msgs = [
      const NotImplied(step: 3, line: 7).toString(),
      const DeleteAbsent(step: 1, line: 2).toString(),
      const NoEmptyClause().toString(),
      const ParseRejection(TruncatedError(line: 9)).toString(),
      const ResourceLimit(step: 4, line: 5).toString(),
    ];
    expect(msgs[4], contains('budget'));
    expect(msgs[0], contains('line 7'));
    expect(msgs[0], contains('step 3'));
    expect(msgs[1], contains('not present'));
    expect(msgs[2], contains('empty clause'));
    expect(msgs[3], contains('truncated'));
  });
}
