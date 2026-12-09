/// Fuzz campaign for `coding_adventures_suffix_tree`,
/// using the in-lane `fuzz` package: hostile bytes become
/// texts and patterns, and the model asserts totality (only
/// the documented [ArgumentError] on lone surrogates),
/// determinism, and internal agreement between the query
/// entry points. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_suffix_tree/suffix_tree.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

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

  String text(int maxChars) {
    final chars = <int>[];
    final count = b() % (maxChars + 1);
    for (var i = 0; i < count; i++) {
      final pick = b();
      if (pick < 160) {
        chars.add(pick % 0x80); // ASCII-heavy.
      } else if (pick < 200) {
        chars.add(0xe000 + pick); // BMP.
      } else if (pick < 230) {
        chars.add(0x10000 + (pick - 200) * 257); // Astral.
      } else {
        // Lone surrogates probe the domain gate.
        chars.add(0xd800 + (pick - 230) % 0x800);
      }
    }
    return String.fromCharCodes(chars);
  }

  try {
    final body = text(16);
    final pattern = text(6);
    final other = text(16);
    cov.recordEdge(32 + (body.length % 16));

    String run() {
      try {
        final tree = SuffixTree.build(body);
        final found = tree.search(pattern);
        final common = longestCommonSubstring(body, other);
        return 'ok:${tree.nodeCount()}:${found.length}:'
            '${tree.countOccurrences(pattern)}:'
            '${tree.longestRepeatedSubstring().length}:'
            '${tree.allSuffixes().length}:${common.length}';
      } on ArgumentError {
        return 'err:domain';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-query', ['determinism']);
    }
    if (a.startsWith('ok:')) {
      // Entry points agree: ukkonen builds equal trees, and
      // counts match search results.
      final first = SuffixTree.build(body);
      final second = SuffixTree.buildUkkonen(body);
      if (first != second) {
        return OutcomeCrash('builder-drift', ['model']);
      }
      if (first.countOccurrences(pattern) != first.search(pattern).length) {
        return OutcomeCrash('count-drift', ['model']);
      }
      if (first.allSuffixes().length != first.nodeCount() - 1) {
        return OutcomeCrash('suffix-count-drift', ['model']);
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList('banana'.codeUnits),
      Uint8List.fromList([97, 0xd8, 0x00, 98]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1436); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1436)),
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
