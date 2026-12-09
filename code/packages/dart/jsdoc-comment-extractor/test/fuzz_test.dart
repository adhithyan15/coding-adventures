/// Fuzz campaign for `coding_adventures_jsdoc_comment_extractor`,
/// using the in-lane `fuzz` package: hostile bytes build JS
/// sources (ASCII soup, comment markers, whitespace tables,
/// multi-byte text), and the model asserts totality (only
/// [ArgumentError] on lone surrogates escapes), determinism,
/// and span/inner well-formedness. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_jsdoc_comment_extractor/jsdoc_comment_extractor.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

/// Build a hostile source: marker soup plus multi-byte text plus
/// whitespace-table probes. Lone surrogates are possible by
/// design (the lane must reject them, not crash).
String _source(Uint8List input, int Function() b) {
  const parts = [
    '/**',
    '*/',
    '/***',
    '/**/',
    '/*',
    '* ',
    '*',
    '@type {x}',
    '\n',
    '\r\n',
    '\t',
    ' ',
    '\u00E9',
    '\u{1D11E}',
    '\u00A0',
    '\uFEFF',
    '\u3000',
    'x',
  ];
  final buf = StringBuffer();
  final n = 1 + b() % 12;
  for (var i = 0; i < n; i++) {
    buf.write(parts[b() % parts.length]);
  }
  // Sometimes splice raw hostile code units (may create lone
  // surrogates).
  if (b() % 3 == 0) {
    buf.write(String.fromCharCodes(
        [for (var i = 0, m = b() % 8; i < m; i++) b() | (b() << 8)]));
  }
  return buf.toString();
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var j = 0;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  try {
    final src = _source(input, b);
    cov.recordEdge(40 + src.length % 64);

    Object run() {
      try {
        return extractBlockComments(src);
      } on ArgumentError catch (e) {
        return e.toString();
      }
    }

    final a = run();
    cov.recordEdge(a is List ? 80 : 81);
    final c = run();
    if ('$a' != '$c') {
      return OutcomeCrash('flaky-extract', ['determinism']);
    }
    if (a is List) {
      final comments = a.cast<BlockComment>();
      final bytes = utf8.encode(src);
      var prevEnd = 0;
      for (final comment in comments) {
        final s = comment.span;
        if (s.start < prevEnd ||
            s.end <= s.start ||
            s.end > bytes.length ||
            comment.anchorByte != s.start) {
          return OutcomeCrash('bad-span', ['shape']);
        }
        prevEnd = s.end;
        // Markers present at the span edges.
        if (bytes[s.start] != 0x2F ||
            bytes[s.start + 1] != 0x2A ||
            bytes[s.start + 2] != 0x2A ||
            bytes[s.end - 2] != 0x2A ||
            bytes[s.end - 1] != 0x2F) {
          return OutcomeCrash('bad-markers', ['shape']);
        }
      }
    }
    return const OutcomePass();
  } on ArgumentError {
    // Unreachable: run() catches ArgumentError. Any escape is a
    // real bug.
    return OutcomeCrash('argerror-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList('/** @type {x} */'.codeUnits),
      Uint8List.fromList('/**\n * a\n */'.codeUnits),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 683); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(683)),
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
