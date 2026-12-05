/// Port of the reference `cdcl-sat` proof suite (1 test).
library;

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';
import 'package:test/test.dart';

Lit lit(int d) => Lit.fromDimacs(d)!;

void main() {
  test('text matches the module example', () {
    final p = DratProof(steps: [
      ProofAdd([lit(1)]),
      ProofDelete([lit(1), lit(2)]),
      ProofAdd([]),
    ]);
    expect(p.toDratText(), equals('1 0\nd 1 2 0\n0\n'));
    expect(p.derivesEmptyClause(), isTrue);
    expect(DratProof().derivesEmptyClause(), isFalse);
    expect(DratProof().toDratText(), equals(''));
  });
}
