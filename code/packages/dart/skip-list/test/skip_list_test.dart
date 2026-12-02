// Tests for coding_adventures_skip_list (DT20).
//
// Part 1 mirrors the reference suites: empty behavior, insert/search/delete,
// sorted order, rank/byRank, inclusive/exclusive ranges, params, and tuning
// accessors. Part 2 is a seeded model-based sweep: 2,000 mixed operations
// against a plain-map oracle with sorted-order invariants checked after
// every step. Part 3 covers nullable values, string keys, and snapshot
// isolation (mutating the list never affects returned snapshots).

import 'dart:io';
import 'dart:math';

import 'package:coding_adventures_skip_list/coding_adventures_skip_list.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectPairsEqual<K, V>(List<(K, V)> actual, List<(K, V)> expected) {
  expect(actual.length).toEqual(expected.length);
  for (var i = 0; i < expected.length; i++) {
    expect(actual[i] == expected[i]).toBeTruthy();
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('reference/empty_list_behaves', (ctx) {
      final sl = SkipList<int, int>();
      expect(sl.length).toEqual(0);
      expect(sl.size()).toEqual(0);
      expect(sl.isEmpty).toBeTruthy();
      expect(sl.isNotEmpty).toBeFalsy();
      expect(sl.search(42)).toBeNull();
      expect(sl.contains(42)).toBeFalsy();
      expect(sl.containsKey(42)).toBeFalsy();
      expect(sl.rank(42)).toBeNull();
      expect(sl.byRank(0)).toBeNull();
      expect(sl.rangeQuery(1, 10, true).isEmpty).toBeTruthy();
      expect(sl.range(1, 10, false).isEmpty).toBeTruthy();
      expect(sl.toList().isEmpty).toBeTruthy();
      expect(sl.entries().isEmpty).toBeTruthy();
      expect(sl.entriesList().isEmpty).toBeTruthy();
      expect(sl.min()).toBeNull();
      expect(sl.max()).toBeNull();
      expect(sl.delete(42)).toBeFalsy();
      expect(sl.toString()).toEqual('SkipList([])');
      expect(sl.currentMax()).toEqual(1);
      return const Pass();
    })
    ..add('reference/insert_search_delete_and_reinsert_update', (ctx) {
      final sl = SkipList<int, String>();
      sl.insert(42, 'answer');
      sl.insert(7, 'lucky');
      expect(sl.search(42)).toEqual('answer');
      expect(sl.search(7)).toEqual('lucky');
      expect(sl.contains(42)).toBeTruthy();
      expect(sl.delete(42)).toBeTruthy();
      expect(sl.contains(42)).toBeFalsy();
      expect(sl.search(42)).toBeNull();
      expect(sl.delete(42)).toBeFalsy();
      sl.insert(7, 'changed');
      expect(sl.search(7)).toEqual('changed');
      expect(sl.length).toEqual(1);
      return const Pass();
    })
    ..add('reference/iteration_and_toList_are_sorted', (ctx) {
      final sl = SkipList<int, int>();
      for (final key in [3, 1, 2]) {
        sl.insert(key, key * 10);
      }
      expect(sl.toList()).toEqual([1, 2, 3]);
      expect(sl.keys.toList()).toEqual([1, 2, 3]);
      expect(sl.min()).toEqual(1);
      expect(sl.max()).toEqual(3);
      return const Pass();
    })
    ..add('reference/rank_and_byRank_use_0_based_sorted_order', (ctx) {
      final sl = SkipList<int, int>();
      for (final key in [10, 20, 30, 40, 50]) {
        sl.insert(key, key * 2);
      }
      expect(sl.rank(10)).toEqual(0);
      expect(sl.rank(30)).toEqual(2);
      expect(sl.rank(99)).toBeNull();
      expect(sl.byRank(0)).toEqual(10);
      expect(sl.byRank(3)).toEqual(40);
      expect(sl.byRank(10)).toBeNull();
      expect(sl.byRank(-1)).toBeNull();
      return const Pass();
    })
    ..add('reference/range_queries_honor_inclusivity', (ctx) {
      final sl = SkipList<int, int>();
      for (final key in [5, 12, 20, 37, 42, 50, 55, 63]) {
        sl.insert(key, key * 10);
      }
      expect(
        sl.rangeQuery(20, 55, true).map((e) => e.$1).toList(),
      ).toEqual([20, 37, 42, 50, 55]);
      expect(
        sl.rangeQuery(20, 55, false).map((e) => e.$1).toList(),
      ).toEqual([37, 42, 50]);
      expect(
        sl.range(20, 55, true).map((e) => e.$2).toList(),
      ).toEqual([200, 370, 420, 500, 550]);
      expect(sl.rangeQuery(55, 20, true).isEmpty).toBeTruthy();
      expect(
        sl.rangeQuery(37, 37, true).map((e) => e.$1).toList(),
      ).toEqual([37]);
      expect(sl.rangeQuery(37, 37, false).isEmpty).toBeTruthy();
      return const Pass();
    })
    ..add('reference/entries_carry_pairs_in_sorted_order', (ctx) {
      final sl = SkipList<int, String>();
      sl.insert(2, 'b');
      sl.insert(1, 'a');
      _expectPairsEqual(sl.entries(), [(1, 'a'), (2, 'b')]);
      _expectPairsEqual(sl.entriesList(), [(1, 'a'), (2, 'b')]);
      return const Pass();
    })
    ..add('reference/parameters_default_store_and_sanitize', (ctx) {
      final d = SkipList<int, int>();
      expect(d.maxLevel()).toEqual(32);
      expect(d.probability()).toEqual(0.5);
      final custom = SkipList<int, int>.withParams(8, 0.9);
      expect(custom.maxLevel()).toEqual(8);
      expect(custom.probability()).toEqual(0.9);
      expect(custom.currentMax()).toEqual(1);
      final alias = SkipList<int, int>.newWithParams(8, 0.9);
      expect(alias.maxLevel()).toEqual(8);
      final bad = SkipList<int, int>.withParams(0, 7.0);
      expect(bad.maxLevel()).toEqual(1);
      expect(bad.probability()).toEqual(0.5);
      final nan = SkipList<int, int>.withParams(4, double.nan);
      expect(nan.probability()).toEqual(0.5);
      return const Pass();
    })
    ..add('reference/currentMax_estimates_height_from_size', (ctx) {
      final sl = SkipList<int, int>();
      expect(sl.currentMax()).toEqual(1);
      for (var i = 0; i < 100; i++) {
        sl.insert(i, i);
      }
      expect(sl.currentMax()).toEqual(7);
      final capped = SkipList<int, int>.withParams(4, 0.5);
      for (var i = 0; i < 100; i++) {
        capped.insert(i, i);
      }
      expect(capped.currentMax()).toEqual(4);
      return const Pass();
    })
    ..add('model/2000_mixed_ops_agree_with_map_oracle', (ctx) {
      final rng = Random(0x51A9);
      final sl = SkipList<int, int>();
      final oracle = <int, int>{};
      for (var step = 0; step < 2000; step++) {
        final op = rng.nextInt(100);
        final key = rng.nextInt(120);
        if (op < 45) {
          final value = rng.nextInt(1000);
          sl.insert(key, value);
          oracle[key] = value;
        } else if (op < 65) {
          expect(sl.delete(key)).toEqual(oracle.containsKey(key));
          oracle.remove(key);
        } else if (op < 85) {
          expect(sl.search(key)).toEqual(oracle[key]);
        } else {
          final lo = rng.nextInt(120);
          final hi = rng.nextInt(120);
          final inclusive = rng.nextBool();
          final want = oracle.keys
              .where(
                (k) => inclusive ? (k >= lo && k <= hi) : (k > lo && k < hi),
              )
              .toList()
            ..sort();
          expect(
            sl.rangeQuery(lo, hi, inclusive).map((e) => e.$1).toList(),
          ).toEqual(want);
        }
        final sortedKeys = oracle.keys.toList()..sort();
        expect(sl.toList()).toEqual(sortedKeys);
        expect(sl.length).toEqual(oracle.length);
        expect(sl.isEmpty).toEqual(oracle.isEmpty);
        if (sortedKeys.isNotEmpty) {
          final sample = sortedKeys[rng.nextInt(sortedKeys.length)];
          expect(sl.rank(sample)).toEqual(sortedKeys.indexOf(sample));
          expect(sl.min()).toEqual(sortedKeys.first);
          expect(sl.max()).toEqual(sortedKeys.last);
        }
      }
      return const Pass();
    })
    ..add('edge_cases/nullable_values_round_trip_and_delete_cleanly', (ctx) {
      final sl = SkipList<int, int?>();
      sl.insert(1, null);
      expect(sl.contains(1)).toBeTruthy();
      expect(sl.search(1)).toBeNull();
      expect(sl.delete(1)).toBeTruthy();
      expect(sl.contains(1)).toBeFalsy();
      expect(sl.delete(1)).toBeFalsy();
      return const Pass();
    })
    ..add('edge_cases/string_keys_sort_lexicographically', (ctx) {
      final sl = SkipList<String, int>();
      sl.insert('pear', 1);
      sl.insert('apple', 2);
      sl.insert('fig', 3);
      expect(sl.toList()).toEqual(['apple', 'fig', 'pear']);
      expect(sl.rank('fig')).toEqual(1);
      expect(sl.byRank(2)).toEqual('pear');
      expect(
        sl.rangeQuery('b', 'g', true).map((e) => e.$1).toList(),
      ).toEqual(['fig']);
      return const Pass();
    })
    ..add('edge_cases/snapshots_isolate_later_mutations', (ctx) {
      final sl = SkipList<int, int>();
      sl.insert(1, 10);
      sl.insert(2, 20);
      final keys = sl.toList();
      final pairs = sl.entries();
      sl.insert(3, 30);
      sl.delete(1);
      expect(keys).toEqual([1, 2]);
      _expectPairsEqual(pairs, [(1, 10), (2, 20)]);
      return const Pass();
    })
    ..add('edge_cases/delete_updates_size_and_extrema', (ctx) {
      final sl = SkipList<int, int>();
      for (var i = 0; i < 10; i++) {
        sl.insert(i, i);
      }
      expect(sl.delete(0)).toBeTruthy();
      expect(sl.delete(9)).toBeTruthy();
      expect(sl.min()).toEqual(1);
      expect(sl.max()).toEqual(8);
      expect(sl.length).toEqual(8);
      expect(sl.size()).toEqual(8);
      expect(sl.isNotEmpty).toBeTruthy();
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
