import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart' as fuzz;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart' as pbt;
import 'package:historical_web/historical_web.dart';
import 'package:test/test.dart';

Uint8List ascii(String value) => Uint8List.fromList(value.codeUnits);

Uint8List fromHex(String value) {
  if (value.length.isOdd) throw FormatException('odd fixture hex');
  return Uint8List.fromList(
    List<int>.generate(
      value.length ~/ 2,
      (i) => int.parse(value.substring(i * 2, i * 2 + 2), radix: 16),
    ),
  );
}

Map<String, dynamic> fixture() {
  var directory = Directory.current.absolute;
  while (true) {
    final file = File(
      '${directory.path}/code/specs/fixtures/historical-web-v1/vectors.json',
    );
    if (file.existsSync())
      return jsonDecode(file.readAsStringSync()) as Map<String, dynamic>;
    final parent = directory.parent;
    if (parent.path == directory.path)
      throw StateError('canonical HWEB00 fixture not found');
    directory = parent;
  }
}

String decodeAscii(Uint8List bytes) => String.fromCharCodes(bytes);

void assertTree(HtmlDocument document, List<dynamic> expectedRoots) {
  expect(document.rootCount, expectedRoots.length);
  var current = document.firstRoot;
  for (final expected in expectedRoots) {
    expect(current, greaterThanOrEqualTo(0));
    _assertNode(document, expected, current);
    current = document.nodeAt(current)!.nextSiblingIndex;
  }
  expect(current, -1);
}

void _assertNode(HtmlDocument document, dynamic expected, int index) {
  final actual = document.nodeAt(index)!;
  if (expected is String) {
    expect(actual.kind.toString(), contains('text'));
    expect(actual.text, expected);
    expect(actual.firstChildIndex, -1);
    expect(actual.attributeCount, 0);
    return;
  }
  final element = expected as Map<String, dynamic>;
  expect(actual.kind.toString(), contains('element'));
  expect(actual.tag, element['tag']);
  final expectedAttributes = element['attributes'] as Map<String, dynamic>;
  expect(actual.attributeCount, expectedAttributes.length);
  var attrIndex = actual.firstAttributeIndex;
  for (final entry in expectedAttributes.entries) {
    final attribute = document.attributeAt(attrIndex++)!;
    expect(attribute.name, entry.key);
    expect(attribute.value, entry.value);
  }
  var child = actual.firstChildIndex;
  for (final expectedChild in element['children'] as List) {
    expect(child, greaterThanOrEqualTo(0));
    _assertNode(document, expectedChild, child);
    child = document.nodeAt(child)!.nextSiblingIndex;
  }
  expect(child, -1);
}

bool validArena(HtmlDocument document) {
  if (document.nodes.length != document.nodeCount ||
      document.attributes.length != document.attributeCount) return false;
  if (document.nodeCount == 0)
    return document.rootCount == 0 && document.firstRoot == -1;
  if (document.firstRoot != 0) return false;
  for (var i = 0; i < document.nodeCount; i++) {
    final node = document.nodeAt(i);
    if (node == null) return false;
    if (node.parentIndex != -1 &&
        (node.parentIndex < 0 || node.parentIndex >= i)) return false;
    if (node.firstChildIndex != -1 &&
        (node.firstChildIndex <= i ||
            node.firstChildIndex >= document.nodeCount)) return false;
    if (node.nextSiblingIndex != -1 &&
        (node.nextSiblingIndex <= i ||
            node.nextSiblingIndex >= document.nodeCount)) return false;
    if (node.attributeCount == 0 && node.firstAttributeIndex != -1)
      return false;
    if (node.attributeCount > 0 &&
        (node.firstAttributeIndex < 0 ||
            node.firstAttributeIndex + node.attributeCount >
                document.attributeCount)) return false;
    var child = node.firstChildIndex;
    while (child >= 0) {
      if (child >= document.nodeCount) return false;
      final childNode = document.nodeAt(child);
      if (childNode == null || childNode.parentIndex != i) return false;
      child = childNode.nextSiblingIndex;
    }
  }
  var roots = 0;
  for (var index = document.firstRoot;
      index >= 0;
      index = document.nodeAt(index)?.nextSiblingIndex ?? -2) {
    if (index >= document.nodeCount) return false;
    final root = document.nodeAt(index);
    if (root == null || root.parentIndex != -1) return false;
    if (++roots > document.nodeCount) return false;
  }
  return roots == document.rootCount;
}

Uint8List? httpOracle(Uint8List wire) {
  if (wire.length < 4 ||
      decodeAscii(Uint8List.sublistView(wire, 0, 4)) != 'GET ') return null;
  var end = -1;
  if (wire.length >= 6 && wire[wire.length - 2] == 13 && wire.last == 10) {
    end = wire.length - 2;
  } else if (wire.length >= 5 && wire.last == 10) {
    final beforeLf = wire.length - 1;
    end = beforeLf > 4 && wire[beforeLf - 1] == 13 ? beforeLf - 1 : beforeLf;
  }
  if (end <= 4) return null;
  final address = Uint8List.fromList(wire.sublist(4, end));
  return address.every((b) => b >= 0x21 && b <= 0x7e) ? address : null;
}

void main() {
  test('replays the shared HTTP, HTML, and exchange fixture', () {
    final root = fixture();
    final http = root['http-0.9'] as Map<String, dynamic>;
    for (final raw in http['requests'] as List) {
      final request = raw as Map<String, dynamic>;
      final address = ascii(request['address'] as String);
      expect(
        encodeHttp09Request(address),
        ascii('GET ${request['address']}\r\n'),
      );
      expect(
        parseHttp09Request(fromHex(request['wire_hex'] as String)),
        address,
      );
    }
    for (final value in http['invalid_addresses'] as List) {
      final error = expectThrows<HistoricalWebException>(
        () => encodeHttp09Request(
          Uint8List.fromList((value as String).codeUnits),
        ),
      );
      expect(error.kind, HistoricalWebErrorKind.invalidAddress);
    }
    for (final value in http['invalid_request_hex'] as List) {
      final error = expectThrows<HistoricalWebException>(
        () => parseHttp09Request(fromHex(value as String)),
      );
      expect(error.kind, HistoricalWebErrorKind.invalidRequest);
    }
    for (final raw in http['responses'] as List) {
      final response = raw as Map<String, dynamic>;
      expect(
        decodeHttp09Response(fromHex(response['wire_hex'] as String)),
        response['body'],
      );
    }
    for (final value in http['invalid_response_hex'] as List) {
      final error = expectThrows<HistoricalWebException>(
        () => decodeHttp09Response(fromHex(value as String)),
      );
      expect(error.kind, HistoricalWebErrorKind.invalidResponse);
    }
    final htmlCases = root['html-tags-1992'] as List;
    expect(htmlCases, isNotEmpty);
    for (final raw in htmlCases) {
      final item = raw as Map<String, dynamic>;
      final document = parseHtmlTags1992(item['source'] as String);
      expect(validArena(document), isTrue, reason: item['id'] as String);
      assertTree(document, item['tree'] as List<dynamic>);
    }
    final exchanges = root['exchanges'] as List;
    expect(exchanges, isNotEmpty);
    for (final raw in exchanges) {
      final exchange = raw as Map<String, dynamic>;
      final address = ascii(exchange['address'] as String);
      expect(
        parseHttp09Request(fromHex(exchange['request_hex'] as String)),
        address,
      );
      final body = decodeHttp09Response(
        fromHex(exchange['response_hex'] as String),
      );
      final document = parseHtmlTags1992(body);
      expect(validArena(document), isTrue);
      assertTree(document, exchange['tree'] as List<dynamic>);
    }
  });

  test('exhausts every short request wire and both line endings', () {
    var checked = 0;
    for (var length = 0; length <= 2; length++) {
      final wordCount = 1 << (8 * length);
      for (var word = 0; word < wordCount; word++) {
        final payload = Uint8List.fromList(
          List<int>.generate(length, (i) => (word >> (i * 8)) & 0xff),
        );
        for (final ending in [ascii('\n'), ascii('\r\n')]) {
          final wire = Uint8List.fromList([
            ...ascii('GET '),
            ...payload,
            ...ending,
          ]);
          final expected = httpOracle(wire);
          try {
            final actual = parseHttp09Request(wire);
            expect(
              expected,
              isNotNull,
              reason: 'unexpected accept ${wire.toList()}',
            );
            expect(actual, expected);
          } on HistoricalWebException catch (error) {
            expect(
              expected,
              isNull,
              reason: 'unexpected reject ${wire.toList()}',
            );
            expect(error.kind, HistoricalWebErrorKind.invalidRequest);
          }
          checked++;
        }
      }
    }
    expect(checked, 131586);
  });

  test('exhausts all response octets and all isolated UTF-16 code units', () {
    for (var octet = 0; octet <= 255; octet++) {
      final input = Uint8List.fromList([octet]);
      if (octet <= 0x7f) {
        expect(decodeHttp09Response(input), String.fromCharCode(octet));
      } else {
        final error = expectThrows<HistoricalWebException>(
          () => decodeHttp09Response(input),
        );
        expect(error.kind, HistoricalWebErrorKind.invalidResponse);
        expect(error.offset, 0);
      }
    }
    for (var value = 0; value <= 0xffff; value++) {
      final unit = String.fromCharCode(value);
      if (value >= 0xd800 && value <= 0xdfff) {
        final error = expectThrows<HistoricalWebException>(
          () => parseHtmlTags1992(unit),
        );
        expect(error.kind, HistoricalWebErrorKind.invalidUnicode);
        expect(error.offset, 0);
      } else {
        final document = parseHtmlTags1992(unit);
        expect(document.rootCount, 1);
        expect(document.nodeAt(document.firstRoot)!.text, unit);
      }
    }
  });

  test(
    'fixed-seed VER05 request properties agree with an independent wire oracle',
    () {
      final verdict = pbt.checkProperty<Uint8List>(
        BigInt.from(0x48454211),
        pbt.PbtOptions(numTests: 900),
        (rng) {
          final length = rng.bounded(49);
          return Uint8List.fromList(
            List<int>.generate(length, (_) => rng.bounded(256)),
          );
        },
        (input) {
          final expected = httpOracle(input);
          try {
            final actual = parseHttp09Request(input);
            return expected != null &&
                _same(actual, expected) &&
                _same(parseHttp09Request(encodeHttp09Request(actual)), actual);
          } on HistoricalWebException catch (error) {
            return expected == null &&
                error.kind == HistoricalWebErrorKind.invalidRequest;
          }
        },
      );
      expect(verdict, isA<pbt.Pass>(), reason: verdict.toString());
    },
  );

  test(
    'VER06 campaign checks full-wire oracle and hostile HTML arena invariants',
    () {
      final seeds = [
        ascii('GET /x\r\n'),
        ascii('<UL><LI>a<LI>b</UL>'),
        ascii('<A HREF=x>t</A>'),
        ascii('<XMP>raw</XMP>'),
        ascii('<'),
      ];
      final report = fuzz.fuzzTarget(
        seeds,
        fuzz.FuzzOptions(
          maxIterations: 2500,
          seed: BigInt.from(0x48454212),
          maxInputLen: 512,
        ),
        (data, coverage) {
          final expected = httpOracle(data);
          try {
            final actual = parseHttp09Request(data);
            coverage.recordEdge(1);
            if (expected == null || !_same(actual, expected))
              return const fuzz.OutcomeCrash('HttpOracle', ['assurance']);
          } on HistoricalWebException catch (error) {
            coverage.recordEdge(2);
            if (expected != null ||
                error.kind != HistoricalWebErrorKind.invalidRequest)
              return const fuzz.OutcomeCrash('HttpReject', ['assurance']);
          }
          final document = parseHtmlTags1992(decodeAscii(data));
          coverage.recordEdge(document.rootCount == 0 ? 3 : 4);
          if (!validArena(document))
            return const fuzz.OutcomeCrash('InvalidArena', ['assurance']);
          return const fuzz.OutcomePass();
        },
      );
      expect(report.iterations, 2500);
      expect(report.crashes, isEmpty, reason: report.toString());
    },
  );

  test(
    'Unicode offsets, raw text, attributes, scopes and immutable snapshots',
    () {
      for (final input in ['x\uD800', '\uD800x', 'x\uDC00', '\uD800\u0000']) {
        final error = expectThrows<HistoricalWebException>(
          () => parseHtmlTags1992(input),
        );
        expect(error.kind, HistoricalWebErrorKind.invalidUnicode);
        expect(error.offset, input.startsWith('x') ? 1 : 0);
      }
      final paired = parseHtmlTags1992('\uD83D\uDE00');
      expect(paired.nodeAt(0)?.text, '😀');
      final scalarBoundaries = [
        0,
        0x7f,
        0x80,
        0x7ff,
        0x800,
        0xd7ff,
        0xe000,
        0xffff,
        0x10000,
        0x10ffff,
      ];
      final boundaryText = String.fromCharCodes(scalarBoundaries);
      expect(parseHtmlTags1992(boundaryText).nodeAt(0)?.text, boundaryText);
      final scalarStream = String.fromCharCodes([
        for (var codePoint = 0; codePoint <= 0x10ffff; codePoint++)
          if (codePoint < 0xd800 || codePoint > 0xdfff) codePoint,
      ]);
      final streamDocument = parseHtmlTags1992(scalarStream);
      expect(streamDocument.rootCount, 1);
      expect(streamDocument.nodeAt(0)?.text, scalarStream);

      final document = parseHtmlTags1992(
        '\u0000😀prefix<TITLE>head</TITLE>suffix'
        '<A NAME HREF=/index NAME=ignored TYPE=x HREF=/ignored>'
        'left<!-- gone --><unknown>right</A>',
      );
      expect(validArena(document), isTrue);
      expect(document.nodeAt(0)?.text, '\u0000😀prefix');
      final anchorIndex = document.nodes.indexWhere((node) => node.tag == 'a');
      expect(anchorIndex, greaterThanOrEqualTo(0));
      final anchor = document.nodeAt(anchorIndex)!;
      expect(anchor.attributeCount, 3);
      expect(document.attributeAt(anchor.firstAttributeIndex)?.name, 'name');
      expect(document.attributeAt(anchor.firstAttributeIndex)?.value, isNull);
      expect(
        document.attributeAt(anchor.firstAttributeIndex + 1)?.value,
        '/index',
      );
      expect(document.attributeAt(anchor.firstAttributeIndex + 2)?.value, 'x');

      final raw = parseHtmlTags1992(
        '<TITLE>pre</TITLE>prefix<XMP>é😀</XMP>tail'
        '<LISTING>水</LISTING>end<PLAINTEXT>🛰',
      );
      expect(validArena(raw), isTrue);
      for (final pair in {
        'xmp': 'é😀',
        'listing': '水',
        'plaintext': '🛰',
      }.entries) {
        final element = raw.nodes.firstWhere((node) => node.tag == pair.key);
        final child = raw.nodeAt(element.firstChildIndex)!;
        expect(child.text, pair.value);
        expect(child.nextSiblingIndex, -1);
      }
      final malformed =
          parseHtmlTags1992(r'<A HREF=x $NAME=bad TYPE=y>bad</A>');
      final malformedAnchor =
          malformed.nodes.firstWhere((node) => node.tag == 'a');
      expect(malformedAnchor.attributeCount, 1);
      expect(
        malformed.attributeAt(malformedAnchor.firstAttributeIndex)?.name,
        'href',
      );
      expect(
        malformed.attributeAt(malformedAnchor.firstAttributeIndex)?.value,
        'x',
      );

      final scopes = parseHtmlTags1992(
        '<UL><LI>outer<MENU><LI>inner</MENU><LI>next</UL>'
        '<DL><DT>a<DL><DD>b<DT>c</DL><DD>d</DL>',
      );
      expect(validArena(scopes), isTrue);
      expect(
        scopes.nodes
            .where((node) => ['li', 'dt', 'dd'].contains(node.tag))
            .length,
        7,
      );
      expect(document.nodeAt(-1), isNull);
      expect(document.attributeAt(document.attributeCount), isNull);
      expect(() => document.nodes.clear(), throwsUnsupportedError);
      expect(() => document.attributes.clear(), throwsUnsupportedError);
    },
  );

  test('HTTP byte arrays are detached and error offsets are exact', () {
    final address = ascii('/snapshot');
    final encoded = encodeHttp09Request(address);
    address[0] = 0x21;
    expect(encoded, ascii('GET /snapshot\r\n'));
    final wire = ascii('GET /copy\n');
    final parsed = parseHttp09Request(wire);
    wire[4] = 0x21;
    expect(parsed, ascii('/copy'));
    expect(decodeHttp09Response(Uint8List.fromList([65, 0])), 'A\u0000');

    final prefixError = expectThrows<HistoricalWebException>(
      () => parseHttp09Request(ascii('GEt /x\n')),
    );
    expect(prefixError.offset, 2);
    final emptyAddress = expectThrows<HistoricalWebException>(
      () => parseHttp09Request(ascii('GET \n')),
    );
    expect(emptyAddress.offset, 4);

    final shortPrefix = expectThrows<HistoricalWebException>(
      () => parseHttp09Request(ascii('GE')),
    );
    expect(shortPrefix.kind, HistoricalWebErrorKind.invalidRequest);
    expect(shortPrefix.offset, 2);
    final missingLf = expectThrows<HistoricalWebException>(
      () => parseHttp09Request(ascii('GET /x')),
    );
    expect(missingLf.kind, HistoricalWebErrorKind.invalidRequest);
    expect(missingLf.offset, 6);
    final invalidAddressOctet = expectThrows<HistoricalWebException>(
      () => parseHttp09Request(
          Uint8List.fromList([...ascii('GET /x'), 0x80, 10])),
    );
    expect(invalidAddressOctet.kind, HistoricalWebErrorKind.invalidRequest);
    expect(invalidAddressOctet.offset, 6);
  });

  test('deep nesting and flat sibling ownership remain valid', () {
    const depth = 12000;
    final document = parseHtmlTags1992(
      '${'<ADDRESS>' * depth}x${'</A></A>'}${'</ADDRESS>' * depth}',
    );
    expect(document.nodeCount, depth + 1);
    expect(validArena(document), isTrue);
    expect(document.nodeAt(document.nodeCount - 1)!.text, 'x');
    final flat = parseHtmlTags1992('<P>a</P>' * 10000);
    expect(flat.rootCount, 20000);
    expect(validArena(flat), isTrue);
  });
}

bool _same(Uint8List a, Uint8List b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

T expectThrows<T extends Object>(void Function() body) {
  try {
    body();
  } catch (error) {
    if (error is T) return error;
    rethrow;
  }
  throw TestFailure('expected $T');
}
