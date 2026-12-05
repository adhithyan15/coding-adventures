import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_fenwick_tree/coding_adventures_fenwick_tree.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

// The reference uses only direct indexing and flat loops, with no Fenwick cells,
// bit operations, cached prefixes or calls back into the implementation.
int flatSum(List<int> values, int start, int end) {
  var result = 0;
  for (var index = start; index < end; index++) {
    result += values[index];
  }
  return result;
}

int? flatKth(List<int> values, int target) {
  var sum = 0;
  for (var index = 0; index < values.length; index++) {
    sum += values[index];
    if (sum >= target) return index + 1;
  }
  return null;
}

Iterable<List<int>> arrays(int length, List<int> alphabet) sync* {
  if (length == 0) {
    yield <int>[];
    return;
  }
  for (final prefix in arrays(length - 1, alphabet)) {
    for (final value in alphabet) {
      yield [...prefix, value];
    }
  }
}

int audit(FenwickTree tree, List<int> values) {
  expect(tree.size).toBe(values.length);
  var queries = 0;
  for (var index = 0; index <= values.length; index++) {
    expect(tree.prefixSum(index)).toBe(flatSum(values, 0, index));
    queries++;
  }
  for (var left = 1; left <= values.length; left++) {
    expect(tree.pointQuery(left)).toBe(values[left - 1]);
    queries++;
    for (var right = left; right <= values.length; right++) {
      expect(tree.rangeSum(left, right)).toBe(flatSum(values, left - 1, right));
      queries++;
    }
  }
  return queries;
}

void expectErrorCode(void Function() fn, String code, {String? reason}) {
  try {
    fn();
  } on FenwickException catch (error) {
    expect(error.code).toBe(code);
    return;
  }
  throw BootstrapAssertionError(
    reason == null
        ? 'expected FenwickException($code), none thrown'
        : '$reason: expected FenwickException($code), none thrown',
  );
}

Object? invoke(FenwickTree tree, Map<String, dynamic> op) {
  switch (op['op']) {
    case 'prefix_sum':
      return tree.prefixSum(op['i'] as int);
    case 'range_sum':
      return tree.rangeSum(op['l'] as int, op['r'] as int);
    case 'point_query':
      return tree.pointQuery(op['i'] as int);
    case 'update':
      tree.update(op['i'] as int, op['delta'] as int);
      return List.generate(tree.size, (index) => tree.pointQuery(index + 1));
    case 'find_kth':
      return tree.findKth(op['k'] as int);
    default:
      throw StateError('Unrecognized fixture operation');
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('dt06/shared_fixtures_and_unchanged_state', (ctx) {
      final file = File(
        Platform.environment['FENWICK_FIXTURE'] ??
            '../../../specs/fixtures/fenwick-tree-v1/cases.json',
      );
      final document =
          jsonDecode(file.readAsStringSync()) as Map<String, dynamic>;
      expect(document['version']).toBe(1);
      final cases = document['cases'] as List<dynamic>;
      expect(cases.length).toBe(19);
      for (final raw in cases) {
        final fixture = raw as Map<String, dynamic>;
        final name = fixture['name'] as String;
        final values = (fixture['values'] as List<dynamic>).cast<int>();
        FenwickTree construct() => fixture.containsKey('size')
            ? FenwickTree(fixture['size'] as int)
            : FenwickTree.fromList(values);
        if (fixture.containsKey('constructor_error')) {
          expectErrorCode(
            construct,
            fixture['constructor_error'] as String,
            reason: name,
          );
          continue;
        }
        final tree = construct();
        var current = List<int>.of(values);
        audit(tree, current);
        for (final rawOp in fixture['ops'] as List<dynamic>) {
          final op = rawOp as Map<String, dynamic>;
          if (op.containsKey('error')) {
            expectErrorCode(
              () => invoke(tree, op),
              op['error'] as String,
              reason: name,
            );
            expect(op['after'] ?? current).toEqual(current);
          } else {
            expect(invoke(tree, op)).toEqual(op['result']);
            if (op['op'] == 'update') {
              current = (op['result'] as List<dynamic>).cast<int>();
            }
          }
          audit(tree, current);
        }
      }
      return const Pass();
    })
    ..add('oracle/bounded_signed_arrays_and_one_step_updates', (ctx) {
      var sourceArrays = 0;
      var updates = 0;
      var states = 0;
      var queries = 0;
      for (var length = 0; length <= 6; length++) {
        for (final values in arrays(length, [-1, 0, 1])) {
          sourceArrays++;
          queries += audit(FenwickTree.fromList(values), values);
          states++;
          for (var index = 1; index <= length; index++) {
            for (final delta in [-1, 0, 1]) {
              final tree = FenwickTree.fromList(values);
              final expected = List<int>.of(values);
              expected[index - 1] += delta;
              tree.update(index, delta);
              queries += audit(tree, expected);
              states++;
              updates++;
            }
          }
        }
      }
      expect([
        sourceArrays,
        updates,
        states,
        queries,
      ]).toEqual([1093, 18045, 19138, 596092]);
      return const Pass();
    })
    ..add('oracle/bounded_nonnegative_arrays_kth', (ctx) {
      var sourceArrays = 0;
      var targets = 0;
      for (var length = 0; length <= 6; length++) {
        for (final values in arrays(length, [0, 1, 2])) {
          sourceArrays++;
          final tree = FenwickTree.fromList(values);
          final total = flatSum(values, 0, values.length);
          for (var target = 1; target <= total + 1; target++) {
            final expected = flatKth(values, target);
            if (expected == null) {
              expectErrorCode(
                () => tree.findKth(target),
                length == 0 ? 'empty' : 'exceeds_total',
              );
            } else {
              expect(tree.findKth(target)).toBe(expected);
            }
            targets++;
          }
        }
      }
      expect([sourceArrays, targets]).toEqual([1093, 7108]);
      return const Pass();
    })
    ..add('oracle/focused_lengths_and_power_of_two_crossings', (ctx) {
      for (final length in [7, 8, 9]) {
        final values = List<int>.filled(length, 0);
        final tree = FenwickTree(length);
        audit(tree, values);
        for (var index = 1; index <= length; index++) {
          for (final delta in [index, -index - 1, 2]) {
            tree.update(index, delta);
            values[index - 1] += delta;
            audit(tree, values);
          }
        }
        final total = flatSum(values, 0, length);
        for (var target = 1; target <= total; target++) {
          expect(tree.findKth(target)).toBe(flatKth(values, target));
        }
      }
      return const Pass();
    })
    ..add('bounds/precedence_portable_endpoints_and_atomicity', (ctx) {
      const limit = FenwickTree.maxMagnitude;
      expect(const FenwickException('x').toString())
          .toBe('FenwickException(x)');
      for (final value in [limit + 1, -limit - 1, -9223372036854775808]) {
        expectErrorCode(
          () => FenwickTree.fromList([value]),
          'out_of_domain',
        );
      }
      expectErrorCode(
        () => FenwickTree.fromList([limit, -limit]),
        'out_of_domain',
      );
      expectErrorCode(() => FenwickTree(-1), 'negative_size');
      final tree = FenwickTree.fromList([limit - 1, 0, -1]);
      final original = [limit - 1, 0, -1];
      for (final index in [-1, 0, 4]) {
        expectErrorCode(
          () => tree.update(index, limit + 1),
          'index_out_of_range',
        );
        expectErrorCode(
          () => tree.pointQuery(index),
          'index_out_of_range',
        );
        audit(tree, original);
      }
      expectErrorCode(() => tree.prefixSum(-1), 'index_out_of_range');
      expectErrorCode(() => tree.prefixSum(4), 'index_out_of_range');
      expectErrorCode(() => tree.rangeSum(0, -1), 'invalid_range');
      expectErrorCode(() => tree.rangeSum(0, 1), 'index_out_of_range');
      expectErrorCode(() => tree.rangeSum(1, 4), 'index_out_of_range');
      for (final delta in [
        1,
        -1,
        limit + 1,
        -limit - 1,
        -9223372036854775808
      ]) {
        expectErrorCode(() => tree.update(2, delta), 'out_of_domain');
        audit(tree, original);
      }
      tree.update(1, -limit);
      audit(tree, [-1, 0, -1]);
      tree.update(1, 1);
      tree.update(3, limit);
      audit(tree, [0, 0, limit - 1]);
      expect(tree.findKth(limit - 1)).toBe(3);
      final negative = FenwickTree.fromList([-limit]);
      negative.update(1, limit);
      audit(negative, [0]);
      final positive = FenwickTree.fromList([limit]);
      expectErrorCode(() => positive.update(1, 1), 'out_of_domain');
      audit(positive, [limit]);
      expect(positive.findKth(limit)).toBe(1);
      return const Pass();
    })
    ..add('kth/negative_frequency_restoration_and_input_ownership', (ctx) {
      final values = [2, 0, 1];
      final tree = FenwickTree.fromList(values);
      values[0] = 999;
      audit(tree, [2, 0, 1]);
      tree.update(2, -1);
      expectErrorCode(() => tree.findKth(1), 'negative_frequency');
      expectErrorCode(() => tree.findKth(0), 'nonpositive_target');
      expectErrorCode(() => tree.findKth(3), 'exceeds_total');
      tree.update(2, 1);
      expect(tree.findKth(3)).toBe(3);
      expectErrorCode(() => tree.update(0, -1), 'index_out_of_range');
      expect(tree.findKth(3)).toBe(3);
      final empty = FenwickTree(0);
      expectErrorCode(() => empty.findKth(0), 'empty');
      expectErrorCode(() => empty.update(1, 0), 'index_out_of_range');
      expectErrorCode(() => empty.rangeSum(1, 1), 'index_out_of_range');
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
