/// Starlark runtime values, built-in functions, and results.
///
/// A complete Starlark bytecode interpreter's runtime half: [StarlarkValue]
/// (every value that can exist during execution), [StarlarkError], all ~25
/// built-ins behind [callBuiltin], and [StarlarkResult].
library;

import 'dart:convert';

import 'float_fmt.dart';

/// A Starlark runtime value.
sealed class StarlarkValue {
  const StarlarkValue();

  /// Check if this value is truthy according to Starlark rules.
  ///
  /// Falsy values: 0, 0.0, "", [], {}, (), None, False.
  /// Everything else is truthy.
  bool get isTruthy => switch (this) {
        StarlarkNone() => false,
        StarlarkBool(value: final b) => b,
        StarlarkInt(value: final i) => i != 0,
        StarlarkFloat(value: final f) => f != 0.0,
        StarlarkString(value: final s) => s.isNotEmpty,
        StarlarkList(items: final l) => l.isNotEmpty,
        StarlarkDict(entries: final d) => d.isNotEmpty,
        StarlarkTuple(items: final t) => t.isNotEmpty,
      };

  /// Get the type name as a string (matches Starlark's type() builtin).
  String get typeName => switch (this) {
        StarlarkInt() => 'int',
        StarlarkFloat() => 'float',
        StarlarkString() => 'string',
        StarlarkBool() => 'bool',
        StarlarkNone() => 'NoneType',
        StarlarkList() => 'list',
        StarlarkDict() => 'dict',
        StarlarkTuple() => 'tuple',
      };

  /// Convert to a display string (for print()).
  String toDisplayString() => switch (this) {
        StarlarkNone() => 'None',
        StarlarkBool(value: true) => 'True',
        StarlarkBool(value: false) => 'False',
        StarlarkInt(value: final i) => '$i',
        StarlarkFloat(value: final f) => formatShortest(f),
        StarlarkString(value: final s) => s,
        StarlarkList(items: final items) =>
          '[${items.map((v) => v.toReprString()).join(', ')}]',
        StarlarkDict(entries: final entries) =>
          '{${entries.map((e) => '${e.$1.toReprString()}: ${e.$2.toReprString()}').join(', ')}}',
        StarlarkTuple(items: final items) => items.length == 1
            ? '(${items[0].toReprString()},)'
            : '(${items.map((v) => v.toReprString()).join(', ')})',
      };

  /// Convert to a repr string (with quotes around strings).
  String toReprString() => switch (this) {
        StarlarkString(value: final s) => '"$s"',
        _ => toDisplayString(),
      };

  @override
  String toString() => toDisplayString();
}

/// A Starlark integer (arbitrary precision in real Starlark, i64 here).
final class StarlarkInt extends StarlarkValue {
  const StarlarkInt(this.value);
  final int value;
  @override
  bool operator ==(Object other) =>
      other is StarlarkInt && other.value == value;
  @override
  int get hashCode => Object.hash('int', value);
}

/// A Starlark float (f64).
final class StarlarkFloat extends StarlarkValue {
  const StarlarkFloat(this.value);
  final double value;
  @override
  bool operator ==(Object other) =>
      other is StarlarkFloat && other.value == value;
  @override
  int get hashCode => Object.hash('float', value);
}

/// A Starlark string.
final class StarlarkString extends StarlarkValue {
  const StarlarkString(this.value);
  final String value;
  @override
  bool operator ==(Object other) =>
      other is StarlarkString && other.value == value;
  @override
  int get hashCode => Object.hash('str', value);
}

/// A Starlark boolean.
final class StarlarkBool extends StarlarkValue {
  const StarlarkBool(this.value);
  final bool value;
  @override
  bool operator ==(Object other) =>
      other is StarlarkBool && other.value == value;
  @override
  int get hashCode => Object.hash('bool', value);
}

/// Starlark None.
final class StarlarkNone extends StarlarkValue {
  const StarlarkNone();
  @override
  bool operator ==(Object other) => other is StarlarkNone;
  @override
  int get hashCode => 0;
}

/// A Starlark list (mutable, ordered sequence).
final class StarlarkList extends StarlarkValue {
  StarlarkList(this.items);
  final List<StarlarkValue> items;
  @override
  bool operator ==(Object other) =>
      other is StarlarkList && _valuesEqual(other.items, items);
  @override
  int get hashCode => Object.hashAll(items);
}

/// A Starlark dict (ordered key-value mapping).
final class StarlarkDict extends StarlarkValue {
  StarlarkDict(this.entries);
  final List<(StarlarkValue, StarlarkValue)> entries;
  @override
  bool operator ==(Object other) =>
      other is StarlarkDict &&
      _valuesEqual([for (final e in other.entries) e.$1],
          [for (final e in entries) e.$1]) &&
      _valuesEqual([for (final e in other.entries) e.$2],
          [for (final e in entries) e.$2]);
  @override
  int get hashCode => Object.hashAll([
        for (final e in entries) Object.hash(e.$1, e.$2),
      ]);
}

/// A Starlark tuple (immutable, ordered sequence).
final class StarlarkTuple extends StarlarkValue {
  StarlarkTuple(this.items);
  final List<StarlarkValue> items;
  @override
  bool operator ==(Object other) =>
      other is StarlarkTuple && _valuesEqual(other.items, items);
  @override
  int get hashCode => Object.hashAll(items);
}

bool _valuesEqual(List<StarlarkValue> a, List<StarlarkValue> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// Errors that can occur during Starlark execution.
sealed class StarlarkError implements Exception {
  const StarlarkError();
}

final class StarlarkTypeError extends StarlarkError {
  const StarlarkTypeError(this.message);
  final String message;
  @override
  String toString() => 'TypeError: $message';
  @override
  bool operator ==(Object other) =>
      other is StarlarkTypeError && other.message == message;
  @override
  int get hashCode => Object.hash('type', message);
}

final class StarlarkNameError extends StarlarkError {
  const StarlarkNameError(this.message);
  final String message;
  @override
  String toString() => 'NameError: $message';
  @override
  bool operator ==(Object other) =>
      other is StarlarkNameError && other.message == message;
  @override
  int get hashCode => Object.hash('name', message);
}

final class StarlarkValueError extends StarlarkError {
  const StarlarkValueError(this.message);
  final String message;
  @override
  String toString() => 'ValueError: $message';
  @override
  bool operator ==(Object other) =>
      other is StarlarkValueError && other.message == message;
  @override
  int get hashCode => Object.hash('value', message);
}

final class StarlarkIndexError extends StarlarkError {
  const StarlarkIndexError(this.message);
  final String message;
  @override
  String toString() => 'IndexError: $message';
  @override
  bool operator ==(Object other) =>
      other is StarlarkIndexError && other.message == message;
  @override
  int get hashCode => Object.hash('index', message);
}

final class StarlarkDivisionByZero extends StarlarkError {
  const StarlarkDivisionByZero();
  @override
  String toString() => 'division by zero';
  @override
  bool operator ==(Object other) => other is StarlarkDivisionByZero;
  @override
  int get hashCode => 1;
}

final class StarlarkStackUnderflow extends StarlarkError {
  const StarlarkStackUnderflow();
  @override
  String toString() => 'stack underflow';
  @override
  bool operator ==(Object other) => other is StarlarkStackUnderflow;
  @override
  int get hashCode => 2;
}

final class StarlarkMaxRecursion extends StarlarkError {
  const StarlarkMaxRecursion();
  @override
  String toString() => 'maximum recursion depth exceeded';
  @override
  bool operator ==(Object other) => other is StarlarkMaxRecursion;
  @override
  int get hashCode => 3;
}

/// Execute a built-in function by name.
///
/// Each built-in takes a list of StarlarkValues and returns a
/// StarlarkValue. Throws [StarlarkError] on failure.
StarlarkValue callBuiltin(String name, List<StarlarkValue> args) {
  switch (name) {
    case 'type':
      return _builtinType(args);
    case 'bool':
      return _builtinBool(args);
    case 'int':
      return _builtinInt(args);
    case 'float':
      return _builtinFloat(args);
    case 'str':
      return _builtinStr(args);
    case 'len':
      return _builtinLen(args);
    case 'list':
      return _builtinList(args);
    case 'dict':
      return _builtinDict(args);
    case 'tuple':
      return _builtinTuple(args);
    case 'range':
      return _builtinRange(args);
    case 'sorted':
      return _builtinSorted(args);
    case 'reversed':
      return _builtinReversed(args);
    case 'enumerate':
      return _builtinEnumerate(args);
    case 'zip':
      return _builtinZip(args);
    case 'min':
      return _builtinMin(args);
    case 'max':
      return _builtinMax(args);
    case 'abs':
      return _builtinAbs(args);
    case 'all':
      return _builtinAll(args);
    case 'any':
      return _builtinAny(args);
    case 'repr':
      return _builtinRepr(args);
    case 'print':
      return const StarlarkNone(); // Handled by PRINT opcode
    default:
      throw StarlarkNameError("name '$name' is not defined");
  }
}

/// Get names of all built-in functions.
List<String> builtinNames() => const [
      'type',
      'bool',
      'int',
      'float',
      'str',
      'len',
      'list',
      'dict',
      'tuple',
      'range',
      'sorted',
      'reversed',
      'enumerate',
      'zip',
      'min',
      'max',
      'abs',
      'all',
      'any',
      'repr',
      'print',
    ];

StarlarkValue _builtinType(List<StarlarkValue> args) {
  if (args.length != 1) {
    throw StarlarkTypeError(
        'type() takes exactly 1 argument (${args.length} given)');
  }
  return StarlarkString(args[0].typeName);
}

StarlarkValue _builtinBool(List<StarlarkValue> args) {
  if (args.length != 1) {
    throw StarlarkTypeError(
        'bool() takes exactly 1 argument (${args.length} given)');
  }
  return StarlarkBool(args[0].isTruthy);
}

StarlarkValue _builtinInt(List<StarlarkValue> args) {
  if (args.isEmpty || args.length > 2) {
    throw StarlarkTypeError(
        'int() takes 1 or 2 arguments (${args.length} given)');
  }
  switch (args[0]) {
    case StarlarkInt(value: final i):
      return StarlarkInt(i);
    case StarlarkFloat(value: final f):
      return StarlarkInt(_floatToInt(f));
    case StarlarkBool(value: final b):
      return StarlarkInt(b ? 1 : 0);
    case StarlarkString(value: final s):
      final int base;
      if (args.length == 2) {
        final b = args[1];
        if (b is! StarlarkInt) {
          throw StarlarkTypeError('int() base must be an integer');
        }
        base = b.value.toUnsigned(32);
      } else {
        base = 10;
      }
      final parsed = _parseIntRadix(s.trim(), base);
      if (parsed == null) {
        throw StarlarkValueError("invalid literal for int(): '$s'");
      }
      return StarlarkInt(parsed);
    default:
      throw StarlarkTypeError(
          "int() argument must be a string or number, not '${args[0].typeName}'");
  }
}

/// Rust's `f as i64`: truncate toward zero, saturating (NaN -> 0).
int _floatToInt(double f) {
  if (f.isNaN) return 0;
  if (f.isInfinite)
    return f.isNegative ? -9223372036854775808 : 9223372036854775807;
  if (f >= 9223372036854775808.0) return 9223372036854775807;
  if (f < -9223372036854775808.0) return -9223372036854775808;
  return f.truncate();
}

/// Rust's `i64::from_str_radix`, or `null` on any parse failure: optional
/// single leading `+`/`-`, base 2..36 digits, i64 range-checked.
///
/// A radix outside 2..=36 is a hard panic in the reference (all builds),
/// so it throws [RangeError] here rather than a catchable [StarlarkError].
int? _parseIntRadix(String s, int base) {
  if (base < 2 || base > 36) {
    throw RangeError.range(base, 2, 36, 'base',
        'int() base must be in range 2..36 (reference panics otherwise)');
  }
  var digits = s;
  var neg = false;
  if (digits.startsWith('-')) {
    neg = true;
    digits = digits.substring(1);
  } else if (digits.startsWith('+')) {
    digits = digits.substring(1);
  }
  if (digits.isEmpty) return null;
  var result = BigInt.zero;
  final limit = neg ? BigInt.one << 63 : (BigInt.one << 63) - BigInt.one;
  final bigBase = BigInt.from(base);
  for (var i = 0; i < digits.length; i++) {
    final unit = digits.codeUnitAt(i);
    var digit = -1;
    if (unit >= 0x30 && unit <= 0x39) {
      digit = unit - 0x30;
    } else if (unit >= 0x41 && unit <= 0x5a) {
      digit = unit - 0x41 + 10;
    } else if (unit >= 0x61 && unit <= 0x7a) {
      digit = unit - 0x61 + 10;
    }
    if (digit < 0 || digit >= base) return null;
    result = result * bigBase + BigInt.from(digit);
    if (result > limit) return null;
  }
  return (neg ? -result : result).toInt();
}

StarlarkValue _builtinFloat(List<StarlarkValue> args) {
  if (args.length != 1) {
    throw StarlarkTypeError(
        'float() takes exactly 1 argument (${args.length} given)');
  }
  switch (args[0]) {
    case StarlarkInt(value: final i):
      return StarlarkFloat(i.toDouble());
    case StarlarkFloat(value: final f):
      return StarlarkFloat(f);
    case StarlarkString(value: final s):
      final parsed = _parseFloat(s.trim());
      if (parsed == null) {
        throw StarlarkValueError("could not convert string to float: '$s'");
      }
      return StarlarkFloat(parsed);
    default:
      throw StarlarkTypeError(
          "float() argument must be a string or number, not '${args[0].typeName}'");
  }
}

/// Rust's `str::parse::<f64>`: full float grammar plus
/// case-insensitive `inf`/`infinity`/`nan` spellings (which Dart's own
/// `double.parse` rejects).
double? _parseFloat(String s) {
  switch (s.toLowerCase()) {
    case 'inf':
    case '+inf':
    case 'infinity':
    case '+infinity':
      return double.infinity;
    case '-inf':
    case '-infinity':
      return double.negativeInfinity;
    case 'nan':
    case '+nan':
    case '-nan':
      return double.nan;
  }
  return double.tryParse(s);
}

StarlarkValue _builtinStr(List<StarlarkValue> args) {
  if (args.length != 1) {
    throw StarlarkTypeError(
        'str() takes exactly 1 argument (${args.length} given)');
  }
  return StarlarkString(args[0].toDisplayString());
}

StarlarkValue _builtinLen(List<StarlarkValue> args) {
  if (args.length != 1) {
    throw StarlarkTypeError(
        'len() takes exactly 1 argument (${args.length} given)');
  }
  switch (args[0]) {
    // Byte length, like Rust's `str::len()` (not UTF-16 units).
    case StarlarkString(value: final s):
      return StarlarkInt(utf8.encode(s).length);
    case StarlarkList(items: final l):
      return StarlarkInt(l.length);
    case StarlarkDict(entries: final d):
      return StarlarkInt(d.length);
    case StarlarkTuple(items: final t):
      return StarlarkInt(t.length);
    default:
      throw StarlarkTypeError(
          "object of type '${args[0].typeName}' has no len()");
  }
}

StarlarkValue _builtinList(List<StarlarkValue> args) {
  if (args.isEmpty) return StarlarkList([]);
  if (args.length != 1) {
    throw StarlarkTypeError(
        'list() takes at most 1 argument (${args.length} given)');
  }
  switch (args[0]) {
    case StarlarkList(items: final l):
      return StarlarkList(List.of(l));
    case StarlarkTuple(items: final t):
      return StarlarkList(List.of(t));
    case StarlarkString(value: final s):
      return StarlarkList(
          [for (final r in s.runes) StarlarkString(String.fromCharCode(r))]);
    default:
      throw StarlarkTypeError('list() argument must be an iterable');
  }
}

StarlarkValue _builtinDict(List<StarlarkValue> args) {
  if (args.isEmpty) return StarlarkDict([]);
  throw StarlarkTypeError('dict() with arguments not yet supported');
}

StarlarkValue _builtinTuple(List<StarlarkValue> args) {
  if (args.isEmpty) return StarlarkTuple([]);
  if (args.length != 1) {
    throw StarlarkTypeError(
        'tuple() takes at most 1 argument (${args.length} given)');
  }
  switch (args[0]) {
    case StarlarkList(items: final l):
      return StarlarkTuple(List.of(l));
    case StarlarkTuple(items: final t):
      return StarlarkTuple(List.of(t));
    default:
      throw StarlarkTypeError('tuple() argument must be an iterable');
  }
}

StarlarkValue _builtinRange(List<StarlarkValue> args) {
  final int start;
  final int stop;
  final int step;
  switch (args.length) {
    case 1:
      if (args[0] is! StarlarkInt) {
        throw StarlarkTypeError('range() argument must be int');
      }
      start = 0;
      stop = (args[0] as StarlarkInt).value;
      step = 1;
    case 2:
      if (args[0] is! StarlarkInt || args[1] is! StarlarkInt) {
        throw StarlarkTypeError('range() arguments must be int');
      }
      start = (args[0] as StarlarkInt).value;
      stop = (args[1] as StarlarkInt).value;
      step = 1;
    case 3:
      if (args[0] is! StarlarkInt ||
          args[1] is! StarlarkInt ||
          args[2] is! StarlarkInt) {
        throw StarlarkTypeError('range() arguments must be int');
      }
      start = (args[0] as StarlarkInt).value;
      stop = (args[1] as StarlarkInt).value;
      step = (args[2] as StarlarkInt).value;
    default:
      throw StarlarkTypeError(
          'range() takes 1 to 3 arguments (${args.length} given)');
  }
  final result = <StarlarkValue>[];
  var val = start;
  if (step > 0) {
    while (val < stop) {
      result.add(StarlarkInt(val));
      val += step;
    }
  } else if (step < 0) {
    while (val > stop) {
      result.add(StarlarkInt(val));
      val += step;
    }
  }
  return StarlarkList(result);
}

int _compareValues(StarlarkValue a, StarlarkValue b) {
  if (a is StarlarkInt && b is StarlarkInt) {
    return a.value.compareTo(b.value);
  }
  if (a is StarlarkFloat && b is StarlarkFloat) {
    if (a.value < b.value) return -1;
    if (a.value > b.value) return 1;
    return 0; // NaN compares Equal, like `partial_cmp.unwrap_or(Equal)`
  }
  if (a is StarlarkString && b is StarlarkString) {
    return a.value.compareTo(b.value);
  }
  return 0;
}

StarlarkValue _builtinSorted(List<StarlarkValue> args) {
  if (args.isEmpty || args.length > 2) {
    throw StarlarkTypeError(
        'sorted() takes 1 or 2 arguments (${args.length} given)');
  }
  final List<StarlarkValue> items;
  switch (args[0]) {
    case StarlarkList(items: final l):
      items = List.of(l);
    case StarlarkTuple(items: final t):
      items = List.of(t);
    default:
      throw StarlarkTypeError('sorted() argument must be iterable');
  }
  final reverse = args.length > 1 && args[1].isTruthy;
  // Stable sort (decorate with index): Dart's own sort is not
  // guaranteed stable, but the reference's is.
  final decorated = [
    for (var i = 0; i < items.length; i++) (items[i], i),
  ];
  decorated.sort((a, b) {
    final c = _compareValues(a.$1, b.$1);
    return c != 0 ? c : a.$2.compareTo(b.$2);
  });
  final sortedItems = [for (final d in decorated) d.$1];
  if (reverse) {
    return StarlarkList(sortedItems.reversed.toList());
  }
  return StarlarkList(sortedItems);
}

StarlarkValue _builtinReversed(List<StarlarkValue> args) {
  if (args.length != 1) {
    throw StarlarkTypeError(
        'reversed() takes exactly 1 argument (${args.length} given)');
  }
  switch (args[0]) {
    case StarlarkList(items: final l):
      return StarlarkList(l.reversed.toList());
    case StarlarkTuple(items: final t):
      return StarlarkList(t.reversed.toList());
    default:
      throw StarlarkTypeError('reversed() argument must be a sequence');
  }
}

StarlarkValue _builtinEnumerate(List<StarlarkValue> args) {
  if (args.isEmpty || args.length > 2) {
    throw StarlarkTypeError(
        'enumerate() takes 1 or 2 arguments (${args.length} given)');
  }
  var start = 0;
  if (args.length > 1 && args[1] is StarlarkInt) {
    start = (args[1] as StarlarkInt).value;
  }
  final List<StarlarkValue> items;
  switch (args[0]) {
    case StarlarkList(items: final l):
      items = List.of(l);
    case StarlarkTuple(items: final t):
      items = List.of(t);
    default:
      throw StarlarkTypeError('enumerate() argument must be iterable');
  }
  return StarlarkList([
    for (var i = 0; i < items.length; i++)
      StarlarkTuple([StarlarkInt(start + i), items[i]]),
  ]);
}

StarlarkValue _builtinZip(List<StarlarkValue> args) {
  final iterables = <List<StarlarkValue>>[];
  for (final arg in args) {
    switch (arg) {
      case StarlarkList(items: final l):
        iterables.add(List.of(l));
      case StarlarkTuple(items: final t):
        iterables.add(List.of(t));
      default:
        throw StarlarkTypeError('zip() argument must be iterable');
    }
  }
  if (iterables.isEmpty) return StarlarkList([]);
  var minLen = iterables.first.length;
  for (final l in iterables.skip(1)) {
    if (l.length < minLen) minLen = l.length;
  }
  return StarlarkList([
    for (var i = 0; i < minLen; i++)
      StarlarkTuple([for (final l in iterables) l[i]]),
  ]);
}

StarlarkValue _builtinMin(List<StarlarkValue> args) {
  final List<StarlarkValue> items;
  if (args.length == 1) {
    switch (args[0]) {
      case StarlarkList(items: final l):
        items = List.of(l);
      case StarlarkTuple(items: final t):
        items = List.of(t);
      default:
        throw StarlarkTypeError('min() argument must be iterable');
    }
  } else {
    items = args;
  }
  if (items.isEmpty) {
    throw StarlarkValueError('min() arg is an empty sequence');
  }
  var minVal = items[0];
  for (final item in items.skip(1)) {
    if (minVal is StarlarkInt && item is StarlarkInt) {
      if (item.value < minVal.value) minVal = item;
    } else if (minVal is StarlarkFloat && item is StarlarkFloat) {
      if (item.value < minVal.value) minVal = item;
    }
  }
  return minVal;
}

StarlarkValue _builtinMax(List<StarlarkValue> args) {
  final List<StarlarkValue> items;
  if (args.length == 1) {
    switch (args[0]) {
      case StarlarkList(items: final l):
        items = List.of(l);
      case StarlarkTuple(items: final t):
        items = List.of(t);
      default:
        throw StarlarkTypeError('max() argument must be iterable');
    }
  } else {
    items = args;
  }
  if (items.isEmpty) {
    throw StarlarkValueError('max() arg is an empty sequence');
  }
  var maxVal = items[0];
  for (final item in items.skip(1)) {
    if (maxVal is StarlarkInt && item is StarlarkInt) {
      if (item.value > maxVal.value) maxVal = item;
    } else if (maxVal is StarlarkFloat && item is StarlarkFloat) {
      if (item.value > maxVal.value) maxVal = item;
    }
  }
  return maxVal;
}

StarlarkValue _builtinAbs(List<StarlarkValue> args) {
  if (args.length != 1) {
    throw StarlarkTypeError(
        'abs() takes exactly 1 argument (${args.length} given)');
  }
  switch (args[0]) {
    case StarlarkInt(value: final i):
      return StarlarkInt(i.abs());
    case StarlarkFloat(value: final f):
      return StarlarkFloat(f.abs());
    default:
      throw StarlarkTypeError(
          "bad operand type for abs(): '${args[0].typeName}'");
  }
}

StarlarkValue _builtinAll(List<StarlarkValue> args) {
  if (args.length != 1) {
    throw StarlarkTypeError(
        'all() takes exactly 1 argument (${args.length} given)');
  }
  switch (args[0]) {
    case StarlarkList(items: final l):
      return StarlarkBool(l.every((v) => v.isTruthy));
    case StarlarkTuple(items: final t):
      return StarlarkBool(t.every((v) => v.isTruthy));
    default:
      throw StarlarkTypeError('all() argument must be iterable');
  }
}

StarlarkValue _builtinAny(List<StarlarkValue> args) {
  if (args.length != 1) {
    throw StarlarkTypeError(
        'any() takes exactly 1 argument (${args.length} given)');
  }
  switch (args[0]) {
    case StarlarkList(items: final l):
      return StarlarkBool(l.any((v) => v.isTruthy));
    case StarlarkTuple(items: final t):
      return StarlarkBool(t.any((v) => v.isTruthy));
    default:
      throw StarlarkTypeError('any() argument must be iterable');
  }
}

StarlarkValue _builtinRepr(List<StarlarkValue> args) {
  if (args.length != 1) {
    throw StarlarkTypeError(
        'repr() takes exactly 1 argument (${args.length} given)');
  }
  return StarlarkString(args[0].toReprString());
}

/// The result of executing a Starlark program.
class StarlarkResult {
  StarlarkResult({Map<String, StarlarkValue>? variables, List<String>? output})
      : variables = variables ?? {},
        output = output ?? [];

  /// Final variable state after execution.
  final Map<String, StarlarkValue> variables;

  /// Captured print output, one entry per print() call.
  final List<String> output;
}
