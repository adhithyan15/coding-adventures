/// Variables, literals and three-valued truth.
///
/// A literal is packed into one int as `2·var + sign`, where
/// `sign = 1` means negated: negating flips the low bit, the
/// variable shifts it away, and the code indexes watch lists.
library;

/// A propositional variable, identified by a dense 0-based index.
final class Var implements Comparable<Var> {
  const Var._(this._index);

  /// The variable with 0-based [index].
  ///
  /// Throws a [RangeError] if [index] does not fit the literal
  /// encoding (below 2^31, because a literal stores `2·index + 1`
  /// in a u32). Negative indices fail closed with the same error.
  factory Var.fromIndex(int index) {
    if (index < 0 || index >= (1 << 31)) {
      throw RangeError('variable index $index exceeds 2^31 - 1');
    }
    return Var._(index);
  }

  final int _index;

  /// The 0-based index of this variable.
  int get index => _index;

  /// The positive literal of this variable: `x`.
  Lit positive() => Lit._(_index << 1);

  /// The negative literal of this variable: `¬x`.
  Lit negative() => Lit._((_index << 1) | 1);

  /// The literal of this variable with the given polarity: `x` if
  /// [negated] is false, `¬x` if it is true.
  Lit lit(bool negated) => Lit._((_index << 1) | (negated ? 1 : 0));

  @override
  bool operator ==(Object other) => other is Var && other._index == _index;

  @override
  int get hashCode => _index.hashCode;

  @override
  int compareTo(Var other) => _index.compareTo(other._index);

  @override
  String toString() => 'Var($index)';
}

/// A literal: a variable or its negation, packed as `2·var + sign`.
final class Lit implements Comparable<Lit> {
  const Lit._(this._code);

  /// The variable this literal mentions.
  ///
  /// Named `variable`: `var` is a reserved word in Dart.
  Var get variable => Var._(_code >> 1);

  /// Whether this is the negative literal `¬x`.
  bool isNegated() => _code & 1 == 1;

  /// The negation: `x ↔ ¬x`.
  Lit negate() => Lit._(_code ^ 1);

  /// The packed code `2·var + sign`, usable as an array index.
  int code() => _code;

  final int _code;

  /// Rebuilds a literal from its packed [code].
  ///
  /// Throws a [RangeError] past the u32 encoding (negative codes
  /// fail closed with the same error).
  factory Lit.fromCode(int code) {
    if (code < 0 || code > 0xFFFFFFFF) {
      throw RangeError('literal code $code exceeds u32');
    }
    return Lit._(code);
  }

  /// Converts a DIMACS literal (1-based, minus sign for negation).
  ///
  /// Returns null for `0`, the clause terminator, and for values
  /// whose variable does not fit the encoding.
  static Lit? fromDimacs(int value) {
    if (value == 0 || value == _minInt64) {
      return null;
    }
    final magnitude = value.abs();
    if (magnitude > (1 << 31)) {
      return null;
    }
    return Var._(magnitude - 1).lit(value < 0);
  }

  /// Converts to DIMACS numbering: variable index + 1, negative if
  /// negated.
  int toDimacs() {
    final magnitude = variable.index + 1;
    return isNegated() ? -magnitude : magnitude;
  }

  /// Literals print in DIMACS numbering: `3`, `-3`.
  @override
  String toString() => '${toDimacs()}';

  @override
  bool operator ==(Object other) => other is Lit && other._code == _code;

  @override
  int get hashCode => _code.hashCode;

  @override
  int compareTo(Lit other) => _code.compareTo(other._code);
}

const int _minInt64 = -0x8000000000000000;

/// Three-valued truth: a variable is true, false, or not yet
/// assigned.
enum LBool {
  /// Assigned true.
  True,

  /// Assigned false.
  False,

  /// Not assigned.
  Undef;

  /// `True` for `true`, `False` for `false`.
  static LBool fromBool(bool b) => b ? LBool.True : LBool.False;

  /// Flips `True ↔ False` when [flip] is set; `Undef` stays
  /// `Undef`. This is how a variable's value becomes a negative
  /// literal's value.
  LBool negateIf(bool flip) {
    if (!flip) return this;
    switch (this) {
      case LBool.True:
        return LBool.False;
      case LBool.False:
        return LBool.True;
      case LBool.Undef:
        return LBool.Undef;
    }
  }
}
