/// `LispyValue` — the tagged-64-bit value representation.
///
/// The Dart lane of the reference `value` module: immediate ints /
/// nil / true / false / symbols plus heap-tagged pointers, all in
/// one 64-bit word with a 3-bit tag.
///
/// Dart notes: heap "pointers" are slot addresses into the heap
/// store ([HeapStore], owned by `heap.dart`), always multiples of
/// 8 — the alignment invariant, tag arithmetic, and all displays
/// are bit-identical to the reference.
library;

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';

/// Bit mask covering the low 3 tag bits.
const int tagBits = 7;

/// Tag for an immediate signed integer.
const int tagInt = 0;

/// Tag for the singleton `nil`.
const int tagNil = 1;

/// Tag for an immediate interned symbol.
const int tagSymbol = 2;

/// Tag for the singleton `#f`.
const int tagFalse = 3;

/// Tag for the singleton `#t`.
const int tagTrue = 5;

/// Tag for a heap pointer.
const int tagHeap = 7;

/// Maximum integer value representable as an immediate (2⁶⁰ − 1).
const int maxImmediateInt = (1 << 60) - 1;

/// Minimum integer value representable as an immediate (−2⁶⁰).
const int minImmediateInt = -(1 << 60);

/// A single Lisp/Scheme/Twig/Clojure value: 64 bits with a 3-bit
/// tag in the low bits.
///
/// The inner word is private: fabricating a heap-tagged value from
/// arbitrary bits would forge a heap pointer, so safe code must
/// use the typed constructors ([LispyValue.int], [bool], [symbol],
/// [fromHeap], [nil]/[trueValue]/[falseValue]). [fromRawBits]
/// documents the same hazard as the reference's `unsafe` constructor.
class LispyValue {
  const LispyValue._(this._bits);

  /// The `nil` value — the empty-list / null-reference sentinel.
  static const LispyValue nil = LispyValue._(tagNil);

  /// The `#t` boolean.
  static const LispyValue trueValue = LispyValue._(tagTrue);

  /// The `#f` boolean.
  static const LispyValue falseValue = LispyValue._(tagFalse);

  final int _bits;

  /// Construct an immediate integer.
  ///
  /// Values outside ±2⁶⁰ truncate by the shift — in checked mode
  /// an assertion fires instead (mirroring the reference's
  /// `debug_assert!`), so test cases catch silent truncation.
  static LispyValue fromInt(int n) {
    assert(
      n >= minImmediateInt && n <= maxImmediateInt,
      'LispyValue.int: value out of range — would truncate. '
      'Box as a future big-int instead.',
    );
    return LispyValue._((n << 3) | tagInt);
  }

  /// Construct an immediate boolean.
  static LispyValue fromBool(bool b) => b ? trueValue : falseValue;

  /// Construct an immediate symbol from its [SymbolId].
  ///
  /// The id occupies the high 32 bits; the low 32 carry only the tag.
  static LispyValue symbol(SymbolId id) =>
      LispyValue._((id.value << 32) | tagSymbol);

  /// Construct a heap-pointer value from a slot [address].
  ///
  /// The address must be 8-byte aligned (slot addresses always
  /// are); anything else throws [StateError] — the hard assert,
  /// not debug-only, exactly like the reference. Callers must
  /// additionally ensure the address names a live heap slot (see
  /// `heap.dart`); fabricated addresses fail closed at slot
  /// resolution instead of dereferencing garbage.
  factory LispyValue.fromHeap(int address) {
    if ((address & tagBits) != 0) {
      final hex = BigInt.from(address).toUnsigned(64).toRadixString(16);
      throw StateError(
        'heap pointer must be 8-byte aligned to use the OR-with-tag '
        'scheme — got 0x$hex with low 3 bits = '
        '${(address & tagBits).toRadixString(2)}',
      );
    }
    return LispyValue._(address | tagHeap);
  }

  /// Reconstruct a `LispyValue` from its raw bits.
  ///
  /// The caller must ensure `bits` was originally produced by a
  /// safe constructor of `LispyValue`. An arbitrary word may carry
  /// the heap-tag pattern without a real slot behind it; slot
  /// resolution fails closed ([StateError]) rather than
  /// dereferencing garbage.
  factory LispyValue.fromRawBits(int bits) => LispyValue._(bits);

  /// The low 3 tag bits.
  int tag() => _bits & tagBits;

  /// `true` iff this value is an immediate integer.
  bool isInt() => tag() == tagInt;

  /// `true` iff this value is `nil`.
  bool isNil() => _bits == tagNil;

  /// `true` iff this value is `#t`.
  bool isTrue() => _bits == tagTrue;

  /// `true` iff this value is `#f`.
  bool isFalse() => _bits == tagFalse;

  /// `true` iff this value is a boolean (`#t` or `#f`).
  bool isBool() => isTrue() || isFalse();

  /// `true` iff this value is an immediate symbol.
  bool isSymbol() => tag() == tagSymbol;

  /// `true` iff this value is a heap pointer.
  bool isHeap() => tag() == tagHeap;

  /// Extract the integer value, or null if this isn't an integer.
  int? asInt() {
    if (isInt()) {
      return _bits >> 3;
    }
    return null;
  }

  /// Extract the boolean value, or null if this isn't a bool.
  bool? asBool() {
    if (isTrue()) {
      return true;
    }
    if (isFalse()) {
      return false;
    }
    return null;
  }

  /// Extract the [SymbolId], or null if this isn't a symbol.
  SymbolId? asSymbol() {
    if (isSymbol()) {
      return SymbolId((_bits >> 32) & 0xFFFFFFFF);
    }
    return null;
  }

  /// Extract the heap slot address (tag bits cleared), or null if
  /// this isn't a heap value. Resolved to a payload by `heap.dart`.
  int? asHeapAddress() {
    if (isHeap()) {
      return _bits & ~tagBits;
    }
    return null;
  }

  /// The raw word representation. Used at ABI boundaries where
  /// values cross as plain words.
  int get bits => _bits;

  /// Truthiness in Scheme / Twig: only `#f` and `nil` are false.
  bool isTruthy() => !(isFalse() || isNil());

  @override
  bool operator ==(Object other) => other is LispyValue && other._bits == _bits;

  @override
  int get hashCode => _bits.hashCode;

  @override
  String toString() {
    final n = asInt();
    if (n != null) {
      return '$n';
    }
    if (isNil()) {
      return 'nil';
    }
    if (isTrue()) {
      return '#t';
    }
    if (isFalse()) {
      return '#f';
    }
    final sym = asSymbol();
    if (sym != null) {
      return "'$sym";
    }
    if (isHeap()) {
      final addr = BigInt.from(_bits & ~tagBits).toUnsigned(64);
      return '<heap@0x${addr.toRadixString(16)}>';
    }
    return '<unknown-tag@0b${tag().toRadixString(2)}>';
  }
}
