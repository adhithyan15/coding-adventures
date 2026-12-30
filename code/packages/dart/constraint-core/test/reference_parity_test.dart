/// Pins behaviors the port mirrors deliberately from the Rust reference,
/// so a future "hardening" cannot silently diverge from it.
///
/// Each case names the reference behavior it mirrors
/// (`code/packages/rust/constraint-core/src/lib.rs`):
/// arm-equality-only arithmetic sorts, `Select`/`Store` ignoring the
/// index/value sorts, the advisory-only depth bound, and the unguarded
/// `from_int` constructor. The port is byte-identical to the reference
/// on in-scope values by differential test; these pins keep the
/// out-of-scope edges identical too.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart';
import 'package:test/test.dart';

void main() {
  group('reference parity pins (mirror, do not "fix")', () {
    test('Add over Bool infers Bool (arm-equality only, like reference)', () {
      final add = PAdd([PBool(true), PBool(false)]);
      expect(inferSort(add, {}), equals(const SortBool()));
    });

    test('Sub over Bool infers Bool (arm-equality only, like reference)', () {
      final sub = PSub(PBool(true), PBool(false));
      expect(inferSort(sub, {}), equals(const SortBool()));
    });

    test('Add over mismatched arms still throws SortMismatch', () {
      final add = PAdd([PInt(BigInt.one), PBool(true)]);
      expect(() => inferSort(add, {}), throwsA(isA<SortMismatch>()));
    });

    test('Select ignores the index sort (like reference)', () {
      final arr = PVar('a');
      final env = <String, Sort>{
        'a': const SortArray(idx: SortInt(), val: SortInt()),
      };
      final sel = PSelect(arr: arr, idx: PBool(true));
      expect(inferSort(sel, env), equals(const SortInt()));
    });

    test('Store ignores index and value sorts (like reference)', () {
      final arr = PVar('a');
      final env = <String, Sort>{
        'a': const SortArray(idx: SortInt(), val: SortInt()),
      };
      final store = PStore(arr: arr, idx: PBool(true), val: PBool(false));
      expect(
        inferSort(store, env),
        equals(const SortArray(idx: SortInt(), val: SortInt())),
      );
    });

    test('Select over a non-array still throws SortMismatch', () {
      final sel = PSelect(arr: PInt(BigInt.one), idx: PInt(BigInt.one));
      expect(() => inferSort(sel, {}), throwsA(isA<SortMismatch>()));
    });

    test('fromInt(minI128) succeeds (mirrors unguarded from_int)', () {
      // den == 1 prints as the bare numerator.
      expect(Rational.fromInt(minI128).toString(), equals('$minI128'));
    });

    test('of(minI128, 1) throws (guarded constructor)', () {
      expect(
        () => Rational.of(minI128, BigInt.one),
        throwsA(isA<ArgumentError>()),
      );
    });

    test('depthOf saturates past the cap instead of hanging', () {
      Predicate deep = PBool(true);
      for (var i = 0; i < maxPredicateDepth + 10; i++) {
        deep = PNot(deep);
      }
      expect(depthOf(deep), greaterThan(maxPredicateDepth));
    });

    test('depthOf flags a very deep chain past the cap', () {
      Predicate deep = PBool(true);
      for (var i = 0; i < 100000; i++) {
        deep = PNot(deep);
      }
      // depthOf itself is capped and saturates instead of overflowing:
      // callers must reject depthOf(p) > maxPredicateDepth before
      // invoking the uncapped recursive passes.
      expect(depthOf(deep), greaterThan(maxPredicateDepth));
    });
  });
}
