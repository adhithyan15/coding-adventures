import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_json_value/coding_adventures_json_value.dart';
import 'package:test/test.dart';

const int _maxFixtureBytes = 1048576;

File _locateFixture(String relativePath) {
  var dir = Directory.current;
  for (var i = 0; i < 6; i++) {
    final candidate = File('${dir.path}/$relativePath');
    if (candidate.existsSync()) {
      return candidate;
    }
    final parent = dir.parent;
    if (parent.path == dir.path) break;
    dir = parent;
  }
  throw StateError('Could not find fixture: $relativePath');
}

Map<String, dynamic> _loadBoundedJson(String relativePath) {
  final file = _locateFixture(relativePath);
  final raf = file.openSync(mode: FileMode.read);
  try {
    final bytes = raf.readSync(_maxFixtureBytes + 1);
    if (bytes.length > _maxFixtureBytes) {
      throw StateError('Fixture file exceeds 1 MB limit: ${bytes.length}');
    }
    return jsonDecode(utf8.decode(bytes, allowMalformed: false))
        as Map<String, dynamic>;
  } finally {
    raf.closeSync();
  }
}

void main() {
  final corpus = _loadBoundedJson(
    'code/specs/fixtures/json-value-v1/cases.json',
  );

  group('D20 json-value-v1 Conformance Suite', () {
    test('Replays all 36 neutral vectors accurately', () {
      expect(corpus['schema_version'], equals(1));
      expect(corpus['profile'], equals('json-value-v1'));

      final cases =
          (corpus['cases'] as List<dynamic>).cast<Map<String, dynamic>>();
      expect(cases.length, greaterThanOrEqualTo(30));

      for (final entry in cases) {
        final id = entry['id'] as String;
        final outcome = entry['outcome'] as String;
        var source = entry['source'] as String;
        final nestingDepth = entry['nesting_depth'] as int?;
        if (nestingDepth != null) {
          source = '${'[' * nestingDepth}${']' * nestingDepth}';
        }

        if (outcome == 'ok') {
          final value = parseJsonValue(source);
          final native = jsonValueToNative(value);
          expect(parseJsonNative(source), equals(native), reason: 'native $id');
          expect(jsonValueFromNative(native), equals(value),
              reason: 'roundtrip $id');

          final numberKind = entry['number_kind'] as String?;
          if (numberKind != null) {
            expect(value, isA<JsonNumber>(), reason: 'num $id');
            final numVal = value as JsonNumber;
            final wantKind = switch (numberKind) {
              'int' => JsonNumberKind.integer,
              'bigint' => JsonNumberKind.bigInteger,
              'double' => JsonNumberKind.decimal,
              _ => throw StateError('Unknown number_kind: $numberKind'),
            };
            expect(numVal.kind, equals(wantKind), reason: 'kind $id');
          }
        } else {
          expect(
            () => parseJsonValue(source),
            throwsA(isA<JsonValueException>()),
            reason: 'Expected JsonValueException for error case "$id"',
          );
        }
      }
    });
  });
}
