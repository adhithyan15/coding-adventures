import 'dart:collection';

import 'errors.dart';

bool _listEquals<T>(List<T> a, List<T> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _mapEquals(Map<String, JsonValue> a, Map<String, JsonValue> b) {
  if (a.length != b.length) return false;
  final iterA = a.entries.iterator;
  final iterB = b.entries.iterator;
  while (iterA.moveNext() && iterB.moveNext()) {
    if (iterA.current.key != iterB.current.key ||
        iterA.current.value != iterB.current.value) {
      return false;
    }
  }
  return true;
}

/// Closed sealed representation of the 6 RFC 8259 JSON value types.
sealed class JsonValue {
  const JsonValue();
}

/// JSON `null` singleton value.
final class JsonNull extends JsonValue {
  const JsonNull._();

  /// Canonical singleton `null` instance.
  static const JsonNull instance = JsonNull._();

  @override
  bool operator ==(Object other) => other is JsonNull;

  @override
  int get hashCode => runtimeType.hashCode;

  @override
  String toString() => 'null';
}

/// JSON boolean value (`true` or `false`).
final class JsonBool extends JsonValue {
  const JsonBool._(this.value);

  /// Canonical `true` instance.
  static const JsonBool trueValue = JsonBool._(true);

  /// Canonical `false` instance.
  static const JsonBool falseValue = JsonBool._(false);

  /// Returns the canonical [JsonBool] instance for [value].
  factory JsonBool.of(bool value) => value ? trueValue : falseValue;

  final bool value;

  @override
  bool operator ==(Object other) =>
      identical(this, other) || other is JsonBool && other.value == value;

  @override
  int get hashCode => Object.hash(JsonBool, value);

  @override
  String toString() => value ? 'true' : 'false';
}

/// Numeric discriminant preserving `int`, `BigInt`, and `double` (`1 != 1.0`).
enum JsonNumberKind { integer, bigInteger, decimal }

/// JSON numeric value preserving integer vs big-integer vs decimal identity.
final class JsonNumber extends JsonValue {
  const JsonNumber._(this.kind, this._value);

  /// Creates an exact 64-bit integer JSON number.
  const JsonNumber.integer(int value) : this._(JsonNumberKind.integer, value);

  /// Creates an arbitrary-precision integer JSON number.
  const JsonNumber.bigInteger(BigInt value)
      : this._(JsonNumberKind.bigInteger, value);

  /// Creates a finite IEEE-754 decimal JSON number.
  factory JsonNumber.decimal(double value) {
    if (!value.isFinite) {
      throw const JsonValueException.invalidNumber();
    }
    return JsonNumber._(JsonNumberKind.decimal, value);
  }

  /// Creates a decimal JSON number without pre-checking finiteness.
  ///
  /// Intended exclusively for negative testing of serializer rejection paths.
  const JsonNumber.rawDecimal(double value)
      : this._(JsonNumberKind.decimal, value);

  final JsonNumberKind kind;
  final Object _value;

  /// Whether this number is stored as an exact integer (`int` or `BigInt`).
  bool get isInteger =>
      kind == JsonNumberKind.integer || kind == JsonNumberKind.bigInteger;

  /// Underlying numeric value (`int`, `BigInt`, or `double`).
  Object get value => _value;

  /// Returns the integer value when [kind] is [JsonNumberKind.integer].
  int get intValue => _value as int;

  /// Returns the [BigInt] value when [kind] is [JsonNumberKind.bigInteger].
  BigInt get bigIntValue => _value as BigInt;

  /// Returns the [double] value when [kind] is [JsonNumberKind.decimal].
  double get doubleValue => _value as double;

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is JsonNumber && other.kind == kind && other._value == _value;

  @override
  int get hashCode => Object.hash(JsonNumber, kind, _value);

  @override
  String toString() => _value.toString();
}

/// JSON string value.
final class JsonString extends JsonValue {
  const JsonString(this.value);

  final String value;

  @override
  bool operator ==(Object other) =>
      identical(this, other) || other is JsonString && other.value == value;

  @override
  int get hashCode => Object.hash(JsonString, value);

  @override
  String toString() => value;
}

/// Immutable ordered JSON array value.
final class JsonArray extends JsonValue {
  JsonArray([Iterable<JsonValue> elements = const <JsonValue>[]])
      : elements = List<JsonValue>.unmodifiable(elements);

  final List<JsonValue> elements;

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is JsonArray && _listEquals(other.elements, elements);

  @override
  int get hashCode => Object.hash(JsonArray, Object.hashAll(elements));
}

/// Immutable insertion-ordered JSON object value.
final class JsonObject extends JsonValue {
  JsonObject([Map<String, JsonValue> pairs = const <String, JsonValue>{}])
      : pairs = Map<String, JsonValue>.unmodifiable(
          LinkedHashMap<String, JsonValue>.from(pairs),
        );

  final Map<String, JsonValue> pairs;

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is JsonObject && _mapEquals(other.pairs, pairs);

  @override
  int get hashCode => Object.hash(
        JsonObject,
        Object.hashAll(pairs.entries.map((e) => Object.hash(e.key, e.value))),
      );
}
