/// Property tests for the garbage-collector lane over the in-lane
/// `pbt` package: collection conservation, reachability model checks,
/// and interning laws. Fixed seeds.
library;

import 'package:coding_adventures_garbage_collector/garbage_collector.dart'
    as gc;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

/// Builds a random gc.ConsCell graph: [n] cells with random car/cdr over
/// the allocated addresses plus negative sentinels. Returns addresses.
List<int> buildGraph(gc.MarkAndSweepGC collector, SplitMix64 rng, int n) {
  final addrs = <int>[];
  for (var i = 0; i < n; i++) {
    addrs.add(collector.allocate(gc.ConsCell(-1, -1)));
  }
  int pick() {
    final roll = rng.bounded(4);
    if (roll == 0 || addrs.isEmpty) return -1 - rng.bounded(3);
    return addrs[rng.bounded(addrs.length)];
  }

  for (final addr in addrs) {
    final cell = collector.derefMut(addr)! as gc.ConsCell;
    cell.car = pick();
    cell.cdr = pick();
  }
  return addrs;
}

/// Model reachability from [roots] over the live heap.
Set<int> reachable(gc.MarkAndSweepGC collector, List<gc.Value> roots) {
  final seen = <int>{};
  final stack = <int>[];
  void pushValue(gc.Value v) {
    if (v is gc.AddressValue) {
      stack.add(v.address);
    } else if (v is gc.IntValue && v.value >= 0) {
      stack.add(v.value);
    } else if (v is gc.ListValue) {
      for (final item in v.items) {
        pushValue(item);
      }
    }
  }

  for (final r in roots) {
    pushValue(r);
  }
  while (stack.isNotEmpty) {
    final addr = stack.removeLast();
    if (!seen.add(addr)) continue;
    final obj = collector.deref(addr);
    if (obj == null) continue;
    stack.addAll(obj.references());
  }
  // Only live heap addresses count.
  return {
    for (final a in seen)
      if (collector.isValidAddress(a)) a
  };
}

void main() {
  group('properties', () {
    test('collection conserves objects', () {
      check(
        'conservation',
        checkProperty<BigInt>(
          BigInt.from(1201),
          PbtOptions(numTests: 200, seed: BigInt.from(1201)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(40)).sample(rng),
          (n) {
            final collector = gc.MarkAndSweepGC();
            final rng = SplitMix64(n * BigInt.from(97) + BigInt.one);
            final addrs = buildGraph(collector, rng, n.toInt());
            final before = collector.heapSize();
            // Random roots: half the addresses plus noise.
            final roots = <gc.Value>[];
            for (final addr in addrs) {
              if (rng.bounded(2) == 0) {
                roots.add(gc.AddressValue(addr));
              }
            }
            roots.add(const gc.IntValue(-3));
            roots.add(const gc.AddressValue(0x99999));
            final freed = collector.collect(roots);
            if (freed + collector.heapSize() != before) return false;
            final stats = collector.stats();
            return stats.totalAllocations == before &&
                stats.totalCollections == 1 &&
                stats.totalFreed == freed &&
                stats.heapSize == collector.heapSize();
          },
        ),
      );
    });

    test('survivors are exactly the reachable set', () {
      check(
        'reachability',
        checkProperty<BigInt>(
          BigInt.from(1202),
          PbtOptions(numTests: 200, seed: BigInt.from(1202)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(40)).sample(rng),
          (n) {
            final collector = gc.MarkAndSweepGC();
            final rng = SplitMix64(n * BigInt.from(31) + BigInt.from(7));
            final addrs = buildGraph(collector, rng, n.toInt());
            final roots = <gc.Value>[];
            for (final addr in addrs) {
              final roll = rng.bounded(3);
              if (roll == 0) {
                roots.add(gc.AddressValue(addr));
              } else if (roll == 1) {
                roots.add(gc.IntValue(addr));
              }
            }
            final want = reachable(collector, roots);
            collector.collect(roots);
            for (final addr in addrs) {
              if (collector.isValidAddress(addr) != want.contains(addr)) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('repeated collects are stable', () {
      check(
        'stability',
        checkProperty<BigInt>(
          BigInt.from(1203),
          PbtOptions(numTests: 200, seed: BigInt.from(1203)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(40)).sample(rng),
          (n) {
            final collector = gc.MarkAndSweepGC();
            final rng = SplitMix64(n * BigInt.from(13) + BigInt.from(3));
            final addrs = buildGraph(collector, rng, n.toInt());
            final roots = [
              for (final addr in addrs)
                if (rng.bounded(2) == 0) gc.AddressValue(addr),
            ];
            final freed1 = collector.collect(roots);
            final size1 = collector.heapSize();
            final freed2 = collector.collect(roots);
            if (freed2 != 0) return false;
            if (collector.heapSize() != size1) return false;
            final stats = collector.stats();
            return stats.totalCollections == 2 && stats.totalFreed == freed1;
          },
        ),
      );
    });

    test('interning is idempotent and live', () {
      check(
        'intern-law',
        checkProperty<BigInt>(
          BigInt.from(1204),
          PbtOptions(numTests: 200, seed: BigInt.from(1204)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(20)).sample(rng),
          (n) {
            final collector = gc.MarkAndSweepGC();
            final table = gc.SymbolTable(collector);
            final names = [
              for (var i = 0; i < n.toInt(); i++) 's${i % 5}',
            ];
            final first = <String, int>{};
            for (final name in names) {
              final addr = table.intern(name);
              if (!collector.isValidAddress(addr)) return false;
              if (table.lookup(name) != addr) return false;
              first.putIfAbsent(name, () => addr);
              if (first[name] != addr) return false;
            }
            final all = table.allSymbols();
            if (all.length != first.length) return false;
            for (final entry in first.entries) {
              if (all[entry.key] != entry.value) return false;
            }
            return true;
          },
        ),
      );
    });
  });
}
