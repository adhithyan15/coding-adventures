import 'dart:math';

import 'package:coding_adventures_sql_csv_source/sql_csv_source.dart';
import 'package:coding_adventures_sql_execution_engine/sql_execution_engine.dart';
import 'package:test/test.dart';

String _describeSealed(SqlCsvSourceException error) => switch (error) {
      TableNotFoundCsvException() => 'tableNotFound',
      InvalidTableNameCsvException() => 'invalidTableName',
      MalformedCsvException() => 'malformedCsv',
      InvalidHeaderCsvException() => 'invalidHeader',
      BudgetExceededCsvException() => 'budgetExceeded',
    };

void main() {
  group('Standing Rule #20 sealed exceptions', () {
    test('all variants are closed, payload-blind, and have null cause', () {
      const variants = <SqlCsvSourceException>[
        SqlCsvSourceException.tableNotFound(),
        SqlCsvSourceException.invalidTableName(),
        SqlCsvSourceException.malformedCsv(),
        SqlCsvSourceException.invalidHeader(),
        SqlCsvSourceException.budgetExceeded(),
      ];
      for (final err in variants) {
        expect(err.cause, isNull);
        expect(err.toString(), startsWith('$exceptionPrefix[${err.code}]: '));
        expect(_describeSealed(err), equals(err.kind.name));
      }
    });

    test('SqlExecutionEngine.execute rethrows SqlCsvSourceException directly',
        () {
      const secretTable = 'CANARY_SECRET_TABLE_9911';
      final source = CsvDataSource(MapCsvTableReader(const <String, String>{}));
      expect(
        () => SqlExecutionEngine.execute('SELECT * FROM $secretTable', source),
        throwsA(
          isA<TableNotFoundCsvException>()
              .having((e) => e.cause, 'cause', isNull)
              .having(
                (e) => e.message.contains(secretTable),
                'leaks table',
                isFalse,
              )
              .having(
                (e) => e.toString().contains(secretTable),
                'toString leaks table',
                isFalse,
              ),
        ),
      );
    });
  });

  group('5-Class Security Showcase', () {
    test('1. table name validation rejects empty, oversized, NUL, surrogates',
        () {
      final source = CsvDataSource(
        MapCsvTableReader(const {'t\u{1F389}': 'id\n1\n'}),
        maxTableNameLength: 8,
      );
      expect(source.schema('t\u{1F389}'), equals(['id']));

      const badNames = <String>[
        '',
        '123456789',
        'bad\x00name',
        'bad\uD800',
        'bad\uD800x',
        'bad\uDC00',
      ];
      for (final name in badNames) {
        expect(
          () => source.schema(name),
          throwsA(isA<InvalidTableNameCsvException>()),
        );
      }
    });

    test('2. resource exhaustion budgets abort cleanly', () {
      // Byte budget with 1-, 2-, 3-, and 4-byte UTF-8 scalars.
      final byteLimited = CsvDataSource(
        MapCsvTableReader(const {
          'ascii': 'a,b\n1,2\n',
          'two': 'ééé\n',
          'three': '中中\n',
          'four': '🎉\n',
        }),
        maxCsvBytes: 5,
      );
      expect(byteLimited.schema('four'), equals(['🎉']));
      expect(
        () => byteLimited.schema('ascii'),
        throwsA(isA<BudgetExceededCsvException>()),
      );
      expect(
        () => byteLimited.schema('two'),
        throwsA(isA<BudgetExceededCsvException>()),
      );
      expect(
        () => byteLimited.schema('three'),
        throwsA(isA<BudgetExceededCsvException>()),
      );

      // Column budget.
      final colLimited = CsvDataSource(
        MapCsvTableReader(const {'t': 'a,b,c\n1,2,3\n'}),
        maxColumns: 2,
      );
      expect(
        () => colLimited.schema('t'),
        throwsA(isA<BudgetExceededCsvException>()),
      );

      // Row budget.
      final rowLimited = CsvDataSource(
        MapCsvTableReader(const {'t': 'id\n1\n2\n3\n'}),
        maxRows: 2,
      );
      expect(
        () => rowLimited.scan('t'),
        throwsA(isA<BudgetExceededCsvException>()),
      );

      // Cell length budget in header and body.
      final cellLimited = CsvDataSource(
        MapCsvTableReader(const {
          'long_hdr': 'abcdef\n1\n',
          'long_body': 'id\n123456\n',
        }),
        maxCellLength: 4,
      );
      expect(
        () => cellLimited.schema('long_hdr'),
        throwsA(isA<BudgetExceededCsvException>()),
      );
      expect(
        () => cellLimited.scan('long_body'),
        throwsA(isA<BudgetExceededCsvException>()),
      );
    });

    test('3. malformed UTF-16 and RFC 4180 header/body edge cases', () {
      final source = CsvDataSource(
        MapCsvTableReader(const {
          'lone_high_eof': 'a\uD800',
          'lone_high_mid': 'a\uD800b',
          'lone_low': 'a\uDC00b',
          'trail_comma_eof': 'a,b,',
          'trail_comma_lf': 'a,b,\n1,2,3\n',
          'lead_blank_line': '\na,b\n1,2\n',
          'unclosed_hdr': '"a,b\n1,2',
          'unclosed_body': 'a,b\n1,"2',
          'quoted_hdr_trailing': '"a"b,c\n1,2\n',
          'quoted_hdr_crlf': '"a\r\nb",c\r\n1,2\r\n',
          'quoted_hdr_only': '"only"\n',
          'quoted_hdr_eof': '"only"',
          'ws_hdr': 'a,   ,b\n1,2,3\n',
          'dup_hdr': 'a,b,a\n1,2,3\n',
          'empty_lead_comma': ',a\n1,2\n',
          'quoted_lead_eol': '"a"\n1\n',
        }),
      );

      expect(
        () => source.schema('lone_high_eof'),
        throwsA(isA<MalformedCsvException>()),
      );
      expect(
        () => source.schema('lone_high_mid'),
        throwsA(isA<MalformedCsvException>()),
      );
      expect(
        () => source.schema('lone_low'),
        throwsA(isA<MalformedCsvException>()),
      );
      expect(
        () => source.schema('trail_comma_eof'),
        throwsA(isA<InvalidHeaderCsvException>()),
      );
      expect(
        () => source.schema('trail_comma_lf'),
        throwsA(isA<InvalidHeaderCsvException>()),
      );
      expect(source.schema('lead_blank_line'), isEmpty);
      expect(source.scan('lead_blank_line'), isEmpty);
      expect(
        () => source.schema('unclosed_hdr'),
        throwsA(isA<MalformedCsvException>()),
      );
      expect(
        () => source.scan('unclosed_body'),
        throwsA(isA<MalformedCsvException>()),
      );
      expect(source.schema('quoted_hdr_trailing'), equals(['ab', 'c']));
      expect(source.schema('quoted_hdr_crlf'), equals(['a\r\nb', 'c']));
      expect(source.schema('quoted_hdr_only'), equals(['only']));
      expect(source.schema('quoted_hdr_eof'), equals(['only']));
      expect(
        () => source.schema('ws_hdr'),
        throwsA(isA<InvalidHeaderCsvException>()),
      );
      expect(
        () => source.schema('dup_hdr'),
        throwsA(isA<InvalidHeaderCsvException>()),
      );
      expect(
        () => source.schema('empty_lead_comma'),
        throwsA(isA<InvalidHeaderCsvException>()),
      );
      expect(source.schema('quoted_lead_eol'), equals(['a']));
    });

    test('4. zero payload reflection on header and body errors', () {
      const secret = 'CANARY_CELL_SECRET_7744';
      final source = CsvDataSource(
        MapCsvTableReader(const {
          'dup': '$secret,$secret\n1,2\n',
          'bad': 'id,note\n1,"$secret',
        }),
      );

      for (final action in [
        () => source.schema('dup'),
        () => source.scan('bad'),
      ]) {
        try {
          action();
          fail('Expected SqlCsvSourceException');
        } on SqlCsvSourceException catch (err) {
          expect(err.message.contains(secret), isFalse);
          expect(err.toString().contains(secret), isFalse);
          expect(err.cause, isNull);
        }
      }
    });

    test('5. cross-call state isolation and defensive copies', () {
      final backing = <String, String>{'t': 'id,val\n1,alpha\n'};
      final snapshotSource = CsvDataSource(MapCsvTableReader(backing));
      backing['t'] = 'id,val\n1,mutated\n';

      final cols = snapshotSource.schema('t');
      cols.add('injected');
      expect(snapshotSource.schema('t'), equals(['id', 'val']));

      final rows = snapshotSource.scan('t');
      rows.first['val'] = 'tampered';
      rows.clear();
      expect(
        snapshotSource.scan('t'),
        equals([
          {'id': 1, 'val': 'alpha'},
        ]),
      );

      final liveSource = CsvDataSource(
        CallbackCsvTableReader((name) => backing[name]),
      );
      expect(
        liveSource.scan('t'),
        equals([
          {'id': 1, 'val': 'mutated'},
        ]),
      );
    });
  });

  group('coerceCsvValue edge coverage', () {
    test('covers null, bool, int, float, overflow, and string fallthrough', () {
      expect(coerceCsvValue(''), isNull);
      expect(coerceCsvValue('true'), isTrue);
      expect(coerceCsvValue('false'), isFalse);
      expect(coerceCsvValue('0'), equals(0));
      expect(coerceCsvValue('9007199254740993'), equals(9007199254740993));
      expect(
        coerceCsvValue('99999999999999999999999'),
        equals('99999999999999999999999'),
      );
      expect(coerceCsvValue('1.25e2'), equals(125.0));
      expect(coerceCsvValue('1e400'), equals('1e400'));
      expect(coerceCsvValue('hello'), equals('hello'));
    });
  });

  group('PRNG property tests & fuzz loop', () {
    test('200-case deterministic PRNG round-trip property test', () {
      final rng = Random(20270101);
      const alphabet = <String>[
        '',
        'true',
        'false',
        'TRUE',
        '0',
        '42',
        '-7',
        '007',
        '3.14',
        '1.25e2',
        'a,b',
        'say "hi"',
        'line1\nline2',
        'plain',
      ];

      String escapeCsv(String field) {
        if (field.contains(',') ||
            field.contains('"') ||
            field.contains('\n')) {
          return '"${field.replaceAll('"', '""')}"';
        }
        return field;
      }

      for (var i = 0; i < 200; i += 1) {
        final colCount = 1 + rng.nextInt(4);
        final headers = [for (var c = 0; c < colCount; c += 1) 'c$c'];
        final rowCount = rng.nextInt(6);
        final sb = StringBuffer()..writeln(headers.join(','));
        final expectedRows = <Map<String, Object?>>[];
        for (var r = 0; r < rowCount; r += 1) {
          final width = 1 + rng.nextInt(colCount + 2);
          final fields = [
            for (var f = 0; f < width; f += 1)
              alphabet[rng.nextInt(alphabet.length)],
          ];
          sb.writeln(fields.map(escapeCsv).join(','));
          final expectedRow = <String, Object?>{};
          for (var c = 0; c < colCount; c += 1) {
            final raw = c < fields.length ? fields[c] : '';
            expectedRow[headers[c]] = coerceCsvValue(raw);
          }
          expectedRows.add(expectedRow);
        }

        final source = CsvDataSource(MapCsvTableReader({'tbl': sb.toString()}));
        expect(source.schema('tbl'), equals(headers));
        expect(source.scan('tbl'), equals(expectedRows));
      }
    });

    test('10,000-iteration deterministic mutation fuzz loop', () {
      final rng = Random(424242);
      const tokens = <String>[
        ',',
        '"',
        '\n',
        '\r\n',
        'a',
        '1',
        'true',
        '""',
        ' ',
        '\uD800',
        '\uDC00',
        'é',
      ];
      for (var i = 0; i < 10000; i += 1) {
        final len = rng.nextInt(16);
        final sb = StringBuffer();
        for (var j = 0; j < len; j += 1) {
          sb.write(tokens[rng.nextInt(tokens.length)]);
        }
        final source = CsvDataSource(MapCsvTableReader({'f': sb.toString()}));
        try {
          source.schema('f');
          source.scan('f');
        } on SqlCsvSourceException catch (err) {
          expect(err.cause, isNull);
          expect(err.code, isNotEmpty);
        }
      }
    });
  });
}
