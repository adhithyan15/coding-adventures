/// Unit tests for Level 1 `expect(...)` matchers and `.not` negation.
library;

import 'dart:typed_data';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:test/test.dart' hide expect;

void main() {
  group('Level 1 expect() matchers', () {
    test(
        'toBe supports Object.is semantics (NaN == NaN, -0.0 != +0.0, int != double)',
        () {
      expect(42).toBe(42);
      expect('hi').toBe('hi');
      expect(BigInt.from(99)).toBe(BigInt.from(99));
      expect(double.nan).toBe(double.nan);
      expect(-0.0).not.toBe(0.0);
      expect(1).not.toBe(1.0);
      expect(() => expect(1).toBe(2)).toThrow(BootstrapAssertionError);
      expect(() => expect(1).not.toBe(1)).toThrow('not expected');
    });

    test(
        'toEqual and toStrictEqual handle structural equality and runtime types',
        () {
      expect({
        'a': 1,
        'b': [2, 3]
      }).toEqual({
        'b': [2, 3],
        'a': 1
      });
      expect(Uint8List.fromList([1, 2])).toEqual(Uint8List.fromList([1, 2]));
      expect(Uint8List.fromList([1, 2])).not.toEqual([1, 2]);
      expect(const [1, 2]).toStrictEqual([1, 2]);
      expect({'a': 1}).toStrictEqual({'a': 1});
      expect(1).not.toStrictEqual(1.0);
      expect([1]).not.toStrictEqual([1, 2]);
      expect([1]).not.toStrictEqual([1.0]);
      expect({'a': 1}).not.toStrictEqual({'a': 1.0});
    });

    test('truthy, falsy, null, instanceOf, NaN', () {
      expect(true).toBeTruthy();
      expect(1).not.toBeTruthy();
      expect(false).toBeFalsy();
      expect(0).not.toBeFalsy();
      expect(null).toBeNull();
      expect(1).not.toBeNull();
      expect(StateError('x')).toBeInstanceOf<StateError>();
      expect('x').not.toBeInstanceOf<int>();
      expect(double.nan).toBeNaN();
      expect(1).not.toBeNaN();
      expect(1.0).not.toBeNaN();
    });

    test('ordering and toBeCloseTo', () {
      expect(5).toBeGreaterThan(3);
      expect(5).toBeGreaterThanOrEqual(5);
      expect(3).toBeLessThan(5);
      expect(3).toBeLessThanOrEqual(3);
      expect(BigInt.from(10)).toBeGreaterThan(5);
      expect(5).toBeLessThan(BigInt.from(10));
      expect(BigInt.from(10)).toBeGreaterThan(BigInt.from(9));
      expect(2.5).toBeGreaterThan(BigInt.two);
      expect(BigInt.two).toBeLessThan(2.5);
      expect('b').toBeGreaterThan('a');
      expect(double.nan).not.toBeGreaterThan(0);
      expect('1').not.toBeLessThan(2);

      expect(0.1 + 0.2).toBeCloseTo(0.3, 5);
      expect(1.0).not.toBeCloseTo(2.0);
      expect(double.nan).not.toBeCloseTo(0.0);
    });

    test('toContain and toHaveLength', () {
      expect('hello world').toContain('world');
      expect('hello').not.toContain('xyz');
      expect([1, 2, 3]).toContain(2);
      expect([1, 2]).not.toContain(9);
      expect({'k': 1}).toContain('k');
      expect({'k': 1}).not.toContain('missing');
      expect(42).not.toContain(4);

      expect('abc').toHaveLength(3);
      expect([1, 2]).toHaveLength(2);
      expect({'a': 1}).toHaveLength(1);
      expect(123).not.toHaveLength(3);
    });

    test(
        'toThrow matches message substrings, RegExp, Type, objects, and non-throwing functions',
        () {
      expect(() => throw StateError('boom')).toThrow();
      expect(() => throw StateError('boom')).toThrow('boom');
      expect(() => throw StateError('boom 42')).toThrow(RegExp(r'boom \d+'));
      expect(() => throw StateError('boom')).toThrow(StateError);
      expect(() => throw 'sentinel').toThrow('sentinel');
      expect(() {}).not.toThrow();
      expect(() => expect(() {}).toThrow('anything'))
          .toThrow(BootstrapAssertionError);
      expect(() => expect(() => throw StateError('x')).toThrow(ArgumentError))
          .toThrow(BootstrapAssertionError);
      expect(() => expect(() => throw 'a').toThrow('b'))
          .toThrow(BootstrapAssertionError);
      expect(() => expect(42).toThrow()).toThrow('requires a zero-argument');

      final err = BootstrapAssertionError('msg', 1, 2, 'toBe');
      expect(err.toString()).toBe('AssertionError: msg');
      expect(err.actual).toBe(1);
      expect(err.expected).toBe(2);
      expect(err.operatorName).toBe('toBe');
    });
  });
}
