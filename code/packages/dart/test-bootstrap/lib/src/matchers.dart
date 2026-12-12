/// Level 1 Jest/Vitest-style assertion matchers built on TF01 deep equality.
///
/// [expect] constructs an [Expectation] wrapping an actual value, supporting
/// `.not` negation and throwing [BootstrapAssertionError] (which extends
/// Dart's `AssertionError`) on failure.
library;

import 'dart:math' as math;

import 'verdict.dart';

/// Error thrown when a Level 1 [expect] assertion fails.
class BootstrapAssertionError extends AssertionError {
  /// Value passed to [expect].
  final Object? actual;

  /// Expected value (when applicable).
  final Object? expected;

  /// Matcher name (e.g. `'toEqual'`).
  final String? operatorName;

  /// Creates an assertion failure.
  BootstrapAssertionError(
    String super.message, [
    this.actual,
    this.expected,
    this.operatorName,
  ]);

  @override
  String toString() => 'AssertionError: $message';
}

/// Outcome of a single matcher evaluation before `.not` inversion.
class MatcherResult {
  /// Whether the unnegated condition held.
  final bool pass;

  /// Failure description (prefixed with `'not '` when negated).
  final String message;

  /// Actual value under test.
  final Object? actual;

  /// Expected value.
  final Object? expected;

  /// Matcher name.
  final String? operatorName;

  /// Creates a [MatcherResult].
  const MatcherResult({
    required this.pass,
    required this.message,
    this.actual,
    this.expected,
    this.operatorName,
  });
}

bool _sameValue(Object? a, Object? b) {
  if (a is double && b is double) {
    if (a.isNaN && b.isNaN) return true;
    if (a == 0 && b == 0) return a.isNegative == b.isNegative;
    return a == b;
  }
  if (a is double || b is double) return false;
  if (a is String && b is String) return a == b;
  if (a is BigInt && b is BigInt) return a == b;
  return identical(a, b);
}

int? _compareValues(Object? a, Object? e) {
  if ((a is double && a.isNaN) || (e is double && e.isNaN)) return null;
  if (a is num && e is num) return a.compareTo(e);
  if (a is BigInt && e is BigInt) return a.compareTo(e);
  if (a is int && e is BigInt) return BigInt.from(a).compareTo(e);
  if (a is BigInt && e is int) return a.compareTo(BigInt.from(e));
  if (a is double && e is BigInt) return a.compareTo(e.toDouble());
  if (a is BigInt && e is double) return a.toDouble().compareTo(e);
  if (a is String && e is String) return a.compareTo(e);
  return null;
}

bool _sameRuntimeKind(Object? a, Object? b) {
  if (identical(a, b)) return true;
  if (a == null || b == null) return a == null && b == null;
  if (a is List && b is List) {
    if (a.length != b.length) return false;
    for (var i = 0; i < a.length; i++) {
      if (!_sameRuntimeKind(a[i], b[i])) return false;
    }
    return true;
  }
  if (a is Map && b is Map) {
    if (a.runtimeType != b.runtimeType) return false;
    for (final entry in a.entries) {
      if (b.containsKey(entry.key) &&
          !_sameRuntimeKind(entry.value, b[entry.key])) {
        return false;
      }
    }
    return true;
  }
  return a.runtimeType == b.runtimeType;
}

/// Fluent expectation wrapper supporting synchronous matchers and `.not`.
class Expectation<T> {
  /// The actual value passed to [expect].
  final T actual;
  final bool _isNot;

  /// Creates an [Expectation] for [actual].
  const Expectation(this.actual, [this._isNot = false]);

  /// Returns an inverted expectation whose matchers negate their pass condition.
  Expectation<T> get not => Expectation<T>(actual, !_isNot);

  /// Evaluates [result], applying `.not` inversion and throwing
  /// [BootstrapAssertionError] on failure.
  void assertResult(MatcherResult result) {
    final passed = _isNot ? !result.pass : result.pass;
    if (!passed) {
      final msg = _isNot ? 'not ${result.message}' : result.message;
      throw BootstrapAssertionError(
        msg,
        result.actual,
        result.expected,
        result.operatorName,
      );
    }
  }

  /// Checks strict identity (`Object.is` semantics: NaN == NaN, -0.0 != +0.0).
  void toBe(Object? expected) {
    assertResult(
      MatcherResult(
        pass: _sameValue(actual, expected),
        message: 'expected $actual to be $expected',
        actual: actual,
        expected: expected,
        operatorName: 'toBe',
      ),
    );
  }

  /// Checks TF01 structural and bit-exact deep equality via `valuesEqual`.
  void toEqual(Object? expected) {
    final aVal = toValue(actual);
    final eVal = toValue(expected);
    assertResult(
      MatcherResult(
        pass: valuesEqual(aVal, eVal),
        message: 'expected ${encodeValue(aVal)} to equal ${encodeValue(eVal)}',
        actual: actual,
        expected: expected,
        operatorName: 'toEqual',
      ),
    );
  }

  /// Checks structural deep equality plus runtime type compatibility.
  void toStrictEqual(Object? expected) {
    final aVal = toValue(actual);
    final eVal = toValue(expected);
    final pass = valuesEqual(aVal, eVal) && _sameRuntimeKind(actual, expected);
    assertResult(
      MatcherResult(
        pass: pass,
        message:
            'expected ${encodeValue(aVal)} to strictly equal ${encodeValue(eVal)}',
        actual: actual,
        expected: expected,
        operatorName: 'toStrictEqual',
      ),
    );
  }

  /// Checks that [actual] is literally `true`.
  void toBeTruthy() {
    assertResult(
      MatcherResult(
        pass: actual == true,
        message: 'expected $actual to be truthy',
        actual: actual,
        expected: true,
        operatorName: 'toBeTruthy',
      ),
    );
  }

  /// Checks that [actual] is literally `false`.
  void toBeFalsy() {
    assertResult(
      MatcherResult(
        pass: actual == false,
        message: 'expected $actual to be falsy',
        actual: actual,
        expected: false,
        operatorName: 'toBeFalsy',
      ),
    );
  }

  /// Checks that [actual] is `null`.
  void toBeNull() {
    assertResult(
      MatcherResult(
        pass: actual == null,
        message: 'expected $actual to be null',
        actual: actual,
        expected: null,
        operatorName: 'toBeNull',
      ),
    );
  }

  /// Checks that [actual] is an instance of [E].
  void toBeInstanceOf<E>() {
    assertResult(
      MatcherResult(
        pass: actual is E,
        message: 'expected $actual to be instance of $E',
        actual: actual,
        expected: E,
        operatorName: 'toBeInstanceOf',
      ),
    );
  }

  /// Checks that [actual] is a `double` with `isNaN == true`.
  void toBeNaN() {
    final val = actual;
    assertResult(
      MatcherResult(
        pass: val is double && val.isNaN,
        message: 'expected $actual to be NaN',
        actual: actual,
        operatorName: 'toBeNaN',
      ),
    );
  }

  /// Checks `actual > expected` across numeric or string types.
  void toBeGreaterThan(Object expected) {
    final cmp = _compareValues(actual, expected);
    assertResult(
      MatcherResult(
        pass: cmp != null && cmp > 0,
        message: 'expected $actual > $expected',
        actual: actual,
        expected: expected,
        operatorName: 'toBeGreaterThan',
      ),
    );
  }

  /// Checks `actual >= expected` across numeric or string types.
  void toBeGreaterThanOrEqual(Object expected) {
    final cmp = _compareValues(actual, expected);
    assertResult(
      MatcherResult(
        pass: cmp != null && cmp >= 0,
        message: 'expected $actual >= $expected',
        actual: actual,
        expected: expected,
        operatorName: 'toBeGreaterThanOrEqual',
      ),
    );
  }

  /// Checks `actual < expected` across numeric or string types.
  void toBeLessThan(Object expected) {
    final cmp = _compareValues(actual, expected);
    assertResult(
      MatcherResult(
        pass: cmp != null && cmp < 0,
        message: 'expected $actual < $expected',
        actual: actual,
        expected: expected,
        operatorName: 'toBeLessThan',
      ),
    );
  }

  /// Checks `actual <= expected` across numeric or string types.
  void toBeLessThanOrEqual(Object expected) {
    final cmp = _compareValues(actual, expected);
    assertResult(
      MatcherResult(
        pass: cmp != null && cmp <= 0,
        message: 'expected $actual <= $expected',
        actual: actual,
        expected: expected,
        operatorName: 'toBeLessThanOrEqual',
      ),
    );
  }

  /// Checks `|(actual as num) - expected| < 10^-precision / 2`.
  void toBeCloseTo(num expected, [int precision = 2]) {
    final tolerance = math.pow(10, -precision) / 2;
    final val = actual;
    final pass = val is num &&
        !val.isNaN &&
        !expected.isNaN &&
        (val - expected).abs() < tolerance;
    assertResult(
      MatcherResult(
        pass: pass,
        message:
            'expected $actual to be close to $expected within tolerance $tolerance',
        actual: actual,
        expected: expected,
        operatorName: 'toBeCloseTo',
      ),
    );
  }

  /// Checks substring inclusion (`String`) or deep-equal membership (`Iterable`, `Map` keys).
  void toContain(Object? item) {
    var pass = false;
    final val = actual;
    if (val is String && item is String) {
      pass = val.contains(item);
    } else if (val is Iterable) {
      final itemVal = toValue(item);
      pass = val.any((element) => valuesEqual(toValue(element), itemVal));
    } else if (val is Map) {
      final itemVal = toValue(item);
      pass = val.keys.any((key) => valuesEqual(toValue(key), itemVal));
    }
    assertResult(
      MatcherResult(
        pass: pass,
        message: 'expected collection to contain $item',
        actual: actual,
        expected: item,
        operatorName: 'toContain',
      ),
    );
  }

  /// Checks length equality for [String], [Iterable], or [Map].
  void toHaveLength(int expectedLength) {
    final val = actual;
    int? actualLen;
    if (val is String) {
      actualLen = val.length;
    } else if (val is Iterable) {
      actualLen = val.length;
    } else if (val is Map) {
      actualLen = val.length;
    }
    assertResult(
      MatcherResult(
        pass: actualLen == expectedLength,
        message: 'expected length $expectedLength, got $actualLen',
        actual: actualLen,
        expected: expectedLength,
        operatorName: 'toHaveLength',
      ),
    );
  }

  /// Invokes a zero-argument function and checks that it throws.
  ///
  /// [expected] may be:
  /// - `null`: any thrown error or exception passes
  /// - `String`: error's `toString()` contains [expected]
  /// - `RegExp`: error's `toString()` matches [expected]
  /// - `Type`: thrown object's `runtimeType == expected`
  /// - any other object: `caught == expected`
  void toThrow([Object? expected]) {
    final fn = actual;
    if (fn is! void Function()) {
      throw BootstrapAssertionError(
        'toThrow() requires a zero-argument function',
        actual,
        expected,
        'toThrow',
      );
    }

    var threw = false;
    Object? caught;
    try {
      fn();
    } catch (err) {
      threw = true;
      caught = err;
    }

    if (!threw) {
      assertResult(
        MatcherResult(
          pass: false,
          message: 'expected function to throw, but it returned normally',
          actual: actual,
          expected: expected,
          operatorName: 'toThrow',
        ),
      );
      return;
    }

    if (expected == null) {
      assertResult(
        const MatcherResult(
          pass: true,
          message: 'function threw',
          operatorName: 'toThrow',
        ),
      );
      return;
    }

    final text = caught.toString();
    final bool pass;
    if (expected is String) {
      pass = text.contains(expected);
    } else if (expected is RegExp) {
      pass = expected.hasMatch(text);
    } else if (expected is Type) {
      pass = caught.runtimeType == expected;
    } else {
      pass = caught == expected;
    }
    assertResult(
      MatcherResult(
        pass: pass,
        message: 'expected error matching $expected, got $text',
        actual: caught,
        expected: expected,
        operatorName: 'toThrow',
      ),
    );
  }
}

/// Entry point for Level 1 assertion chains.
Expectation<T> expect<T>(T actual) => Expectation<T>(actual);
