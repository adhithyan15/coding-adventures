/// Mirrors of the reference `RefinedType` tests (5 tests).
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart';
import 'package:test/test.dart';

void main() {
  group('refined type', () {
    test('unrefined type has no predicate', () {
      final t = RefinedType.unrefined(const KindInt());
      expect(t.isUnrefined(), isTrue);
      expect(t.isRefined(), isFalse);
      expect(t.toString(), equals('i64'));
    });

    test('refined type has predicate', () {
      final p =
          Range(lo: BigInt.zero, hi: BigInt.from(128), inclusiveHi: false);
      final t = RefinedType.refined(const KindInt(), p);
      expect(t.isRefined(), isTrue);
      expect(t.isUnrefined(), isFalse);
      expect(t.toString(), contains('i64'));
      expect(t.toString(), contains('where'));
    });

    test('display unrefined int', () {
      final t = RefinedType.unrefined(const KindInt());
      expect('$t', equals('i64'));
    });

    test('display refined bool', () {
      final t = RefinedType.refined(
          const KindBool(), Range(lo: null, hi: null, inclusiveHi: true));
      expect(t.toString(), contains('bool'));
    });

    test('eq and hash', () {
      final t1 = RefinedType.unrefined(const KindInt());
      final t2 = RefinedType.unrefined(const KindInt());
      expect(t1, equals(t2));
      final map = <RefinedType, int>{};
      map[t1] = 1;
      expect(map[t2], equals(1));
    });
  });
}
