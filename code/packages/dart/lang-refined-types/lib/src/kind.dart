/// Kind — the base type for a refined type.
///
/// The Dart lane of the reference `kind` module.
library;

/// The base type of a refined variable.
///
/// Refinement predicates over an [KindInt] or bounded integer kind are
/// discharged by the LIA tactic in `constraint-engine`. Predicates over
/// [KindBool] are discharged by the SAT tactic. Predicates over all other
/// kinds are [Opaque] in v1 (degrade to a runtime check).
sealed class Kind {
  const Kind();

  /// Parse a LANG22 type-hint string into a [Kind].
  ///
  /// Unknown strings become [KindClassId].
  static Kind fromTypeHint(String s) {
    switch (s) {
      case 'i64':
        return const KindInt();
      case 'i8':
        return const KindI8();
      case 'i16':
        return const KindI16();
      case 'i32':
        return const KindI32();
      case 'u8':
        return const KindU8();
      case 'u16':
        return const KindU16();
      case 'u32':
        return const KindU32();
      case 'u64':
        return const KindU64();
      case 'f32':
        return const KindF32();
      case 'f64':
        return const KindFloat();
      case 'bool':
        return const KindBool();
      case 'nil':
      case 'null':
      case 'void':
        return const KindNil();
      case 'str':
      case 'string':
        return const KindStr();
      case 'any':
        return const KindAny();
      default:
        return KindClassId(s);
    }
  }

  /// Return the canonical LANG22 type-hint string for this kind.
  ///
  /// This is the inverse of [fromTypeHint] for the built-in kinds.
  /// [KindClassId] returns the inner string directly.
  String asTypeHint() {
    switch (this) {
      case KindInt():
        return 'i64';
      case KindI8():
        return 'i8';
      case KindI16():
        return 'i16';
      case KindI32():
        return 'i32';
      case KindU8():
        return 'u8';
      case KindU16():
        return 'u16';
      case KindU32():
        return 'u32';
      case KindU64():
        return 'u64';
      case KindF32():
        return 'f32';
      case KindFloat():
        return 'f64';
      case KindBool():
        return 'bool';
      case KindNil():
        return 'nil';
      case KindStr():
        return 'str';
      case KindAny():
        return 'any';
      case KindClassId(:final name):
        return name;
    }
  }

  /// Return `true` if the refinement solver can reason about this kind
  /// in v1. Only integer kinds and `Bool` are supported.
  bool isSolverSupported() {
    final self = this;
    return self is KindInt ||
        self is KindI8 ||
        self is KindI16 ||
        self is KindI32 ||
        self is KindU8 ||
        self is KindU16 ||
        self is KindU32 ||
        self is KindU64 ||
        self is KindBool;
  }

  /// Return the integer range `(min, max)` defining the valid domain
  /// of this kind, if it is a bounded integer kind.
  ///
  /// Returns null for [KindInt] (unbounded), [KindBool], and all
  /// non-integer kinds.
  (BigInt, BigInt)? integerBounds() {
    final self = this;
    if (self is KindI8) {
      return (BigInt.from(-128), BigInt.from(127));
    } else if (self is KindI16) {
      return (BigInt.from(-32768), BigInt.from(32767));
    } else if (self is KindI32) {
      return (BigInt.from(-2147483648), BigInt.from(2147483647));
    } else if (self is KindU8) {
      return (BigInt.zero, BigInt.from(255));
    } else if (self is KindU16) {
      return (BigInt.zero, BigInt.from(65535));
    } else if (self is KindU32) {
      return (BigInt.zero, BigInt.from(4294967295));
    } else if (self is KindU64) {
      return (BigInt.zero, (BigInt.one << 64) - BigInt.one);
    } else {
      return null;
    }
  }

  /// Return `true` if this is any integer kind (signed, unsigned, or
  /// [KindInt]).
  bool isInteger() {
    final self = this;
    return self is KindInt ||
        self is KindI8 ||
        self is KindI16 ||
        self is KindI32 ||
        self is KindU8 ||
        self is KindU16 ||
        self is KindU32 ||
        self is KindU64;
  }

  @override
  String toString() => asTypeHint();
}

/// 64-bit signed integer (the canonical integer kind for LANG22/23).
final class KindInt extends Kind {
  const KindInt();

  @override
  bool operator ==(Object other) => other is KindInt;

  @override
  int get hashCode => 0x164;
}

/// 8-bit signed integer (range −128 to 127).
final class KindI8 extends Kind {
  const KindI8();

  @override
  bool operator ==(Object other) => other is KindI8;

  @override
  int get hashCode => 0x18;
}

/// 16-bit signed integer.
final class KindI16 extends Kind {
  const KindI16();

  @override
  bool operator ==(Object other) => other is KindI16;

  @override
  int get hashCode => 0x116;
}

/// 32-bit signed integer.
final class KindI32 extends Kind {
  const KindI32();

  @override
  bool operator ==(Object other) => other is KindI32;

  @override
  int get hashCode => 0x132;
}

/// 8-bit unsigned integer (range 0 to 255).
final class KindU8 extends Kind {
  const KindU8();

  @override
  bool operator ==(Object other) => other is KindU8;

  @override
  int get hashCode => 0x08;
}

/// 16-bit unsigned integer.
final class KindU16 extends Kind {
  const KindU16();

  @override
  bool operator ==(Object other) => other is KindU16;

  @override
  int get hashCode => 0x016;
}

/// 32-bit unsigned integer.
final class KindU32 extends Kind {
  const KindU32();

  @override
  bool operator ==(Object other) => other is KindU32;

  @override
  int get hashCode => 0x032;
}

/// 64-bit unsigned integer.
final class KindU64 extends Kind {
  const KindU64();

  @override
  bool operator ==(Object other) => other is KindU64;

  @override
  int get hashCode => 0x064;
}

/// 32-bit IEEE 754 float.
final class KindF32 extends Kind {
  const KindF32();

  @override
  bool operator ==(Object other) => other is KindF32;

  @override
  int get hashCode => 0xf32;
}

/// 64-bit IEEE 754 float.
final class KindFloat extends Kind {
  const KindFloat();

  @override
  bool operator ==(Object other) => other is KindFloat;

  @override
  int get hashCode => 0xf64;
}

/// Boolean (the canonical boolean kind).
final class KindBool extends Kind {
  const KindBool();

  @override
  bool operator ==(Object other) => other is KindBool;

  @override
  int get hashCode => 0xb001;
}

/// Nil / void (no value; no meaningful predicate).
final class KindNil extends Kind {
  const KindNil();

  @override
  bool operator ==(Object other) => other is KindNil;

  @override
  int get hashCode => 0x971;
}

/// String.
final class KindStr extends Kind {
  const KindStr();

  @override
  bool operator ==(Object other) => other is KindStr;

  @override
  int get hashCode => 0x57;
}

/// Any language value (gradual typing's top type).
final class KindAny extends Kind {
  const KindAny();

  @override
  bool operator ==(Object other) => other is KindAny;

  @override
  int get hashCode => 0xa47;
}

/// A user-defined class or struct identified by its LANG22 class-id.
final class KindClassId extends Kind {
  const KindClassId(this.name);

  final String name;

  @override
  bool operator ==(Object other) => other is KindClassId && other.name == name;

  @override
  int get hashCode => Object.hash(0xc1a55, name);
}
