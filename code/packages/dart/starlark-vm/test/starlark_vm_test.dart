/// Mirror of the reference `starlark-vm` test module.
library;

import 'dart:math';
import 'dart:typed_data';

import 'package:coding_adventures_starlark_vm/starlark_vm.dart';
import 'package:test/test.dart';

/// A float from raw IEEE-754 words, for oracle-pinned vectors.
StarlarkFloat floatBits(int hi, int lo) => StarlarkFloat((ByteData(8)
      ..setUint32(0, hi)
      ..setUint32(4, lo))
    .getFloat64(0));

void main() {
  test('test_truthiness', () {
    expect(const StarlarkNone().isTruthy, isFalse);
    expect(const StarlarkBool(false).isTruthy, isFalse);
    expect(const StarlarkBool(true).isTruthy, isTrue);
    expect(const StarlarkInt(0).isTruthy, isFalse);
    expect(const StarlarkInt(42).isTruthy, isTrue);
    expect(const StarlarkFloat(0.0).isTruthy, isFalse);
    expect(const StarlarkFloat(3.14).isTruthy, isTrue);
    expect(const StarlarkString('').isTruthy, isFalse);
    expect(const StarlarkString('hello').isTruthy, isTrue);
    expect(StarlarkList([]).isTruthy, isFalse);
    expect(StarlarkList([const StarlarkInt(1)]).isTruthy, isTrue);
    expect(StarlarkDict([]).isTruthy, isFalse);
    expect(StarlarkTuple([]).isTruthy, isFalse);
  });

  test('test_type_name', () {
    expect(const StarlarkInt(42).typeName, 'int');
    expect(const StarlarkFloat(3.14).typeName, 'float');
    expect(const StarlarkString('hi').typeName, 'string');
    expect(const StarlarkBool(true).typeName, 'bool');
    expect(const StarlarkNone().typeName, 'NoneType');
    expect(StarlarkList([]).typeName, 'list');
    expect(StarlarkDict([]).typeName, 'dict');
    expect(StarlarkTuple([]).typeName, 'tuple');
  });

  test('test_display_string', () {
    expect(const StarlarkInt(42).toDisplayString(), '42');
    expect(const StarlarkBool(true).toDisplayString(), 'True');
    expect(const StarlarkNone().toDisplayString(), 'None');
    expect(const StarlarkString('hello').toDisplayString(), 'hello');
  });

  test('test_repr_string', () {
    expect(const StarlarkString('hello').toReprString(), '"hello"');
    expect(const StarlarkInt(42).toReprString(), '42');
  });

  test('test_builtin_type', () {
    expect(callBuiltin('type', [const StarlarkInt(42)]),
        const StarlarkString('int'));
    expect(callBuiltin('type', [const StarlarkString('hi')]),
        const StarlarkString('string'));
  });

  test('test_builtin_bool', () {
    expect(
        callBuiltin('bool', [const StarlarkInt(0)]), const StarlarkBool(false));
    expect(
        callBuiltin('bool', [const StarlarkInt(1)]), const StarlarkBool(true));
    expect(callBuiltin('bool', [const StarlarkString('')]),
        const StarlarkBool(false));
  });

  test('test_builtin_int', () {
    expect(
        callBuiltin('int', [const StarlarkFloat(3.7)]), const StarlarkInt(3));
    expect(callBuiltin('int', [const StarlarkString('42')]),
        const StarlarkInt(42));
    expect(
        callBuiltin('int', [const StarlarkBool(true)]), const StarlarkInt(1));
  });

  test('test_builtin_float', () {
    expect(callBuiltin('float', [const StarlarkInt(42)]),
        const StarlarkFloat(42.0));
    expect(callBuiltin('float', [const StarlarkString('3.14')]),
        const StarlarkFloat(3.14));
  });

  test('test_builtin_str', () {
    expect(callBuiltin('str', [const StarlarkInt(42)]),
        const StarlarkString('42'));
    expect(callBuiltin('str', [const StarlarkNone()]),
        const StarlarkString('None'));
  });

  test('test_builtin_len', () {
    expect(callBuiltin('len', [const StarlarkString('hello')]),
        const StarlarkInt(5));
    expect(
        callBuiltin('len', [
          StarlarkList([const StarlarkInt(1), const StarlarkInt(2)])
        ]),
        const StarlarkInt(2));
  });

  test('test_builtin_range', () {
    final result = callBuiltin('range', [const StarlarkInt(5)]);
    expect(
        result,
        StarlarkList([
          const StarlarkInt(0),
          const StarlarkInt(1),
          const StarlarkInt(2),
          const StarlarkInt(3),
          const StarlarkInt(4),
        ]));
  });

  test('test_builtin_range_start_stop', () {
    final result =
        callBuiltin('range', [const StarlarkInt(2), const StarlarkInt(5)]);
    expect(
        result,
        StarlarkList([
          const StarlarkInt(2),
          const StarlarkInt(3),
          const StarlarkInt(4),
        ]));
  });

  test('test_builtin_range_with_step', () {
    final result = callBuiltin('range',
        [const StarlarkInt(0), const StarlarkInt(10), const StarlarkInt(3)]);
    expect(
        result,
        StarlarkList([
          const StarlarkInt(0),
          const StarlarkInt(3),
          const StarlarkInt(6),
          const StarlarkInt(9),
        ]));
  });

  test('test_builtin_sorted', () {
    final input = StarlarkList(
        [const StarlarkInt(3), const StarlarkInt(1), const StarlarkInt(2)]);
    final result = callBuiltin('sorted', [input]);
    expect(
        result,
        StarlarkList([
          const StarlarkInt(1),
          const StarlarkInt(2),
          const StarlarkInt(3)
        ]));
  });

  test('test_builtin_reversed', () {
    final input = StarlarkList(
        [const StarlarkInt(1), const StarlarkInt(2), const StarlarkInt(3)]);
    final result = callBuiltin('reversed', [input]);
    expect(
        result,
        StarlarkList([
          const StarlarkInt(3),
          const StarlarkInt(2),
          const StarlarkInt(1)
        ]));
  });

  test('test_builtin_enumerate', () {
    final input =
        StarlarkList([const StarlarkString('a'), const StarlarkString('b')]);
    final result = callBuiltin('enumerate', [input]);
    expect(
        result,
        StarlarkList([
          StarlarkTuple([const StarlarkInt(0), const StarlarkString('a')]),
          StarlarkTuple([const StarlarkInt(1), const StarlarkString('b')]),
        ]));
  });

  test('test_builtin_zip', () {
    final a = StarlarkList([const StarlarkInt(1), const StarlarkInt(2)]);
    final b =
        StarlarkList([const StarlarkString('a'), const StarlarkString('b')]);
    final result = callBuiltin('zip', [a, b]);
    expect(
        result,
        StarlarkList([
          StarlarkTuple([const StarlarkInt(1), const StarlarkString('a')]),
          StarlarkTuple([const StarlarkInt(2), const StarlarkString('b')]),
        ]));
  });

  test('test_builtin_min_max', () {
    expect(
        callBuiltin('min',
            [const StarlarkInt(3), const StarlarkInt(1), const StarlarkInt(2)]),
        const StarlarkInt(1));
    expect(
        callBuiltin('max',
            [const StarlarkInt(3), const StarlarkInt(1), const StarlarkInt(2)]),
        const StarlarkInt(3));
  });

  test('test_builtin_abs', () {
    expect(callBuiltin('abs', [const StarlarkInt(-5)]), const StarlarkInt(5));
    expect(callBuiltin('abs', [const StarlarkFloat(-3.14)]),
        const StarlarkFloat(3.14));
  });

  test('test_builtin_all_any', () {
    final allTrue =
        StarlarkList([const StarlarkBool(true), const StarlarkInt(1)]);
    expect(callBuiltin('all', [allTrue]), const StarlarkBool(true));

    final hasFalse =
        StarlarkList([const StarlarkBool(true), const StarlarkInt(0)]);
    expect(callBuiltin('all', [hasFalse]), const StarlarkBool(false));

    final hasTrue =
        StarlarkList([const StarlarkBool(false), const StarlarkInt(1)]);
    expect(callBuiltin('any', [hasTrue]), const StarlarkBool(true));

    final allFalse =
        StarlarkList([const StarlarkBool(false), const StarlarkInt(0)]);
    expect(callBuiltin('any', [allFalse]), const StarlarkBool(false));
  });

  test('test_builtin_repr', () {
    expect(callBuiltin('repr', [const StarlarkString('hello')]),
        const StarlarkString('"hello"'));
    expect(callBuiltin('repr', [const StarlarkInt(42)]),
        const StarlarkString('42'));
  });

  test('test_builtin_list_from_tuple', () {
    final input = StarlarkTuple([const StarlarkInt(1), const StarlarkInt(2)]);
    final result = callBuiltin('list', [input]);
    expect(result, StarlarkList([const StarlarkInt(1), const StarlarkInt(2)]));
  });

  test('test_builtin_tuple_from_list', () {
    final input = StarlarkList([const StarlarkInt(1), const StarlarkInt(2)]);
    final result = callBuiltin('tuple', [input]);
    expect(result, StarlarkTuple([const StarlarkInt(1), const StarlarkInt(2)]));
  });

  test('test_builtin_names', () {
    final names = builtinNames();
    expect(names, contains('type'));
    expect(names, contains('len'));
    expect(names, contains('range'));
    expect(names, contains('print'));
    expect(names.length, greaterThanOrEqualTo(20));
  });

  test('test_error_wrong_arg_count', () {
    expect(() => callBuiltin('type', []), throwsA(isA<StarlarkError>()));
    expect(
        () => callBuiltin('len', [const StarlarkInt(1), const StarlarkInt(2)]),
        throwsA(isA<StarlarkError>()));
  });

  test('test_error_type_mismatch', () {
    expect(() => callBuiltin('len', [const StarlarkInt(42)]),
        throwsA(isA<StarlarkError>()));
    expect(() => callBuiltin('int', [StarlarkList([])]),
        throwsA(isA<StarlarkError>()));
  });

  test('float_display_matches_rust_shortest_plain_decimal', () {
    expect(const StarlarkFloat(42.0).toDisplayString(), '42');
    expect(const StarlarkFloat(0.0).toDisplayString(), '0');
    expect(const StarlarkFloat(-0.0).toDisplayString(), '-0');
    expect(const StarlarkFloat(0.1).toDisplayString(), '0.1');
    expect(const StarlarkFloat(3.14).toDisplayString(), '3.14');
    expect(const StarlarkFloat(100.0).toDisplayString(), '100');
    expect(const StarlarkFloat(1e300).toDisplayString(), '1${'0' * 300}');
    expect(const StarlarkFloat(1e-7).toDisplayString(), '0.0000001');
    expect(const StarlarkFloat(double.infinity).toDisplayString(), 'inf');
    expect(
        const StarlarkFloat(double.negativeInfinity).toDisplayString(), '-inf');
    expect(const StarlarkFloat(double.nan).toDisplayString(), 'NaN');
    expect(const StarlarkFloat(-2.5).toDisplayString(), '-2.5');
  });

  test('collections_display_with_repr_elements', () {
    expect(
        StarlarkList([const StarlarkInt(1), const StarlarkString('a')])
            .toDisplayString(),
        '[1, "a"]');
    expect(
        StarlarkDict([(const StarlarkString('k'), const StarlarkInt(1))])
            .toDisplayString(),
        '{"k": 1}');
    expect(StarlarkTuple([]).toDisplayString(), '()');
    expect(StarlarkTuple([const StarlarkInt(1)]).toDisplayString(), '(1,)');
    expect(
        StarlarkTuple([const StarlarkInt(1), const StarlarkInt(2)])
            .toDisplayString(),
        '(1, 2)');
  });

  test('int_builtin_radix_and_edge_forms', () {
    expect(() => callBuiltin('int', [const StarlarkString('ff')]),
        throwsA(isA<StarlarkError>()));
    expect(
        callBuiltin('int', [const StarlarkString('ff'), const StarlarkInt(16)]),
        const StarlarkInt(255));
    expect(
        callBuiltin('int', [const StarlarkString('101'), const StarlarkInt(2)]),
        const StarlarkInt(5));
    expect(
        () => callBuiltin(
            'int', [const StarlarkString('10'), const StarlarkString('x')]),
        throwsA(isA<StarlarkError>()));
    // Out-of-range radix panics in the reference (all builds), so the
    // port throws RangeError rather than a catchable StarlarkError.
    for (final base in [0, 1, 37, 99, -1]) {
      expect(
          () => callBuiltin(
              'int', [const StarlarkString('10'), StarlarkInt(base)]),
          throwsA(isA<RangeError>()));
    }
    expect(
        () => callBuiltin(
            'int', [const StarlarkString('9999999999999999999999')]),
        throwsA(isA<StarlarkError>()));
    expect(callBuiltin('int', [const StarlarkString('  42  ')]),
        const StarlarkInt(42));
    expect(() => callBuiltin('int', []), throwsA(isA<StarlarkError>()));
  });

  test('float_builtin_spellings_and_edges', () {
    expect(callBuiltin('float', [const StarlarkString('inf')]),
        const StarlarkFloat(double.infinity));
    expect(callBuiltin('float', [const StarlarkString('nan')]),
        isA<StarlarkFloat>());
    expect(() => callBuiltin('float', [const StarlarkString('abc')]),
        throwsA(isA<StarlarkError>()));
    expect(() => callBuiltin('float', [const StarlarkBool(true)]),
        throwsA(isA<StarlarkError>()));
  });

  test('int_from_float_saturates_like_rust_as_cast', () {
    expect(callBuiltin('int', [const StarlarkFloat(double.nan)]),
        const StarlarkInt(0));
    expect(callBuiltin('int', [const StarlarkFloat(double.infinity)]),
        const StarlarkInt(9223372036854775807));
    expect(callBuiltin('int', [const StarlarkFloat(double.negativeInfinity)]),
        const StarlarkInt(-9223372036854775808));
    expect(
        callBuiltin('int', [const StarlarkFloat(-3.7)]), const StarlarkInt(-3));
  });

  test('len_counts_bytes_and_rejects_scalars', () {
    expect(
        callBuiltin('len', [const StarlarkString('é')]), const StarlarkInt(2));
    expect(callBuiltin('len', [StarlarkDict([])]), const StarlarkInt(0));
    expect(
        callBuiltin('len', [
          StarlarkTuple([const StarlarkInt(1)])
        ]),
        const StarlarkInt(1));
  });

  test('collection_builtin_edges', () {
    expect(callBuiltin('list', []), StarlarkList([]));
    expect(
        () => callBuiltin('list', [const StarlarkInt(1), const StarlarkInt(2)]),
        throwsA(isA<StarlarkError>()));
    expect(callBuiltin('dict', []), StarlarkDict([]));
    expect(() => callBuiltin('dict', [const StarlarkInt(1)]),
        throwsA(isA<StarlarkError>()));
    expect(callBuiltin('tuple', []), StarlarkTuple([]));
    expect(callBuiltin('list', [const StarlarkString('ab')]),
        StarlarkList([const StarlarkString('a'), const StarlarkString('b')]));
    expect(() => callBuiltin('list', [const StarlarkInt(1)]),
        throwsA(isA<StarlarkError>()));
    expect(() => callBuiltin('tuple', [const StarlarkInt(1)]),
        throwsA(isA<StarlarkError>()));
    expect(
        callBuiltin('range', [
          const StarlarkInt(5),
          const StarlarkInt(0),
          const StarlarkInt(-2)
        ]),
        StarlarkList([
          const StarlarkInt(5),
          const StarlarkInt(3),
          const StarlarkInt(1)
        ]));
    expect(callBuiltin('range', [const StarlarkInt(0)]), StarlarkList([]));
    expect(() => callBuiltin('range', [const StarlarkString('x')]),
        throwsA(isA<StarlarkError>()));
    expect(
        callBuiltin('sorted', [
          StarlarkList([
            const StarlarkInt(1),
            const StarlarkInt(3),
            const StarlarkInt(2)
          ]),
          const StarlarkBool(true)
        ]),
        StarlarkList([
          const StarlarkInt(3),
          const StarlarkInt(2),
          const StarlarkInt(1)
        ]));
    expect(
        callBuiltin('enumerate', [
          StarlarkList([const StarlarkString('a')]),
          const StarlarkInt(7)
        ]),
        StarlarkList([
          StarlarkTuple([const StarlarkInt(7), const StarlarkString('a')])
        ]));
    expect(callBuiltin('zip', []), StarlarkList([]));
    expect(() => callBuiltin('min', [StarlarkList([])]),
        throwsA(isA<StarlarkError>()));
    expect(() => callBuiltin('max', [StarlarkTuple([])]),
        throwsA(isA<StarlarkError>()));
    expect(callBuiltin('print', [const StarlarkInt(1)]), const StarlarkNone());
    expect(() => callBuiltin('nosuchbuiltin', []),
        throwsA(isA<StarlarkNameError>()));
  });

  test('error_display_and_equality', () {
    expect(const StarlarkTypeError('m').toString(), 'TypeError: m');
    expect(const StarlarkNameError('m').toString(), 'NameError: m');
    expect(const StarlarkValueError('m').toString(), 'ValueError: m');
    expect(const StarlarkIndexError('m').toString(), 'IndexError: m');
    expect(const StarlarkDivisionByZero().toString(), 'division by zero');
    expect(const StarlarkStackUnderflow().toString(), 'stack underflow');
    expect(const StarlarkMaxRecursion().toString(),
        'maximum recursion depth exceeded');
    expect(
        const StarlarkTypeError('a') == const StarlarkTypeError('b'), isFalse);
    expect(
        const StarlarkNameError('a') == const StarlarkNameError('a'), isTrue);
    expect(
        const StarlarkValueError('a') == const StarlarkValueError('a'), isTrue);
    expect(
        const StarlarkIndexError('a') == const StarlarkIndexError('a'), isTrue);
    expect(const StarlarkDivisionByZero() == const StarlarkDivisionByZero(),
        isTrue);
    expect(const StarlarkStackUnderflow() == const StarlarkStackUnderflow(),
        isTrue);
    expect(
        const StarlarkMaxRecursion() == const StarlarkMaxRecursion(), isTrue);
    expect(const StarlarkTypeError('a') == 'x', isFalse);
  });

  test('float_display_oracle_pinned_vectors', () {
    // Shortest-tie cases where Dart's own toString picks a different (but
    // also round-tripping) last digit than Rust: the Grisu port must match
    // Rust exactly.
    expect(floatBits(0xc313dbd9, 0x4cc04ee1).toDisplayString(),
        '-1397437724890040.3');
    expect(floatBits(0x431702ca, 0x484c0f69).toDisplayString(),
        '1619248070984666.3');
    expect(floatBits(0xc3176e69, 0x9a70be55).toDisplayString(),
        '-1648831076511637.3');
    expect(floatBits(0xc31639c3, 0x1bcee891).toDisplayString(),
        '-1563989908896292.3');
    // Extremes and subnormal boundaries.
    expect(floatBits(0x00100000, 0x00000000).toDisplayString(),
        '0.${'0' * 307}22250738585072014'); // min positive normal
    expect(floatBits(0x7fefffff, 0xffffffff).toDisplayString(),
        '17976931348623157${'0' * 292}'); // max double
    expect(floatBits(0x00000000, 0x00000001).toDisplayString(),
        '0.${'0' * 323}5'); // min subnormal
    expect(floatBits(0x000fffff, 0xffffffff).toDisplayString(),
        '0.${'0' * 307}2225073858507201'); // max subnormal
    expect(floatBits(0x000730d6, 0x7819e8d1).toDisplayString(),
        '0.${'0' * 308}9999999999999994');
    // Grisu-fallback (Dragon) triggers found by differential search.
    expect(floatBits(0x7c79f9a0, 0x79f9a084).toDisplayString(),
        '40501688638100095${'0' * 275}');
    expect(floatBits(0x2cb889ed, 0xb889edac).toDisplayString(),
        '0.${'0' * 92}29409956574853314');
    expect(floatBits(0xc3b2b3af, 0xb2b3af82).toDisplayString(),
        '-13476138955675735${'0' * 2}');
    expect(floatBits(0x0246c630, 0x46c630f2).toDisplayString(),
        '0.${'0' * 296}1088220578132015');
    expect(floatBits(0x00776483, 0x77648358).toDisplayString(),
        '0.${'0' * 305}2082013270369556');
  });

  test('float_display_sweep_roundtrips', () {
    final rng = Random(97531);
    var checked = 0;
    for (var i = 0; i < 1500; i++) {
      final double f;
      final pick = i % 10;
      if (pick < 5) {
        f = (ByteData(8)
              ..setUint32(0, rng.nextInt(1 << 32))
              ..setUint32(4, rng.nextInt(1 << 32)))
            .getFloat64(0);
      } else if (pick < 8) {
        f = (rng.nextDouble() - 0.5) * 2e307 / (1 + rng.nextInt(600));
      } else if (pick == 8) {
        f = (ByteData(8)
              ..setUint32(0, rng.nextInt(1 << 20))
              ..setUint32(4, rng.nextInt(1 << 32)))
            .getFloat64(0);
      } else {
        f = (rng.nextInt(2000001) - 1000000) / (1 + rng.nextInt(100));
      }
      if (!f.isFinite) continue;
      final s = StarlarkFloat(f).toDisplayString();
      final back = double.parse(s);
      final b1 = ByteData(8)..setFloat64(0, f);
      final b2 = ByteData(8)..setFloat64(0, back);
      expect(b2.getUint64(0), b1.getUint64(0), reason: 'round-trip $f -> $s');
      checked++;
    }
    expect(checked, greaterThan(1400));
  });

  test('value_tostring_hashcode_and_cross_type_equality', () {
    expect(const StarlarkInt(1).toString(), '1');
    expect(StarlarkList([const StarlarkInt(1)]).toString(), '[1]');
    // Equal values share hash codes, across every class.
    expect(const StarlarkInt(1).hashCode, const StarlarkInt(1).hashCode);
    expect(
        const StarlarkFloat(1.5).hashCode, const StarlarkFloat(1.5).hashCode);
    expect(
        const StarlarkString('a').hashCode, const StarlarkString('a').hashCode);
    expect(
        const StarlarkBool(true).hashCode, const StarlarkBool(true).hashCode);
    expect(const StarlarkNone().hashCode, const StarlarkNone().hashCode);
    expect(StarlarkList([const StarlarkInt(1)]).hashCode,
        StarlarkList([const StarlarkInt(1)]).hashCode);
    expect(
        StarlarkDict([(const StarlarkString('k'), const StarlarkInt(1))])
            .hashCode,
        StarlarkDict([(const StarlarkString('k'), const StarlarkInt(1))])
            .hashCode);
    expect(StarlarkTuple([const StarlarkInt(1)]).hashCode,
        StarlarkTuple([const StarlarkInt(1)]).hashCode);
    expect(const StarlarkTypeError('a').hashCode,
        const StarlarkTypeError('a').hashCode);
    expect(const StarlarkNameError('a').hashCode,
        const StarlarkNameError('a').hashCode);
    expect(const StarlarkValueError('a').hashCode,
        const StarlarkValueError('a').hashCode);
    expect(const StarlarkIndexError('a').hashCode,
        const StarlarkIndexError('a').hashCode);
    expect(const StarlarkDivisionByZero().hashCode,
        const StarlarkDivisionByZero().hashCode);
    expect(const StarlarkStackUnderflow().hashCode,
        const StarlarkStackUnderflow().hashCode);
    expect(const StarlarkMaxRecursion().hashCode,
        const StarlarkMaxRecursion().hashCode);
    // Cross-type inequality, every class.
    expect(const StarlarkInt(1) == const StarlarkFloat(1.0), isFalse);
    expect(const StarlarkFloat(1.0) == const StarlarkInt(1), isFalse);
    expect(const StarlarkString('1') == const StarlarkInt(1), isFalse);
    expect(const StarlarkBool(true) == const StarlarkInt(1), isFalse);
    expect(const StarlarkNone() == const StarlarkBool(false), isFalse);
    expect(StarlarkList([]) == StarlarkTuple([]), isFalse);
    expect(StarlarkTuple([]) == StarlarkList([]), isFalse);
    expect(StarlarkDict([]) == StarlarkList([]), isFalse);
    expect(const StarlarkInt(1) == 'x', isFalse);
    // NaN is not equal to itself, like Rust's derived PartialEq.
    expect(const StarlarkFloat(double.nan) == const StarlarkFloat(double.nan),
        isFalse);
    // Errors compare by type as well as message.
    expect(
        const StarlarkTypeError('a') == const StarlarkNameError('a'), isFalse);
    expect(
        const StarlarkNameError('a') == const StarlarkValueError('a'), isFalse);
    expect(const StarlarkDivisionByZero() == const StarlarkStackUnderflow(),
        isFalse);
    expect(const StarlarkStackUnderflow() == const StarlarkMaxRecursion(),
        isFalse);
    expect(
        const StarlarkMaxRecursion() == const StarlarkTypeError('x'), isFalse);
  });

  test('value_equality_hashing_and_result_shape', () {
    expect(
        StarlarkList([const StarlarkInt(1)]) ==
            StarlarkList([const StarlarkInt(2)]),
        isFalse);
    expect(StarlarkDict([]) == StarlarkDict([]), isTrue);
    expect(
        StarlarkDict([(const StarlarkString('k'), const StarlarkInt(1))]) ==
            StarlarkDict([(const StarlarkString('k'), const StarlarkInt(2))]),
        isFalse);
    expect(StarlarkTuple([]) == StarlarkTuple([]), isTrue);
    final r = StarlarkResult();
    expect(r.variables, isEmpty);
    expect(r.output, isEmpty);
    r.variables['x'] = const StarlarkInt(1);
    r.output.add('hi');
    expect(r.variables['x'], const StarlarkInt(1));
    expect(r.output, ['hi']);
  });

  test('builtin_arity_errors', () {
    final two = [const StarlarkInt(1), const StarlarkInt(2)];
    final three = [
      const StarlarkInt(1),
      const StarlarkInt(2),
      const StarlarkInt(3)
    ];
    for (final name in [
      'type',
      'bool',
      'float',
      'str',
      'len',
      'reversed',
      'abs',
      'all',
      'any',
      'repr'
    ]) {
      expect(() => callBuiltin(name, []), throwsA(isA<StarlarkError>()),
          reason: name);
      expect(() => callBuiltin(name, two), throwsA(isA<StarlarkError>()),
          reason: name);
    }
    for (final name in ['list', 'dict', 'tuple']) {
      expect(() => callBuiltin(name, two), throwsA(isA<StarlarkError>()),
          reason: name);
    }
    expect(() => callBuiltin('int', []), throwsA(isA<StarlarkError>()));
    expect(() => callBuiltin('int', [...two, const StarlarkInt(3)]),
        throwsA(isA<StarlarkError>()));
    expect(() => callBuiltin('sorted', []), throwsA(isA<StarlarkError>()));
    expect(() => callBuiltin('sorted', three), throwsA(isA<StarlarkError>()));
    expect(() => callBuiltin('enumerate', []), throwsA(isA<StarlarkError>()));
    expect(
        () => callBuiltin('enumerate', three), throwsA(isA<StarlarkError>()));
    expect(() => callBuiltin('range', []), throwsA(isA<StarlarkError>()));
    expect(() => callBuiltin('range', [...three, const StarlarkInt(4)]),
        throwsA(isA<StarlarkError>()));
    expect(callBuiltin('sorted', [StarlarkList([])]), StarlarkList([]));
    expect(() => callBuiltin('min', []), throwsA(isA<StarlarkValueError>()));
    expect(() => callBuiltin('max', []), throwsA(isA<StarlarkValueError>()));
  });

  test('passthrough_and_copy_forms', () {
    expect(callBuiltin('int', [const StarlarkInt(6)]), const StarlarkInt(6));
    // A base argument is ignored unless the input is a string.
    expect(callBuiltin('int', [const StarlarkInt(6), const StarlarkInt(2)]),
        const StarlarkInt(6));
    expect(callBuiltin('float', [const StarlarkFloat(2.5)]),
        const StarlarkFloat(2.5));
    final l = StarlarkList([const StarlarkInt(1)]);
    final l2 = callBuiltin('list', [l]) as StarlarkList;
    expect(l2, l);
    expect(identical(l2.items, l.items), isFalse);
    final t = StarlarkTuple([const StarlarkInt(1)]);
    final t2 = callBuiltin('tuple', [t]) as StarlarkTuple;
    expect(t2, t);
    expect(identical(t2.items, t.items), isFalse);
  });

  test('int_signs_cases_and_boundaries', () {
    expect(callBuiltin('int', [const StarlarkString('-42')]),
        const StarlarkInt(-42));
    expect(callBuiltin('int', [const StarlarkString('+42')]),
        const StarlarkInt(42));
    expect(callBuiltin('int', [const StarlarkString('  +42  ')]),
        const StarlarkInt(42));
    expect(
        callBuiltin(
            'int', [const StarlarkString('-FF'), const StarlarkInt(16)]),
        const StarlarkInt(-255));
    expect(
        callBuiltin(
            'int', [const StarlarkString('+ff'), const StarlarkInt(16)]),
        const StarlarkInt(255));
    expect(
        callBuiltin('int', [const StarlarkString('z'), const StarlarkInt(36)]),
        const StarlarkInt(35));
    expect(
        callBuiltin('int', [const StarlarkString('Z'), const StarlarkInt(36)]),
        const StarlarkInt(35));
    expect(callBuiltin('int', [const StarlarkString('9223372036854775807')]),
        const StarlarkInt(9223372036854775807));
    expect(callBuiltin('int', [const StarlarkString('-9223372036854775808')]),
        const StarlarkInt(-9223372036854775808));
    for (final s in [
      '+',
      '-',
      '',
      '   ',
      '1z1',
      '4 2',
      '0x10',
      '９',
      '9223372036854775808',
      '-9223372036854775809'
    ]) {
      expect(() => callBuiltin('int', [StarlarkString(s)]),
          throwsA(isA<StarlarkValueError>()),
          reason: 'int($s)');
    }
    // A digit valid in decimal can still fail in a smaller base.
    expect(
        () => callBuiltin(
            'int', [const StarlarkString('8'), const StarlarkInt(8)]),
        throwsA(isA<StarlarkValueError>()));
    expect(
        callBuiltin('int', [const StarlarkString('-0')]), const StarlarkInt(0));
  });

  test('float_spellings_and_saturating_casts', () {
    for (final s in ['+inf', 'INFINITY', '-Infinity', '+infinity']) {
      final v = callBuiltin('float', [StarlarkString(s)]) as StarlarkFloat;
      expect(v.value.isInfinite, isTrue, reason: s);
      expect(v.value.isNegative, s.startsWith('-'), reason: s);
    }
    for (final s in ['+NaN', '-nan', 'NAN']) {
      final v = callBuiltin('float', [StarlarkString(s)]) as StarlarkFloat;
      expect(v.value.isNaN, isTrue, reason: s);
    }
    expect(callBuiltin('float', [const StarlarkString('.5')]),
        const StarlarkFloat(0.5));
    expect(callBuiltin('float', [const StarlarkString('5.')]),
        const StarlarkFloat(5.0));
    expect(callBuiltin('float', [const StarlarkString('5.e3')]),
        const StarlarkFloat(5000.0));
    // Finite saturating `as` casts.
    expect(callBuiltin('int', [const StarlarkFloat(1e300)]),
        const StarlarkInt(9223372036854775807));
    expect(callBuiltin('int', [const StarlarkFloat(-1e300)]),
        const StarlarkInt(-9223372036854775808));
    expect(callBuiltin('int', [const StarlarkFloat(-9223372036854775808.0)]),
        const StarlarkInt(-9223372036854775808));
    expect(callBuiltin('int', [const StarlarkFloat(9223372036854774784.0)]),
        const StarlarkInt(9223372036854774784));
    expect(
        callBuiltin('int', [const StarlarkFloat(0.9)]), const StarlarkInt(0));
    expect(
        callBuiltin('int', [const StarlarkFloat(-0.9)]), const StarlarkInt(0));
  });

  test('range_errors_and_empty_forms', () {
    expect(callBuiltin('range', [const StarlarkInt(1), const StarlarkInt(5)]),
        isA<StarlarkList>());
    expect(
        () => callBuiltin(
            'range', [const StarlarkInt(1), const StarlarkString('x')]),
        throwsA(isA<StarlarkTypeError>()));
    expect(
        () => callBuiltin('range', [
              const StarlarkInt(1),
              const StarlarkInt(5),
              const StarlarkString('x')
            ]),
        throwsA(isA<StarlarkTypeError>()));
    expect(
        callBuiltin('range',
            [const StarlarkInt(0), const StarlarkInt(5), const StarlarkInt(0)]),
        StarlarkList([]));
    expect(
        callBuiltin('range',
            [const StarlarkInt(5), const StarlarkInt(0), const StarlarkInt(1)]),
        StarlarkList([]));
  });

  test('sorted_floats_strings_tuples_and_stability', () {
    expect(
        callBuiltin('sorted', [
          StarlarkList([
            const StarlarkFloat(2.5),
            const StarlarkFloat(-1.0),
            const StarlarkFloat(0.5)
          ])
        ]),
        StarlarkList([
          const StarlarkFloat(-1.0),
          const StarlarkFloat(0.5),
          const StarlarkFloat(2.5)
        ]));
    expect(
        callBuiltin('sorted', [
          StarlarkList([
            const StarlarkString('b'),
            const StarlarkString('a'),
            const StarlarkString('c')
          ])
        ]),
        StarlarkList([
          const StarlarkString('a'),
          const StarlarkString('b'),
          const StarlarkString('c')
        ]));
    expect(
        callBuiltin('sorted', [
          StarlarkTuple([const StarlarkInt(2), const StarlarkInt(1)])
        ]),
        StarlarkList([const StarlarkInt(1), const StarlarkInt(2)]));
    // Falsy reverse flag keeps ascending order.
    for (final flag in [
      const StarlarkBool(false),
      const StarlarkInt(0),
      const StarlarkString(''),
      const StarlarkNone()
    ]) {
      expect(
          callBuiltin('sorted', [
            StarlarkList([const StarlarkInt(2), const StarlarkInt(1)]),
            flag
          ]),
          StarlarkList([const StarlarkInt(1), const StarlarkInt(2)]));
    }
    // Mixed types compare Equal, so a stable sort keeps their order.
    final mixed = StarlarkList([
      const StarlarkString('b'),
      const StarlarkInt(1),
      const StarlarkString('a')
    ]);
    expect(callBuiltin('sorted', [mixed]), mixed);
    expect(() => callBuiltin('sorted', [const StarlarkInt(1)]),
        throwsA(isA<StarlarkTypeError>()));
  });

  test('reversed_enumerate_zip_tuple_forms', () {
    expect(
        callBuiltin('reversed', [
          StarlarkTuple([const StarlarkInt(1), const StarlarkInt(2)])
        ]),
        StarlarkList([const StarlarkInt(2), const StarlarkInt(1)]));
    expect(() => callBuiltin('reversed', [const StarlarkString('ab')]),
        throwsA(isA<StarlarkTypeError>()));
    expect(
        callBuiltin('enumerate', [
          StarlarkTuple([const StarlarkString('a')])
        ]),
        StarlarkList([
          StarlarkTuple([const StarlarkInt(0), const StarlarkString('a')])
        ]));
    // A non-int start is silently ignored (reference: unwrap_or(0)).
    expect(
        callBuiltin('enumerate', [
          StarlarkList([const StarlarkString('a')]),
          const StarlarkString('x')
        ]),
        StarlarkList([
          StarlarkTuple([const StarlarkInt(0), const StarlarkString('a')])
        ]));
    expect(() => callBuiltin('enumerate', [const StarlarkInt(1)]),
        throwsA(isA<StarlarkTypeError>()));
    expect(
        callBuiltin('zip', [
          StarlarkTuple([const StarlarkInt(1), const StarlarkInt(2)]),
          StarlarkList([
            const StarlarkString('a'),
            const StarlarkString('b'),
            const StarlarkString('c')
          ])
        ]),
        StarlarkList([
          StarlarkTuple([const StarlarkInt(1), const StarlarkString('a')]),
          StarlarkTuple([const StarlarkInt(2), const StarlarkString('b')]),
        ]));
    expect(callBuiltin('zip', [StarlarkList([]), StarlarkList([])]),
        StarlarkList([]));
    expect(() => callBuiltin('zip', [StarlarkList([]), const StarlarkInt(1)]),
        throwsA(isA<StarlarkTypeError>()));
  });

  test('min_max_single_float_and_mixed', () {
    expect(
        callBuiltin('min', [
          StarlarkList([const StarlarkInt(2), const StarlarkInt(1)])
        ]),
        const StarlarkInt(1));
    expect(
        callBuiltin('min', [
          StarlarkTuple([const StarlarkInt(2), const StarlarkInt(1)])
        ]),
        const StarlarkInt(1));
    expect(
        callBuiltin('min', [
          const StarlarkFloat(2.5),
          const StarlarkFloat(0.5),
          const StarlarkFloat(9.0)
        ]),
        const StarlarkFloat(0.5));
    expect(
        callBuiltin('max', [
          StarlarkList([const StarlarkInt(1), const StarlarkInt(2)])
        ]),
        const StarlarkInt(2));
    expect(
        callBuiltin('max', [
          StarlarkTuple([const StarlarkInt(1), const StarlarkInt(2)])
        ]),
        const StarlarkInt(2));
    expect(
        callBuiltin('max', [
          const StarlarkFloat(0.5),
          const StarlarkFloat(9.0),
          const StarlarkFloat(2.5)
        ]),
        const StarlarkFloat(9.0));
    // Mixed types never compare: the first value wins.
    expect(
        callBuiltin('min', [const StarlarkInt(1), const StarlarkString('a')]),
        const StarlarkInt(1));
    expect(
        callBuiltin('max', [const StarlarkString('a'), const StarlarkInt(1)]),
        const StarlarkString('a'));
    expect(() => callBuiltin('min', [const StarlarkInt(1)]),
        throwsA(isA<StarlarkTypeError>()));
    expect(() => callBuiltin('max', [const StarlarkInt(1)]),
        throwsA(isA<StarlarkTypeError>()));
  });

  test('abs_all_any_edges', () {
    expect(callBuiltin('abs', [const StarlarkInt(-9223372036854775808)]),
        const StarlarkInt(-9223372036854775808));
    expect(() => callBuiltin('abs', [const StarlarkString('x')]),
        throwsA(isA<StarlarkTypeError>()));
    expect(
        callBuiltin('all', [
          StarlarkTuple([const StarlarkBool(true), const StarlarkInt(1)])
        ]),
        const StarlarkBool(true));
    expect(
        callBuiltin('any', [
          StarlarkTuple([const StarlarkBool(false), const StarlarkInt(0)])
        ]),
        const StarlarkBool(false));
    expect(callBuiltin('all', [StarlarkList([])]), const StarlarkBool(true));
    expect(callBuiltin('any', [StarlarkList([])]), const StarlarkBool(false));
    expect(() => callBuiltin('all', [const StarlarkInt(1)]),
        throwsA(isA<StarlarkTypeError>()));
    expect(() => callBuiltin('any', [const StarlarkInt(1)]),
        throwsA(isA<StarlarkTypeError>()));
  });

  test('hostile_strings_fail_closed', () {
    // Lone surrogates, NUL, and non-ASCII digits are not valid int/float
    // syntax; they raise StarlarkError, never a Dart error.
    for (final s in [
      '\ud800',
      '\udfff',
      'a\ud800b',
      '\x00',
      '12\x003',
      '٤٢',
      '５',
      '  ',
      '\u00a0',
      'e',
      'e5',
      '1e',
      '--5',
      '+-5',
      '0x10',
      '1_0',
      'nan(1)',
      'infinityx'
    ]) {
      expect(() => callBuiltin('int', [StarlarkString(s)]),
          throwsA(isA<StarlarkError>()),
          reason: 'int($s)');
      expect(() => callBuiltin('float', [StarlarkString(s)]),
          throwsA(isA<StarlarkError>()),
          reason: 'float($s)');
    }
  });

  test('list_string_splits_unicode_scalars', () {
    expect(callBuiltin('list', [const StarlarkString('é𝄞')]),
        StarlarkList([const StarlarkString('é'), const StarlarkString('𝄞')]));
    expect(
        callBuiltin('len', [const StarlarkString('𝄞')]), const StarlarkInt(4));
  });

  test('result_constructor_and_identity_edges', () {
    final r = StarlarkResult(
        variables: {'x': const StarlarkInt(1)}, output: ['a', 'b']);
    expect(r.variables, {'x': const StarlarkInt(1)});
    expect(r.output, ['a', 'b']);
    final l = StarlarkList([const StarlarkInt(1)]);
    expect(l == l, isTrue);
    final d = StarlarkDict([(const StarlarkString('k'), const StarlarkInt(1))]);
    expect(d == d, isTrue);
    expect(
        StarlarkDict([(const StarlarkString('a'), const StarlarkInt(1))]) ==
            StarlarkDict([(const StarlarkString('b'), const StarlarkInt(1))]),
        isFalse);
    expect(
        StarlarkTuple([const StarlarkInt(1)]) ==
            StarlarkTuple([const StarlarkInt(1), const StarlarkInt(2)]),
        isFalse);
    expect(callBuiltin('print', []), const StarlarkNone());
    expect(builtinNames(), hasLength(21));
  });
}
