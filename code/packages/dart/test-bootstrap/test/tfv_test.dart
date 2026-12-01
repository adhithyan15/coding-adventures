/// Unit and contract tests for the TFV v1 parser and canonical encoder.
library;

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:test/test.dart' hide expect;

void main() {
  group('TFV v1 parser & canonical encoder', () {
    test('accepts header-only with or without trailing newline', () {
      expect(parseTfvFile('tfv 1').length).toBe(0);
      expect(parseTfvFile('tfv 1\n').length).toBe(0);
    });

    test(
        'skips blank lines and # comments (even with CR) while tracking line numbers',
        () {
      const doc = 'tfv 1\n'
          '\n'
          '# comment with\r carriage return\n'
          'r1 R1 Kx N\n'
          '# trailing comment\n';
      final records = parseTfvFile(doc);
      expect(records.length).toBe(1);
      expect(records[0].id).toBe('r1');
      expect(encodeTfvFile(records)).toBe('tfv 1\nr1 R1 Kx N\n');
    });

    test('parses and round-trips all 8 value kinds', () {
      const line = 'all_kinds R8 '
          'Ka N '
          'Kb T '
          'Kc F '
          'Kd I-123456789012345678901234567890 '
          'Ke D3ff0000000000000 '
          'Kf X00ff10 '
          'Kg S68656c6c6f '
          'Kh L2 M1 S61 I1 N';
      final records = parseTfvFile('tfv 1\n$line\n');
      expect(records.length).toBe(1);
      expect(encodeTfvRecord(records[0])).toBe(line);
    });

    test('enforces 1000-digit integer limit and 64-level nesting limit', () {
      final thousandNines = '9' * 1000;
      final thousandOneNines = '9' * 1001;
      expect(parseTfvFile('tfv 1\nr1 R1 Kv I$thousandNines\n').length).toBe(1);
      expect(parseTfvFile('tfv 1\nr1 R1 Kv I-$thousandNines\n').length).toBe(1);
      expect(() => parseTfvFile('tfv 1\nr1 R1 Kv I$thousandOneNines\n'))
          .toThrow(TfvError);
      expect(() => parseTfvFile('tfv 1\nr1 R1 Kv I-$thousandOneNines\n'))
          .toThrow(TfvError);

      final depth64List = '${'L1 ' * 64}N';
      final depth65List = '${'L1 ' * 65}N';
      expect(parseTfvFile('tfv 1\nr1 R1 Kv $depth64List\n').length).toBe(1);
      expect(() => parseTfvFile('tfv 1\nr1 R1 Kv $depth65List\n'))
          .toThrow(TfvError);

      final depth64Map = '${'M1 S61 ' * 64}N';
      final depth65Map = '${'M1 S61 ' * 65}N';
      expect(parseTfvFile('tfv 1\nr1 R1 Kv $depth64Map\n').length).toBe(1);
      expect(() => parseTfvFile('tfv 1\nr1 R1 Kv $depth65Map\n'))
          .toThrow(TfvError);
    });

    test(
        'rejects malformed headers, whitespace, counts, tokens, and duplicates',
        () {
      final invalidDocs = <String>[
        '',
        '\n',
        '\ufefftfv 1\n',
        'tfv 1\r\n',
        'tfv 2\n',
        'tfv 1\nr1 R0\r\n',
        'tfv 1\n r1 R0\n',
        'tfv 1\nr1 R0 \n',
        'tfv 1\nr1  R0\n',
        'tfv 1\nr1\n',
        'tfv 1\nr1! R0\n',
        'tfv 1\nr1 X0\n',
        'tfv 1\nr1 R01\n',
        'tfv 1\nr1 R99999999999999999999999999999\n',
        'tfv 1\nr1 R1\n',
        'tfv 1\nr1 R1 Kx\n',
        'tfv 1\nr1 R1 bad N\n',
        'tfv 1\nr1 R1 KBad N\n',
        'tfv 1\nr1 R2 Kx N Kx T\n',
        'tfv 1\nr1 R1 Kx N N\n',
        'tfv 1\nr1 R0\nr1 R0\n',
        'tfv 1\nr1 R1 Kx N1\n',
        'tfv 1\nr1 R1 Kx T1\n',
        'tfv 1\nr1 R1 Kx F1\n',
        'tfv 1\nr1 R1 Kx I\n',
        'tfv 1\nr1 R1 Kx I-0\n',
        'tfv 1\nr1 R1 Kx I007\n',
        'tfv 1\nr1 R1 Kx I+1\n',
        'tfv 1\nr1 R1 Kx D3ff0\n',
        'tfv 1\nr1 R1 Kx D3FF0000000000000\n',
        'tfv 1\nr1 R1 Kx X0\n',
        'tfv 1\nr1 R1 Kx XFF\n',
        'tfv 1\nr1 R1 Kx S0\n',
        'tfv 1\nr1 R1 Kx SFF\n',
        // Strict UTF-8 rejections: overlong, surrogate, >U+10FFFF, truncated, stray cont
        'tfv 1\nr1 R1 Kx Sc080\n',
        'tfv 1\nr1 R1 Kx Seda080\n',
        'tfv 1\nr1 R1 Kx Sf4908080\n',
        'tfv 1\nr1 R1 Kx Se282\n',
        'tfv 1\nr1 R1 Kx S80\n',
        // Duplicate map keys (including two distinct NaN payloads)
        'tfv 1\nr1 R1 Kx M2 I1 N I1 T\n',
        'tfv 1\nr1 R1 Kx M2 D7ff8000000000000 N D7ff0000000000001 T\n',
        // Unknown tag
        'tfv 1\nr1 R1 Kx Q\n',
      ];
      for (final doc in invalidDocs) {
        expect(() => parseTfvFile(doc)).toThrow(TfvError);
      }
    });

    test('TfvError toString includes line and message', () {
      const err = TfvError(4, 'bad token');
      expect(err.toString()).toContain('line 4: bad token');
    });
  });
}
