/// Hostile-input fuzz campaign for the gfm-parser lane over the in-lane
/// `fuzz` package: raw bytes decode (malformed sequences become U+FFFD) and
/// drive `parse`. It returns a DocumentNode or throws StateError at the
/// same mid-sequence points the reference panics (mirrored-panic class);
/// anything else is a crash. Successful parses must be deterministic.
/// Fixed seed.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_document_ast/document_ast.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_gfm_parser/gfm_parser.dart';
import 'package:test/test.dart';

DocumentNode? tryParse(String text, CoverageBitmap cov) {
  try {
    final doc = parse(text);
    cov.recordEdge(doc.children.length % 64);
    return doc;
  } on StateError {
    return null;
  }
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  final first = tryParse(text, cov);
  final second = tryParse(text, cov);
  if ((first == null) != (second == null)) {
    return const OutcomeCrash('model-divergence', ['nondeterministic']);
  }
  if (first != null && second != null && first != second) {
    return const OutcomeCrash('model-divergence', ['ast-unstable']);
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final corpus = <Uint8List>[
      Uint8List.fromList('# h\n\npara *em* [l](/u)\n'.codeUnits),
      Uint8List.fromList('| a | b |\n|---|---|\n| 1 | 2 |\n'.codeUnits),
      Uint8List.fromList([0, 255, 128, 200, 91, 93, 40, 41, 96]),
      Uint8List.fromList('```rust\nlet x = 1;\n```\n'.codeUnits),
      Uint8List.fromList('<!-- c --> <? p ?> <![CDATA[d]]> <!E>\n'.codeUnits),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(
          maxIterations: 2000, seed: BigInt.from(777), maxInputLen: 128),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(2000));
  });
}
