/// Hostile-input fuzz campaign for the rope lane over the in-lane
/// `fuzz` package: op scripts (concat/split/insert/delete/rebalance
/// with hostile indices) over hostile strings, model-checked against
/// plain-string rune ops. Nothing may throw; every script must be
/// deterministic. Fixed seed.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_rope/rope.dart';
import 'package:test/test.dart';

String hostileChunk(int seed, int len) {
  final sb = StringBuffer();
  var s = seed;
  for (var i = 0; i < len; i++) {
    s = (s * 1103515245 + 12345) & 0x7fffffff;
    switch (s % 10) {
      case 0:
        sb.write('é');
      case 1:
        sb.write('😀');
      case 2:
        sb.write('\x00');
      case 3:
        sb.write('\n');
      default:
        sb.writeCharCode(97 + (s % 26));
    }
  }
  return sb.toString();
}

/// Runs one script, returning observations (or 'DIVERGE').
String runScript(Uint8List input) {
  var rope = ropeFromString(hostileChunk(1, input.length % 24));
  var model = ropeToString(rope);
  final out = StringBuffer();
  var i = 0;

  bool checkModel() {
    if (ropeToString(rope) != model) return false;
    if (rope.length != model.runes.length) return false;
    return true;
  }

  int nextByte() => i < input.length ? input[i++] : 0;

  while (i < input.length) {
    final op = nextByte() % 7;
    final a = nextByte() - 64;
    final b = nextByte() % 32;
    switch (op) {
      case 0: // concat a chunk
        final chunk = hostileChunk(a, b % 8);
        rope = concat(rope, ropeFromString(chunk));
        model += chunk;
      case 1: // split, keep one side, rejoin check
        final parts = split(rope, a);
        rope = concat(parts.$1, parts.$2);
      case 2: // insert
        final chunk = hostileChunk(b, a.abs() % 8);
        rope = insert(rope, a, chunk);
        final runes = model.runes.toList();
        final at = a.clamp(0, runes.length);
        model = String.fromCharCodes([
          ...runes.sublist(0, at),
          ...chunk.runes,
          ...runes.sublist(at),
        ]);
      case 3: // delete
        rope = delete(rope, a, b);
        final runes = model.runes.toList();
        final start = a.clamp(0, runes.length);
        final end = (start + (b < 0 ? 0 : b)).clamp(0, runes.length);
        model = String.fromCharCodes([
          ...runes.sublist(0, start),
          ...runes.sublist(end),
        ]);
      case 4: // substring observation
        out.write(substring(rope, a, a + b));
        out.write(';');
      case 5: // index observation
        out.write(index(rope, a) ?? '#');
        out.write(';');
      default: // rebalance
        rope = rebalance(rope);
    }
    if (!checkModel()) return 'DIVERGE';
    out.write('${rope.length},${rope.depth()};');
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
    // Every op clamps: nothing may throw.
    return const OutcomeCrash('unexpected-throw', ['rope']);
  }
}

void main() {
  test('fuzz hostile edit scripts match the model', () {
    final corpus = <Uint8List>[
      Uint8List.fromList([0, 1, 2, 3, 4, 5]),
      Uint8List.fromList([255, 255, 0, 128, 64]),
      Uint8List.fromList('hello'.codeUnits),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(
          maxIterations: 3000, seed: BigInt.from(1212), maxInputLen: 64),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(3000));
  });
}
