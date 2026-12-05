/// Port of the reference `cdcl-sat` literal suite (5 tests).
library;

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';
import 'package:test/test.dart';

void main() {
  test('packing matches the table', () {
    final x0 = Var.fromIndex(0);
    final x2 = Var.fromIndex(2);
    expect(x0.positive().code(), equals(0));
    expect(x0.negative().code(), equals(1));
    expect(x2.positive().code(), equals(4));
    expect(x2.negative().code(), equals(5));
    expect(x2.lit(false), equals(x2.positive()));
    expect(x2.lit(true), equals(x2.negative()));
    expect(Lit.fromCode(5), equals(x2.negative()));
  });

  test('negation is an involution', () {
    final l = Var.fromIndex(7).positive();
    expect(l.negate(), equals(Var.fromIndex(7).negative()));
    expect(l.negate().negate(), equals(l));
    expect(!l.isNegated(), isTrue);
    expect(l.negate().isNegated(), isTrue);
    expect(l.negate().variable, equals(l.variable));
  });

  test('dimacs round trip', () {
    for (final d in [-5, -1, 1, 2, 17]) {
      final l = Lit.fromDimacs(d)!;
      expect(l.toDimacs(), equals(d));
      expect('$l', equals('$d'));
    }
    expect(Lit.fromDimacs(1), equals(Var.fromIndex(0).positive()));
    expect(Lit.fromDimacs(-1), equals(Var.fromIndex(0).negative()));
    expect(Lit.fromDimacs(0), isNull);
    expect(Lit.fromDimacs(-0x8000000000000000), isNull);
    expect(Lit.fromDimacs((1 << 31) + 1), isNull);
    expect(Lit.fromDimacs(1 << 31), isNotNull);
  });

  test('oversized variable panics', () {
    expect(
        () => Var.fromIndex(1 << 31),
        throwsA(isA<RangeError>()
            .having((e) => e.message, 'message', contains('exceeds 2^31'))));
  });

  test('lbool negation', () {
    expect(LBool.fromBool(true), equals(LBool.True));
    expect(LBool.fromBool(false), equals(LBool.False));
    expect(LBool.True.negateIf(true), equals(LBool.False));
    expect(LBool.False.negateIf(true), equals(LBool.True));
    expect(LBool.Undef.negateIf(true), equals(LBool.Undef));
    expect(LBool.True.negateIf(false), equals(LBool.True));
  });
}
