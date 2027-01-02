import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_sql_csv_source/sql_csv_source.dart';
import 'package:coding_adventures_sql_execution_engine/sql_execution_engine.dart';
import 'package:test/test.dart';

const int _maxCorpusBytes = 1048576;
const int _readChunkBytes = 16384;
const String _corpusPath =
    '../../../specs/fixtures/sql-csv-source-v1/cases.json';

Map<String, Object?> _loadBoundedCorpus(String path) {
  final file = File(path);
  final raf = file.openSync();
  try {
    final buffer = BytesBuilder(copy: false);
    var totalRead = 0;
    while (true) {
      final chunk = raf.readSync(_readChunkBytes);
      if (chunk.isEmpty) break;
      totalRead += chunk.length;
      if (totalRead > _maxCorpusBytes) {
        throw StateError('Conformance corpus exceeded byte limit.');
      }
      buffer.add(chunk);
    }
    final decoded = jsonDecode(utf8.decode(buffer.toBytes()));
    if (decoded is! Map<String, Object?>) {
      throw StateError('Conformance corpus root must be a JSON object.');
    }
    return decoded;
  } finally {
    raf.closeSync();
  }
}

Map<String, String> _toTableMap(Object? raw) {
  final map = raw! as Map<String, Object?>;
  return {
    for (final entry in map.entries) entry.key: entry.value! as String,
  };
}

void _expectCoerced(Object? actual, Map<String, Object?> expected) {
  final kind = expected['kind']! as String;
  final value = expected['value'];
  switch (kind) {
    case 'null':
      expect(actual, isNull);
      break;
    case 'bool':
      expect(actual, isA<bool>());
      expect(actual, equals(value));
      break;
    case 'int':
      expect(actual, isA<int>());
      final expectedInt = value is int ? value : int.parse(value! as String);
      expect(actual, equals(expectedInt));
      break;
    case 'float':
      expect(actual, isA<double>());
      expect(actual, equals((value! as num).toDouble()));
      break;
    case 'string':
      expect(actual, isA<String>());
      expect(actual, equals(value));
      break;
    default:
      fail('Unknown expected kind: $kind');
  }
}

void main() {
  final corpus = _loadBoundedCorpus(_corpusPath);
  final cases = (corpus['cases']! as List<Object?>)
      .map((entry) => entry! as Map<String, Object?>)
      .toList();

  test('sql-csv-source-v1 corpus contains at least 25 vectors', () {
    expect(corpus['version'], equals(1));
    expect(cases.length, greaterThanOrEqualTo(25));
  });

  for (final vector in cases) {
    final id = vector['id']! as String;
    final operation = vector['operation']! as String;
    final outcome = vector['outcome'] as String? ?? 'ok';

    test('conformance[$id]', () {
      switch (operation) {
        case 'coerce':
          final input = vector['input']! as String;
          final expected = vector['expected']! as Map<String, Object?>;
          _expectCoerced(coerceCsvValue(input), expected);
          break;
        case 'schema':
          final source = CsvDataSource(
            MapCsvTableReader(_toTableMap(vector['tables'])),
          );
          final table = vector['table']! as String;
          if (outcome == 'error') {
            final expectedKind = vector['error_kind']! as String;
            expect(
              () => source.schema(table),
              throwsA(
                isA<SqlCsvSourceException>().having(
                  (e) => e.kind.name,
                  'kind',
                  expectedKind,
                ),
              ),
            );
          } else {
            final expectedCols = (vector['expected']! as List<Object?>)
                .map((e) => e! as String)
                .toList();
            expect(source.schema(table), equals(expectedCols));
          }
          break;
        case 'scan':
          final source = CsvDataSource(
            MapCsvTableReader(_toTableMap(vector['tables'])),
          );
          final table = vector['table']! as String;
          if (outcome == 'error') {
            final expectedKind = vector['error_kind']! as String;
            expect(
              () => source.scan(table),
              throwsA(
                isA<SqlCsvSourceException>().having(
                  (e) => e.kind.name,
                  'kind',
                  expectedKind,
                ),
              ),
            );
          } else {
            final expectedRows = vector['expected']! as List<Object?>;
            expect(source.scan(table), equals(expectedRows));
          }
          break;
        case 'snapshot':
          var current = _toTableMap(vector['tables_before']);
          final table = vector['table']! as String;
          final source = CsvDataSource(
            CallbackCsvTableReader((name) => current[name]),
          );
          expect(source.scan(table), equals(vector['expected_before']));
          current = _toTableMap(vector['tables_after']);
          expect(source.scan(table), equals(vector['expected_after']));
          break;
        case 'query':
          final source = CsvDataSource(
            MapCsvTableReader(_toTableMap(vector['tables'])),
          );
          final sql = vector['sql']! as String;
          final result = SqlExecutionEngine.execute(sql, source);
          expect(result.columns, equals(vector['expected_columns']));
          expect(result.rows, equals(vector['expected_rows']));
          break;
        default:
          fail('Unsupported operation: $operation');
      }
    });
  }
}
