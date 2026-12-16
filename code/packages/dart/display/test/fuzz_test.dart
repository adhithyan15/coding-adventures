/// Op-sequence fuzz campaign for `coding_adventures_display`,
/// using the in-lane `fuzz` package: raw bytes decode to driver
/// operations on a compact screen. Every campaign must keep the
/// cursor in bounds, the snapshot consistent, and reproduce the
/// exact memory + cursor on replay. Nothing may throw: all
/// inputs stay in-range, so the API is total here.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_display/display.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

DisplayDriver freshCompact() {
  final config = DisplayConfig.compact();
  return DisplayDriver(
      config, List.filled(config.columns * config.rows * bytesPerCell, 0));
}

void applyByteOp(DisplayDriver d, int kind, int a, int b, int c) {
  switch (kind % 6) {
    case 0:
      d.putChar(a);
    case 1:
      d.putCharAt(a % 12, b % 44, c, a);
    case 2:
      d.setCursor(a % 12, b % 44);
    case 3:
      d.clear();
    case 4:
      d.scroll();
    default:
      d.puts(String.fromCharCodes([32 + (a % 95), 32 + (b % 95)]));
  }
}

String dumpDriver(DisplayDriver d) {
  final snap = d.snapshot();
  return '${d.getCursor().row},${d.getCursor().col}|'
      '${snap.lines.join('\n')}|${d.memory.join(',')}';
}

String runAll(Uint8List input) {
  final d = freshCompact();
  for (var i = 0; i + 2 < input.length; i += 3) {
    applyByteOp(
        d, input[i], input[i + 1], input[i + 2], input[(i + 3) % input.length]);
    final c = d.getCursor();
    if (c.row < 0 ||
        c.col < 0 ||
        c.row >= d.config.rows ||
        c.col >= d.config.columns) {
      throw StateError('cursor escaped');
    }
  }
  final snap = d.snapshot();
  if (snap.lines.length != d.config.rows) {
    throw StateError('snapshot row count diverged');
  }
  final first = dumpDriver(d);
  // Replay determinism: rebuild from scratch, compare dumps.
  final replay = freshCompact();
  for (var i = 0; i + 2 < input.length; i += 3) {
    applyByteOp(replay, input[i], input[i + 1], input[i + 2],
        input[(i + 3) % input.length]);
  }
  if (dumpDriver(replay) != first) {
    throw StateError('nondeterministic replay');
  }
  return first;
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  try {
    final first = runAll(input);
    cov.recordEdge(100 + (first.length % 16));
    if (runAll(input) != first) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    return const OutcomePass();
  } catch (_) {
    return const OutcomeCrash('model-divergence', ['unexpected-throw']);
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('fuzz/ops-never-diverge', (_) {
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.filled(64, 0)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
        // putChar bytes incl. specials, then scrolls.
        Uint8List.fromList([0, 65, 0, 0, 10, 0, 0, 9, 0, 4, 0, 0]),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 3000, seed: BigInt.from(22421)),
        target,
      );
      if (report.crashes.isNotEmpty) {
        throw StateError(
          'fuzz crashes: ${report.crashes.take(5).join('; ')}',
        );
      }
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
