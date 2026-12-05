/// Hostile-input fuzz campaign for the garbage-collector lane over
/// the in-lane `fuzz` package: op scripts (allocate/mutate/collect/
/// intern with hostile addresses and shapes) that must never throw
/// and must be deterministic. Collection results are model-checked
/// against a reachability oracle. Fixed seed.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_garbage_collector/garbage_collector.dart';
import 'package:test/test.dart';

Set<int> reachable(MarkAndSweepGC gc, List<Value> roots) {
  final seen = <int>{};
  final stack = <int>[];
  void pushValue(Value v) {
    if (v is AddressValue) {
      stack.add(v.address);
    } else if (v is IntValue && v.value >= 0) {
      stack.add(v.value);
    } else if (v is ListValue) {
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
    final obj = gc.deref(addr);
    if (obj == null) continue;
    stack.addAll(obj.references());
  }
  return {
    for (final a in seen)
      if (gc.isValidAddress(a)) a
  };
}

/// Runs one script, returning observations (or 'DIVERGE').
String runScript(Uint8List input) {
  final gc = MarkAndSweepGC();
  final table = SymbolTable(gc);
  final addrs = <int>[];
  final out = StringBuffer();
  var i = 0;

  int nextByte() => i < input.length ? input[i++] : 0;
  int hostileAddr() =>
      nextByte() % 5 == 0 ? 0x10000 + (nextByte() % 8) : nextByte() - 100;

  Value hostileValue(int depth) {
    switch (nextByte() % 7) {
      case 0:
        return AddressValue(hostileAddr());
      case 1:
        return IntValue(nextByte() - 100);
      case 2:
        return StrValue('s${nextByte()}');
      case 3:
        return BoolValue(nextByte().isEven);
      case 4:
        return const NilValue();
      case 5:
        if (depth >= 3) return const NilValue();
        return ListValue([
          hostileValue(depth + 1),
          hostileValue(depth + 1),
        ]);
      default:
        return AddressValue(
            addrs.isEmpty ? 0x10000 : addrs[nextByte() % addrs.length]);
    }
  }

  while (i < input.length) {
    switch (nextByte() % 6) {
      case 0: // allocate cons
        addrs.add(gc.allocate(ConsCell(nextByte() - 100, nextByte() - 100)));
      case 1: // allocate symbol
        addrs.add(gc.allocate(Symbol('sym${nextByte()}')));
      case 2: // allocate closure
        addrs.add(gc.allocate(LispClosure('code', {
          'a': nextByte() - 100,
          'b': nextByte() - 100,
        }, [
          'p'
        ])));
      case 3: // mutate a cell
        if (addrs.isNotEmpty) {
          final obj = gc.derefMut(addrs[nextByte() % addrs.length]);
          if (obj is ConsCell) {
            obj.car = nextByte() - 100;
            obj.cdr = nextByte() - 100;
          }
        }
      case 4: // collect with hostile roots
        final roots = [hostileValue(0), hostileValue(0)];
        final before = gc.heapSize();
        final wantLive = reachable(gc, roots);
        final freed = gc.collect(roots);
        if (freed + gc.heapSize() != before) return 'DIVERGE';
        for (final addr in addrs) {
          if (gc.isValidAddress(addr) != wantLive.contains(addr)) {
            return 'DIVERGE';
          }
        }
        out.write('c$freed/${gc.heapSize()};');
      default: // intern
        final addr = table.intern('n${nextByte() % 4}');
        addrs.add(addr);
        out.write('i$addr;');
    }
    out.write('s${gc.stats().totalFreed};');
  }
  return out.toString();
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  cov.recordEdge(text.length % 64);
  try {
    final a = runScript(input);
    final b = runScript(input);
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    if (a == 'DIVERGE') {
      return const OutcomeCrash('model-divergence', ['oracle-mismatch']);
    }
    cov.recordEdge(a.length % 64);
    return const OutcomePass();
  } catch (_) {
    // The collector is total over hostile inputs: any escape is a
    // fail-closed violation.
    return const OutcomeCrash('unexpected-throw', ['gc']);
  }
}

void main() {
  test('fuzz hostile gc scripts match the oracle', () {
    final corpus = <Uint8List>[
      Uint8List.fromList([0, 1, 2, 3, 4, 5]),
      Uint8List.fromList([4, 4, 4, 4]),
      Uint8List.fromList([5, 5, 0, 1, 2]),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(
          maxIterations: 2000, seed: BigInt.from(1313), maxInputLen: 64),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(2000));
  });
}
