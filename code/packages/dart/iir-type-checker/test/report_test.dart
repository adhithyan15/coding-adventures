/// Mirrors of the reference `report` tests.
///
/// The reference builds reports through the crate-private
/// `TypeCheckReport::new`; the mirrors construct the identical state
/// through the public constructor (the struct literal it ports).
library;

import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
import 'package:test/test.dart';

TypeCheckReport _fresh(double fraction) => TypeCheckReport(
      tier: TypingTier.fromFraction(fraction),
      typedFraction: fraction,
      errors: [],
      warnings: [],
      inferredTypes: {},
    );

void main() {
  group('report', () {
    test('new empty report', () {
      final r = _fresh(0.0);
      expect(r.ok(), isTrue);
      expect(r.tier, equals(const Untyped()));
      expect(r.errors, isEmpty);
      expect(r.warnings, isEmpty);
      expect(r.inferredTypes, isEmpty);
    });

    test('ok is false when errors present', () {
      final r = _fresh(1.0);
      r.errors.add(
        TypeCheckError(
          fnName: 'f',
          instrIdx: 0,
          kind: ErrorKind.InvalidType,
          message: 'bad',
        ),
      );
      expect(r.ok(), isFalse);
    });

    test('summary contains key fields', () {
      final r = _fresh(0.5);
      final s = r.summary();
      expect(s, contains('Partial'));
      expect(s, contains('errors=0'));
      expect(s, contains('warnings=0'));
    });
  });
}
