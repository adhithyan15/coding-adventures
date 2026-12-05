/// Hostile-input fuzz campaign for the bounded-json lane over the
/// in-lane `fuzz` package: arbitrary text (truncated escapes, lone
/// surrogates, deep nesting, number soup) parsed with hostile depth
/// bounds. Parsing must throw only [JsonError]; serializing accepted
/// values must succeed (parsed floats are finite); round-trips must
/// hold; everything must be deterministic. Fixed seed.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_bounded_json/bounded_json.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final asUtf8 = input.isNotEmpty && input[0].isEven;
  final text = asUtf8
      ? utf8.decode(input, allowMalformed: true)
      : String.fromCharCodes(input);
  cov.recordEdge(input.length % 64);
  cov.recordEdge(text.length % 64);
  // Hostile depth bound, including 0 and huge.
  final maxDepth = input.isEmpty ? 128 : input[input.length - 1] % 130;

  String? run() {
    try {
      final value = parseWithDepthLimit(text, maxDepth);
      cov.recordEdge(100 + maxDepth % 64);
      final serialized = serializeWithDepthLimit(value, maxDepth);
      final back = parseWithDepthLimit(serialized, maxDepth);
      if (back != value) {
        return 'DIVERGE';
      }
      return '$serialized|${value.hashCode}';
    } on JsonError catch (e) {
      cov.recordEdge(200 + e.kind.index % 64);
      return null;
    } on JsonSerializeError {
      // Only depth can trigger this on parsed values (floats parsed
      // are finite); still fail-closed either way.
      return null;
    }
  }

  try {
    final a = run();
    final b = run();
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    if (a == 'DIVERGE') {
      return const OutcomeCrash('model-divergence', ['round-trip']);
    }
    return const OutcomePass();
  } catch (_) {
    // Engine errors are caught above; anything else is a
    // fail-closed violation.
    return const OutcomeCrash('unexpected-throw', ['json']);
  }
}

void main() {
  test('fuzz hostile inputs fail closed and round-trip', () {
    final corpus = <Uint8List>[
      Uint8List.fromList('{"a":[1,2.5,true,null]}'.codeUnits),
      Uint8List.fromList('"\\ud83d'.codeUnits),
      Uint8List.fromList('[[[[[[[[[['.codeUnits),
      Uint8List.fromList([255, 254, 0, 1, 34, 92]),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(
          maxIterations: 3000, seed: BigInt.from(1919), maxInputLen: 128),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(3000));
  });
}
