/// Fuzz campaign for `coding_adventures_http1_fixed_request_body`,
/// using the in-lane `fuzz` package: hostile bytes frame bodies
/// and length values, and the model asserts validation only ever
/// throws [Http1FixedRequestBodyError], stays deterministic, and
/// encodes accepted lengths exactly. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_http1_fixed_request_body/http1_fixed_request_body.dart';
import 'package:coding_adventures_http1_request_header_field/http1_request_header_field.dart'
    as header_field;
import 'package:test/test.dart';

final _limits = Http1FixedRequestBodyLimits(4096);
final _fieldLimits = header_field.Http1RequestHeaderFieldLimits(64, 64, 132);

Object _run(Uint8List input) {
  final split = input.isEmpty ? 0 : input[0] % (input.length + 1);
  final body = Uint8List.sublistView(input, 1, split > 1 ? split : 1);
  final value = Uint8List.sublistView(input, split > 1 ? split : 1);
  try {
    final evidence = validateHttp1FixedRequestBody(body, _limits);
    final field = header_field.validateHttp1RequestHeaderField(
        Uint8List.fromList('Content-Length'.codeUnits),
        Uint8List.sublistView(value, 0, value.length > 8 ? 8 : value.length),
        _fieldLimits);
    return bindHttp1FixedRequestContentLengthField(evidence, field);
  } on Http1FixedRequestBodyError catch (e) {
    return e;
  } on Http1FixedRequestContentLengthFieldError catch (e) {
    return e;
  } on header_field.Http1RequestHeaderFieldError catch (e) {
    return 'FIELD $e';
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
    cov.recordEdge(a is Http1FixedRequestContentLengthField ? 80 : 81);
    final b = _run(input);
    // Bindings carry no `==` (like the reference, which derives
    // no `PartialEq` for them), so determinism compares
    // renderings.
    final same = a is Http1FixedRequestContentLengthField &&
            b is Http1FixedRequestContentLengthField
        ? a.toString() == b.toString()
        : a == b;
    if (!same) {
      return OutcomeCrash('flaky-bind', ['determinism']);
    }
    if (a is Http1FixedRequestContentLengthField) {
      // Accepted bindings re-encode their length exactly, and
      // short outputs fail cleanly.
      final evidence = a.body;
      final output = Uint8List(evidence.contentLengthValueLength);
      final encoded = encodeHttp1FixedRequestContentLength(evidence, output);
      if (!_bytesEqual(encoded, '${evidence.contentLength}'.codeUnits)) {
        return OutcomeCrash('bad-encode', ['decode']);
      }
      try {
        encodeHttp1FixedRequestContentLength(
            evidence, Uint8List(evidence.contentLengthValueLength - 1));
        return OutcomeCrash('short-accepted', ['decode']);
      } on OutputTooSmall {
        // Expected.
      }
    } else if (a is Http1FixedRequestBodyError ||
        a is Http1FixedRequestContentLengthFieldError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on Http1FixedRequestBodyError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } on Http1FixedRequestContentLengthFieldError {
    // Unreachable: _run catches every binding error too.
    return OutcomeCrash('bind-escape', ['plumbing']);
  } on header_field.Http1RequestHeaderFieldError {
    // Unreachable: _run catches dep-lane failures too.
    return OutcomeCrash('field-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

bool _bytesEqual(Uint8List a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var index = 0; index < a.length; index++) {
    if (a[index] != b[index]) {
      return false;
    }
  }
  return true;
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x07, ...'secret6'.codeUnits]),
      Uint8List.fromList([0x01, ...'x'.codeUnits]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0x36)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 699); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(699)),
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
