/// ESTree-compatible expression nodes: the [Expression] tagged
/// union, every payload struct, and the operator enums.
///
/// Wire format is `{"type": "<Variant>", ...}` per ESTree. Every
/// struct carries `cv` first (omitted when `None`); operator enums
/// serialize to ESTree-canonical strings (`"=="`, `"==="`, `"&&"`).
/// Docs below keep the shape/wire contracts; emitter/precedence
/// essays from the reference are trimmed (no Dart emitter exists).
///
/// Ownership: node fields are final, but component `List`s stay
/// growable (Dart has no `const`-compatible freeze). Do not mutate
/// a node's lists after construction — cyclic structures recurse
/// `toJson`/`==`/`hashCode`/`eqIgnoringCv` until [StackOverflowError]
/// (untrusted JSON cannot induce one: `fromJson` builds fresh
/// bottom-up lists, and decoded JSON is always acyclic).
library;

import 'dart:convert';
import 'dart:typed_data';

import 'declaration.dart' show FunctionParam;
import 'equality.dart';
import 'program.dart' show CvId;
import 'statement.dart' show BlockStatement;

/// Thrown when JSON does not match the expected node shape. Serde
/// errors have no Dart equivalent; every `fromJson` failure surfaces
/// here with the offending path.
class AstFormatException extends FormatException {
  AstFormatException(super.message);
}

/// Maximum `fromJson` nesting depth. Every factory call consumes
/// one level, so ~170–250 AST levels fit (each level costs 2–3
/// calls: dispatcher plus payload, plus the tagged-statement hop).
/// Far above any legitimate tree, and 8× below `hashCode`'s ~4k
/// overflow floor — so every parseable tree is safely hashable,
/// comparable, and serializable. Deeper input fails closed with
/// [AstFormatException], never [StackOverflowError] (the reference
/// relies on serde_json's own 128-level limit for the same).
const int maxJsonDepth = 512;

/// Consume one nesting level, throwing past [maxJsonDepth].
int nestDepth(int depth) {
  final next = depth + 1;
  if (next > maxJsonDepth) {
    throw AstFormatException('nesting too deep (over $maxJsonDepth)');
  }
  return next;
}

/// Bounded rendering of a hostile JSON value for error messages.
/// Never recurses into values (a cyclic or 10k-deep offending value
/// must not blow up message construction) and never emits more than
/// ~70 characters.
String describeJson(Object? v) {
  if (v == null) return 'null';
  if (v is String) {
    final s = v.length > 60 ? '${v.substring(0, 60)}...' : v;
    return '"$s"';
  }
  if (v is num || v is bool) return '$v';
  if (v is List) return 'array(length ${v.length})';
  if (v is Map) return 'object(${v.length} keys)';
  return v.runtimeType.toString();
}

/// Decode a JSON object map, throwing [AstFormatException] on any
/// other shape.
Map<String, Object?> asObject(Object? json, String what) {
  if (json is Map<String, Object?>) return json;
  throw AstFormatException(
      'expected object for $what, got ${describeJson(json)}');
}

/// Read a required string field.
String reqString(Map<String, Object?> json, String key, String what) {
  final v = json[key];
  if (v is String) return v;
  throw AstFormatException(
      'expected string $key in $what, got ${describeJson(v)}');
}

/// Read an optional CV id (missing or null both mean untraced).
CvId? optCv(Map<String, Object?> json) {
  final v = json['cv'];
  if (v == null) return null;
  if (v is String) return v;
  throw AstFormatException('expected string cv, got ${describeJson(v)}');
}

/// Read a required bool field.
bool reqBool(Map<String, Object?> json, String key, String what) {
  final v = json[key];
  if (v is bool) return v;
  throw AstFormatException(
      'expected bool $key in $what, got ${describeJson(v)}');
}

/// Read a required double field (ints widen, as in serde_json).
/// Non-finite values are refused: serde_json can never emit them,
/// so no legitimate wire data is lost, and accepting would only move
/// the failure to `toJsonString` as an undocumented error.
double reqDouble(Map<String, Object?> json, String key, String what) {
  final v = json[key];
  if (v is num) {
    final d = v.toDouble();
    if (d.isFinite) return d;
    throw AstFormatException('non-finite number $key in $what');
  }
  throw AstFormatException(
      'expected number $key in $what, got ${describeJson(v)}');
}

/// Read a required nested expression field. [depth] is required (no
/// default) so the compiler rejects any call site that would
/// silently reset the nesting budget.
Expression reqExpr(
    Map<String, Object?> json, String key, String what, int depth) {
  if (!json.containsKey(key)) {
    throw AstFormatException('missing $key in $what');
  }
  return Expression.fromJson(json[key], depth);
}

/// Read an optional nested expression field (missing and null both
/// mean absent; present-but-malformed throws).
Expression? optExpr(Map<String, Object?> json, String key, int depth) {
  if (!json.containsKey(key) || json[key] == null) return null;
  return Expression.fromJson(json[key], depth);
}

/// Read a required expression list field. Siblings share [depth].
List<Expression> reqExprList(
    Map<String, Object?> json, String key, String what, int depth) {
  final v = json[key];
  if (v is List) {
    return [for (final e in v) Expression.fromJson(e, depth)];
  }
  throw AstFormatException(
      'expected array $key in $what, got ${describeJson(v)}');
}

/// Bit-exact double equality: NaN is unequal to itself, +0 and -0
/// are unequal. Mirrors the reference's `to_bits` comparison.
bool _eqF64(double a, double b) {
  if (a != b) return false;
  final ba = ByteData(8)..setFloat64(0, a);
  final bb = ByteData(8)..setFloat64(0, b);
  return ba.getUint64(0) == bb.getUint64(0);
}

/// Tagged union of every expression variant. JSON wire format is
/// `{"type": "<Variant>", ...}` per ESTree.
sealed class Expression {
  const Expression();

  /// Structural equality ignoring CV identity at every node. NaN is
  /// unequal to itself; +0 and -0 are unequal.
  bool eqIgnoringCv(Expression other);

  Map<String, Object?> toJson();

  factory Expression.fromJson(Object? json, [int depth = 0]) {
    depth = nestDepth(depth);
    final map = asObject(json, 'Expression');
    final type = reqString(map, 'type', 'Expression');
    switch (type) {
      case 'Identifier':
        return Identifier.fromJson(map, depth);
      case 'NumericLiteral':
        return NumericLiteral.fromJson(map, depth);
      case 'StringLiteral':
        return StringLiteral.fromJson(map, depth);
      case 'BooleanLiteral':
        return BooleanLiteral.fromJson(map, depth);
      case 'NullLiteral':
        return NullLiteral.fromJson(map, depth);
      case 'BigIntLiteral':
        return BigIntLiteral.fromJson(map, depth);
      case 'UndefinedLiteral':
        return UndefinedLiteral.fromJson(map, depth);
      case 'RegExpLiteral':
        return RegExpLiteral.fromJson(map, depth);
      case 'BinaryExpression':
        return BinaryExpression.fromJson(map, depth);
      case 'LogicalExpression':
        return LogicalExpression.fromJson(map, depth);
      case 'UnaryExpression':
        return UnaryExpression.fromJson(map, depth);
      case 'AssignmentExpression':
        return AssignmentExpression.fromJson(map, depth);
      case 'ConditionalExpression':
        return ConditionalExpression.fromJson(map, depth);
      case 'CallExpression':
        return CallExpression.fromJson(map, depth);
      case 'MemberExpression':
        return MemberExpression.fromJson(map, depth);
      case 'OptionalMemberExpression':
        return OptionalMemberExpression.fromJson(map, depth);
      case 'OptionalCallExpression':
        return OptionalCallExpression.fromJson(map, depth);
      case 'ChainExpression':
        return ChainExpression.fromJson(map, depth);
      case 'ArrayExpression':
        return ArrayExpression.fromJson(map, depth);
      case 'ObjectExpression':
        return ObjectExpression.fromJson(map, depth);
      case 'FunctionExpression':
        return FunctionExpression.fromJson(map, depth);
      case 'ArrowFunctionExpression':
        return ArrowFunctionExpression.fromJson(map, depth);
      case 'ClassExpression':
        return ClassExpression.fromJson(map, depth);
      case 'TemplateLiteral':
        return TemplateLiteral.fromJson(map, depth);
      case 'UpdateExpression':
        return UpdateExpression.fromJson(map, depth);
      case 'NewExpression':
        return NewExpression.fromJson(map, depth);
      case 'SequenceExpression':
        return SequenceExpression.fromJson(map, depth);
      case 'TaggedTemplateExpression':
        return TaggedTemplateExpression.fromJson(map, depth);
      case 'SpreadElement':
        return SpreadElement.fromJson(map, depth);
      case 'YieldExpression':
        return YieldExpression.fromJson(map, depth);
      case 'AwaitExpression':
        return AwaitExpression.fromJson(map, depth);
      case 'ThisExpression':
        return ThisExpression.fromJson(map, depth);
      case 'Super':
        return Super.fromJson(map, depth);
      case 'NewTarget':
        return NewTarget.fromJson(map, depth);
      case 'ImportMeta':
        return ImportMeta.fromJson(map, depth);
      case 'ImportExpression':
        return ImportExpression.fromJson(map, depth);
      default:
        throw AstFormatException(
            'unknown Expression type: ${describeJson(type)}');
    }
  }

  /// `jsonEncode(toJson())`, mirroring `serde_json::to_string`.
  String toJsonString() => jsonEncode(toJson());

  /// `Expression.fromJson(jsonDecode(s))`, mirroring
  /// `serde_json::from_str`.
  static Expression fromJsonString(String s) =>
      Expression.fromJson(jsonDecode(s));
}

/// A name reference: variable, parameter, function name, property key
/// (when not computed). ESTree `Identifier`.
final class Identifier extends Expression {
  const Identifier({this.cv, required this.name});

  final CvId? cv;
  final String name;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is Identifier && other.name == name;

  @override
  bool operator ==(Object other) =>
      other is Identifier && other.cv == cv && other.name == name;

  @override
  int get hashCode => Object.hash(cv, name);

  @override
  String toString() => 'Identifier($name)';

  @override
  Map<String, Object?> toJson() => {
        'type': 'Identifier',
        if (cv != null) 'cv': cv,
        'name': name,
      };

  factory Identifier.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      Identifier(cv: optCv(json), name: reqString(json, 'name', 'Identifier'));
}

/// A numeric literal — `42`, `3.14`, `0xff`. The value is always an
/// IEEE 754 double; `raw` preserves the source text (`0xFF` stays
/// `0xFF`).
final class NumericLiteral extends Expression {
  const NumericLiteral({this.cv, required this.value, required this.raw});

  final CvId? cv;
  final double value;
  final String raw;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is NumericLiteral && _eqF64(value, other.value) && raw == other.raw;

  @override
  bool operator ==(Object other) =>
      other is NumericLiteral &&
      other.cv == cv &&
      other.value == value &&
      other.raw == raw;

  @override
  int get hashCode => Object.hash(cv, value, raw);

  @override
  String toString() => 'NumericLiteral($raw)';

  @override
  Map<String, Object?> toJson() => {
        'type': 'NumericLiteral',
        if (cv != null) 'cv': cv,
        'value': value,
        'raw': raw,
      };

  factory NumericLiteral.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      NumericLiteral(
        cv: optCv(json),
        value: reqDouble(json, 'value', 'NumericLiteral'),
        raw: reqString(json, 'raw', 'NumericLiteral'),
      );
}

/// A string literal. `value` is the unescaped contents; `raw` keeps
/// the source representation including quotes and escapes.
final class StringLiteral extends Expression {
  const StringLiteral({this.cv, required this.value, required this.raw});

  final CvId? cv;
  final String value;
  final String raw;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is StringLiteral && other.value == value && other.raw == raw;

  @override
  bool operator ==(Object other) =>
      other is StringLiteral &&
      other.cv == cv &&
      other.value == value &&
      other.raw == raw;

  @override
  int get hashCode => Object.hash(cv, value, raw);

  @override
  String toString() => 'StringLiteral($raw)';

  @override
  Map<String, Object?> toJson() => {
        'type': 'StringLiteral',
        if (cv != null) 'cv': cv,
        'value': value,
        'raw': raw,
      };

  factory StringLiteral.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      StringLiteral(
        cv: optCv(json),
        value: reqString(json, 'value', 'StringLiteral'),
        raw: reqString(json, 'raw', 'StringLiteral'),
      );
}

/// A regular-expression literal — `/ab+c/gi`. Stored split:
/// `pattern` is the body, `flags` the trailing set. Mirrors ESTree's
/// `RegExpLiteral` minus the live-`value` field.
final class RegExpLiteral extends Expression {
  const RegExpLiteral({this.cv, required this.pattern, required this.flags});

  final CvId? cv;
  final String pattern;
  final String flags;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is RegExpLiteral &&
      other.pattern == pattern &&
      other.flags == flags;

  @override
  bool operator ==(Object other) =>
      other is RegExpLiteral &&
      other.cv == cv &&
      other.pattern == pattern &&
      other.flags == flags;

  @override
  int get hashCode => Object.hash(cv, pattern, flags);

  @override
  String toString() => 'RegExpLiteral($pattern)';

  @override
  Map<String, Object?> toJson() => {
        'type': 'RegExpLiteral',
        if (cv != null) 'cv': cv,
        'pattern': pattern,
        'flags': flags,
      };

  factory RegExpLiteral.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      RegExpLiteral(
        cv: optCv(json),
        pattern: reqString(json, 'pattern', 'RegExpLiteral'),
        flags: reqString(json, 'flags', 'RegExpLiteral'),
      );
}

/// A boolean literal — `true` / `false`.
final class BooleanLiteral extends Expression {
  const BooleanLiteral({this.cv, required this.value});

  final CvId? cv;
  final bool value;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is BooleanLiteral && other.value == value;

  @override
  bool operator ==(Object other) =>
      other is BooleanLiteral && other.cv == cv && other.value == value;

  @override
  int get hashCode => Object.hash(cv, value);

  @override
  String toString() => 'BooleanLiteral($value)';

  @override
  Map<String, Object?> toJson() => {
        'type': 'BooleanLiteral',
        if (cv != null) 'cv': cv,
        'value': value,
      };

  factory BooleanLiteral.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      BooleanLiteral(
        cv: optCv(json),
        value: reqBool(json, 'value', 'BooleanLiteral'),
      );
}

/// The `null` literal. No payload beyond `cv`.
final class NullLiteral extends Expression {
  const NullLiteral({this.cv});

  final CvId? cv;

  @override
  bool eqIgnoringCv(Expression other) => other is NullLiteral;

  @override
  bool operator ==(Object other) => other is NullLiteral && other.cv == cv;

  @override
  int get hashCode => cv.hashCode;

  @override
  String toString() => 'NullLiteral()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'NullLiteral',
        if (cv != null) 'cv': cv,
      };

  factory NullLiteral.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      NullLiteral(cv: optCv(json));
}

/// The `undefined` literal. A dedicated leaf (not `Identifier`) so
/// passes pattern-match it structurally; the emitter renders `void 0`.
final class UndefinedLiteral extends Expression {
  const UndefinedLiteral({this.cv});

  final CvId? cv;

  @override
  bool eqIgnoringCv(Expression other) => other is UndefinedLiteral;

  @override
  bool operator ==(Object other) => other is UndefinedLiteral && other.cv == cv;

  @override
  int get hashCode => cv.hashCode;

  @override
  String toString() => 'UndefinedLiteral()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'UndefinedLiteral',
        if (cv != null) 'cv': cv,
      };

  factory UndefinedLiteral.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      UndefinedLiteral(cv: optCv(json));
}

/// A BigInt literal — `123n`, `0x1fn`. `value` holds the decimal
/// expansion as a string (bigints exceed f64); `raw` keeps the source
/// including the trailing `n`.
final class BigIntLiteral extends Expression {
  const BigIntLiteral({this.cv, required this.value, required this.raw});

  final CvId? cv;
  final String value;
  final String raw;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is BigIntLiteral && other.value == value && other.raw == raw;

  @override
  bool operator ==(Object other) =>
      other is BigIntLiteral &&
      other.cv == cv &&
      other.value == value &&
      other.raw == raw;

  @override
  int get hashCode => Object.hash(cv, value, raw);

  @override
  String toString() => 'BigIntLiteral($raw)';

  @override
  Map<String, Object?> toJson() => {
        'type': 'BigIntLiteral',
        if (cv != null) 'cv': cv,
        'value': value,
        'raw': raw,
      };

  factory BigIntLiteral.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      BigIntLiteral(
        cv: optCv(json),
        value: reqString(json, 'value', 'BigIntLiteral'),
        raw: reqString(json, 'raw', 'BigIntLiteral'),
      );
}

/// `a op b` where `op` is non-short-circuiting. Short-circuiting
/// operators live in [LogicalExpression].
final class BinaryExpression extends Expression {
  const BinaryExpression(
      {this.cv,
      required this.operator,
      required this.left,
      required this.right});

  final CvId? cv;
  final BinaryOperator operator;
  final Expression left;
  final Expression right;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is BinaryExpression &&
      other.operator == operator &&
      left.eqIgnoringCv(other.left) &&
      right.eqIgnoringCv(other.right);

  @override
  bool operator ==(Object other) =>
      other is BinaryExpression &&
      other.cv == cv &&
      other.operator == operator &&
      other.left == left &&
      other.right == right;

  @override
  int get hashCode => Object.hash(cv, operator, left, right);

  @override
  String toString() => 'BinaryExpression(${operator.wire})';

  @override
  Map<String, Object?> toJson() => {
        'type': 'BinaryExpression',
        if (cv != null) 'cv': cv,
        'operator': operator.wire,
        'left': left.toJson(),
        'right': right.toJson(),
      };

  factory BinaryExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      BinaryExpression(
        cv: optCv(json),
        operator: BinaryOperator.fromWire(
            reqString(json, 'operator', 'BinaryExpression')),
        left: reqExpr(json, 'left', 'BinaryExpression', depth),
        right: reqExpr(json, 'right', 'BinaryExpression', depth),
      );
}

/// Binary operators per ECMAScript. Serializes as the
/// ESTree-canonical source-text string.
enum BinaryOperator {
  eq('=='),
  notEq('!='),
  strictEq('==='),
  strictNotEq('!=='),
  lt('<'),
  ltEq('<='),
  gt('>'),
  gtEq('>='),
  leftShift('<<'),
  rightShift('>>'),
  unsignedRightShift('>>>'),
  add('+'),
  sub('-'),
  mul('*'),
  div('/'),
  mod('%'),
  exp('**'),
  bitOr('|'),
  bitXor('^'),
  bitAnd('&'),
  inOp('in'),
  instanceOf('instanceof');

  const BinaryOperator(this.wire);

  /// The ESTree wire string.
  final String wire;

  static BinaryOperator fromWire(String wire) {
    for (final op in BinaryOperator.values) {
      if (op.wire == wire) return op;
    }
    throw AstFormatException('unknown BinaryOperator: $wire');
  }
}

/// `a && b`, `a || b`, `a ?? b`. Split from [BinaryExpression]
/// because these short-circuit.
final class LogicalExpression extends Expression {
  const LogicalExpression(
      {this.cv,
      required this.operator,
      required this.left,
      required this.right});

  final CvId? cv;
  final LogicalOperator operator;
  final Expression left;
  final Expression right;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is LogicalExpression &&
      other.operator == operator &&
      left.eqIgnoringCv(other.left) &&
      right.eqIgnoringCv(other.right);

  @override
  bool operator ==(Object other) =>
      other is LogicalExpression &&
      other.cv == cv &&
      other.operator == operator &&
      other.left == left &&
      other.right == right;

  @override
  int get hashCode => Object.hash(cv, operator, left, right);

  @override
  String toString() => 'LogicalExpression(${operator.wire})';

  @override
  Map<String, Object?> toJson() => {
        'type': 'LogicalExpression',
        if (cv != null) 'cv': cv,
        'operator': operator.wire,
        'left': left.toJson(),
        'right': right.toJson(),
      };

  factory LogicalExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      LogicalExpression(
        cv: optCv(json),
        operator: LogicalOperator.fromWire(
            reqString(json, 'operator', 'LogicalExpression')),
        left: reqExpr(json, 'left', 'LogicalExpression', depth),
        right: reqExpr(json, 'right', 'LogicalExpression', depth),
      );
}

enum LogicalOperator {
  and('&&'),
  or('||'),
  nullishCoalescing('??');

  const LogicalOperator(this.wire);

  /// The ESTree wire string.
  final String wire;

  static LogicalOperator fromWire(String wire) {
    for (final op in LogicalOperator.values) {
      if (op.wire == wire) return op;
    }
    throw AstFormatException('unknown LogicalOperator: $wire');
  }
}

/// Prefix unary: `-x`, `typeof x`, etc. `prefix` is true in v1. The
/// read-modify-write `++`/`--` live in [UpdateExpression], not here.
final class UnaryExpression extends Expression {
  const UnaryExpression(
      {this.cv,
      required this.operator,
      required this.prefix,
      required this.argument});

  final CvId? cv;
  final UnaryOperator operator;
  final bool prefix;
  final Expression argument;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is UnaryExpression &&
      other.operator == operator &&
      other.prefix == prefix &&
      argument.eqIgnoringCv(other.argument);

  @override
  bool operator ==(Object other) =>
      other is UnaryExpression &&
      other.cv == cv &&
      other.operator == operator &&
      other.prefix == prefix &&
      other.argument == argument;

  @override
  int get hashCode => Object.hash(cv, operator, prefix, argument);

  @override
  String toString() => 'UnaryExpression(${operator.wire})';

  @override
  Map<String, Object?> toJson() => {
        'type': 'UnaryExpression',
        if (cv != null) 'cv': cv,
        'operator': operator.wire,
        'prefix': prefix,
        'argument': argument.toJson(),
      };

  factory UnaryExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      UnaryExpression(
        cv: optCv(json),
        operator: UnaryOperator.fromWire(
            reqString(json, 'operator', 'UnaryExpression')),
        prefix: reqBool(json, 'prefix', 'UnaryExpression'),
        argument: reqExpr(json, 'argument', 'UnaryExpression', depth),
      );
}

enum UnaryOperator {
  negate('-'),
  plus('+'),
  not('!'),
  bitNot('~'),
  typeOf('typeof'),
  voidOp('void'),
  deleteOp('delete');

  const UnaryOperator(this.wire);

  /// The ESTree wire string.
  final String wire;

  static UnaryOperator fromWire(String wire) {
    for (final op in UnaryOperator.values) {
      if (op.wire == wire) return op;
    }
    throw AstFormatException('unknown UnaryOperator: $wire');
  }
}

/// Update expression: `++x`, `x++`, `--x`, `x--`. Distinct from
/// [UnaryExpression] because it mutates its operand; `prefix`
/// distinguishes the two evaluation orders.
final class UpdateExpression extends Expression {
  const UpdateExpression(
      {this.cv,
      required this.operator,
      required this.prefix,
      required this.argument});

  final CvId? cv;
  final UpdateOperator operator;
  final bool prefix;
  final Expression argument;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is UpdateExpression &&
      other.operator == operator &&
      other.prefix == prefix &&
      argument.eqIgnoringCv(other.argument);

  @override
  bool operator ==(Object other) =>
      other is UpdateExpression &&
      other.cv == cv &&
      other.operator == operator &&
      other.prefix == prefix &&
      other.argument == argument;

  @override
  int get hashCode => Object.hash(cv, operator, prefix, argument);

  @override
  String toString() => 'UpdateExpression(${operator.wire})';

  @override
  Map<String, Object?> toJson() => {
        'type': 'UpdateExpression',
        if (cv != null) 'cv': cv,
        'operator': operator.wire,
        'prefix': prefix,
        'argument': argument.toJson(),
      };

  factory UpdateExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      UpdateExpression(
        cv: optCv(json),
        operator: UpdateOperator.fromWire(
            reqString(json, 'operator', 'UpdateExpression')),
        prefix: reqBool(json, 'prefix', 'UpdateExpression'),
        argument: reqExpr(json, 'argument', 'UpdateExpression', depth),
      );
}

enum UpdateOperator {
  increment('++'),
  decrement('--');

  const UpdateOperator(this.wire);

  /// The ESTree wire string.
  final String wire;

  static UpdateOperator fromWire(String wire) {
    for (final op in UpdateOperator.values) {
      if (op.wire == wire) return op;
    }
    throw AstFormatException('unknown UpdateOperator: $wire');
  }
}

/// `x = y`, `x += y`, etc. The target is an [AssignmentTarget].
final class AssignmentExpression extends Expression {
  const AssignmentExpression(
      {this.cv,
      required this.operator,
      required this.left,
      required this.right});

  final CvId? cv;
  final AssignmentOperator operator;
  final AssignmentTarget left;
  final Expression right;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is AssignmentExpression &&
      other.operator == operator &&
      left.eqIgnoringCv(other.left) &&
      right.eqIgnoringCv(other.right);

  @override
  bool operator ==(Object other) =>
      other is AssignmentExpression &&
      other.cv == cv &&
      other.operator == operator &&
      other.left == left &&
      other.right == right;

  @override
  int get hashCode => Object.hash(cv, operator, left, right);

  @override
  String toString() => 'AssignmentExpression(${operator.wire})';

  @override
  Map<String, Object?> toJson() => {
        'type': 'AssignmentExpression',
        if (cv != null) 'cv': cv,
        'operator': operator.wire,
        'left': left.toJson(),
        'right': right.toJson(),
      };

  factory AssignmentExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      AssignmentExpression(
        cv: optCv(json),
        operator: AssignmentOperator.fromWire(
            reqString(json, 'operator', 'AssignmentExpression')),
        left: AssignmentTarget.fromJson(reqField(json, 'left'), depth),
        right: reqExpr(json, 'right', 'AssignmentExpression', depth),
      );
}

/// Read a required present (possibly null-valued) field.
Object? reqField(Map<String, Object?> json, String key) {
  if (!json.containsKey(key)) {
    throw AstFormatException('missing $key');
  }
  return json[key];
}

enum AssignmentOperator {
  eq('='),
  addEq('+='),
  subEq('-='),
  mulEq('*='),
  divEq('/='),
  modEq('%='),
  expEq('**='),
  leftShiftEq('<<='),
  rightShiftEq('>>='),
  unsignedRightShiftEq('>>>='),
  bitOrEq('|='),
  bitXorEq('^='),
  bitAndEq('&='),
  logicalAndEq('&&='),
  logicalOrEq('||='),
  nullishCoalescingEq('??=');

  const AssignmentOperator(this.wire);

  /// The ESTree wire string.
  final String wire;

  static AssignmentOperator fromWire(String wire) {
    for (final op in AssignmentOperator.values) {
      if (op.wire == wire) return op;
    }
    throw AstFormatException('unknown AssignmentOperator: $wire');
  }
}

/// The left-hand side of an [AssignmentExpression]. Untagged on the
/// wire: tries [IdentifierTarget] first, then [MemberTarget]
/// (serde tries variants in order).
sealed class AssignmentTarget {
  const AssignmentTarget();

  bool eqIgnoringCv(AssignmentTarget other);

  Map<String, Object?> toJson();

  factory AssignmentTarget.fromJson(Object? json, [int depth = 0]) {
    final map = asObject(json, 'AssignmentTarget');
    // Order mirrors serde's untagged try-order: Identifier first.
    if (map.containsKey('name')) {
      return IdentifierTarget(Identifier.fromJson(map, depth));
    }
    return MemberTarget(MemberExpression.fromJson(map, depth));
  }
}

/// An identifier assignment target.
final class IdentifierTarget extends AssignmentTarget {
  const IdentifierTarget(this.identifier);

  final Identifier identifier;

  @override
  bool eqIgnoringCv(AssignmentTarget other) =>
      other is IdentifierTarget && identifier.eqIgnoringCv(other.identifier);

  @override
  bool operator ==(Object other) =>
      other is IdentifierTarget && other.identifier == identifier;

  @override
  int get hashCode => identifier.hashCode;

  @override
  String toString() => 'IdentifierTarget($identifier)';

  @override
  Map<String, Object?> toJson() {
    final json = identifier.toJson();
    json.remove('type');
    return json;
  }
}

/// A member-expression assignment target.
final class MemberTarget extends AssignmentTarget {
  const MemberTarget(this.member);

  final MemberExpression member;

  @override
  bool eqIgnoringCv(AssignmentTarget other) =>
      other is MemberTarget && member.eqIgnoringCv(other.member);

  @override
  bool operator ==(Object other) =>
      other is MemberTarget && other.member == member;

  @override
  int get hashCode => member.hashCode;

  @override
  String toString() => 'MemberTarget($member)';

  @override
  Map<String, Object?> toJson() {
    final json = member.toJson();
    json.remove('type');
    return json;
  }
}

/// `test ? consequent : alternate`. The ternary.
final class ConditionalExpression extends Expression {
  const ConditionalExpression(
      {this.cv,
      required this.test,
      required this.consequent,
      required this.alternate});

  final CvId? cv;
  final Expression test;
  final Expression consequent;
  final Expression alternate;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is ConditionalExpression &&
      test.eqIgnoringCv(other.test) &&
      consequent.eqIgnoringCv(other.consequent) &&
      alternate.eqIgnoringCv(other.alternate);

  @override
  bool operator ==(Object other) =>
      other is ConditionalExpression &&
      other.cv == cv &&
      other.test == test &&
      other.consequent == consequent &&
      other.alternate == alternate;

  @override
  int get hashCode => Object.hash(cv, test, consequent, alternate);

  @override
  String toString() => 'ConditionalExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ConditionalExpression',
        if (cv != null) 'cv': cv,
        'test': test.toJson(),
        'consequent': consequent.toJson(),
        'alternate': alternate.toJson(),
      };

  factory ConditionalExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      ConditionalExpression(
        cv: optCv(json),
        test: reqExpr(json, 'test', 'ConditionalExpression', depth),
        consequent: reqExpr(json, 'consequent', 'ConditionalExpression', depth),
        alternate: reqExpr(json, 'alternate', 'ConditionalExpression', depth),
      );
}

/// `f(x, y, z)`.
final class CallExpression extends Expression {
  const CallExpression(
      {this.cv, required this.callee, this.arguments = const []});

  final CvId? cv;
  final Expression callee;
  final List<Expression> arguments;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is CallExpression &&
      callee.eqIgnoringCv(other.callee) &&
      eqExpressionList(arguments, other.arguments);

  @override
  bool operator ==(Object other) =>
      other is CallExpression &&
      other.cv == cv &&
      other.callee == callee &&
      _listsEqual(other.arguments, arguments);

  @override
  int get hashCode => Object.hash(cv, callee, Object.hashAll(arguments));

  @override
  String toString() => 'CallExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'CallExpression',
        if (cv != null) 'cv': cv,
        'callee': callee.toJson(),
        'arguments': [for (final a in arguments) a.toJson()],
      };

  factory CallExpression.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      CallExpression(
        cv: optCv(json),
        callee: reqExpr(json, 'callee', 'CallExpression', depth),
        arguments: reqExprList(json, 'arguments', 'CallExpression', depth),
      );
}

/// `new Ctor(a, b)`. A distinct node from [CallExpression] (different
/// semantics and precedence); no-paren and empty-paren forms collapse
/// to `arguments: []`.
final class NewExpression extends Expression {
  const NewExpression(
      {this.cv, required this.callee, this.arguments = const []});

  final CvId? cv;
  final Expression callee;
  final List<Expression> arguments;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is NewExpression &&
      callee.eqIgnoringCv(other.callee) &&
      eqExpressionList(arguments, other.arguments);

  @override
  bool operator ==(Object other) =>
      other is NewExpression &&
      other.cv == cv &&
      other.callee == callee &&
      _listsEqual(other.arguments, arguments);

  @override
  int get hashCode => Object.hash(cv, callee, Object.hashAll(arguments));

  @override
  String toString() => 'NewExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'NewExpression',
        if (cv != null) 'cv': cv,
        'callee': callee.toJson(),
        'arguments': [for (final a in arguments) a.toJson()],
      };

  factory NewExpression.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      NewExpression(
        cv: optCv(json),
        callee: reqExpr(json, 'callee', 'NewExpression', depth),
        arguments: reqExprList(json, 'arguments', 'NewExpression', depth),
      );
}

/// `a, b, c` — the comma operator. Evaluates left to right, yields
/// the last; `expressions` has length ≥ 2.
final class SequenceExpression extends Expression {
  const SequenceExpression({this.cv, this.expressions = const []});

  final CvId? cv;
  final List<Expression> expressions;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is SequenceExpression &&
      eqExpressionList(expressions, other.expressions);

  @override
  bool operator ==(Object other) =>
      other is SequenceExpression &&
      other.cv == cv &&
      _listsEqual(other.expressions, expressions);

  @override
  int get hashCode => Object.hash(cv, Object.hashAll(expressions));

  @override
  String toString() => 'SequenceExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'SequenceExpression',
        if (cv != null) 'cv': cv,
        'expressions': [for (final e in expressions) e.toJson()],
      };

  factory SequenceExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      SequenceExpression(
        cv: optCv(json),
        expressions:
            reqExprList(json, 'expressions', 'SequenceExpression', depth),
      );
}

/// A spread element `...arg`. Not a free-standing expression, but
/// modelled as an [Expression] variant so it slots into argument and
/// element lists directly.
final class SpreadElement extends Expression {
  const SpreadElement({this.cv, required this.argument});

  final CvId? cv;
  final Expression argument;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is SpreadElement && argument.eqIgnoringCv(other.argument);

  @override
  bool operator ==(Object other) =>
      other is SpreadElement && other.cv == cv && other.argument == argument;

  @override
  int get hashCode => Object.hash(cv, argument);

  @override
  String toString() => 'SpreadElement()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'SpreadElement',
        if (cv != null) 'cv': cv,
        'argument': argument.toJson(),
      };

  factory SpreadElement.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      SpreadElement(
        cv: optCv(json),
        argument: reqExpr(json, 'argument', 'SpreadElement', depth),
      );
}

/// A `yield` expression. `delegate` marks `yield*`; `argument` is
/// absent only for a bare `yield`.
final class YieldExpression extends Expression {
  const YieldExpression({this.cv, required this.delegate, this.argument});

  final CvId? cv;
  final bool delegate;
  final Expression? argument;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is YieldExpression &&
      other.delegate == delegate &&
      eqOptExpression(argument, other.argument);

  @override
  bool operator ==(Object other) =>
      other is YieldExpression &&
      other.cv == cv &&
      other.delegate == delegate &&
      other.argument == argument;

  @override
  int get hashCode => Object.hash(cv, delegate, argument);

  @override
  String toString() => 'YieldExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'YieldExpression',
        if (cv != null) 'cv': cv,
        'delegate': delegate,
        if (argument != null) 'argument': argument!.toJson(),
      };

  factory YieldExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      YieldExpression(
        cv: optCv(json),
        delegate: reqBool(json, 'delegate', 'YieldExpression'),
        argument: optExpr(json, 'argument', depth),
      );
}

/// An `await` expression. Always has an operand (bare `await` is a
/// syntax error).
final class AwaitExpression extends Expression {
  const AwaitExpression({this.cv, required this.argument});

  final CvId? cv;
  final Expression argument;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is AwaitExpression && argument.eqIgnoringCv(other.argument);

  @override
  bool operator ==(Object other) =>
      other is AwaitExpression && other.cv == cv && other.argument == argument;

  @override
  int get hashCode => Object.hash(cv, argument);

  @override
  String toString() => 'AwaitExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'AwaitExpression',
        if (cv != null) 'cv': cv,
        'argument': argument.toJson(),
      };

  factory AwaitExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      AwaitExpression(
        cv: optCv(json),
        argument: reqExpr(json, 'argument', 'AwaitExpression', depth),
      );
}

/// A dynamic `import()` — `import(specifier)`. ESTree
/// `ImportExpression` with a single `source` operand.
final class ImportExpression extends Expression {
  const ImportExpression({this.cv, required this.source});

  final CvId? cv;
  final Expression source;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is ImportExpression && source.eqIgnoringCv(other.source);

  @override
  bool operator ==(Object other) =>
      other is ImportExpression && other.cv == cv && other.source == source;

  @override
  int get hashCode => Object.hash(cv, source);

  @override
  String toString() => 'ImportExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ImportExpression',
        if (cv != null) 'cv': cv,
        'source': source.toJson(),
      };

  factory ImportExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      ImportExpression(
        cv: optCv(json),
        source: reqExpr(json, 'source', 'ImportExpression', depth),
      );
}

/// The `this` keyword. A leaf: reserved word, never renamed.
final class ThisExpression extends Expression {
  const ThisExpression({this.cv});

  final CvId? cv;

  @override
  bool eqIgnoringCv(Expression other) => other is ThisExpression;

  @override
  bool operator ==(Object other) => other is ThisExpression && other.cv == cv;

  @override
  int get hashCode => cv.hashCode;

  @override
  String toString() => 'ThisExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ThisExpression',
        if (cv != null) 'cv': cv,
      };

  factory ThisExpression.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      ThisExpression(cv: optCv(json));
}

/// The `super` keyword. A leaf, like [ThisExpression].
final class Super extends Expression {
  const Super({this.cv});

  final CvId? cv;

  @override
  bool eqIgnoringCv(Expression other) => other is Super;

  @override
  bool operator ==(Object other) => other is Super && other.cv == cv;

  @override
  int get hashCode => cv.hashCode;

  @override
  String toString() => 'Super()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'Super',
        if (cv != null) 'cv': cv,
      };

  factory Super.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      Super(cv: optCv(json));
}

/// The `new.target` meta-property. An atomic leaf despite its
/// two-token spelling.
final class NewTarget extends Expression {
  const NewTarget({this.cv});

  final CvId? cv;

  @override
  bool eqIgnoringCv(Expression other) => other is NewTarget;

  @override
  bool operator ==(Object other) => other is NewTarget && other.cv == cv;

  @override
  int get hashCode => cv.hashCode;

  @override
  String toString() => 'NewTarget()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'NewTarget',
        if (cv != null) 'cv': cv,
      };

  factory NewTarget.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      NewTarget(cv: optCv(json));
}

/// `import.meta` — the module meta-property. An atomic leaf; the
/// `.meta` is fixed spelling, not a member access.
final class ImportMeta extends Expression {
  const ImportMeta({this.cv});

  final CvId? cv;

  @override
  bool eqIgnoringCv(Expression other) => other is ImportMeta;

  @override
  bool operator ==(Object other) => other is ImportMeta && other.cv == cv;

  @override
  int get hashCode => cv.hashCode;

  @override
  String toString() => 'ImportMeta()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ImportMeta',
        if (cv != null) 'cv': cv,
      };

  factory ImportMeta.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      ImportMeta(cv: optCv(json));
}

/// `obj.prop` or `obj[key]`. `computed` distinguishes them; when
/// false the property is conventionally an [Identifier].
final class MemberExpression extends Expression {
  const MemberExpression(
      {this.cv,
      required this.object,
      required this.property,
      required this.computed});

  final CvId? cv;
  final Expression object;
  final Expression property;
  final bool computed;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is MemberExpression &&
      object.eqIgnoringCv(other.object) &&
      property.eqIgnoringCv(other.property) &&
      other.computed == computed;

  @override
  bool operator ==(Object other) =>
      other is MemberExpression &&
      other.cv == cv &&
      other.object == object &&
      other.property == property &&
      other.computed == computed;

  @override
  int get hashCode => Object.hash(cv, object, property, computed);

  @override
  String toString() => 'MemberExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'MemberExpression',
        if (cv != null) 'cv': cv,
        'object': object.toJson(),
        'property': property.toJson(),
        'computed': computed,
      };

  factory MemberExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      MemberExpression(
        cv: optCv(json),
        object: reqExpr(json, 'object', 'MemberExpression', depth),
        property: reqExpr(json, 'property', 'MemberExpression', depth),
        computed: reqBool(json, 'computed', 'MemberExpression'),
      );
}

/// `obj?.prop` / `obj?.[prop]` — an optional member access.
/// Structurally identical to [MemberExpression]; the distinct type
/// records the `?.` spelling.
final class OptionalMemberExpression extends Expression {
  const OptionalMemberExpression(
      {this.cv,
      required this.object,
      required this.property,
      required this.computed});

  final CvId? cv;
  final Expression object;
  final Expression property;
  final bool computed;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is OptionalMemberExpression &&
      object.eqIgnoringCv(other.object) &&
      property.eqIgnoringCv(other.property) &&
      other.computed == computed;

  @override
  bool operator ==(Object other) =>
      other is OptionalMemberExpression &&
      other.cv == cv &&
      other.object == object &&
      other.property == property &&
      other.computed == computed;

  @override
  int get hashCode => Object.hash(cv, object, property, computed);

  @override
  String toString() => 'OptionalMemberExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'OptionalMemberExpression',
        if (cv != null) 'cv': cv,
        'object': object.toJson(),
        'property': property.toJson(),
        'computed': computed,
      };

  factory OptionalMemberExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      OptionalMemberExpression(
        cv: optCv(json),
        object: reqExpr(json, 'object', 'OptionalMemberExpression', depth),
        property: reqExpr(json, 'property', 'OptionalMemberExpression', depth),
        computed: reqBool(json, 'computed', 'OptionalMemberExpression'),
      );
}

/// `callee?.(args)` — an optional call. Structurally a
/// [CallExpression]; the distinct type records the `?.(` spelling.
final class OptionalCallExpression extends Expression {
  const OptionalCallExpression(
      {this.cv, required this.callee, this.arguments = const []});

  final CvId? cv;
  final Expression callee;
  final List<Expression> arguments;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is OptionalCallExpression &&
      callee.eqIgnoringCv(other.callee) &&
      eqExpressionList(arguments, other.arguments);

  @override
  bool operator ==(Object other) =>
      other is OptionalCallExpression &&
      other.cv == cv &&
      other.callee == callee &&
      _listsEqual(other.arguments, arguments);

  @override
  int get hashCode => Object.hash(cv, callee, Object.hashAll(arguments));

  @override
  String toString() => 'OptionalCallExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'OptionalCallExpression',
        if (cv != null) 'cv': cv,
        'callee': callee.toJson(),
        'arguments': [for (final a in arguments) a.toJson()],
      };

  factory OptionalCallExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      OptionalCallExpression(
        cv: optCv(json),
        callee: reqExpr(json, 'callee', 'OptionalCallExpression', depth),
        arguments:
            reqExprList(json, 'arguments', 'OptionalCallExpression', depth),
      );
}

/// The boundary wrapper around an optional chain. Marks where the
/// `undefined` short-circuit resolves; prints transparently.
final class ChainExpression extends Expression {
  const ChainExpression({this.cv, required this.expression});

  final CvId? cv;
  final Expression expression;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is ChainExpression && expression.eqIgnoringCv(other.expression);

  @override
  bool operator ==(Object other) =>
      other is ChainExpression &&
      other.cv == cv &&
      other.expression == expression;

  @override
  int get hashCode => Object.hash(cv, expression);

  @override
  String toString() => 'ChainExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ChainExpression',
        if (cv != null) 'cv': cv,
        'expression': expression.toJson(),
      };

  factory ChainExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      ChainExpression(
        cv: optCv(json),
        expression: reqExpr(json, 'expression', 'ChainExpression', depth),
      );
}

/// `[a, b, c]`. `None` elements are elisions (holes) — `[1, , 3]`
/// holds `[Some(1), None, Some(3)]`, distinct from `undefined`.
final class ArrayExpression extends Expression {
  const ArrayExpression({this.cv, this.elements = const []});

  final CvId? cv;
  final List<Expression?> elements;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is ArrayExpression &&
      eqList(elements, other.elements,
          (a, b) => eqOpt(a, b, (x, y) => x.eqIgnoringCv(y)));

  @override
  bool operator ==(Object other) =>
      other is ArrayExpression &&
      other.cv == cv &&
      _listsEqual(other.elements, elements);

  @override
  int get hashCode => Object.hash(cv, Object.hashAll(elements));

  @override
  String toString() => 'ArrayExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ArrayExpression',
        if (cv != null) 'cv': cv,
        'elements': [for (final e in elements) e?.toJson()],
      };

  factory ArrayExpression.fromJson(Map<String, Object?> json, [int depth = 0]) {
    final v = json['elements'];
    if (v is! List) {
      throw AstFormatException(
          'expected array elements in ArrayExpression, got \${describeJson(v)}');
    }
    return ArrayExpression(
      cv: optCv(json),
      elements: [
        for (final e in v) e == null ? null : Expression.fromJson(e, depth)
      ],
    );
  }
}

/// `{ key1: value1, ... }`. Insertion order is preserved (observable
/// via `Object.keys`).
final class ObjectExpression extends Expression {
  const ObjectExpression({this.cv, this.properties = const []});

  final CvId? cv;
  final List<ObjectMember> properties;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is ObjectExpression &&
      eqList(properties, other.properties, (a, b) => a.eqIgnoringCv(b));

  @override
  bool operator ==(Object other) =>
      other is ObjectExpression &&
      other.cv == cv &&
      _listsEqual(other.properties, properties);

  @override
  int get hashCode => Object.hash(cv, Object.hashAll(properties));

  @override
  String toString() => 'ObjectExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ObjectExpression',
        if (cv != null) 'cv': cv,
        'properties': [for (final p in properties) p.toJson()],
      };

  factory ObjectExpression.fromJson(Map<String, Object?> json,
      [int depth = 0]) {
    final v = json['properties'];
    if (v is! List) {
      throw AstFormatException(
          'expected array properties in ObjectExpression, got \${describeJson(v)}');
    }
    return ObjectExpression(
      cv: optCv(json),
      properties: [for (final e in v) ObjectMember.fromJson(e, depth)],
    );
  }
}

/// One entry of an [ObjectExpression]: a normal [Property] or an
/// object spread. Untagged on the wire: only a spread carries
/// `argument`; only a property carries `kind`/`key`/`value`.
sealed class ObjectMember {
  const ObjectMember();

  bool eqIgnoringCv(ObjectMember other);

  Map<String, Object?> toJson();

  factory ObjectMember.fromJson(Object? json, [int depth = 0]) {
    final map = asObject(json, 'ObjectMember');
    // Order mirrors serde's untagged try-order: Property first. A
    // spread is distinguishable by shape (see docs above).
    if (map.containsKey('kind')) {
      return PropertyMember(Property.fromJson(map, depth));
    }
    return SpreadMember(SpreadElement.fromJson(map, depth));
  }
}

/// A normal `k: v` / shorthand / getter / setter / method property.
final class PropertyMember extends ObjectMember {
  const PropertyMember(this.property);

  final Property property;

  @override
  bool eqIgnoringCv(ObjectMember other) =>
      other is PropertyMember && property.eqIgnoringCv(other.property);

  @override
  bool operator ==(Object other) =>
      other is PropertyMember && other.property == property;

  @override
  int get hashCode => property.hashCode;

  @override
  String toString() => 'PropertyMember($property)';

  @override
  Map<String, Object?> toJson() => property.toJson();
}

/// An object spread `...expr`. Reuses [SpreadElement].
final class SpreadMember extends ObjectMember {
  const SpreadMember(this.spread);

  final SpreadElement spread;

  @override
  bool eqIgnoringCv(ObjectMember other) =>
      other is SpreadMember && spread.eqIgnoringCv(other.spread);

  @override
  bool operator ==(Object other) =>
      other is SpreadMember && other.spread == spread;

  @override
  int get hashCode => spread.hashCode;

  @override
  String toString() => 'SpreadMember($spread)';

  @override
  Map<String, Object?> toJson() {
    final json = spread.toJson();
    json.remove('type');
    return json;
  }
}

/// One entry of an [ObjectExpression]. Carries its own
/// `"type": "Property"` tag on the wire.
final class Property {
  const Property(
      {this.cv,
      required this.kind,
      required this.key,
      required this.value,
      required this.computed,
      required this.shorthand,
      required this.method});

  final CvId? cv;
  final PropertyKind kind;
  final PropertyKey key;
  final Expression value;
  final bool computed;
  final bool shorthand;
  final bool method;

  bool eqIgnoringCv(Property other) =>
      other.kind == kind &&
      key.eqIgnoringCv(other.key) &&
      value.eqIgnoringCv(other.value) &&
      other.computed == computed &&
      other.shorthand == shorthand &&
      other.method == method;

  @override
  bool operator ==(Object other) =>
      other is Property &&
      other.cv == cv &&
      other.kind == kind &&
      other.key == key &&
      other.value == value &&
      other.computed == computed &&
      other.shorthand == shorthand &&
      other.method == method;

  @override
  int get hashCode =>
      Object.hash(cv, kind, key, value, computed, shorthand, method);

  @override
  String toString() => 'Property()';

  Map<String, Object?> toJson() => {
        'type': 'Property',
        if (cv != null) 'cv': cv,
        'kind': kind.wire,
        'key': key.toJson(),
        'value': value.toJson(),
        'computed': computed,
        'shorthand': shorthand,
        'method': method,
      };

  factory Property.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      Property(
        cv: optCv(json),
        kind: PropertyKind.fromWire(reqString(json, 'kind', 'Property')),
        key: PropertyKey.fromJson(reqField(json, 'key'), depth),
        value: reqExpr(json, 'value', 'Property', depth),
        computed: reqBool(json, 'computed', 'Property'),
        shorthand: reqBool(json, 'shorthand', 'Property'),
        method: reqBool(json, 'method', 'Property'),
      );
}

enum PropertyKind {
  init('init'),
  get('get'),
  set('set');

  const PropertyKind(this.wire);

  /// The ESTree wire string (lowercase).
  final String wire;

  static PropertyKind fromWire(String wire) {
    for (final k in PropertyKind.values) {
      if (k.wire == wire) return k;
    }
    throw AstFormatException('unknown PropertyKind: $wire');
  }
}

/// A private name — `#x`. The `name` holds the bare name without `#`.
/// Serializes under the distinct key `private_name` (not `name`) so
/// the untagged [PropertyKey] disambiguates it from [Identifier].
final class PrivateName {
  const PrivateName({this.cv, required this.name});

  final CvId? cv;
  final String name;

  bool eqIgnoringCv(PrivateName other) => other.name == name;

  @override
  bool operator ==(Object other) =>
      other is PrivateName && other.cv == cv && other.name == name;

  @override
  int get hashCode => Object.hash(cv, name);

  @override
  String toString() => 'PrivateName($name)';

  Map<String, Object?> toJson() => {
        if (cv != null) 'cv': cv,
        'private_name': name,
      };

  factory PrivateName.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      PrivateName(
        cv: optCv(json),
        name: reqString(json, 'private_name', 'PrivateName'),
      );
}

/// The key side of a [Property]. Untagged: Identifier, PrivateName
/// (via `private_name`), StringLiteral, NumericLiteral, or a computed
/// Expression, tried in that order.
sealed class PropertyKey {
  const PropertyKey();

  bool eqIgnoringCv(PropertyKey other);

  Map<String, Object?> toJson();

  factory PropertyKey.fromJson(Object? json, [int depth = 0]) {
    final map = asObject(json, 'PropertyKey');
    // Order mirrors serde's untagged try-order exactly: Identifier,
    // PrivateName, StringLiteral, NumericLiteral, Expression. The two
    // literals share the `value`/`raw` shape; serde tells them apart
    // by value type (string vs number), so do we.
    if (map.containsKey('name')) {
      return IdentifierKey(Identifier.fromJson(map, depth));
    }
    if (map.containsKey('private_name')) {
      return PrivateNameKey(PrivateName.fromJson(map, depth));
    }
    if (map.containsKey('value')) {
      final v = map['value'];
      if (v is String) {
        return StringLiteralKey(StringLiteral.fromJson(map, depth));
      }
      return NumericLiteralKey(NumericLiteral.fromJson(map, depth));
    }
    return ExpressionKey(Expression.fromJson(map, depth));
  }
}

/// An identifier property key.
final class IdentifierKey extends PropertyKey {
  const IdentifierKey(this.identifier);

  final Identifier identifier;

  @override
  bool eqIgnoringCv(PropertyKey other) =>
      other is IdentifierKey && identifier.eqIgnoringCv(other.identifier);

  @override
  bool operator ==(Object other) =>
      other is IdentifierKey && other.identifier == identifier;

  @override
  int get hashCode => identifier.hashCode;

  @override
  String toString() => 'IdentifierKey($identifier)';

  @override
  Map<String, Object?> toJson() {
    final json = identifier.toJson();
    json.remove('type');
    return json;
  }
}

/// A private-name property key (`#x`).
final class PrivateNameKey extends PropertyKey {
  const PrivateNameKey(this.name);

  final PrivateName name;

  @override
  bool eqIgnoringCv(PropertyKey other) =>
      other is PrivateNameKey && name.eqIgnoringCv(other.name);

  @override
  bool operator ==(Object other) =>
      other is PrivateNameKey && other.name == name;

  @override
  int get hashCode => name.hashCode;

  @override
  String toString() => 'PrivateNameKey($name)';

  @override
  Map<String, Object?> toJson() => name.toJson();
}

/// A string-literal property key.
final class StringLiteralKey extends PropertyKey {
  const StringLiteralKey(this.literal);

  final StringLiteral literal;

  @override
  bool eqIgnoringCv(PropertyKey other) =>
      other is StringLiteralKey && literal.eqIgnoringCv(other.literal);

  @override
  bool operator ==(Object other) =>
      other is StringLiteralKey && other.literal == literal;

  @override
  int get hashCode => literal.hashCode;

  @override
  String toString() => 'StringLiteralKey($literal)';

  @override
  Map<String, Object?> toJson() {
    final json = literal.toJson();
    json.remove('type');
    return json;
  }
}

/// A numeric-literal property key.
final class NumericLiteralKey extends PropertyKey {
  const NumericLiteralKey(this.literal);

  final NumericLiteral literal;

  @override
  bool eqIgnoringCv(PropertyKey other) =>
      other is NumericLiteralKey && literal.eqIgnoringCv(other.literal);

  @override
  bool operator ==(Object other) =>
      other is NumericLiteralKey && other.literal == literal;

  @override
  int get hashCode => literal.hashCode;

  @override
  String toString() => 'NumericLiteralKey($literal)';

  @override
  Map<String, Object?> toJson() {
    final json = literal.toJson();
    json.remove('type');
    return json;
  }
}

/// A computed (`[expr]`) property key.
final class ExpressionKey extends PropertyKey {
  const ExpressionKey(this.expression);

  final Expression expression;

  @override
  bool eqIgnoringCv(PropertyKey other) =>
      other is ExpressionKey && expression.eqIgnoringCv(other.expression);

  @override
  bool operator ==(Object other) =>
      other is ExpressionKey && other.expression == expression;

  @override
  int get hashCode => expression.hashCode;

  @override
  String toString() => 'ExpressionKey($expression)';

  @override
  Map<String, Object?> toJson() => expression.toJson();
}

/// `function (p1, p2) { body }` in value position. `id` is optional
/// (anonymous is the common case) and body-local when present.
final class FunctionExpression extends Expression {
  const FunctionExpression(
      {this.cv,
      this.id,
      this.params = const [],
      required this.body,
      required this.generator,
      required this.isAsync});

  final CvId? cv;
  final Identifier? id;
  final List<FunctionParam> params;
  final BlockStatement body;
  final bool generator;
  final bool isAsync;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is FunctionExpression &&
      eqOpt(id, other.id, (a, b) => a.eqIgnoringCv(b)) &&
      eqList(params, other.params, (a, b) => a.eqIgnoringCv(b)) &&
      body.eqIgnoringCv(other.body) &&
      other.generator == generator &&
      other.isAsync == isAsync;

  @override
  bool operator ==(Object other) =>
      other is FunctionExpression &&
      other.cv == cv &&
      other.id == id &&
      _listsEqual(other.params, params) &&
      other.body == body &&
      other.generator == generator &&
      other.isAsync == isAsync;

  @override
  int get hashCode =>
      Object.hash(cv, id, Object.hashAll(params), body, generator, isAsync);

  @override
  String toString() => 'FunctionExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'FunctionExpression',
        if (cv != null) 'cv': cv,
        if (id != null) 'id': id!.toJson()..remove('type'),
        'params': [for (final p in params) p.toJson()],
        'body': body.toJson()..remove('type'),
        'generator': generator,
        'async': isAsync,
      };

  factory FunctionExpression.fromJson(Map<String, Object?> json,
      [int depth = 0]) {
    final p = json['params'];
    if (p is! List) {
      throw AstFormatException(
          'expected array params in FunctionExpression, got \${describeJson(p)}');
    }
    return FunctionExpression(
      cv: optCv(json),
      id: json.containsKey('id') && json['id'] != null
          ? Identifier.fromJson(
              asObject(json['id'], 'FunctionExpression.id'), depth)
          : null,
      params: [for (final e in p) FunctionParam.fromJson(e, depth)],
      body: BlockStatement.fromJson(
          asObject(reqField(json, 'body'), 'FunctionExpression.body'), depth),
      generator: reqBool(json, 'generator', 'FunctionExpression'),
      isAsync: reqBool(json, 'async', 'FunctionExpression'),
    );
  }
}

/// A class expression — `class` in value position. `id` is optional
/// (anonymous); `superClass` is the optional `extends` operand.
final class ClassExpression extends Expression {
  const ClassExpression(
      {this.cv, this.id, this.superClass, this.body = const []});

  final CvId? cv;
  final Identifier? id;
  final Expression? superClass;
  final List<ClassMember> body;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is ClassExpression &&
      eqOpt(id, other.id, (a, b) => a.eqIgnoringCv(b)) &&
      eqOptExpression(superClass, other.superClass) &&
      eqList(body, other.body, (a, b) => a.eqIgnoringCv(b));

  @override
  bool operator ==(Object other) =>
      other is ClassExpression &&
      other.cv == cv &&
      other.id == id &&
      other.superClass == superClass &&
      _listsEqual(other.body, body);

  @override
  int get hashCode => Object.hash(cv, id, superClass, Object.hashAll(body));

  @override
  String toString() => 'ClassExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ClassExpression',
        if (cv != null) 'cv': cv,
        if (id != null) 'id': id!.toJson()..remove('type'),
        if (superClass != null) 'superClass': superClass!.toJson(),
        'body': [for (final m in body) m.toJson()],
      };

  factory ClassExpression.fromJson(Map<String, Object?> json, [int depth = 0]) {
    final b = json['body'];
    if (b is! List) {
      throw AstFormatException(
          'expected array body in ClassExpression, got \${describeJson(b)}');
    }
    return ClassExpression(
      cv: optCv(json),
      id: json.containsKey('id') && json['id'] != null
          ? Identifier.fromJson(
              asObject(json['id'], 'ClassExpression.id'), depth)
          : null,
      superClass: json.containsKey('superClass') && json['superClass'] != null
          ? Expression.fromJson(json['superClass'], depth)
          : null,
      body: [for (final e in b) ClassMember.fromJson(e, depth)],
    );
  }
}

/// One member of a class body. Tagged (`Method` / `Field` /
/// `StaticBlock`) on the wire.
sealed class ClassMember {
  const ClassMember();

  bool eqIgnoringCv(ClassMember other);

  Map<String, Object?> toJson();

  factory ClassMember.fromJson(Object? json, [int depth = 0]) {
    final map = asObject(json, 'ClassMember');
    final type = reqString(map, 'type', 'ClassMember');
    switch (type) {
      case 'Method':
        return MethodMember(MethodDefinition.fromJson(map, depth));
      case 'Field':
        return FieldMember(PropertyDefinition.fromJson(map, depth));
      case 'StaticBlock':
        // The block's fields ({cv?, body}) are flattened into this
        // map alongside the tag.
        return StaticBlockMember(BlockStatement.fromJson(map, depth));
      default:
        throw AstFormatException(
            'unknown ClassMember type: ${describeJson(type)}');
    }
  }
}

/// A method / accessor / constructor member.
final class MethodMember extends ClassMember {
  const MethodMember(this.method);

  final MethodDefinition method;

  @override
  bool eqIgnoringCv(ClassMember other) =>
      other is MethodMember && method.eqIgnoringCv(other.method);

  @override
  bool operator ==(Object other) =>
      other is MethodMember && other.method == method;

  @override
  int get hashCode => method.hashCode;

  @override
  String toString() => 'MethodMember($method)';

  @override
  Map<String, Object?> toJson() => {
        'type': 'Method',
        ...method.toJson(),
      };
}

/// A field member.
final class FieldMember extends ClassMember {
  const FieldMember(this.field);

  final PropertyDefinition field;

  @override
  bool eqIgnoringCv(ClassMember other) =>
      other is FieldMember && field.eqIgnoringCv(other.field);

  @override
  bool operator ==(Object other) =>
      other is FieldMember && other.field == field;

  @override
  int get hashCode => field.hashCode;

  @override
  String toString() => 'FieldMember($field)';

  @override
  Map<String, Object?> toJson() => {
        'type': 'Field',
        ...field.toJson(),
      };
}

/// A `static { … }` block member. Wraps the statement list directly.
final class StaticBlockMember extends ClassMember {
  const StaticBlockMember(this.block);

  final BlockStatement block;

  @override
  bool eqIgnoringCv(ClassMember other) =>
      other is StaticBlockMember && block.eqIgnoringCv(other.block);

  @override
  bool operator ==(Object other) =>
      other is StaticBlockMember && other.block == block;

  @override
  int get hashCode => block.hashCode;

  @override
  String toString() => 'StaticBlockMember($block)';

  @override
  Map<String, Object?> toJson() {
    final bodyJson = block.toJson();
    bodyJson.remove('type');
    return {
      'type': 'StaticBlock',
      ...bodyJson,
    };
  }
}

/// A method-like class member. Unlike an object-literal [Property]
/// it can be `static`, can be the `constructor`, and its value is
/// always a [FunctionExpression].
final class MethodDefinition {
  const MethodDefinition(
      {this.cv,
      required this.key,
      required this.kind,
      required this.value,
      required this.computed,
      required this.isStatic});

  final CvId? cv;
  final PropertyKey key;
  final MethodKind kind;
  final FunctionExpression value;
  final bool computed;
  final bool isStatic;

  bool eqIgnoringCv(MethodDefinition other) =>
      key.eqIgnoringCv(other.key) &&
      other.kind == kind &&
      value.eqIgnoringCv(other.value) &&
      other.computed == computed &&
      other.isStatic == isStatic;

  @override
  bool operator ==(Object other) =>
      other is MethodDefinition &&
      other.cv == cv &&
      other.key == key &&
      other.kind == kind &&
      other.value == value &&
      other.computed == computed &&
      other.isStatic == isStatic;

  @override
  int get hashCode => Object.hash(cv, key, kind, value, computed, isStatic);

  @override
  String toString() => 'MethodDefinition()';

  /// Bare struct (no `type` key of its own — the enclosing
  /// [ClassMember] variant supplies `"Method"`).
  Map<String, Object?> toJson() => {
        if (cv != null) 'cv': cv,
        'key': key.toJson(),
        'kind': kind.wire,
        'value': value.toJson(),
        'computed': computed,
        'static': isStatic,
      };

  factory MethodDefinition.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      MethodDefinition(
        cv: optCv(json),
        key: PropertyKey.fromJson(reqField(json, 'key'), depth),
        kind: MethodKind.fromWire(reqString(json, 'kind', 'MethodDefinition')),
        value: FunctionExpression.fromJson(
            asObject(reqField(json, 'value'), 'MethodDefinition.value'), depth),
        computed: reqBool(json, 'computed', 'MethodDefinition'),
        isStatic: reqBool(json, 'static', 'MethodDefinition'),
      );
}

/// A class field member: `x = 1;`, `y;`, `static z = 2;`.
final class PropertyDefinition {
  const PropertyDefinition(
      {this.cv,
      required this.key,
      this.value,
      required this.computed,
      required this.isStatic});

  final CvId? cv;
  final PropertyKey key;
  final Expression? value;
  final bool computed;
  final bool isStatic;

  bool eqIgnoringCv(PropertyDefinition other) =>
      key.eqIgnoringCv(other.key) &&
      eqOptExpression(value, other.value) &&
      other.computed == computed &&
      other.isStatic == isStatic;

  @override
  bool operator ==(Object other) =>
      other is PropertyDefinition &&
      other.cv == cv &&
      other.key == key &&
      other.value == value &&
      other.computed == computed &&
      other.isStatic == isStatic;

  @override
  int get hashCode => Object.hash(cv, key, value, computed, isStatic);

  @override
  String toString() => 'PropertyDefinition()';

  /// Bare struct (no `type` key of its own — the enclosing
  /// [ClassMember] variant supplies `"Field"`).
  Map<String, Object?> toJson() => {
        if (cv != null) 'cv': cv,
        'key': key.toJson(),
        if (value != null) 'value': value!.toJson(),
        'computed': computed,
        'static': isStatic,
      };

  factory PropertyDefinition.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      PropertyDefinition(
        cv: optCv(json),
        key: PropertyKey.fromJson(reqField(json, 'key'), depth),
        value: optExpr(json, 'value', depth),
        computed: reqBool(json, 'computed', 'PropertyDefinition'),
        isStatic: reqBool(json, 'static', 'PropertyDefinition'),
      );
}

enum MethodKind {
  constructor('constructor'),
  method('method'),
  get('get'),
  set('set');

  const MethodKind(this.wire);

  /// The ESTree wire string (lowercase).
  final String wire;

  static MethodKind fromWire(String wire) {
    for (final k in MethodKind.values) {
      if (k.wire == wire) return k;
    }
    throw AstFormatException('unknown MethodKind: $wire');
  }
}

/// `x => x + 1`. Always anonymous, never a generator; the body is a
/// block or a concise expression ([ArrowBody]).
final class ArrowFunctionExpression extends Expression {
  const ArrowFunctionExpression(
      {this.cv,
      this.params = const [],
      required this.body,
      required this.isAsync});

  final CvId? cv;
  final List<FunctionParam> params;
  final ArrowBody body;
  final bool isAsync;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is ArrowFunctionExpression &&
      eqList(params, other.params, (a, b) => a.eqIgnoringCv(b)) &&
      body.eqIgnoringCv(other.body) &&
      other.isAsync == isAsync;

  @override
  bool operator ==(Object other) =>
      other is ArrowFunctionExpression &&
      other.cv == cv &&
      _listsEqual(other.params, params) &&
      other.body == body &&
      other.isAsync == isAsync;

  @override
  int get hashCode => Object.hash(cv, Object.hashAll(params), body, isAsync);

  @override
  String toString() => 'ArrowFunctionExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ArrowFunctionExpression',
        if (cv != null) 'cv': cv,
        'params': [for (final p in params) p.toJson()],
        'body': body.toJson(),
        'async': isAsync,
      };

  factory ArrowFunctionExpression.fromJson(Map<String, Object?> json,
      [int depth = 0]) {
    final p = json['params'];
    if (p is! List) {
      throw AstFormatException(
          'expected array params in ArrowFunctionExpression, got \${describeJson(p)}');
    }
    return ArrowFunctionExpression(
      cv: optCv(json),
      params: [for (final e in p) FunctionParam.fromJson(e, depth)],
      body: ArrowBody.fromJson(reqField(json, 'body'), depth),
      isAsync: reqBool(json, 'async', 'ArrowFunctionExpression'),
    );
  }
}

/// The body of an [ArrowFunctionExpression]: a block or a concise
/// expression. Untagged: concise bodies carry `"type"`, block bodies
/// do not, so the shapes are unambiguous (expression arm first).
sealed class ArrowBody {
  const ArrowBody();

  bool eqIgnoringCv(ArrowBody other);

  Map<String, Object?> toJson();

  factory ArrowBody.fromJson(Object? json, [int depth = 0]) {
    final map = asObject(json, 'ArrowBody');
    if (map.containsKey('type')) {
      return ConciseBody(Expression.fromJson(map, depth));
    }
    return BlockBody(BlockStatement.fromJson(map, depth));
  }
}

/// Concise body: `x => x + 1`.
final class ConciseBody extends ArrowBody {
  const ConciseBody(this.expression);

  final Expression expression;

  @override
  bool eqIgnoringCv(ArrowBody other) =>
      other is ConciseBody && expression.eqIgnoringCv(other.expression);

  @override
  bool operator ==(Object other) =>
      other is ConciseBody && other.expression == expression;

  @override
  int get hashCode => expression.hashCode;

  @override
  String toString() => 'ConciseBody($expression)';

  @override
  Map<String, Object?> toJson() => expression.toJson();
}

/// Block body: `x => { return x + 1; }`.
final class BlockBody extends ArrowBody {
  const BlockBody(this.block);

  final BlockStatement block;

  @override
  bool eqIgnoringCv(ArrowBody other) =>
      other is BlockBody && block.eqIgnoringCv(other.block);

  @override
  bool operator ==(Object other) => other is BlockBody && other.block == block;

  @override
  int get hashCode => block.hashCode;

  @override
  String toString() => 'BlockBody($block)';

  @override
  Map<String, Object?> toJson() {
    final json = block.toJson();
    json.remove('type');
    return json;
  }
}

/// A template literal with parallel `quasis` / `expressions`
/// (`quasis.length == expressions.length + 1`).
final class TemplateLiteral extends Expression {
  const TemplateLiteral(
      {this.cv, this.quasis = const [], this.expressions = const []});

  final CvId? cv;
  final List<TemplateElement> quasis;
  final List<Expression> expressions;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is TemplateLiteral &&
      eqList(quasis, other.quasis, (a, b) => a.eqIgnoringCv(b)) &&
      eqExpressionList(expressions, other.expressions);

  @override
  bool operator ==(Object other) =>
      other is TemplateLiteral &&
      other.cv == cv &&
      _listsEqual(other.quasis, quasis) &&
      _listsEqual(other.expressions, expressions);

  @override
  int get hashCode =>
      Object.hash(cv, Object.hashAll(quasis), Object.hashAll(expressions));

  @override
  String toString() => 'TemplateLiteral()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'TemplateLiteral',
        if (cv != null) 'cv': cv,
        'quasis': [for (final q in quasis) q.toJson()],
        'expressions': [for (final e in expressions) e.toJson()],
      };

  factory TemplateLiteral.fromJson(Map<String, Object?> json, [int depth = 0]) {
    final q = json['quasis'];
    final e = json['expressions'];
    if (q is! List || e is! List) {
      throw AstFormatException(
          'expected array quasis/expressions in TemplateLiteral');
    }
    return TemplateLiteral(
      cv: optCv(json),
      quasis: [
        for (final x in q)
          TemplateElement.fromJson(asObject(x, 'TemplateElement'), depth)
      ],
      expressions: [for (final x in e) Expression.fromJson(x, depth)],
    );
  }
}

/// One fixed string segment of a [TemplateLiteral]. `raw` is verbatim
/// source; `cooked` is absent for escapes legal only in tagged
/// templates; `tail` marks the final segment.
final class TemplateElement {
  const TemplateElement(
      {this.cv, required this.raw, this.cooked, required this.tail});

  final CvId? cv;
  final String raw;
  final String? cooked;
  final bool tail;

  bool eqIgnoringCv(TemplateElement other) =>
      other.raw == raw && other.cooked == cooked && other.tail == tail;

  @override
  bool operator ==(Object other) =>
      other is TemplateElement &&
      other.cv == cv &&
      other.raw == raw &&
      other.cooked == cooked &&
      other.tail == tail;

  @override
  int get hashCode => Object.hash(cv, raw, cooked, tail);

  @override
  String toString() => 'TemplateElement($raw)';

  Map<String, Object?> toJson() => {
        if (cv != null) 'cv': cv,
        'raw': raw,
        if (cooked != null) 'cooked': cooked,
        'tail': tail,
      };

  factory TemplateElement.fromJson(Map<String, Object?> json, [int depth = 0]) {
    final c = json['cooked'];
    if (c != null && c is! String) {
      throw AstFormatException(
          'expected string cooked in TemplateElement, got \${describeJson(c)}');
    }
    return TemplateElement(
      cv: optCv(json),
      raw: reqString(json, 'raw', 'TemplateElement'),
      cooked: c as String?,
      tail: reqBool(json, 'tail', 'TemplateElement'),
    );
  }
}

/// `` tag`a${x}b` `` — a tagged template. `tag` is any function-valued
/// expression; `quasi` is the [TemplateLiteral] being tagged.
final class TaggedTemplateExpression extends Expression {
  const TaggedTemplateExpression(
      {this.cv, required this.tag, required this.quasi});

  final CvId? cv;
  final Expression tag;
  final TemplateLiteral quasi;

  @override
  bool eqIgnoringCv(Expression other) =>
      other is TaggedTemplateExpression &&
      tag.eqIgnoringCv(other.tag) &&
      quasi.eqIgnoringCv(other.quasi);

  @override
  bool operator ==(Object other) =>
      other is TaggedTemplateExpression &&
      other.cv == cv &&
      other.tag == tag &&
      other.quasi == quasi;

  @override
  int get hashCode => Object.hash(cv, tag, quasi);

  @override
  String toString() => 'TaggedTemplateExpression()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'TaggedTemplateExpression',
        if (cv != null) 'cv': cv,
        'tag': tag.toJson(),
        'quasi': quasi.toJson(),
      };

  factory TaggedTemplateExpression.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      TaggedTemplateExpression(
        cv: optCv(json),
        tag: reqExpr(json, 'tag', 'TaggedTemplateExpression', depth),
        quasi: TemplateLiteral.fromJson(
            asObject(reqField(json, 'quasi'), 'TaggedTemplateExpression.quasi'),
            depth),
      );
}

bool _listsEqual<T>(List<T> a, List<T> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}
