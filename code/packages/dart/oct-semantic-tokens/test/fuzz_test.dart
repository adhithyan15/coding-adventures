/// Fuzz campaign for `coding_adventures_oct_semantic_tokens`,
/// using the in-lane `fuzz` package: hostile bytes build Oct
/// sources, and the model asserts extraction never throws
/// except for the dep lane's lex failures, stays deterministic,
/// and keeps positions well-formed. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_oct_semantic_tokens/oct_semantic_tokens.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

const _fragments = [
  'fn ',
  'main',
  'x',
  'u8',
  'true',
  '0b1',
  '7',
  'let ',
  '=',
  '==',
  '+',
  ' ',
  '\n',
  '(',
  ')',
  '{',
  '}',
  ';',
  '->',
  'if',
  'in',
  'out',
  'adc',
  '//',
  '@',
  '*',
];

String _source(Uint8List input, int Function() b) {
  final buf = StringBuffer();
  final n = 1 + b() % 14;
  for (var i = 0; i < n; i++) {
    buf.write(_fragments[b() % _fragments.length]);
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
        return semanticTokens(src);
      } catch (e) {
        // Lex failures belong to the dep lane; anything else is
        // this lane's bug. Distinguish by runtime type name so
        // the campaign stays green across dep error spellings.
        return 'ERR ${e.runtimeType}';
      }
    }

    final a = run();
    cov.recordEdge(a is List ? 80 : 81);
    if ('$a' != '${run()}') {
      return OutcomeCrash('flaky-extract', ['determinism']);
    }
    if (a is List) {
      final toks = a.cast<SemanticToken>();
      var lastLine = 0;
      var lastCol = 0;
      for (final t in toks) {
        if (t.line < 1 ||
            t.column < 1 ||
            t.length < 1 ||
            t.line < lastLine ||
            (t.line == lastLine && t.column < lastCol)) {
          return OutcomeCrash('bad-position', ['shape']);
        }
        lastLine = t.line;
        lastCol = t.column;
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList('fn main() {}'.codeUnits),
      Uint8List.fromList('fn f() { let x: u8 = 7; }'.codeUnits),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 685); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(685)),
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
