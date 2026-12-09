/// Fuzz campaign for `coding_adventures_http1_empty_trailer_section`,
/// using the in-lane `fuzz` package: hostile bytes frame
/// trailer sections, and the model asserts decoding only ever
/// throws [Http1EmptyTrailerSectionError], stays deterministic,
/// and keeps accepted splits exact. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_http1_empty_trailer_section/http1_empty_trailer_section.dart';
import 'package:test/test.dart';

Object _run(Uint8List input) {
  try {
    return decodeHttp1EmptyTrailerSection(input);
  } on Http1EmptyTrailerSectionError catch (e) {
    return e;
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  cov.recordEdge(40 + input.length % 32);

  try {
    final a = _run(input);
    cov.recordEdge(a is Http1EmptyTrailerSection ? 80 : 81);
    final b = _run(input);
    // Values carry no `==` (like the reference, which derives no
    // `PartialEq` for them), so determinism compares field by field.
    final same = a is Http1EmptyTrailerSection && b is Http1EmptyTrailerSection
        ? a.encodedSection.length == b.encodedSection.length &&
            a.remainder.length == b.remainder.length
        : a == b;
    if (!same) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a is Http1EmptyTrailerSection) {
      // Accepted sections consume exactly one CRLF.
      if (a.encodedSection.length != 2 ||
          a.encodedSection.length + a.remainder.length != input.length) {
        return OutcomeCrash('bad-split', ['decode']);
      }
    } else if (a is Http1EmptyTrailerSectionError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on Http1EmptyTrailerSectionError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList('\r\n'.codeUnits),
      Uint8List.fromList('\r\nnext'.codeUnits),
      Uint8List.fromList('\r'.codeUnits),
      Uint8List.fromList('\n'.codeUnits),
      Uint8List.fromList('X'.codeUnits),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 692); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(692)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, well-formed', () {
      final report = runCampaign();
      expect(report.crashes, isEmpty,
          reason: report.crashes
              .map((c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}')
              .join('; '));
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
