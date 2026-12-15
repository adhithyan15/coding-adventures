/// Hostile-input fuzz campaign for `coding_adventures_cfbwriter`,
/// using the in-lane `fuzz` package: raw bytes (0–255 only, so the
/// RangeError integer boundaries — pinned by committed tests — stay
/// out of scope) decode into hostile names (arbitrary UTF-16 units
/// including lone surrogates, overlong) and payloads spanning the
/// cutoff. `writeCfb` must never throw on such inputs, and every
/// input must produce identical bytes on a second run. Fixed seed,
/// so the campaign reproduces exactly.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_cfbwriter/cfbwriter.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

import 'cfbwriter_test.dart' as unit;

/// Decode hostile bytes into name/data pairs.
///
/// The first byte picks 0–4 streams; each stream takes a unit count
/// (0–40, spanning the truncation boundary), units drawn from the
/// full 0–0xFFFF range (lone surrogates included), then a size class
/// byte mapping onto boundary sizes plus a bounded random tail.
List<(String, List<int>)> decodePairs(Uint8List input) {
  final bytes = [...input];
  while (bytes.length < 16) {
    bytes.add(bytes.length * 37 & 0xFF);
  }
  var pos = 0;
  int take() => bytes[pos++ % bytes.length];
  final n = take() % 5;
  final pairs = <(String, List<int>)>[];
  for (var s = 0; s < n; s++) {
    final unitCount = take() % 41;
    final units = <int>[];
    for (var i = 0; i < unitCount; i++) {
      units.add((take() << 8) | take());
    }
    final sizeClass = take();
    final int size;
    switch (sizeClass % 10) {
      case 0:
        size = 0;
      case 1:
        size = 1;
      case 2:
        size = 63;
      case 3:
        size = 64;
      case 4:
        size = 512;
      case 5:
        size = 4095;
      case 6:
        size = 4096;
      case 7:
        size = 4097;
      case 8:
        size = 8192;
      default:
        size = take() * 17 % 3000;
    }
    pairs.add((
      String.fromCharCodes(units),
      List.generate(size, (_) => take()),
    ));
  }
  return pairs;
}

String runAll(Uint8List input) {
  final pairs = decodePairs(input);
  final bytes = writeCfb(pairs);
  // Reopen through the test reader: every byte pattern the writer
  // emits must stay readable.
  final cf = unit.mustOpen(bytes);
  final names = cf.streamNames();
  var hash = 0x811c9dc5;
  void mix(int v) {
    hash = ((hash ^ (v & 0xFF)) * 0x01000193) & 0xFFFFFFFF;
    hash = ((hash ^ ((v >> 8) & 0xFF)) * 0x01000193) & 0xFFFFFFFF;
  }

  mix(bytes.length);
  mix(names.length);
  for (final n in names) {
    for (final u in n.codeUnits) {
      mix(u);
    }
  }
  for (final e in cf.entries) {
    mix(e.start);
    mix(e.size);
  }
  // Determinism within the run: same pairs, same bytes.
  final again = writeCfb(pairs);
  if (!unit.listsEqual(bytes, again)) {
    throw StateError('nondeterministic output');
  }
  return '${bytes.length}:$hash';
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
    ..add('fuzz/write-never-throws', (_) {
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.filled(64, 0)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 2000, seed: BigInt.from(22021)),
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
