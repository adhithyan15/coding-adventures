/// Hostile-input fuzz campaign for the prolog-parser lane over the
/// in-lane `fuzz` package: raw bytes decode (malformed sequences become
/// U+FFFD) and drive both parse entry points. Only the engine's
/// `GrammarParseError`/`LexerError` (try) and `StateError` (panicking) may
/// escape; every successful parse must collect deterministically. Fixed
/// seed.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_prolog_parser/prolog_parser.dart';
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);

  List<ProgramItem>? first;
  try {
    first = collectClausesAndQueries(tryParseIsoProlog(text));
    cov.recordEdge(100);
  } on GrammarParseError {
    first = null;
  } on LexerError {
    // Hostile bytes may fail at the lexer; fail-closed.
    first = null;
  }
  List<ProgramItem>? second;
  try {
    second = collectClausesAndQueries(tryParseIsoProlog(text));
  } on GrammarParseError {
    second = null;
  } on LexerError {
    second = null;
  }
  if ((first == null) != (second == null)) {
    return const OutcomeCrash('model-divergence', ['nondeterministic']);
  }
  if (first != null && second != null) {
    if (first.length != second.length) {
      return const OutcomeCrash('model-divergence', ['count-unstable']);
    }
    for (var i = 0; i < first.length; i++) {
      if (first[i].runtimeType != second[i].runtimeType) {
        return const OutcomeCrash('model-divergence', ['shape-unstable']);
      }
    }
  }
  // The panicking entry point must agree (success) or throw StateError.
  try {
    collectClausesAndQueries(parseIsoProlog(text));
    if (first == null) {
      return const OutcomeCrash('model-divergence', ['entry-disagree']);
    }
  } on StateError {
    if (first != null) {
      return const OutcomeCrash('model-divergence', ['entry-disagree']);
    }
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final corpus = <Uint8List>[
      Uint8List.fromList('p(a).'.codeUnits),
      Uint8List.fromList('p(X) :- q(X), r(X).'.codeUnits),
      Uint8List.fromList('?- \\+ p, q(X) | T.'.codeUnits),
      Uint8List.fromList([0, 255, 128, 200, 40, 41, 46]),
      Uint8List.fromList('0.5 :: p :- q, r.'.codeUnits),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(999), maxInputLen: 64),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(2000));
  });
}
