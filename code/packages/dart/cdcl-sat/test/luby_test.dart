/// Port of the reference `cdcl-sat` Luby suite (2 tests).
library;

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';
import 'package:test/test.dart';

void main() {
  test('first terms match the published sequence', () {
    const expected = [1, 1, 2, 1, 1, 2, 4, 1, 1, 2, 1, 1, 2, 4, 8, 1, 1, 2];
    final got = [for (var i = 0; i < expected.length; i++) luby(i)];
    expect(got, equals(expected));
  });

  test('block ends are powers of two', () {
    // Position 2^k - 2 is the end of the block of length 2^k - 1.
    for (var k = 1; k < 20; k++) {
      expect(luby((1 << k) - 2), equals(1 << (k - 1)));
    }
  });
}
