library;

// SPDX-License-Identifier: Apache-2.0
//
// The fixture of the VOS-028b capacity probe.
//
// A set of thread ids `0..N` is one machine word with bit `i`
// set when `i` is ready. `insert8` and `pick8` work on a `u8`
// (N = 8); `insert10` works on a `u16` of which only the low
// ten bits mean anything (N = 10).
//
// Fidelity notes: inputs validate their reference widths
// ([ArgumentError] outside) — the bare-integer returns carry
// no out-of-range channel, so unrepresentable inputs fail
// closed instead of silently no-opping. Within range every
// function is total: an id past `N` changes nothing, and
// `insert10` never sets a bit above nine (caller-provided high
// bits pass through untouched, exactly as `mask | (1 << t)`
// does). `pick8` answers 255 for the empty set.

void _checkU8(int value, String name) {
  if (value < 0 || value > 255) {
    throw ArgumentError.value(value, name, 'must be a u8 (0..255)');
  }
}

void _checkU16(int value, String name) {
  if (value < 0 || value > 0xffff) {
    throw ArgumentError.value(value, name, 'must be a u16 (0..65535)');
  }
}

/// Insert thread `t` into an eight-thread ready set; ids `>= 8`
/// change nothing.
int insert8(int mask, int t) {
  _checkU8(mask, 'mask');
  _checkU8(t, 't');
  if (t >= 8) {
    return mask;
  } else {
    return mask | (1 << t);
  }
}

/// Insert thread `t` into a ten-thread ready set; ids `>= 10`
/// change nothing.
int insert10(int mask, int t) {
  _checkU16(mask, 'mask');
  _checkU8(t, 't');
  if (t >= 10) {
    return mask;
  } else {
    return mask | (1 << t);
  }
}

/// The highest ready thread of an eight-thread set, or 255 for
/// the empty set.
///
/// `7 - leading_zeros` is `bitLength - 1` on a nonzero byte.
int pick8(int mask) {
  _checkU8(mask, 'mask');
  if (mask == 0) {
    return 255;
  } else {
    return mask.bitLength - 1;
  }
}
