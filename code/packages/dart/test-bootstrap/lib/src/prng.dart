/// Deterministic PRNG, FNV-1a hashing, sub-seed derivation, and Fisher-Yates
/// test ordering (TF01 §5.1, §5.2).
///
/// Rather than duplicating SplitMix64 and FNV-1a 64, this module imports
/// [SplitMix64] and [fnv1a64] directly from `coding_adventures_pbt` (`../pbt`)
/// and implements TF01's strict bounded sampler, TF01 sub-seed derivation,
/// and UTF-8 byte-ordered Fisher-Yates shuffle on top.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    show SplitMix64, fnv1a64;

export 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    show SplitMix64, fnv1a64;

final BigInt _mask64 = (BigInt.one << 64) - BigInt.one;
const int _maxBoundedN = 0x100000000;

/// Draws an unbiased integer in `[0, n)` for `1 <= n <= 2^32` (TF01 §5.1, §8.5).
///
/// Unlike `coding_adventures_pbt`'s permissive `bounded(0) == 0`, TF01 §8.5
/// requires `n = 0` and `n > 2^32` to throw, so this wrapper checks the bounds
/// before delegating to [SplitMix64.bounded].
int boundedStrict(SplitMix64 rng, int n) {
  if (n < 1 || n > _maxBoundedN) {
    throw ArgumentError.value(n, 'n', 'bounded(n) needs 1 <= n <= 2^32');
  }
  return rng.bounded(n);
}

/// Derives an isolated per-test sub-seed from [runSeed] and [testId] (TF01 §5.2 rule 4).
///
/// Computed as the first output of `SplitMix64((runSeed & mask64) XOR fnv1a64(utf8(testId)))`.
/// Note: `coding_adventures_pbt`'s own `subSeed` returns only the XORed seed for
/// VER05 streams; TF01 L0 advances SplitMix64 one step so test streams stay
/// decorrelated across neighboring seeds.
BigInt subSeed(BigInt runSeed, String testId) {
  final idHash = fnv1a64(Uint8List.fromList(utf8.encode(testId)));
  final combined = (runSeed & _mask64) ^ idHash;
  return SplitMix64(combined).nextU64();
}

int _compareUtf8Bytes(String a, String b) {
  final bytesA = utf8.encode(a);
  final bytesB = utf8.encode(b);
  final minLen = bytesA.length < bytesB.length ? bytesA.length : bytesB.length;
  for (var i = 0; i < minLen; i++) {
    if (bytesA[i] != bytesB[i]) {
      return bytesA[i] - bytesB[i];
    }
  }
  return bytesA.length - bytesB.length;
}

/// Computes the deterministic test execution order (TF01 §5.2 rules 2–3).
///
/// 1. Sorts a copy of [ids] by exact UTF-8 byte order (never registration order).
/// 2. Shuffles the sorted list with Fisher-Yates driven by `SplitMix64(seed)`
///    from `i = len - 1` down to `1`, swapping `i` with `boundedStrict(rng, i + 1)`.
List<String> shuffleOrder(BigInt seed, List<String> ids) {
  final order = List<String>.of(ids)..sort(_compareUtf8Bytes);
  if (order.length > 1) {
    final rng = SplitMix64(seed);
    for (var i = order.length - 1; i >= 1; i--) {
      final j = boundedStrict(rng, i + 1);
      final tmp = order[i];
      order[i] = order[j];
      order[j] = tmp;
    }
  }
  return order;
}
