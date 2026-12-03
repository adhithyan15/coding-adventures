import 'dart:io';

import 'package:coding_adventures_bitset/coding_adventures_bitset.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('construction/empty_and_sized_bitsets_have_rounded_capacity', (_) {
      expect(Bitset().length).toBe(0);
      expect(Bitset().capacity).toBe(0);
      expect(Bitset().all).toBeTruthy();
      expect(Bitset(1).capacity).toBe(64);
      expect(Bitset(64).capacity).toBe(64);
      expect(Bitset(65).capacity).toBe(128);
      expect(Bitset(200).capacity).toBe(256);
      return const Pass();
    })
    ..add('construction/negative_size_is_rejected', (_) {
      expect(() => Bitset(-1)).toThrow(RangeError);
      return const Pass();
    })
    ..add('construction/from_integer_accepts_int_and_arbitrarily_large_bigint',
        (_) {
      final small = Bitset.fromInteger(42);
      expect(small.length).toBe(6);
      expect(small.toInteger()).toBe(BigInt.from(42));
      final value = (BigInt.one << 200) | (BigInt.one << 100) | BigInt.one;
      final large = Bitset.fromInteger(value);
      expect(large.length).toBe(201);
      expect(large.setBits.toList()).toEqual([0, 100, 200]);
      expect(large.toInteger()).toBe(value);
      return const Pass();
    })
    ..add('construction/from_integer_rejects_negative_and_unsupported_values',
        (_) {
      expect(() => Bitset.fromInteger(-1)).toThrow(BitsetError);
      expect(() => Bitset.fromInteger('1')).toThrow(BitsetError);
      return const Pass();
    })
    ..add('construction/from_binary_string_preserves_leading_zeros', (_) {
      final bits = Bitset.fromBinaryString('0001');
      expect(bits.length).toBe(4);
      expect(bits.toInteger()).toBe(BigInt.one);
      expect(bits.toBinaryString()).toBe('0001');
      return const Pass();
    })
    ..add('construction/from_binary_string_validates_input', (_) {
      expect(Bitset.fromBinaryString('').length).toBe(0);
      for (final invalid in ['102', 'abc', '10 01', '1.0']) {
        expect(() => Bitset.fromBinaryString(invalid)).toThrow(BitsetError);
      }
      return const Pass();
    })
    ..add('single_bit/set_test_clear_and_toggle', (_) {
      final bits = Bitset(100);
      bits.set(50);
      expect(bits.test(50)).toBeTruthy();
      expect(bits.popcount).toBe(1);
      bits.set(50);
      expect(bits.popcount).toBe(1);
      bits.clear(50);
      expect(bits.test(50)).toBeFalsy();
      bits.toggle(5);
      expect(bits.test(5)).toBeTruthy();
      bits.toggle(5);
      expect(bits.test(5)).toBeFalsy();
      return const Pass();
    })
    ..add('single_bit/set_and_toggle_auto_grow_with_doubling_capacity', (_) {
      final bits = Bitset();
      bits.set(0);
      expect(bits.capacity).toBe(64);
      bits.set(64);
      expect(bits.capacity).toBe(128);
      bits.toggle(200);
      expect(bits.length).toBe(201);
      expect(bits.capacity).toBe(256);
      expect(bits.test(200)).toBeTruthy();
      return const Pass();
    })
    ..add('single_bit/clear_and_test_beyond_length_do_not_grow', (_) {
      final bits = Bitset(10);
      bits.clear(999);
      expect(bits.test(999)).toBeFalsy();
      expect(bits.length).toBe(10);
      return const Pass();
    })
    ..add('single_bit/negative_indices_are_rejected_consistently', (_) {
      final bits = Bitset();
      expect(() => bits.set(-1)).toThrow(RangeError);
      expect(() => bits.clear(-1)).toThrow(RangeError);
      expect(() => bits.test(-1)).toThrow(RangeError);
      expect(() => bits.toggle(-1)).toThrow(RangeError);
      return const Pass();
    })
    ..add('single_bit/word_boundaries_remain_independent', (_) {
      final bits = Bitset(200);
      for (final index in [0, 63, 64, 127, 128, 199]) {
        bits.set(index);
      }
      expect(bits.setBits.toList()).toEqual([0, 63, 64, 127, 128, 199]);
      return const Pass();
    })
    ..add('bulk/and_or_xor_not_and_and_not_truth_tables', (_) {
      final a = Bitset.fromInteger(0x0c);
      final b = Bitset.fromInteger(0x0a);
      expect(a.bitwiseAnd(b).toInteger()).toBe(BigInt.from(0x08));
      expect(a.bitwiseOr(b).toInteger()).toBe(BigInt.from(0x0e));
      expect(a.bitwiseXor(b).toInteger()).toBe(BigInt.from(0x06));
      expect(b.bitwiseNot().toInteger()).toBe(BigInt.from(0x05));
      expect(a.andNot(b).toInteger()).toBe(BigInt.from(0x04));
      return const Pass();
    })
    ..add('bulk/operators_delegate_to_bulk_methods', (_) {
      final a = Bitset.fromInteger(0x0c);
      final b = Bitset.fromInteger(0x0a);
      expect((a & b).toInteger()).toBe(BigInt.from(0x08));
      expect((a | b).toInteger()).toBe(BigInt.from(0x0e));
      expect((a ^ b).toInteger()).toBe(BigInt.from(0x06));
      expect((~b).toInteger()).toBe(BigInt.from(0x05));
      return const Pass();
    })
    ..add('bulk/different_lengths_are_zero_extended_to_the_maximum_length',
        (_) {
      final short = Bitset.fromInteger(0x0a);
      final long = Bitset.fromInteger(0xcc);
      final union = short | long;
      expect(union.length).toBe(8);
      expect(union.toInteger()).toBe(BigInt.from(0xce));
      expect((short & Bitset()).length).toBe(short.length);
      expect((short & Bitset()).none).toBeTruthy();
      return const Pass();
    })
    ..add('bulk/bulk_operations_do_not_mutate_operands', (_) {
      final a = Bitset.fromInteger(0x0c);
      final b = Bitset.fromInteger(0x0a);
      final left = a.toInteger();
      final right = b.toInteger();
      a & b;
      a | b;
      a ^ b;
      ~a;
      a.andNot(b);
      expect(a.toInteger()).toBe(left);
      expect(b.toInteger()).toBe(right);
      return const Pass();
    })
    ..add('bulk/not_cleans_trailing_capacity_bits', (_) {
      final result = ~Bitset.fromBinaryString('10101');
      expect(result.toBinaryString()).toBe('01010');
      expect(result.popcount).toBe(2);
      return const Pass();
    })
    ..add('bulk/not_clears_whole_spare_words_left_by_capacity_doubling', (_) {
      final bits = Bitset()..set(128);
      expect(bits.length).toBe(129);
      expect(bits.capacity).toBe(256);
      final result = ~bits;
      expect(result.length).toBe(129);
      expect(result.capacity).toBe(256);
      expect(result.popcount).toBe(128);
      expect(result.toInteger().bitLength).toBeLessThanOrEqual(129);
      expect(result.setBits.last).toBe(127);
      return const Pass();
    })
    ..add('queries/popcount_any_none_and_all', (_) {
      final bits = Bitset(70);
      expect(bits.popcount).toBe(0);
      expect(bits.hasAny).toBeFalsy();
      expect(bits.none).toBeTruthy();
      expect(bits.all).toBeFalsy();
      for (var index = 0; index < bits.length; index++) {
        bits.set(index);
      }
      expect(bits.popcount).toBe(70);
      expect(bits.all).toBeTruthy();
      bits.clear(69);
      expect(bits.all).toBeFalsy();
      return const Pass();
    })
    ..add('queries/iteration_yields_ascending_set_bit_indices', (_) {
      final bits = Bitset.fromInteger(0xa5);
      expect(bits.setBits.toList()).toEqual([0, 2, 5, 7]);
      expect(bits.iterSetBits().toList()).toEqual([0, 2, 5, 7]);
      expect(bits.toList()).toEqual([0, 2, 5, 7]);
      final collected = <int>[];
      for (final index in bits) {
        collected.add(index);
      }
      expect(collected).toEqual([0, 2, 5, 7]);
      expect(bits.contains(5)).toBeTruthy();
      expect(bits.contains(6)).toBeFalsy();
      expect(bits.contains('5')).toBeFalsy();
      return const Pass();
    })
    ..add('queries/large_sparse_iteration_matches_membership', (_) {
      final bits = Bitset(10000);
      for (var index = 0; index < bits.length; index += 3) {
        bits.set(index);
      }
      expect(bits.popcount).toBe((10000 + 2) ~/ 3);
      expect(bits.setBits.toList()).toEqual([
        for (var index = 0; index < 10000; index += 3) index,
      ]);
      return const Pass();
    })
    ..add('identity/length_participates_in_equality_and_hash_code', (_) {
      final a = Bitset.fromBinaryString('101');
      final b = Bitset.fromInteger(5);
      final leadingZero = Bitset.fromBinaryString('0101');
      expect(a == b).toBeTruthy();
      expect(a.hashCode).toBe(b.hashCode);
      expect(a == leadingZero).toBeFalsy();
      expect(a == (5 as Object)).toBeFalsy();
      return const Pass();
    })
    ..add('identity/boolean_algebra_laws_hold_across_multiple_words', (_) {
      final a = Bitset(200);
      final b = Bitset(200);
      for (var index = 0; index < 200; index += 3) {
        a.set(index);
      }
      for (var index = 0; index < 200; index += 5) {
        b.set(index);
      }
      expect(~(a & b) == ((~a) | (~b))).toBeTruthy();
      expect(~(a | b) == ((~a) & (~b))).toBeTruthy();
      expect(((a ^ b) ^ b) == a).toBeTruthy();
      expect((a & a) == a).toBeTruthy();
      expect((a | a) == a).toBeTruthy();
      expect((a ^ a).none).toBeTruthy();
      expect(a.andNot(b) == (a & (~b))).toBeTruthy();
      return const Pass();
    })
    ..add('identity/word_operations_match_bigint_at_boundary_heavy_widths',
        (_) {
      for (final width in [0, 1, 5, 63, 64, 65, 127, 128, 129, 200]) {
        final a = Bitset(width);
        final b = Bitset(width);
        for (var index = 0; index < width; index++) {
          if (index % 3 == 0) a.set(index);
          if (index % 5 == 0) b.set(index);
        }
        final av = a.toInteger();
        final bv = b.toInteger();
        final mask =
            width == 0 ? BigInt.zero : (BigInt.one << width) - BigInt.one;
        expect((a & b).toInteger()).toBe(av & bv);
        expect((a | b).toInteger()).toBe(av | bv);
        expect((a ^ b).toInteger()).toBe(av ^ bv);
        expect((~a).toInteger()).toBe(mask ^ av);
        expect(a.andNot(b).toInteger()).toBe(av & (mask ^ bv));
      }
      return const Pass();
    })
    ..add('identity/string_and_integer_conversions_round_trip', (_) {
      for (final value in [0, 1, 5, 42, 255, 65535]) {
        final first = Bitset.fromInteger(value);
        final second = Bitset.fromBinaryString(first.toBinaryString());
        expect(second == first).toBeTruthy();
        expect(second.toInteger()).toBe(BigInt.from(value));
      }
      expect(Bitset.fromInteger(5).toString()).toBe("Bitset('101')");
      expect(Bitset().toString()).toBe("Bitset('')");
      expect(Bitset.fromBinaryStr('101').toBinaryStr()).toBe('101');
      return const Pass();
    })
    ..add('identity/copy_is_independent', (_) {
      final original = Bitset.fromInteger(42);
      final copied = original.copy();
      original.set(100);
      expect(copied.toInteger()).toBe(BigInt.from(42));
      expect(copied == original).toBeFalsy();
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
