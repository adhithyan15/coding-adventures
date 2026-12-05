/// The six-variant symbolic expression tree with rational
/// normalization and bit-exact float semantics.
library;

import 'dart:typed_data';

// ─── Float bits ─────────────────────────────────────────────────────────

final _bitsScratchF64 = Float64List(1);
final _bitsScratchU64 = Uint64List.view(_bitsScratchF64.buffer);

/// The raw IEEE-754 bit pattern of [v] as a (possibly negative) int.
///
/// Used for float equality and hashing so NaNs with identical bits
/// compare equal, exactly like the reference's `to_bits` semantics.
/// Verified: typed-data u64 reads wrap high-bit patterns to negative
/// ints (two's complement), so the round-trip is exact.
int _doubleBits(double v) {
  _bitsScratchF64[0] = v;
  return _bitsScratchU64[0];
}

// ─── Rust float Debug rendering ─────────────────────────────────────────

/// Renders [x] exactly like Rust's `{:?}` for `f64`: shortest
/// round-trip digits, scientific notation iff the scientific exponent
/// E satisfies E < -4 or E >= 16, no `+` in exponents, and a forced
/// `.0` for integral fixed values.
///
/// Dart's `toString` already finds the shortest digits; this only
/// re-places the point, re-spells the exponent, and spells `inf`.
String _rustDebugFloat(double x) {
  if (x.isNaN) return 'NaN';
  if (x.isInfinite) return x.isNegative ? '-inf' : 'inf';
  var s = x.toString();
  var sign = '';
  if (s.startsWith('-')) {
    sign = '-';
    s = s.substring(1);
  }
  var mantissa = s;
  var exp10 = 0;
  final eIndex = s.indexOf('e');
  if (eIndex >= 0) {
    mantissa = s.substring(0, eIndex);
    exp10 = int.parse(s.substring(eIndex + 1));
  }
  final dot = mantissa.indexOf('.');
  var digits = dot >= 0
      ? mantissa.substring(0, dot) + mantissa.substring(dot + 1)
      : mantissa;
  var point = dot >= 0 ? dot : mantissa.length;
  // Strip leading zeros (adjusting the point).
  var stripped = 0;
  while (stripped < digits.length && digits.codeUnitAt(stripped) == 0x30) {
    stripped++;
  }
  digits = digits.substring(stripped);
  point -= stripped;
  if (digits.isEmpty) {
    return '${sign}0.0';
  }
  // Strip trailing zeros (shortest digits have none, but Dart's
  // forced `.0` adds one).
  var end = digits.length;
  while (end > 0 && digits.codeUnitAt(end - 1) == 0x30) {
    end--;
  }
  digits = digits.substring(0, end);
  // Scientific exponent: value = d.ddd * 10^E.
  final e = point - 1 + exp10;
  if (e < -4 || e >= 16) {
    final mantissaOut =
        digits.length == 1 ? digits : '${digits[0]}.${digits.substring(1)}';
    return '$sign${mantissaOut}e$e';
  }
  if (e >= 0) {
    final intPart = digits.padRight(e + 1, '0').substring(0, e + 1);
    final fracPart = digits.length > e + 1 ? digits.substring(e + 1) : '';
    if (fracPart.isEmpty) {
      return '$sign$intPart.0';
    }
    return '$sign$intPart.$fracPart';
  }
  return '${sign}0.${'0' * (-e - 1)}$digits';
}

// ─── IRApply ────────────────────────────────────────────────────────────

/// A compound apply expression: `head(arg0, arg1, …)`.
final class IRApply {
  /// An application of [head] to [args] (copied).
  IRApply({required this.head, required List<IRNode> args})
      : args = List<IRNode>.of(args);

  /// The operator or function head.
  final IRNode head;

  /// The operands, in order.
  final List<IRNode> args;

  @override
  bool operator ==(Object other) =>
      other is IRApply && other.head == head && _nodesEqual(other.args, args);

  @override
  int get hashCode => Object.hash(head, Object.hashAll(args));

  @override
  String toString() {
    final sb = StringBuffer()
      ..write(head)
      ..write('(');
    for (var i = 0; i < args.length; i++) {
      if (i > 0) sb.write(', ');
      sb.write(args[i]);
    }
    sb.write(')');
    return sb.toString();
  }
}

bool _nodesEqual(List<IRNode> a, List<IRNode> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

// ─── IRNode ─────────────────────────────────────────────────────────────

/// The six IR node variants.
///
/// Floats compare and hash by raw bit pattern (like the reference's
/// `to_bits` semantics), so identical NaNs compare equal while `0.0`
/// and `-0.0` do not.
sealed class IRNode {
  const IRNode();

  /// Builds a fully reduced `Rational(numer, denom)`.
  ///
  /// Normalizes the sign (denominator positive) and divides by GCD;
  /// collapses to [IntegerNode] when the denominator reduces to 1.
  /// Throws a [StateError] when [denom] is zero.
  ///
  /// Min-int64 corners match release-mode wrapping (debug-mode Rust
  /// panics on the negations instead); see the implementation notes.
  static IRNode rational(int numer, int denom) {
    if (denom == 0) {
      throw StateError('IRNode::rational: denominator cannot be zero');
    }
    var n = BigInt.from(numer);
    var d = BigInt.from(denom);
    if (d < BigInt.zero) {
      n = -n;
      d = -d;
    }
    // BigInt throughout: only |minInt64| == 2^63 exceeds int range,
    // and this keeps every corner (including it) exact.
    final g = n.abs().gcd(d.abs());
    n ~/= g;
    d ~/= g;
    if (d == BigInt.one) {
      return IntegerNode(n.toSigned(64).toInt());
    }
    return RationalNode(n.toSigned(64).toInt(), d.toSigned(64).toInt());
  }
}

/// A named atom: variable, constant, or operation head.
final class SymbolNode extends IRNode {
  /// A symbol named [name] (case-sensitive).
  const SymbolNode(this.name);

  /// The name.
  final String name;

  @override
  bool operator ==(Object other) => other is SymbolNode && other.name == name;

  @override
  int get hashCode => Object.hash(0, name);

  @override
  String toString() => name;
}

/// A 64-bit integer literal (negatives stored directly).
final class IntegerNode extends IRNode {
  /// An integer of [value].
  const IntegerNode(this.value);

  /// The value.
  final int value;

  @override
  bool operator ==(Object other) =>
      other is IntegerNode && other.value == value;

  @override
  int get hashCode => Object.hash(1, value);

  @override
  String toString() => '$value';
}

/// An exact rational in lowest terms (denominator positive).
///
/// Construct with [IRNode.rational] to guarantee the invariants;
/// direct construction bypasses normalization, like the reference.
final class RationalNode extends IRNode {
  /// A rational `numer/denom` as given.
  const RationalNode(this.numer, this.denom);

  /// The numerator (carries the sign).
  final int numer;

  /// The denominator.
  final int denom;

  @override
  bool operator ==(Object other) =>
      other is RationalNode && other.numer == numer && other.denom == denom;

  @override
  int get hashCode => Object.hash(2, numer, denom);

  @override
  String toString() => '$numer/$denom';
}

/// A double-precision floating-point literal.
///
/// Equality and hashing use the raw bit pattern.
final class FloatNode extends IRNode {
  /// A float of [value].
  const FloatNode(this.value);

  /// The value.
  final double value;

  @override
  bool operator ==(Object other) =>
      other is FloatNode && _doubleBits(other.value) == _doubleBits(value);

  @override
  int get hashCode => Object.hash(3, _doubleBits(value));

  @override
  String toString() => _rustDebugFloat(value);
}

/// A string literal.
final class StrNode extends IRNode {
  /// A string of [value].
  const StrNode(this.value);

  /// The value.
  final String value;

  @override
  bool operator ==(Object other) => other is StrNode && other.value == value;

  @override
  int get hashCode => Object.hash(4, value);

  @override
  String toString() => '"$value"';
}

/// A compound expression: `head` applied to `args`.
final class ApplyNode extends IRNode {
  /// An application of [apply].
  const ApplyNode(this.apply);

  /// The application.
  final IRApply apply;

  @override
  bool operator ==(Object other) => other is ApplyNode && other.apply == apply;

  @override
  int get hashCode => Object.hash(5, apply);

  @override
  String toString() => '$apply';
}

// ─── Convenience constructors ───────────────────────────────────────────

/// Builds a [SymbolNode] named [name].
IRNode sym(String name) => SymbolNode(name);

/// Builds an [IntegerNode] of [n].
///
/// Named `intNode`: bare `int` is the Dart integer type.
IRNode intNode(int n) => IntegerNode(n);

/// Builds a reduced rational; collapses to [IntegerNode] at denom 1.
IRNode rat(int numer, int denom) => IRNode.rational(numer, denom);

/// Builds a [FloatNode] of [v].
IRNode flt(double v) => FloatNode(v);

/// Builds a [StrNode] of [s].
///
/// Named `strNode`: `str` reads as a verb/adjective in Dart.
IRNode strNode(String s) => StrNode(s);

/// Builds an [ApplyNode] of [head] applied to [args] (copied).
IRNode apply(IRNode head, List<IRNode> args) =>
    ApplyNode(IRApply(head: head, args: args));

// ─── Standard head-name constants ───────────────────────────────────────

// Arithmetic
/// Addition head.
const String add = 'Add';

/// Subtraction head.
const String sub = 'Sub';

/// Multiplication head.
const String mul = 'Mul';

/// Division head.
const String div = 'Div';

/// Power head.
const String pow = 'Pow';

/// Negation head.
const String neg = 'Neg';

/// Reciprocal head.
const String inv = 'Inv';

// Elementary functions
/// Exponential head.
const String exp = 'Exp';

/// Logarithm head.
const String log = 'Log';

/// Sine head.
const String sin = 'Sin';

/// Cosine head.
const String cos = 'Cos';

/// Tangent head.
const String tan = 'Tan';

/// Square-root head.
const String sqrt = 'Sqrt';

/// Arctangent head.
const String atan = 'Atan';

/// Arcsine head.
const String asin = 'Asin';

/// Arccosine head.
const String acos = 'Acos';

// Hyperbolic functions
/// Hyperbolic sine head.
const String sinh = 'Sinh';

/// Hyperbolic cosine head.
const String cosh = 'Cosh';

/// Hyperbolic tangent head.
const String tanh = 'Tanh';

/// Inverse hyperbolic sine head.
const String asinh = 'Asinh';

/// Inverse hyperbolic cosine head.
const String acosh = 'Acosh';

/// Inverse hyperbolic tangent head.
const String atanh = 'Atanh';

/// Hyperbolic cotangent head.
const String coth = 'Coth';

/// Hyperbolic secant head.
const String sech = 'Sech';

/// Hyperbolic cosecant head.
const String csch = 'Csch';

// Calculus
/// Derivative head.
const String d = 'D';

/// Integration head.
const String integrate = 'Integrate';

// Relations
/// Equality head.
const String equal = 'Equal';

/// Inequality head.
const String notEqual = 'NotEqual';

/// Less-than head.
const String less = 'Less';

/// Greater-than head.
const String greater = 'Greater';

/// Less-or-equal head.
const String lessEqual = 'LessEqual';

/// Greater-or-equal head.
const String greaterEqual = 'GreaterEqual';

// Logic
/// Conjunction head.
const String and = 'And';

/// Disjunction head.
const String or = 'Or';

/// Negation head.
const String not = 'Not';

/// Conditional head.
const String if_ = 'If';

// Containers and binding
/// List head.
const String list = 'List';

/// Assignment head.
const String assign = 'Assign';

/// Definition head.
const String define = 'Define';

/// Rewrite-rule head.
const String rule = 'Rule';

// Named ODE solution function heads
/// Legendre P head.
const String legendreP = 'LegendreP';

/// Legendre Q head.
const String legendreQ = 'LegendreQ';

/// Bessel J head.
const String besselJ = 'BesselJ';

/// Bessel Y head.
const String besselY = 'BesselY';

/// Hermite H head.
const String hermiteH = 'HermiteH';

/// Second Hermite solution head.
const String hermiteH2 = 'HermiteH2';

/// Chebyshev T head.
const String chebyshevT = 'ChebyshevT';

/// Chebyshev U head.
const String chebyshevU = 'ChebyshevU';

// NOTE: the reference's private `gcd(u64, u64)` helper has no Dart
// counterpart: normalization runs on BigInt (exact at min-int64,
// where a u64 magnitude exceeds int range), and its observable
// behavior is pinned behaviorally through `rational` (see tests).
