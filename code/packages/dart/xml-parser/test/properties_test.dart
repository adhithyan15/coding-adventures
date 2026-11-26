/// Property tests for `coding_adventures_xml_parser`, using the
/// in-lane `pbt` package: the failure vocabulary over hostile text,
/// document shapes, determinism, deep-nesting refusal, positions,
/// valid-document parsing, error shapes, and API agreement — all with
/// fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_xml_parser/xml_parser.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<int> smallInt(int lo, int hi) =>
    Gen.integer(BigInt.from(lo), BigInt.from(hi)).map((i) => i.toInt());

/// XML-dense hostile text: tags, attributes, entities, and
/// declarations plus whitespace and out-of-alphabet noise.
Gen<String> hostileXml(int minLen, int maxLen) {
  const pieces = [
    '<',
    '>',
    '</',
    '/>',
    '<![CDATA[',
    ']]>',
    '<!--',
    '-->',
    '<?',
    '?>',
    'xml',
    'version',
    '=',
    '"1.0"',
    "'en'",
    'xmlns',
    'xmlns:w',
    'w:p',
    'note',
    'lang',
    'a',
    '&amp;',
    '&lt;',
    '&bogus;',
    '&',
    '&#65;',
    '&#x41;',
    ';',
    ' ',
    '\n',
    '\t',
    '\r',
    '0',
    '@',
    '`',
    '\\',
    'é',
    '🎉',
  ];
  return Gen.list(minLen, maxLen, smallInt(0, pieces.length - 1))
      .map((idx) => idx.map((i) => pieces[i]).join());
}

void main() {
  group('properties', () {
    test('parse fails closed with XmlParseError only', () {
      check(
        'closed-vocabulary',
        checkProperty<String>(
          BigInt.from(5571),
          PbtOptions(numTests: 400, seed: BigInt.from(5571)),
          (rng) => hostileXml(0, 60).sample(rng),
          (input) {
            try {
              parseXml(input);
            } on XmlParseError {
              return true;
            }
            return true;
          },
        ),
      );
    });

    test('successful parses expose a root element', () {
      check(
        'root-shape',
        checkProperty<String>(
          BigInt.from(5572),
          PbtOptions(numTests: 400, seed: BigInt.from(5572)),
          (rng) => hostileXml(0, 60).sample(rng),
          (input) {
            final doc = tryParseXml(input);
            if (doc == null) return true;
            return doc.root.localName.isNotEmpty;
          },
        ),
      );
    });

    test('parse is deterministic', () {
      check(
        'determinism',
        checkProperty<String>(
          BigInt.from(5573),
          PbtOptions(numTests: 200, seed: BigInt.from(5573)),
          (rng) => hostileXml(0, 60).sample(rng),
          (input) {
            final a = tryParseXml(input);
            final b = tryParseXml(input);
            if (a == null || b == null) return a == null && b == null;
            return a == b;
          },
        ),
      );
    });

    test('deep nesting refuses cleanly at any depth past the cap', () {
      check(
        'depth-refusal',
        checkProperty<int>(
          BigInt.from(5574),
          PbtOptions(numTests: 20, seed: BigInt.from(5574)),
          (rng) => smallInt(500, 2000).sample(rng),
          (depth) {
            // Far past the 128 cap at any depth: must refuse with a
            // catchable error, never crash.
            final src = '${'<a>' * depth}${'</a>' * depth}';
            try {
              parseXml(src);
              return false;
            } on XmlParseError {
              return true;
            }
          },
        ),
      );
    });

    test('shallow nesting always parses', () {
      check(
        'shallow-nesting',
        checkProperty<int>(
          BigInt.from(5575),
          PbtOptions(numTests: 20, seed: BigInt.from(5575)),
          (rng) => smallInt(0, 10).sample(rng),
          (depth) {
            final src =
                depth == 0 ? '<a/>' : '${'<a>' * depth}x${'</a>' * depth}';
            final doc = tryParseXml(src);
            if (doc == null) return false;
            return doc.root.localName == 'a';
          },
        ),
      );
    });

    test('valid documents always parse', () {
      check(
        'valid-corpus',
        checkProperty<int>(
          BigInt.from(5576),
          PbtOptions(numTests: 100, seed: BigInt.from(5576)),
          (rng) => smallInt(0, 9).sample(rng),
          (index) {
            const programs = [
              '<p>text</p>',
              '<br/>',
              '<a href="u" target="_blank"/>',
              '<p>Hello <b>world</b>!</p>',
              '<root xmlns="http://example.com/ns"><child/></root>',
              '<p>&#x41;&#x2764;</p>',
              '<p><![CDATA[x < y]]></p>',
              '<?xml version="1.0"?><root/>',
              '<a><b><c>deep</c></b></a>',
              '<!-- header --><root/>',
            ];
            return tryParseXml(programs[index]) != null;
          },
        ),
      );
    });

    test('failures carry non-empty messages', () {
      check(
        'error-shape',
        checkProperty<String>(
          BigInt.from(5577),
          PbtOptions(numTests: 400, seed: BigInt.from(5577)),
          (rng) => hostileXml(0, 60).sample(rng),
          (input) {
            try {
              parseXml(input);
              return true;
            } on XmlParseError catch (e) {
              return e.message.isNotEmpty;
            }
          },
        ),
      );
    });

    test('nullable API agrees with the throwing API', () {
      check(
        'api-agreement',
        checkProperty<String>(
          BigInt.from(5578),
          PbtOptions(numTests: 400, seed: BigInt.from(5578)),
          (rng) => hostileXml(0, 60).sample(rng),
          (input) {
            final soft = tryParseXml(input);
            try {
              final hard = parseXml(input);
              if (soft == null) return false;
              if (soft != hard) return false;
            } on XmlParseError {
              if (soft != null) return false;
            }
            return true;
          },
        ),
      );
    });
  });
}
