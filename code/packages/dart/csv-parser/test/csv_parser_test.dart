import 'dart:io';

import 'package:coding_adventures_csv_parser/csv_parser.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('parseCsv/simple_table', (ctx) {
      final rows =
          parseCsv('name,age,city\nAlice,30,New York\nBob,25,London\n');

      expect(rows).toHaveLength(2);
      expect(rows[0])
          .toEqual({'name': 'Alice', 'age': '30', 'city': 'New York'});
      expect(rows[1]).toEqual({'name': 'Bob', 'age': '25', 'city': 'London'});
      return const Pass();
    })
    ..add('parseCsv/returns_values_as_strings', (ctx) {
      final rows = parseCsv('x,y\n1,2\n');

      expect(rows[0]['x']).toBe('1');
      expect(rows[0]['y']).toBe('2');
      expect(rows[0]['x']).toBeInstanceOf<String>();
      return const Pass();
    })
    ..add('parseCsv/no_trailing_newline', (ctx) {
      final rows = parseCsv('name,value\nhello,world');

      expect(rows).toHaveLength(1);
      expect(rows[0]).toEqual({'name': 'hello', 'value': 'world'});
      return const Pass();
    })
    ..add('parseCsv/quoted_fields_embedded_comma_newline_escaped_quotes', (
      ctx,
    ) {
      final rows = parseCsv(
        'id,note\n1,"Line one\nLine two"\n2,"She said ""hello"""\n',
      );

      expect(rows).toHaveLength(2);
      expect(rows[0]['note']).toBe('Line one\nLine two');
      expect(rows[1]['note']).toBe('She said "hello"');
      return const Pass();
    })
    ..add('parseCsv/empty_fields', (ctx) {
      final rows = parseCsv('a,b,c\n1,,3\n,2,\n,,\n');

      expect(rows[0]).toEqual({'a': '1', 'b': '', 'c': '3'});
      expect(rows[1]).toEqual({'a': '', 'b': '2', 'c': ''});
      expect(rows[2]).toEqual({'a': '', 'b': '', 'c': ''});
      return const Pass();
    })
    ..add('parseCsv/pads_short_rows_truncates_long_rows', (ctx) {
      final rows = parseCsv('a,b,c\n1\n2,two\n3,three,THREE,extra\n');

      expect(rows[0]).toEqual({'a': '1', 'b': '', 'c': ''});
      expect(rows[1]).toEqual({'a': '2', 'b': 'two', 'c': ''});
      expect(rows[2]).toEqual({'a': '3', 'b': 'three', 'c': 'THREE'});
      return const Pass();
    })
    ..add('parseCsv/edge_cases', (ctx) {
      expect(parseCsv('')).toEqual(<CsvRow>[]);
      expect(parseCsv('name,age\n')).toEqual(<CsvRow>[]);
      expect(parseCsv('name,age')).toEqual(<CsvRow>[]);
      expect(parseCsv('a\n\n')).toEqual([
        {'a': ''},
      ]);
      return const Pass();
    })
    ..add('parseCsv/lf_crlf_cr_line_endings', (ctx) {
      expect(parseCsv('name\nAlice\nBob\n')).toHaveLength(2);
      expect(parseCsv('name\r\nAlice\r\nBob\r\n')).toHaveLength(2);
      expect(parseCsv('name\rAlice\rBob\r')).toHaveLength(2);
      return const Pass();
    })
    ..add('parseCsv/preserves_whitespace', (ctx) {
      final rows = parseCsv('key,value\nspaced,  hello  \n');

      expect(rows[0]['value']).toBe('  hello  ');
      return const Pass();
    })
    ..add('parseCsv/throws_unclosed_quoted_field', (ctx) {
      _expectThrows<UnclosedQuoteException>(
        () => parseCsv('name,value\n1,"unclosed\n'),
      );
      return const Pass();
    })
    ..add('parseCsv/lenient_quoted_suffixes', (ctx) {
      final rows = parseCsv('a,b\n1,"hello"world\n');

      expect(rows[0]['b']).toBe('helloworld');
      return const Pass();
    })
    ..add('parseCsvWithDelimiter/tab_semicolon_pipe', (ctx) {
      expect(parseCsvWithDelimiter('name\tage\nAlice\t30\n', '\t')[0]).toEqual({
        'name': 'Alice',
        'age': '30',
      });
      expect(parseCsvWithDelimiter('name;city\nAlice;Paris\n', ';')[0])
          .toEqual({
        'name': 'Alice',
        'city': 'Paris',
      });
      expect(parseCsvWithDelimiter('a|b|c\n1|2|3\n', '|')[0]).toEqual({
        'a': '1',
        'b': '2',
        'c': '3',
      });
      return const Pass();
    })
    ..add('parseCsvWithDelimiter/rejects_multi_character_delimiters', (ctx) {
      _expectThrows<ArgumentError>(
        () => parseCsvWithDelimiter('a,b\n1,2\n', ',,'),
      );
      return const Pass();
    })
    ..add('UnclosedQuoteException/expected_message', (ctx) {
      const error = UnclosedQuoteException();

      expect(error.message).toBe(
        'Unclosed quoted field: EOF reached inside a quoted field',
      );
      expect(error.toString()).toContain('UnclosedQuoteException');
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
