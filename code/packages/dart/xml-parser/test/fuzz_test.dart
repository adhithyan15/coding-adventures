/// Hostile-input fuzz campaign for `coding_adventures_xml_parser`,
/// using the in-lane `fuzz` package: raw bytes decode (malformed
/// sequences become U+FFFD, like any caller-supplied string) and drive
/// [parseXml]. Only [XmlParseError] may escape; every successful run
/// must agree with the nullable twin and re-parse deterministically.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_xml_parser/xml_parser.dart';
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  late final XmlDocument doc;
  try {
    doc = parseXml(text);
  } on XmlParseError catch (e) {
    cov.recordEdge(100 + (e.message.length % 8));
    if (e.message.isEmpty) {
      return const OutcomeCrash('model-divergence', ['error-shape']);
    }
    if (tryParseXml(text) != null) {
      return const OutcomeCrash('model-divergence', ['api-disagree']);
    }
    return const OutcomePass();
  }
  cov.recordEdge(200 + (doc.root.localName.length % 16));
  final soft = tryParseXml(text);
  if (soft == null || soft != doc) {
    return const OutcomeCrash('model-divergence', ['twin-disagree']);
  }
  final again = parseXml(text);
  if (again != doc) {
    return const OutcomeCrash('model-divergence', ['nondeterministic']);
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(utf8.encode('<p>Hello <b>world</b>!</p>')),
      Uint8List.fromList(
          utf8.encode('<w:doc xmlns:w="u" w:a="1"><w:b>&#x41;</w:b></w:doc>')),
      Uint8List.fromList(
          utf8.encode('<?xml version="1.0"?><r><!--c--><![CDATA[<]]></r>')),
      Uint8List.fromList(utf8.encode('<<//>> && ;; ` ~ @ é\n')),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(5570)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  });
}
