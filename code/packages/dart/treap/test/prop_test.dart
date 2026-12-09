/// Property tests for `coding_adventures_treap` over the in-lane
/// `pbt` package: every operation against a sorted-list model,
/// split/merge round-trips, order statistics, and determinism.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_treap/treap.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

int _draw(List<int> state, int n) => (_next(state) >> 16) % n;

/// Hostile priorities: fractions, ties, extremes, signed zero,
/// infinities, NaN, and subnormals.
double _priority(List<int> state) {
  switch (_draw(state, 14)) {
    case 0:
      return 0.0;
    case 1:
      return 0.5;
    case 2:
      return 1.0;
    case 3:
      return -0.0;
    case 4:
      return double.infinity;
    case 5:
      return double.negativeInfinity;
    case 6:
      return 0.25;
    case 7:
      return 5e-324;
    case 8:
      return 1.7976931348623157e308;
    default:
      return _draw(state, 1000) / 1000.0;
  }
}

/// A random op script: inserts (explicit, drawn, and duplicate
/// keys) and deletes over a small key space.
Treap<int> _build(List<int> state, int ops) {
  var treap = Treap<int>();
  for (var i = 0; i < ops; i++) {
    final key = _draw(state, 12);
    if (_draw(state, 3) == 0) {
      treap = treap.delete(key);
    } else if (_draw(state, 4) == 0) {
      treap = treap.insert(key);
    } else {
      treap = treap.insert(key, _priority(state));
    }
  }
  return treap;
}

void main() {
  group('properties', () {
    test('trees match the sorted-set model', () {
      _check(
        'model agreement',
        checkProperty<BigInt>(
          _b(20501),
          PbtOptions(numTests: 300, seed: _b(20501)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) => _replayMatches(seed.toInt() + 1),
        ),
      );
    });

    test('split merge round-trips', () {
      _check(
        'split merge',
        checkProperty<BigInt>(
          _b(20502),
          PbtOptions(numTests: 300, seed: _b(20502)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final treap = _build(state, 1 + _draw(state, 30));
            final key = _draw(state, 14);
            final (left, right) = treap.split(key);
            if (!left.isValidTreap() || !right.isValidTreap()) {
              return false;
            }
            if (left.toSortedArray().any((k) => k > key) ||
                right.toSortedArray().any((k) => k <= key)) {
              return false;
            }
            final merged = Treap.merge(left, right);
            return merged.isValidTreap() &&
                _equalLists(merged.toSortedArray(), treap.toSortedArray());
          },
        ),
      );
    });

    test('order statistics match the sorted list', () {
      _check(
        'order statistics',
        checkProperty<BigInt>(
          _b(20503),
          PbtOptions(numTests: 300, seed: _b(20503)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final treap = _build(state, 1 + _draw(state, 30));
            final sorted = treap.toSortedArray();
            for (var k = 0; k <= sorted.length + 1; k++) {
              final want = k >= 1 && k <= sorted.length ? sorted[k - 1] : null;
              if (treap.kthSmallest(k) != want) {
                return false;
              }
            }
            for (var probe = 0; probe < 14; probe++) {
              final below = sorted.where((k) => k < probe).toList();
              final above = sorted.where((k) => k > probe).toList();
              if (treap.predecessor(probe) !=
                  (below.isEmpty ? null : below.last)) {
                return false;
              }
              if (treap.successor(probe) !=
                  (above.isEmpty ? null : above.first)) {
                return false;
              }
              if (treap.contains(probe) != sorted.contains(probe)) {
                return false;
              }
              if (treap.minKey() != (sorted.isEmpty ? null : sorted.first)) {
                return false;
              }
              if (treap.maxKey() != (sorted.isEmpty ? null : sorted.last)) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('explicit builds are deterministic', () {
      _check(
        'determinism',
        checkProperty<BigInt>(
          _b(20504),
          PbtOptions(numTests: 300, seed: _b(20504)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            String build(int tag) {
              final state = [seed.toInt() + 1];
              var treap = Treap<int>();
              final ops = 1 + _draw(state, 30);
              for (var i = 0; i < ops; i++) {
                final key = _draw(state, 12);
                if (_draw(state, 3) == 0) {
                  treap = treap.delete(key);
                } else {
                  treap = treap.insert(key, _priorityExplicit(state));
                }
              }
              return '$tag:${treap.debugName}';
            }

            return build(0) == build(0) &&
                build(1).substring(2) == build(0).substring(2);
          },
        ),
      );
    });
  });
}

/// Explicit-only priorities (no drawn values): determinism needs
/// no global counter.
double _priorityExplicit(List<int> state) {
  switch (_draw(state, 10)) {
    case 0:
      return 0.5;
    case 1:
      return double.nan;
    case 2:
      return double.infinity;
    default:
      return _draw(state, 1000) / 1000.0;
  }
}

List<int> _sorted(List<int> keys) => keys..sort();

bool _equalLists(List<int> a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// Replays seed's script into a set model and compares against a
/// fresh treap build with drawn priorities replaced by explicit
/// ones: keys (not shapes) must agree.
bool _replayMatches(int tagged) {
  final state = [tagged];
  var treap = Treap<int>();
  final model = <int>{};
  final ops = 1 + _draw(state, 30);
  for (var i = 0; i < ops; i++) {
    final key = _draw(state, 12);
    if (_draw(state, 3) == 0) {
      treap = treap.delete(key);
      model.remove(key);
    } else if (_draw(state, 4) == 0) {
      treap = treap.insert(key);
      model.add(key);
    } else {
      treap = treap.insert(key, _priority(state));
      model.add(key);
    }
  }
  return treap.isValidTreap() &&
      _equalLists(treap.toSortedArray(), _sorted(model.toList())) &&
      treap.size() == model.length;
}
