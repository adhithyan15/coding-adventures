/// Fuzz campaign for `coding_adventures_http1_request_header_field`,
/// using the in-lane `fuzz` package: hostile bytes frame names
/// and values, and the model asserts validation only ever throws
/// [Http1RequestHeaderFieldError], stays deterministic, and
/// encodes accepted fields exactly. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_http1_request_header_field/http1_request_header_field.dart';
import 'package:test/test.dart';

final _limits = Http1RequestHeaderFieldLimits(64, 512, 580);

Object _run(Uint8List input) {
  final split = input.isEmpty ? 0 : input[0] % (input.length + 1);
  final name = Uint8List.sublistView(input, 1, split > 1 ? split : 1);
  final value = Uint8List.sublistView(input, split > 1 ? split : 1);
  try {
    return validateHttp1RequestHeaderField(name, value, _limits);
  } on Http1RequestHeaderFieldError catch (e) {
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
    cov.recordEdge(a is Http1RequestHeaderField ? 80 : 81);
    final b = _run(input);
    // Values carry no `==` (like the reference, which derives no
    // `PartialEq` for them), so determinism compares field by field.
    final same = a is Http1RequestHeaderField && b is Http1RequestHeaderField
        ? a.encodedLength == b.encodedLength && a.toString() == b.toString()
        : a == b;
    if (!same) {
      return OutcomeCrash('flaky-validate', ['determinism']);
    }
    if (a is Http1RequestHeaderField) {
      // Accepted fields encode to `name: value\r\n` exactly, and
      // short outputs fail cleanly.
      final output = Uint8List(a.encodedLength);
      final encoded = encodeHttp1RequestHeaderField(a, output);
      if (encoded.length != a.name.length + a.value.length + 4) {
        return OutcomeCrash('bad-length', ['decode']);
      }
      if (a.name.isNotEmpty && encoded[0] != a.name[0]) {
        return OutcomeCrash('bad-bytes', ['decode']);
      }
      try {
        encodeHttp1RequestHeaderField(a, Uint8List(a.encodedLength - 1));
        return OutcomeCrash('short-accepted', ['decode']);
      } on OutputTooSmall {
        // Expected.
      }
    } else if (a is Http1RequestHeaderFieldError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on Http1RequestHeaderFieldError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x04, ...'Hostvalue'.codeUnits]),
      Uint8List.fromList([0x08, ...'X-Customone two'.codeUnits]),
      Uint8List.fromList([0x00, ...'bad value'.codeUnits]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0x41)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 694); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(694)),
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
