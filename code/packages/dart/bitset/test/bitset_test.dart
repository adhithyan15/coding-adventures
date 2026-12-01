import 'dart:io';

import 'package:coding_adventures_bitset/coding_adventures_bitset.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

T _expectThrows<T extends Object>(void Function() fn) {
  try {
    fn();
  } on T catch (err) {
    return err;
  } catch (err) {
    throw BootstrapAssertionError('expected $T, got ${err.runtimeType}: $err');
  }
  throw BootstrapAssertionError('expected $T, but function returned normally');
}

Future<void> main(List<String> args) async {
  final a = Bitset.fromInteger(0x0c);
  final b = Bitset.fromInteger(0x0a);

  final suite = Suite()
    ..add('construction/empty-and-sized-bitsets-have-rounded-capacity', (_) {
      expect(Bitset().length).toBe(0);
      expect(Bitset().capacity).toBe(0);
      expect(Bitset().all).toBeTruthy();
      expect(Bitset(1).capacity).toBe(64);
      expect(Bitset(64).capacity).toBe(64);
      expect(Bitset(65).capacity).toBe(128);
      expect(Bitset(200).capacity).toBe(256);
      return const Pass();
    })
    ..add('construction/negative-size-is-rejected', (_) {
      expect(() => Bitset(-1)).toThrow(RangeError);
      return const Pass();
    })
    ..add('construction/from-integer-accepts-int-and-bigint', (_) {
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
    ..add('construction/from-integer-rejects-negative-and-unsupported', (_) {
      _expectThrows<BitsetError>(() => Bitset.fromInteger(-1));
      _expectThrows<BitsetError>(() => Bitset.fromInteger('1'));
      return const Pass();
    })
    ..add('construction/from-binary-string-preserves-leading-zeros', (_) {
      final bits = Bitset.fromBinaryString('0001');
      expect(bits.length).toBe(4);
      expect(bits.toInteger()).toBe(BigInt.one);
      expect(bits.toBinaryString()).toBe('0001');
      return const Pass();
    })
    ..add('construction/from-binary-string-validates-input', (_) {
      expect(Bitset.fromBinaryString('').length).toBe(0);
      for (final invalid in ['102', 'abc', '10 01', '1.0']) {
        _expectThrows<BitsetError>(() => Bitset.fromBinaryString(invalid));
      }
      return const Pass();
    })
    ..add('single-bit/set-test-clear-and-toggle', (_) {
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
    ..add('single-bit/set-and-toggle-auto-grow-doubling-capacity', (_) {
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
    ..add('single-bit/clear-and-test-beyond-length-do-not-grow', (_) {
      final bits = Bitset(10);
      bits.clear(999);
      expect(bits.test(999)).toBeFalsy();
      expect(bits.length).toBe(10);
      return const Pass();
    })
    ..add('single-bit/negative-indices-rejected-consistently', (_) {
      final bits = Bitset();
      expect(() => bits.set(-1)).toThrow(RangeError);
      expect(() => bits.clear(-1)).toThrow(RangeError);
      expect(() => bits.test(-1)).toThrow(RangeError);
      expect(() => bits.toggle(-1)).toThrow(RangeError);
      return const Pass();
    })
    ..add('single-bit/word-boundaries-remain-independent', (_) {
      final bits = Bitset(200);
      for (final index in [0, 63, 64, 127, 128, 199]) {
        bits.set(index);
      }
      expect(bits.setBits.toList()).toEqual([0, 63, 64, 127, 128, 199]);
      return const Pass();
    })
    ..add('bulk/and-or-xor-not-and-not-truth-tables', (_) {
      expect(a.bitwiseAnd(b).toInteger()).toBe(BigInt.from(0x08));
      expect(a.bitwiseOr(b).toInteger()).toBe(BigInt.from(0x0e));
      expect(a.bitwiseXor(b).toInteger()).toBe(BigInt.from(0x06));
      expect(b.bitwiseNot().toInteger()).toBe(BigInt.from(0x05));
      expect(a.andNot(b).toInteger()).toBe(BigInt.from(0x04));
      return const Pass();
    })
    ..add('bulk/operators-delegate-to-bulk-methods', (_) {
      expect((a & b).toInteger()).toBe(BigInt.from(0x08));
      expect((a | b).toInteger()).toBe(BigInt.from(0x0e));
      expect((a ^ b).toInteger()).toBe(BigInt.from(0x06));
      expect((~b).toInteger()).toBe(BigInt.from(0x05));
      return const Pass();
    })
    ..add('bulk/different-lengths-zero-extended-to-max-length', (_) {
      final short = Bitset.fromInteger(0x0a);
      final long = Bitset.fromInteger(0xcc);
      final union = short | long;
      expect(union.length).toBe(8);
      expect(union.toInteger()).toBe(BigInt.from(0xce));
      expect((short & Bitset()).length).toBe(short.length);
      expect((short & Bitset()).none).toBeTruthy();
      return const Pass();
    })
    ..add('bulk/bulk-operations-do-not-mutate-operands', (_) {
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
    ..add('bulk/not-cleans-trailing-capacity-bits', (_) {
      final result = ~Bitset.fromBinaryString('10101');
      expect(result.toBinaryString()).toBe('01010');
      expect(result.popcount).toBe(2);
      return const Pass();
    })
    ..add('bulk/not-clears-whole-spare-words', (_) {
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
    ..add('queries/popcount-any-none-and-all', (_) {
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
    ..add('queries/iteration-yields-ascending-set-bit-indices', (_) {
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
    ..add('queries/large-sparse-iteration-matches-membership', (_) {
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
    ..add('identity-algebra/length-participates-in-equality-and-hash', (_) {
      final first = Bitset.fromBinaryString('101');
      final second = Bitset.fromInteger(5);
      final leadingZero = Bitset.fromBinaryString('0101');
      expect(first == second).toBeTruthy();
      expect(first.hashCode).toBe(second.hashCode);
      expect(first == leadingZero).toBeFalsy();
      expect(first == (5 as Object)).toBeFalsy();
      return const Pass();
    })
    ..add('identity-algebra/boolean-algebra-laws-hold-across-words', (_) {
      final left = Bitset(200);
      final right = Bitset(200);
      for (var index = 0; index < 200; index += 3) {
        left.set(index);
      }
      for (var index = 0; index < 200; index += 5) {
        right.set(index);
      }
      expect((~(left & right)) == ((~left) | (~right))).toBeTruthy();
      expect((~(left | right)) == ((~left) & (~right))).toBeTruthy();
      expect(((left ^ right) ^ right) == left).toBeTruthy();
      expect((left & left) == left).toBeTruthy();
      expect((left | left) == left).toBeTruthy();
      expect((left ^ left).none).toBeTruthy();
      expect(left.andNot(right) == (left & (~right))).toBeTruthy();
      return const Pass();
    })
    ..add('identity-algebra/word-operations-match-bigint', (_) {
      for (final width in [0, 1, 5, 63, 64, 65, 127, 128, 129, 200]) {
        final left = Bitset(width);
        final right = Bitset(width);
        for (var index = 0; index < width; index++) {
          if (index % 3 == 0) left.set(index);
          if (index % 5 == 0) right.set(index);
        }
        final av = left.toInteger();
        final bv = right.toInteger();
        final mask =
            width == 0 ? BigInt.zero : (BigInt.one << width) - BigInt.one;
        expect((left & right).toInteger()).toBe(av & bv);
        expect((left | right).toInteger()).toBe(av | bv);
        expect((left ^ right).toInteger()).toBe(av ^ bv);
        expect((~left).toInteger()).toBe(mask ^ av);
        expect(left.andNot(right).toInteger()).toBe(av & (mask ^ bv));
      }
      return const Pass();
    })
    ..add('identity-algebra/string-and-integer-conversions-round-trip', (_) {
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
    ..add('identity-algebra/copy-is-independent', (_) {
      final original = Bitset.fromInteger(42);
      final copied = original.copy();
      original.set(100);
      expect(copied.toInteger()).toBe(BigInt.from(42));
      expect(copied == original).toBeFalsy();
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
