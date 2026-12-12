/// Pure verdict core, bit-exact IEEE-754 float64 comparison, and TFV value
/// encoding (TF01 §3).
///
/// Nothing in this module throws on valid inputs, prints to stdout, or reads
/// configuration. Every comparison is deterministic across Dart VM and JS.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'types.dart';

// ─── IEEE-754 Float64 Bit Helpers ────────────────────────────────────────────
//
// In JavaScript-compiled Dart, `int` is limited to 53-bit integer precision.
// Splitting 64-bit IEEE-754 patterns into two unsigned 32-bit `ByteData` reads
// and combining them into a `BigInt` avoids any sign-extension or 53-bit
// rounding hazard on every platform.

final BigInt _mask64 = (BigInt.one << 64) - BigInt.one;
final BigInt _mask52 = (BigInt.one << 52) - BigInt.one;
final BigInt _mask32 = (BigInt.one << 32) - BigInt.one;
final BigInt _exponentMask11 = BigInt.from(0x7ff);

/// Canonical quiet NaN bit pattern (`0x7ff8000000000000`).
final BigInt canonicalNanBits = BigInt.parse('7ff8000000000000', radix: 16);

/// Extracts the raw unsigned 64-bit IEEE-754 bit pattern of [value].
BigInt doubleToF64Bits(double value) {
  final bd = ByteData(8);
  bd.setFloat64(0, value, Endian.big);
  final hi = BigInt.from(bd.getUint32(0, Endian.big));
  final lo = BigInt.from(bd.getUint32(4, Endian.big));
  return (hi << 32) | lo;
}

/// Reconstructs a `double` from its raw 64-bit IEEE-754 bit pattern [bits].
double f64BitsToDouble(BigInt bits) {
  final masked = bits & _mask64;
  final bd = ByteData(8);
  bd.setUint32(0, ((masked >> 32) & _mask32).toInt(), Endian.big);
  bd.setUint32(4, (masked & _mask32).toInt(), Endian.big);
  return bd.getFloat64(0, Endian.big);
}

/// Canonicalizes NaN bit patterns to [canonicalNanBits] (TF01 §3.1).
///
/// Every NaN (quiet or signaling, any sign bit, any nonzero payload) maps to
/// [canonicalNanBits], while `-0.0` (`0x8000000000000000`), `+0.0`, infinities,
/// and all finite bit patterns are returned unchanged.
BigInt canonicalF64(BigInt bits) {
  final masked = bits & _mask64;
  final exponent = (masked >> 52) & _exponentMask11;
  final mantissa = masked & _mask52;
  if (exponent == _exponentMask11 && mantissa != BigInt.zero) {
    return canonicalNanBits;
  }
  return masked;
}

// ─── Structural Deep Equality (TF01 §3.1) ────────────────────────────────────
//
// Truth table for `valuesEqual(a, b)`:
//   different kinds     → false (`I1` ≠ `D3ff0000000000000`, `X61` ≠ `S61`)
//   TfvNull             → true
//   TfvBool             → a.value == b.value
//   TfvInt              → a.value == b.value
//   TfvF64              → canonicalF64(a.bits) == canonicalF64(b.bits)
//   TfvBytes            → length and byte-by-byte equal
//   TfvText             → exact string equal
//   TfvList             → length and pairwise valuesEqual
//   TfvMap              → same size, bijective valuesEqual on (key, value)

/// Returns `true` iff [a] and [b] are deep-equal under TF01 §3.1.
bool valuesEqual(TfvValue a, TfvValue b) {
  switch (a) {
    case TfvNull():
      return b is TfvNull;
    case TfvBool():
      return b is TfvBool && a.value == b.value;
    case TfvInt():
      return b is TfvInt && a.value == b.value;
    case TfvF64():
      return b is TfvF64 && canonicalF64(a.bits) == canonicalF64(b.bits);
    case TfvBytes():
      if (b is! TfvBytes || a.value.length != b.value.length) return false;
      for (var i = 0; i < a.value.length; i++) {
        if (a.value[i] != b.value[i]) return false;
      }
      return true;
    case TfvText():
      return b is TfvText && a.value == b.value;
    case TfvList():
      if (b is! TfvList || a.items.length != b.items.length) return false;
      for (var i = 0; i < a.items.length; i++) {
        if (!valuesEqual(a.items[i], b.items[i])) return false;
      }
      return true;
    case TfvMap():
      if (b is! TfvMap || a.entries.length != b.entries.length) return false;
      final matched = List<bool>.filled(b.entries.length, false);
      for (final (aKey, aVal) in a.entries) {
        var found = false;
        for (var j = 0; j < b.entries.length; j++) {
          if (matched[j]) continue;
          final (bKey, bVal) = b.entries[j];
          if (valuesEqual(aKey, bKey) && valuesEqual(aVal, bVal)) {
            matched[j] = true;
            found = true;
            break;
          }
        }
        if (!found) return false;
      }
      return true;
  }
}

// ─── Canonical Value Rendering & Verdict Core ────────────────────────────────

String _bytesToLowerHex(List<int> bytes) {
  if (bytes.isEmpty) return '';
  final buf = StringBuffer();
  for (final byte in bytes) {
    buf.write((byte & 0xff).toRadixString(16).padLeft(2, '0'));
  }
  return buf.toString();
}

/// Encodes [value] into canonical TFV v1 token notation.
///
/// Used both for canonical file serialization and for failure diagnostic
/// messages (`expected <expected>, got <actual>`).
String encodeValue(TfvValue value) {
  switch (value) {
    case TfvNull():
      return 'N';
    case TfvBool():
      return value.value ? 'T' : 'F';
    case TfvInt():
      return 'I${value.value}';
    case TfvF64():
      final masked = value.bits & _mask64;
      return 'D${masked.toRadixString(16).padLeft(16, '0')}';
    case TfvBytes():
      return 'X${_bytesToLowerHex(value.value)}';
    case TfvText():
      return 'S${_bytesToLowerHex(utf8.encode(value.value))}';
    case TfvList():
      final buf = StringBuffer('L${value.items.length}');
      for (final item in value.items) {
        buf.write(' ');
        buf.write(encodeValue(item));
      }
      return buf.toString();
    case TfvMap():
      final buf = StringBuffer('M${value.entries.length}');
      for (final (k, v) in value.entries) {
        buf.write(' ');
        buf.write(encodeValue(k));
        buf.write(' ');
        buf.write(encodeValue(v));
      }
      return buf.toString();
  }
}

/// Pure `deep_equal(actual, expected)` check (TF01 §3.1).
Verdict deepEqual(TfvValue actual, TfvValue expected) {
  if (valuesEqual(actual, expected)) {
    return const Pass();
  }
  return Fail(
    fidNotDeepEqual,
    'expected ${encodeValue(expected)}, got ${encodeValue(actual)}',
  );
}

/// Pure `error_is(raised, expected_id)` check (TF01 §3.2).
///
/// `raised` is `null` when nothing was raised, or the error identifier string.
Verdict errorIs(String? raised, String expectedId) {
  if (raised == null) {
    return Fail(
      fidNoError,
      'expected error ${jsonEncode(expectedId)}, none raised',
    );
  }
  if (raised == expectedId) {
    return const Pass();
  }
  return Fail(
    fidWrongError,
    'expected error ${jsonEncode(expectedId)}, got ${jsonEncode(raised)}',
  );
}

// ─── Native Dart → TfvValue Normalization ────────────────────────────────────

/// Converts an arbitrary Dart value into a [TfvValue] for structural checks.
///
/// Note that in Dart [Uint8List] implements `List<int>`, so [Uint8List] is
/// checked *before* [List] to preserve the byte-string vs list distinction.
/// Cyclic containers along the active recursion path collapse to
/// `TfvText('[Circular]')`.
TfvValue toValue(Object? val) {
  final active = Set<Object>.identity();
  return _toValueInternal(val, active);
}

TfvValue _toValueInternal(Object? val, Set<Object> active) {
  if (val == null) return const TfvNull();
  if (val is TfvValue) return val;
  if (val is bool) return TfvBool(val);
  if (val is int) return TfvInt(BigInt.from(val));
  if (val is BigInt) return TfvInt(val);
  if (val is double) return TfvF64(doubleToF64Bits(val));
  if (val is Uint8List) return TfvBytes(val);
  if (val is String) return TfvText(val);

  if (val is List) {
    if (!active.add(val)) return const TfvText('[Circular]');
    try {
      return TfvList([for (final e in val) _toValueInternal(e, active)]);
    } finally {
      active.remove(val);
    }
  }
  if (val is Set) {
    if (!active.add(val)) return const TfvText('[Circular]');
    try {
      return TfvList([for (final e in val) _toValueInternal(e, active)]);
    } finally {
      active.remove(val);
    }
  }
  if (val is Map) {
    if (!active.add(val)) return const TfvText('[Circular]');
    try {
      final entries = <(TfvValue, TfvValue)>[];
      for (final entry in val.entries) {
        entries.add((
          _toValueInternal(entry.key, active),
          _toValueInternal(entry.value, active),
        ));
      }
      return TfvMap(entries);
    } finally {
      active.remove(val);
    }
  }
  return TfvText(val.toString());
}
