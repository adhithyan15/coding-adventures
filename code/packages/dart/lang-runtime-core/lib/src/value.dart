/// Value-related types: `SymbolId`, `BoxedReprToken`.
///
/// The Dart lane of the reference `value` module: intern-table
/// handles and deopt representation discriminators.
///
/// Integer domains mirror the reference (`u32` ids, `u8` register,
/// `i32` offset); callers must pass in-range values.
library;

/// A 32-bit handle into the runtime's symbol intern table.
class SymbolId implements Comparable<SymbolId> {
  /// Create an id from its raw value (0 to 2³²−1).
  const SymbolId(this.value);

  /// The reserved id for the empty string `""`.
  static const SymbolId empty = SymbolId(0);

  /// Sentinel for "no symbol" — never returned by the intern table.
  static const SymbolId none = SymbolId(0xFFFFFFFF);

  /// The raw id.
  final int value;

  /// True if this is the [none] sentinel.
  bool isNone() => value == 0xFFFFFFFF;

  @override
  int compareTo(SymbolId other) => value.compareTo(other.value);

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator <(SymbolId other) => value < other.value;

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator <=(SymbolId other) => value <= other.value;

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator >(SymbolId other) => value > other.value;

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator >=(SymbolId other) => value >= other.value;

  @override
  bool operator ==(Object other) => other is SymbolId && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'sym#$value';
}

/// Discriminator for how a value is encoded at a specific native
/// location during JIT/AOT execution.
sealed class BoxedReprToken {
  const BoxedReprToken();
}

/// Value is a fully boxed value — store the bits as-is.
final class BoxedRef extends BoxedReprToken {
  const BoxedRef();

  @override
  bool operator ==(Object other) => other is BoxedRef;

  @override
  int get hashCode => runtimeType.hashCode;
}

/// Value is an unboxed signed i64 — wrap as the language integer.
final class I64Unboxed extends BoxedReprToken {
  const I64Unboxed();

  @override
  bool operator ==(Object other) => other is I64Unboxed;

  @override
  int get hashCode => runtimeType.hashCode;
}

/// Value is an unboxed double — wrap as the language float.
final class F64Unboxed extends BoxedReprToken {
  const F64Unboxed();

  @override
  bool operator ==(Object other) => other is F64Unboxed;

  @override
  int get hashCode => runtimeType.hashCode;
}

/// Value is an unboxed bool — wrap as the language bool.
final class BoolUnboxed extends BoxedReprToken {
  const BoolUnboxed();

  @override
  bool operator ==(Object other) => other is BoolUnboxed;

  @override
  int get hashCode => runtimeType.hashCode;
}

/// Value is a derived pointer; rebuild from `baseRegister + offset`
/// before materialising.
final class DerivedPtr extends BoxedReprToken {
  /// Create the token.
  const DerivedPtr({required this.baseRegister, required this.offset});

  /// Hardware-register index holding the base pointer (u8 domain).
  final int baseRegister;

  /// Byte offset added to the base (i32 domain).
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is DerivedPtr &&
      other.baseRegister == baseRegister &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(runtimeType, baseRegister, offset);
}
