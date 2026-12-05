/// Hostile-input fuzz campaign for the irc-framing lane over the
/// in-lane `fuzz` package: arbitrary byte chunks (NULs, lone CRs/LFs,
/// 0xFF, huge runs) fed in random splits with random drains. Feeding
/// and draining must never throw; the run must be deterministic; and
/// output bytes must never exceed input bytes. Fixed seed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_irc_framing/irc_framing.dart';
import 'package:test/test.dart';

/// Splits [input] into hostile chunks and drains on a hostile
/// schedule, returning a fingerprint of everything observed.
String runSchedule(Uint8List input, int schedule) {
  final f = Framer();
  final out = StringBuffer();
  var totalFed = 0;
  var totalOut = 0;
  var i = 0;
  var step = 0;
  while (i < input.length) {
    // Hostile chunk lengths: 0, 1, small, and overlong.
    final len = switch ((schedule + step) % 6) {
      0 => 0,
      1 => 1,
      2 => 7,
      3 => 511,
      4 => 512,
      _ => 64,
    };
    final end = (i + len).clamp(0, input.length);
    final chunk = input.sublist(i, end);
    i = end == i ? input.length : end;
    totalFed += chunk.length;
    f.feed(chunk);
    out.write('s${f.bufferSize()}');
    // Hostile drain schedule.
    if ((schedule >> step) % 3 == 0) {
      for (final frame in f.frames()) {
        totalOut += frame.length;
        out.write('f${frame.length}:');
        for (final b in frame.take(4)) {
          out.write(b.toRadixString(16));
        }
        out.write(';');
      }
    }
    step++;
    if (step > 10000) break;
  }
  for (final frame in f.frames()) {
    totalOut += frame.length;
  }
  out.write('t$totalFed/$totalOut');
  if (totalOut > totalFed) {
    throw StateError('output exceeded input');
  }
  return out.toString();
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  var crlf = 0;
  for (var i = 0; i + 1 < input.length; i++) {
    if (input[i] == 13 && input[i + 1] == 10) crlf++;
  }
  cov.recordEdge(crlf % 64);
  try {
    final a = runSchedule(input, input.length);
    final b = runSchedule(input, input.length);
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    return const OutcomePass();
  } catch (_) {
    // feed/frames are total: any escape is a fail-closed violation.
    return const OutcomeCrash('unexpected-throw', ['framer']);
  }
}

void main() {
  test('fuzz hostile chunks never throw and stay consistent', () {
    final corpus = <Uint8List>[
      Uint8List.fromList('NICK a\r\n'.codeUnits),
      Uint8List.fromList([13, 10, 13, 10]),
      Uint8List.fromList([255, 0, 13, 10, 65]),
      Uint8List.fromList(List<int>.filled(600, 65)),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(
          maxIterations: 3000, seed: BigInt.from(999), maxInputLen: 256),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(3000));
  });
}
