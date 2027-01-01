import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_json_serializer/coding_adventures_json_serializer.dart';
import 'package:coding_adventures_json_value/coding_adventures_json_value.dart'
    show parseJsonValue;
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

SerializerConfig _configFromJson(Map<String, dynamic>? raw) {
  if (raw == null) return SerializerConfig.defaults;
  return SerializerConfig(
    indentSize: raw['indent_size'] as int? ?? defaultIndentSize,
    indentChar: raw['indent_char'] as String? ?? defaultIndentChar,
    sortKeys: raw['sort_keys'] as bool? ?? false,
    trailingNewline: raw['trailing_newline'] as bool? ?? false,
  );
}

void main() {
  final corpus = _loadBoundedJson(
    'code/specs/fixtures/json-value-v1/cases.json',
  );

  group('D20 json-serializer Conformance Suite', () {
    test('Matches exact compact and pretty bytes for all ok vectors', () {
      final cases = (corpus['cases'] as List<dynamic>)
          .cast<Map<String, dynamic>>()
          .where((c) => c['outcome'] == 'ok')
          .toList();
      expect(cases, isNotEmpty);

      for (final entry in cases) {
        final id = entry['id'] as String;
        final source = entry['source'] as String;
        final wantCompact = entry['compact'] as String;
        final wantPretty = entry['pretty'] as String;
        final cfg = _configFromJson(entry['config'] as Map<String, dynamic>?);

        final parsed = parseJsonValue(source);
        expect(serialize(parsed), equals(wantCompact), reason: 'compact $id');
        expect(serializePretty(parsed, cfg), equals(wantPretty),
            reason: 'pretty $id');
        expect(parseJsonValue(wantCompact), equals(parsed),
            reason: 'roundtrip compact $id');
        final roundtrippedPretty = parseJsonValue(wantPretty);
        if (cfg.sortKeys &&
            parsed is JsonObject &&
            roundtrippedPretty is JsonObject) {
          expect(roundtrippedPretty.pairs.keys.toList(),
              equals(parsed.pairs.keys.toList()..sort()),
              reason: 'sorted keys $id');
          for (final entry in parsed.pairs.entries) {
            expect(roundtrippedPretty.pairs[entry.key], equals(entry.value),
                reason: 'sorted value $id ${entry.key}');
          }
        } else {
          expect(roundtrippedPretty, equals(parsed),
              reason: 'roundtrip pretty $id');
        }
      }
    });
  });
}
