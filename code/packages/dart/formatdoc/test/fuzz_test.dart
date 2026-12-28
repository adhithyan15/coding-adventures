/// Fuzz tests for `coding_adventures_formatdoc`: hostile bytes
/// through text/layout/render stay total (RangeError only for width
/// 0), deterministic, and shape-clean.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_formatdoc/formatdoc.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final part = input.length.clamp(0, 48);
  final bytes = input.sublist(0, part);
  final s = utf8.decode(bytes, allowMalformed: true);
  cov.recordEdge(s.length % 64);
  final width = 1 + (input.length % 60);
  final opts = LayoutOptions(printWidth: width);
  // Mix builder shapes over the hostile string.
  final docs = [
    text(s),
    group(concat([text(s), line(), text(s)])),
    indent(join(softline(), [text(s), text(s), text(s)]), 2),
    annotate(const DocAnnotationStr('fuzz'), text(s)),
  ];
  for (final doc in docs) {
    cov.recordEdge(docs.indexOf(doc));
    late DocLayoutTree tree;
    try {
      tree = layoutDoc(doc, opts);
    } catch (e) {
      return OutcomeCrash('unexpected-throw', ['${e.runtimeType}']);
    }
    final rendered = renderText(tree);
    cov.recordEdge(100 + (rendered.length % 16));
    if (rendered.split('\n').length != tree.lines.length) {
      return const OutcomeCrash('model-divergence', ['line-count']);
    }
    final again = renderText(layoutDoc(doc, opts));
    if (again != rendered) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
  }
  // Width 0 must fail loud with RangeError, nothing else.
  try {
    layoutDoc(text(s), LayoutOptions(printWidth: 0));
    return const OutcomeCrash('model-divergence', ['missing-range-error']);
  } on RangeError {
    cov.recordEdge(200);
  }
  return const OutcomePass();
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('fuzz/hostile-text-stays-total', (_) {
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList(utf8.encode('hello')),
        Uint8List.fromList(utf8.encode('a\r\nb\rc\nd')),
        Uint8List.fromList(utf8.encode('😀éü/\t ')),
        Uint8List.fromList(List.filled(48, 0x0A)),
        Uint8List.fromList(List.filled(48, 0xFF)),
        Uint8List.fromList(List.generate(64, (i) => (i * 31 + 7) & 255)),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 2000, seed: BigInt.from(22610)),
        target,
      );
      expect(report.crashes.isEmpty).toBeTruthy();
      expect(report.iterations).toEqual(2000);
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
