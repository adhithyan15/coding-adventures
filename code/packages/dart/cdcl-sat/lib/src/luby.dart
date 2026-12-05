/// The Luby restart sequence: `1, 1, 2, 1, 1, 2, 4, …`.
/// The solver runs `100 · luby(i)` conflicts before restart `i`.
library;

/// Term [i] (0-based) of the Luby sequence.
///
/// Counts are 64-bit signed (the reference counts in `u64`); restart
/// indices never approach the ceiling.
int luby(int i) {
  // Find the smallest complete block (length 2^k - 1) that contains
  // position i, tracking k in `exponent`.
  var size = 1;
  var exponent = 0;
  while (size < i + 1) {
    exponent += 1;
    size = 2 * size + 1;
  }
  // Walk down: if i is not the block's final slot, it lies in one of
  // the two copies of the previous block, at position i mod (that
  // block's size).
  while (size - 1 != i) {
    size = (size - 1) >> 1;
    exponent -= 1;
    i %= size;
  }
  return 1 << exponent;
}
