/// Hostile-input fuzz campaign for the symbolic-ir lane over the
/// in-lane `fuzz` package: hostile node trees (weird strings, huge
/// ints, NaN/inf payloads, deep nesting) exercised through display,
/// equality, hashing, and rational normalization. Nothing may throw
/// except the documented zero-denominator [StateError]; everything
/// must be deterministic. Fixed seed.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart';
import 'package:test/test.dart';

String hostileString(int seed, int len) {
  final sb = StringBuffer();
  var s = seed;
  for (var i = 0; i < len; i++) {
    s = (s * 1103515245 + 12345) & 0x7fffffff;
    switch (s % 8) {
      case 0:
        sb.write('"');
      case 1:
        sb.write('(');
      case 2:
        sb.write(',');
      case 3:
        sb.write('é');
      case 4:
        sb.write('\x00');
      default:
        sb.writeCharCode(97 + (s % 26));
    }
  }
  return sb.toString();
}

double hostileDouble(int b0, int b1) {
  switch (b0 % 8) {
    case 0:
      return double.nan;
    case 1:
      return double.infinity;
    case 2:
      return double.negativeInfinity;
    case 3:
      return -0.0;
    case 4:
      return b1 / 13.0;
    case 5:
      return (b1 - 128) * 1e100;
    case 6:
      return (b1 - 128) * 1e-100;
    default:
      return b1.toDouble();
  }
}

IRNode treeFromBytes(Uint8List input) {
  var cursor = 0;
  int next() => cursor < input.length ? input[cursor++] : 0;

  IRNode gen(int depth) {
    final b = next();
    if (depth >= 5) {
      return sym(hostileString(b, b % 6));
    }
    switch (b % 8) {
      case 0:
        return sym(hostileString(b, b % 8));
      case 1:
        return intNode((b - 128) * 1000003);
      case 2:
        final denom = (next() % 17) - 8;
        if (denom == 0) return intNode(b);
        return rat((b - 128) * 7919, denom);
      case 3:
        return flt(hostileDouble(b, next()));
      case 4:
        return strNode(hostileString(b, b % 8));
      default:
        final arity = b % 4;
        return apply(sym('F${b % 3}'), [
          for (var i = 0; i < arity; i++) gen(depth + 1),
        ]);
    }
  }

  return gen(0);
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  cov.recordEdge(text.length % 64);

  String run() {
    final node = treeFromBytes(input);
    final sb = StringBuffer();
    sb.write(node.toString());
    sb.write('|${node.hashCode}');
    sb.write('|${node == node}');
    cov.recordEdge(sb.length % 128);
    return sb.toString();
  }

  try {
    final a = run();
    final b = run();
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    return const OutcomePass();
  } catch (_) {
    // Total over these inputs (zero denominators excluded by
    // construction): any escape is a fail-closed violation.
    return const OutcomeCrash('unexpected-throw', ['ir']);
  }
}

void main() {
  test('fuzz hostile trees never throw and stay consistent', () {
    final corpus = <Uint8List>[
      Uint8List.fromList([0, 1, 2, 3, 4, 5]),
      Uint8List.fromList([255, 255, 0, 128]),
      Uint8List.fromList('Add(x, 1)'.codeUnits),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(
          maxIterations: 3000, seed: BigInt.from(1515), maxInputLen: 64),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(3000));
  });
}
