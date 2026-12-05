/// Shared oracles for the integration tests: BigInt reference
/// semantics (the reference's `u128`/`i128` do not exist in Dart)
/// and the deterministic xorshift generator.
library;

/// Remainder of the `u64` bit pattern [state] modulo [n].
int u64mod(int state, int n) {
  if (state >= 0) {
    return state % n;
  }
  final p32 = (1 << 32) % n;
  final p = (p32 * p32) % n;
  return (p + state) % n;
}

/// xorshift64 with the reference's exact bit stream.
class Rng {
  Rng(this.state);

  int state;

  int next() {
    state ^= state << 13;
    state ^= state >>> 7;
    state ^= state << 17;
    return state;
  }

  int below(int n) => u64mod(next(), n);

  /// The state read as unsigned, for masking into operand values.
  BigInt nextU128() => BigInt.from(next()).toUnsigned(64);
}

/// `w` one-bits.
BigInt mask(int w) => (BigInt.one << w) - BigInt.one;

/// Two's-complement reading of a `w`-bit value.
BigInt signed(BigInt x, int w) {
  if (((x >> (w - 1)) & BigInt.one) == BigInt.one) {
    return x - (BigInt.one << w);
  }
  return x;
}

/// A signed value read back as `w` bits.
BigInt fromSigned(BigInt x, int w) => x & mask(w);
