import 'dart:io';

import 'package:coding_adventures_hash_functions/coding_adventures_hash_functions.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart'
    hide fnv1a64;

const _mask32 = 0xffffffff;
final _mask64 = (BigInt.one << 64) - BigInt.one;

/// SplitMix64 uses only BigInt so the test seed and stream are identical on VM
/// and Node. This is deterministic generated testing, not coverage-guided fuzz.
class _SplitMix64 {
  _SplitMix64(BigInt seed) : _state = seed & _mask64;

  BigInt _state;

  BigInt next64() {
    _state = (_state + BigInt.parse('9e3779b97f4a7c15', radix: 16)) & _mask64;
    var value = _state;
    value = ((value ^ (value >> 30)) *
            BigInt.parse('bf58476d1ce4e5b9', radix: 16)) &
        _mask64;
    value = ((value ^ (value >> 27)) *
            BigInt.parse('94d049bb133111eb', radix: 16)) &
        _mask64;
    return value ^ (value >> 31);
  }

  int nextInt(int maxExclusive) =>
      (next64() % BigInt.from(maxExclusive)).toInt();
}

BigInt _referenceFnv64(List<int> data) {
  var value = BigInt.parse('cbf29ce484222325', radix: 16);
  final prime = BigInt.parse('100000001b3', radix: 16);
  for (final byte in data) {
    value = ((value ^ BigInt.from(byte)) * prime) & _mask64;
  }
  return value;
}

int _referenceFnv32(List<int> data) {
  var value = BigInt.parse('811c9dc5', radix: 16);
  final prime = BigInt.parse('1000193', radix: 16);
  final modulus = BigInt.one << 32;
  for (final byte in data) {
    value = ((value ^ BigInt.from(byte)) * prime) % modulus;
  }
  return value.toInt();
}

BigInt _referenceDjb2(List<int> data) {
  var value = BigInt.from(5381);
  for (final byte in data) {
    value = ((value * BigInt.from(33)) + BigInt.from(byte)) & _mask64;
  }
  return value;
}

BigInt _referencePolynomial(List<int> data, BigInt base, BigInt modulus) {
  var value = BigInt.zero;
  for (final byte in data) {
    value = (value * base + BigInt.from(byte)) % modulus;
  }
  return value;
}

void registerPropertyMutationTests(Suite suite) {
  suite
    ..add('property-mutation/seeded-long-input-and-one-bit-mutation', (ctx) {
      final random = _SplitMix64(BigInt.parse('445431375f70726f70', radix: 16));
      final defaultModulus = BigInt.parse('2305843009213693951');

      for (var caseIndex = 0; caseIndex < 192; caseIndex++) {
        final length = random.nextInt(513);
        final data = List<int>.generate(length, (_) => random.nextInt(256));
        final original = List<int>.of(data);
        final seed = random.nextInt(0x100000000);
        final key = List<int>.generate(16, (_) => random.nextInt(256));
        final keySnapshot = List<int>.of(key);
        final base = random.next64();
        final generatedModulus = random.next64();
        final modulus =
            generatedModulus == BigInt.zero ? BigInt.one : generatedModulus;

        final fnv32 = fnv1a32(data);
        final fnv64 = fnv1a64(data);
        final djb = djb2(data);
        final polyDefault = polynomialRolling(data);
        final polyCustom = polynomialRollingWithParams(
          data,
          base: base,
          modulus: modulus,
        );
        final murmur = murmur3_32(data, seed: seed);
        final sip = siphash2_4(data, key);

        expect(fnv32).toBe(_referenceFnv32(data));
        expect(fnv64).toBe(_referenceFnv64(data));
        expect(djb).toBe(_referenceDjb2(data));
        expect(polyDefault).toBe(
          _referencePolynomial(data, BigInt.from(31), defaultModulus),
        );
        expect(polyCustom).toBe(_referencePolynomial(data, base, modulus));
        expect(fnv32 >= 0 && fnv32 <= _mask32).toBeTruthy();
        expect(fnv64 >= BigInt.zero && fnv64 <= _mask64).toBeTruthy();
        expect(djb >= BigInt.zero && djb <= _mask64).toBeTruthy();
        expect(murmur >= 0 && murmur <= _mask32).toBeTruthy();
        expect(sip >= BigInt.zero && sip <= _mask64).toBeTruthy();

        // Interleave the same operations and wrappers to catch hidden state and
        // accidental mutation of caller-owned input/key lists.
        expect(fnv1a32(data)).toBe(fnv32);
        expect(Murmur3_32(seed: seed).hash(data)).toBe(murmur);
        expect(SipHash24(key).hash(data)).toBe(sip);
        expect(data).toEqual(original);
        expect(key).toEqual(keySnapshot);

        if (data.isNotEmpty) {
          final changed = List<int>.of(data);
          final byteIndex = random.nextInt(changed.length);
          changed[byteIndex] ^= 1 << random.nextInt(8);
          final changedBeforeCall = List<int>.of(changed);
          // A mutation may collide for some hash functions; the property here
          // is that each mutated input remains independently processable and
          // does not alter either the original or the supplied mutation.
          final changedHash = fnv1a64(changed);
          expect(changedHash).toBe(_referenceFnv64(changed));
          expect(changed).toEqual(changedBeforeCall);
          expect(data).toEqual(original);
        }
      }
      return const Pass();
    })
    ..add('property-mutation/strategy-wrappers-consistent', (ctx) {
      final random = _SplitMix64(BigInt.parse('445431375f77726170', radix: 16));
      final fnv32 = Fnv1a32();
      final fnv64 = Fnv1a64();
      final djb = Djb2();
      final polynomial = PolynomialRolling();
      final murmur = Murmur3_32(seed: 0x9747b28c);
      final key = List<int>.generate(16, (_) => random.nextInt(256));
      final sip = SipHash24(key);

      for (var callIndex = 0; callIndex < 96; callIndex++) {
        final data = List<int>.generate(
          random.nextInt(257),
          (_) => random.nextInt(256),
        );
        expect(fnv32.hash(data)).toBe(fnv1a32(data));
        expect(fnv64.hash(data)).toBe(fnv1a64(data));
        expect(djb.hash(data)).toBe(djb2(data));
        expect(polynomial.hash(data)).toBe(polynomialRolling(data));
        expect(murmur.hash(data)).toBe(murmur3_32(data, seed: 0x9747b28c));
        expect(sip.hash(data)).toBe(siphash2_4(data, key));
      }
      return const Pass();
    });
}

void main(List<String> args) {
  final suite = Suite();
  registerPropertyMutationTests(suite);
  if (identical(1, 1.0)) {
    final out = StringBuffer();
    final err = StringBuffer();
    final summary = suite.run(out: out, errOut: err);
    if (err.isNotEmpty) {
      print(err.toString());
    }
    print(out.toString());
    if (summary.exitCode != 0) {
      throw StateError('TAP suite failed');
    }
    return;
  }
  runMain(suite, args).then((code) => exitCode = code);
}
