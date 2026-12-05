/// Hostile-input fuzz campaign for the irc-proto lane over the
/// in-lane `fuzz` package: arbitrary lines (NULs, unicode spaces,
/// colon soup, lone CRs). Parsing must throw only [ParseError];
/// serializing accepted messages must succeed; everything must be
/// deterministic. Fixed seed.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_irc_proto/irc_proto.dart';
import 'package:test/test.dart';

String fingerprint(Message msg) {
  final sb = StringBuffer();
  sb.write('${msg.prefix}|${msg.command}|');
  for (final p in msg.params) {
    sb.write('$p;');
  }
  sb.write('|${utf8.decode(serialize(msg), allowMalformed: true)}');
  return sb.toString();
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  // Alternate decodings so every byte value gets exercised: half the
  // time malformed-tolerant UTF-8, otherwise latin-1.
  final asUtf8 = input.isNotEmpty && input[0].isEven;
  final line = asUtf8
      ? utf8.decode(input, allowMalformed: true)
      : String.fromCharCodes(input);
  cov.recordEdge(input.length % 64);
  cov.recordEdge(line.length % 64);

  String? run() {
    try {
      final msg = parse(line);
      cov.recordEdge(msg.params.length % 16);
      return fingerprint(msg);
    } on ParseError catch (e) {
      // Fail-closed engine errors carry hostile slices safely.
      cov.recordEdge(e.message.length % 64);
      return null;
    }
  }

  try {
    final a = run();
    final b = run();
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    return const OutcomePass();
  } catch (_) {
    // Only ParseError may escape parse (caught above); anything else
    // is a fail-closed violation.
    return const OutcomeCrash('unexpected-throw', ['proto']);
  }
}

void main() {
  test('fuzz hostile lines fail closed and stay consistent', () {
    final corpus = <Uint8List>[
      Uint8List.fromList('NICK alice'.codeUnits),
      Uint8List.fromList(':p PRIVMSG #c :hi there'.codeUnits),
      Uint8List.fromList([58, 32, 58, 0, 255, 13, 10]),
      Uint8List.fromList(':::::'.codeUnits),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(
          maxIterations: 3000, seed: BigInt.from(1616), maxInputLen: 128),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(3000));
  });
}
