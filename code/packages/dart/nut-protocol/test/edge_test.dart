/// Edge-case, contract, and boundary tests for `nut-protocol`.
library;

import 'dart:convert';

import 'package:coding_adventures_nut_protocol/nut_protocol.dart';
import 'package:test/test.dart';

List<int> _bytes(String text) => utf8.encode(text);

Object? _tryDecode(List<int> bytes, String ups) {
  try {
    return decodeListVarResponse(bytes, ups);
  } on NutProtocolError catch (e) {
    return e;
  }
}

void main() {
  group('constants', () {
    test('profile constants', () {
      expect(version, '0.1.0');
      expect(defaultPort, 3493);
      expect(maxLineBytes, 4096);
      expect(maxResponseBytes, 65536);
      expect(maxVariables, 64);
      expect(maxNameBytes, 128);
      expect(maxValueBytes, 1024);
    });
  });

  group('token validation', () {
    test('names accept alphanumerics and dot underscore dash', () {
      for (final name in ['a', 'UPS-1', 'battery.charge', 'x_y-z.9']) {
        validateUpsName(name);
        validateVariableName(name);
      }
      expect(encodeListVarRequest('a'), _bytes('LIST VAR a\n'));
      expect(listVarEndLine('a'), 'END LIST VAR a');
    });

    test('names reject empties punctuation spaces and controls', () {
      for (final bad in ['', ' ', 'a b', 'a@b', 'a/b', 'a:b', 'a\tb', 'a\nb']) {
        expect(
          () => validateUpsName(bad),
          throwsA(
            predicate<NutProtocolError>(
              (e) => e is NutInvalidName && e.field == 'UPS name',
            ),
          ),
        );
        expect(
          () => validateVariableName(bad),
          throwsA(
            predicate<NutProtocolError>(
              (e) => e is NutInvalidName && e.field == 'variable name',
            ),
          ),
        );
      }
    });

    test('name length boundary is 128', () {
      validateUpsName('a' * 128);
      expect(() => validateUpsName('a' * 129), throwsA(isA<NutInvalidName>()));
      // Non-ASCII fails the alphabet regardless of length (the
      // byte-length check and the alphabet check agree on every
      // input: the alphabet admits only single-byte chars).
      expect(() => validateUpsName('\u{e9}'), throwsA(isA<NutInvalidName>()));
      expect(
        () => validateUpsName('\u{e9}' * 64),
        throwsA(isA<NutInvalidName>()),
      );
    });
  });

  group('framing', () {
    test('leading BOM is preserved like from_utf8', () {
      // BOM + valid body: the first line no longer matches BEGIN.
      final result = _tryDecode(
        [0xef, 0xbb, 0xbf, ..._bytes('BEGIN LIST VAR ups\nEND LIST VAR ups\n')],
        'ups',
      );
      expect(
        result,
        NutProtocolError.malformed('expected BEGIN LIST VAR header'),
      );
      // Bare BOM without newline.
      expect(
        _tryDecode([0xef, 0xbb, 0xbf], 'ups'),
        NutProtocolError.malformed('response must end with a newline'),
      );
    });

    test('invalid UTF-8 refuses', () {
      for (final bad in [
        [0xff],
        [0x80],
        [0x41, 0xff, 0x0a],
        [0xed, 0xa0, 0x80, 0x0a], // surrogate half
        [0xc3], // truncated sequence
        [0xf0, 0x28, 0x8c, 0x28], // overlong/invalid
      ]) {
        expect(
          _tryDecode(bad, 'ups'),
          NutProtocolError.invalidUtf8,
          reason: '$bad',
        );
      }
    });

    test('newline rules', () {
      expect(
        _tryDecode(_bytes('BEGIN LIST VAR ups'), 'ups'),
        NutProtocolError.malformed('response must end with a newline'),
      );
      expect(
        _tryDecode([], 'ups'),
        NutProtocolError.malformed('response must end with a newline'),
      );
      expect(
        _tryDecode(_bytes('\n'), 'ups'),
        NutProtocolError.malformed('empty response line'),
      );
      expect(
        _tryDecode(_bytes('BEGIN LIST VAR ups\n\nEND LIST VAR ups\n'), 'ups'),
        NutProtocolError.malformed('empty response line'),
      );
    });

    test('carriage returns', () {
      // Lone CR inside a line is a control character.
      expect(
        _tryDecode(_bytes('BEGIN LIST VAR up\rs\nEND LIST VAR ups\n'), 'ups'),
        NutProtocolError.malformed(
            'response line contains a control character'),
      );
      // Two trailing CRs: one strips, one remains -> control.
      expect(
        _tryDecode(_bytes('BEGIN LIST VAR ups\r\r\nEND LIST VAR ups\n'), 'ups'),
        NutProtocolError.malformed(
            'response line contains a control character'),
      );
    });

    test('expected name validates before the size check', () {
      final huge = List.filled(maxResponseBytes + 1, 0x41);
      expect(
        _tryDecode(huge, 'bad name'),
        NutProtocolError.invalidName('UPS name'),
      );
    });

    test('response size boundary', () {
      // Exactly at the limit with otherwise-broken content:
      // some error, but not ResponseTooLarge.
      final exact = List.filled(maxResponseBytes, 0x41);
      final result = _tryDecode(exact, 'ups');
      expect(result, isNot(NutProtocolError.responseTooLarge));
      expect(result, isA<NutProtocolError>());
      final over = List.filled(maxResponseBytes + 1, 0x41);
      expect(_tryDecode(over, 'ups'), NutProtocolError.responseTooLarge);
    });

    test('line size boundary counts bytes', () {
      // Stripped line is `VAR ups v "` + filler + `"`: 12 fixed bytes.
      // No 4096-byte line can be otherwise valid (its value alone
      // exceeds the value limit), so the boundary is pinned by
      // error kind: 4096 passes the length gate and fails later,
      // 4097 fails at the gate.
      String lineOf(int contentBytes) =>
          'VAR ups v "${'x' * (contentBytes - 12)}"';
      expect(
        _tryDecode(
          _bytes(
            'BEGIN LIST VAR ups\n${lineOf(maxLineBytes)}\nEND LIST VAR ups\n',
          ),
          'ups',
        ),
        NutProtocolError.malformed('variable value exceeds the byte limit'),
      );
      expect(
        _tryDecode(
          _bytes(
            'BEGIN LIST VAR ups\n${lineOf(maxLineBytes + 1)}\nEND LIST VAR ups\n',
          ),
          'ups',
        ),
        NutProtocolError.lineTooLong,
      );
    });
  });

  group('header and terminator', () {
    test('header errors', () {
      expect(
        _tryDecode(_bytes('VAR ups x "1"\nEND LIST VAR ups\n'), 'ups'),
        NutProtocolError.malformed('expected BEGIN LIST VAR header'),
      );
      // Bare ERR without the space is not a server error.
      expect(
        _tryDecode(_bytes('ERR\n'), 'ups'),
        NutProtocolError.malformed('expected BEGIN LIST VAR header'),
      );
      expect(
        _tryDecode(_bytes('ERR \n'), 'ups'),
        NutProtocolError.serverError(''),
      );
      expect(
        _tryDecode(_bytes('begin list var ups\n'), 'ups'),
        NutProtocolError.malformed('expected BEGIN LIST VAR header'),
      );
      // Header name validates before correlation.
      expect(
        _tryDecode(_bytes('BEGIN LIST VAR bad!name\n'), 'ups'),
        NutProtocolError.invalidName('UPS name'),
      );
      final mismatch =
          _tryDecode(_bytes('BEGIN LIST VAR other\n'), 'ups') as NutUpsMismatch;
      expect(mismatch.expected, 'ups');
      expect(mismatch.actual, 'other');
    });

    test('terminator errors', () {
      expect(
        _tryDecode(_bytes('BEGIN LIST VAR ups\n'), 'ups'),
        NutProtocolError.malformed('missing END LIST VAR terminator'),
      );
      expect(
        _tryDecode(
          _bytes('BEGIN LIST VAR ups\nEND LIST VAR\n'),
          'ups',
        ),
        NutProtocolError.malformed(
          'expected VAR record or list terminator',
        ),
      );
      final mismatch = _tryDecode(
        _bytes('BEGIN LIST VAR ups\nEND LIST VAR other\n'),
        'ups',
      ) as NutUpsMismatch;
      expect(mismatch.expected, 'ups');
      expect(mismatch.actual, 'other');
      // Records after END refuse even when they look like errors.
      expect(
        _tryDecode(
          _bytes('BEGIN LIST VAR ups\nEND LIST VAR ups\nERR x\n'),
          'ups',
        ),
        NutProtocolError.malformed('records follow the list terminator'),
      );
    });

    test('empty listing decodes', () {
      final response = decodeListVarResponse(
        _bytes('BEGIN LIST VAR ups\nEND LIST VAR ups\n'),
        'ups',
      );
      expect(response.upsName, 'ups');
      expect(response.variables, isEmpty);
    });

    test('mid-list server error', () {
      expect(
        _tryDecode(
          _bytes('BEGIN LIST VAR ups\nVAR ups x "1"\nERR gone\n'),
          'ups',
        ),
        NutProtocolError.serverError('gone'),
      );
      // Bare ERR mid-list falls through to record parsing.
      expect(
        _tryDecode(
          _bytes('BEGIN LIST VAR ups\nERR\nEND LIST VAR ups\n'),
          'ups',
        ),
        NutProtocolError.malformed('expected VAR record or list terminator'),
      );
    });
  });

  group('records', () {
    test('field splitting', () {
      for (final bad in [
        'VAR ',
        'VAR ups',
        'VAR ups ',
        'VAR  ups x "1"',
        'VAR ups  x "1"',
        'VAR ups x',
      ]) {
        final result = _tryDecode(
          _bytes('BEGIN LIST VAR ups\n$bad\nEND LIST VAR ups\n'),
          'ups',
        );
        expect(result, isA<NutMalformed>(), reason: bad);
      }
      // Lowercase verbs are not verbs.
      expect(
        _tryDecode(
          _bytes('BEGIN LIST VAR ups\nvar ups x "1"\nEND LIST VAR ups\n'),
          'ups',
        ),
        NutProtocolError.malformed('expected VAR record or list terminator'),
      );
      // Extra fields land in the value, which then must be quoted.
      expect(
        _tryDecode(
          _bytes('BEGIN LIST VAR ups\nVAR ups x "1" extra\nEND LIST VAR ups\n'),
          'ups',
        ),
        NutProtocolError.malformed('variable value must be quoted'),
      );
    });

    test('record ups correlation', () {
      expect(
        _tryDecode(
          _bytes('BEGIN LIST VAR ups\nVAR bad!x v "1"\nEND LIST VAR ups\n'),
          'ups',
        ),
        NutProtocolError.invalidName('UPS name'),
      );
      final mismatch = _tryDecode(
        _bytes('BEGIN LIST VAR ups\nVAR other x "1"\nEND LIST VAR ups\n'),
        'ups',
      ) as NutUpsMismatch;
      expect(mismatch.expected, 'ups');
      expect(mismatch.actual, 'other');
    });

    test('duplicates are case sensitive', () {
      final response = decodeListVarResponse(
        _bytes(
          'BEGIN LIST VAR ups\n'
          'VAR ups X "1"\n'
          'VAR ups x "2"\n'
          'END LIST VAR ups\n',
        ),
        'ups',
      );
      expect(response.variables.length, 2);
      expect(
        _tryDecode(
          _bytes(
            'BEGIN LIST VAR ups\n'
            'VAR ups x "1"\n'
            'VAR ups x "2"\n'
            'END LIST VAR ups\n',
          ),
          'ups',
        ),
        NutProtocolError.duplicateVariable('x'),
      );
    });

    test('variable cap counts records before parsing the 65th', () {
      final vars = [
        for (var i = 0; i < 64; i++) 'VAR ups v$i "1"',
      ];
      // 64 valid records decode.
      final ok = decodeListVarResponse(
        _bytes('BEGIN LIST VAR ups\n${vars.join('\n')}\nEND LIST VAR ups\n'),
        'ups',
      );
      expect(ok.variables.length, 64);
      // A garbage 65th line still reports the cap, not the garbage.
      expect(
        _tryDecode(
          _bytes(
            'BEGIN LIST VAR ups\n${vars.join('\n')}\nNOT A RECORD\nEND LIST VAR ups\n',
          ),
          'ups',
        ),
        NutProtocolError.tooManyVariables,
      );
    });
  });

  group('values', () {
    test('quoting rules', () {
      String decodeValue(String literal) {
        final response = decodeListVarResponse(
          _bytes('BEGIN LIST VAR ups\nVAR ups x $literal\nEND LIST VAR ups\n'),
          'ups',
        );
        return response.variables.single.value;
      }

      Object? tryValue(String literal) => _tryDecode(
            _bytes(
                'BEGIN LIST VAR ups\nVAR ups x $literal\nEND LIST VAR ups\n'),
            'ups',
          );

      expect(decodeValue('""'), '');
      expect(decodeValue('"a b"'), 'a b');
      expect(decodeValue(r'"a\"b\\c"'), 'a"b\\c');
      expect(tryValue('"a'),
          NutProtocolError.malformed('variable value must be quoted'));
      expect(tryValue('a"'),
          NutProtocolError.malformed('variable value must be quoted'));
      expect(tryValue('"'),
          NutProtocolError.malformed('variable value must be quoted'));
      expect(
        tryValue(r'"a"b"'),
        NutProtocolError.malformed(
            'unescaped quote or control character in value'),
      );
      expect(
        tryValue(r'"\n"'),
        NutProtocolError.malformed('unsupported quoted-string escape'),
      );
      expect(
        tryValue(r'"\t"'),
        NutProtocolError.malformed('unsupported quoted-string escape'),
      );
      expect(
        tryValue(r'"ab\'),
        NutProtocolError.malformed('variable value must be quoted'),
      );
      expect(
        tryValue(r'"ab\"'),
        NutProtocolError.malformed('unterminated quoted-string escape'),
      );
    });

    test('value byte limit counts bytes', () {
      String decodeValue(String literal) {
        final response = decodeListVarResponse(
          _bytes('BEGIN LIST VAR ups\nVAR ups x $literal\nEND LIST VAR ups\n'),
          'ups',
        );
        return response.variables.single.value;
      }

      Object? tryValue(String literal) => _tryDecode(
            _bytes(
                'BEGIN LIST VAR ups\nVAR ups x $literal\nEND LIST VAR ups\n'),
            'ups',
          );

      expect(decodeValue('"${'x' * 1024}"').length, 1024);
      expect(
        tryValue('"${'x' * 1025}"'),
        NutProtocolError.malformed('variable value exceeds the byte limit'),
      );
      // 512 two-byte chars are exactly 1024 bytes: valid.
      expect(decodeValue('"${'\u{e9}' * 512}"').length, 512);
      // 513 two-byte chars are 1026 bytes: refused.
      expect(
        tryValue('"${'\u{e9}' * 513}"'),
        NutProtocolError.malformed('variable value exceeds the byte limit'),
      );
    });

    test('controls refuse at the line level', () {
      // DEL and C1 never reach the quote parser.
      // DEL and C1 (as proper UTF-8) never reach the quote parser.
      // Lone 0x80/0x9f bytes are invalid UTF-8 instead (pinned above).
      for (final middle in [
        [0x7f],
        [0xc2, 0x80],
        [0xc2, 0x9f],
      ]) {
        final line = [
          0x56,
          0x41,
          0x52,
          0x20,
          0x75,
          0x70,
          0x73,
          0x20,
          0x78,
          0x20,
          0x22,
          ...middle,
          0x22
        ];
        expect(
          _tryDecode(
            [
              ..._bytes('BEGIN LIST VAR ups\n'),
              ...line,
              ..._bytes('\nEND LIST VAR ups\n')
            ],
            'ups',
          ),
          NutProtocolError.malformed(
              'response line contains a control character'),
        );
      }
      // Above-0x9F unprintables decode and escape in Debug.
      final response = decodeListVarResponse(
        utf8.encode(
            'BEGIN LIST VAR ups\nVAR ups x "\u{a0}\u{2028}\u{2603}"\nEND LIST VAR ups\n'),
        'ups',
      );
      expect(
        response.variables.single.toString(),
        'NutVariable { name: "x", value: "\\u{a0}\\u{2028}\u{2603}" }',
      );
    });
  });

  group('debug spellings', () {
    test('errors debug bytewise', () {
      expect(
        NutProtocolError.invalidName('UPS name').debugName,
        'InvalidName { field: "UPS name" }',
      );
      expect(
        NutProtocolError.responseTooLarge.debugName,
        'ResponseTooLarge',
      );
      expect(
        NutProtocolError.lineTooLong.debugName,
        'LineTooLong',
      );
      expect(
        NutProtocolError.invalidUtf8.debugName,
        'InvalidUtf8',
      );
      expect(
        NutProtocolError.malformed('x\ny"z\\w').debugName,
        'Malformed("x\\ny\\"z\\\\w")',
      );
      expect(
        NutProtocolError.serverError('boom').debugName,
        'ServerError("boom")',
      );
      expect(
        NutProtocolError.upsMismatch(expected: 'b', actual: 'a').debugName,
        'UpsMismatch { expected: "b", actual: "a" }',
      );
      expect(
        NutProtocolError.duplicateVariable('x').debugName,
        'DuplicateVariable("x")',
      );
      expect(
        NutProtocolError.tooManyVariables.debugName,
        'TooManyVariables',
      );
    });

    test('unit displays render', () {
      expect(
        NutProtocolError.invalidName('UPS name').toString(),
        'invalid NUT UPS name',
      );
      expect(
        NutProtocolError.responseTooLarge.toString(),
        'NUT response exceeds the byte limit',
      );
      expect(
        NutProtocolError.lineTooLong.toString(),
        'NUT response line exceeds the byte limit',
      );
      expect(
        NutProtocolError.invalidUtf8.toString(),
        'NUT response is not valid UTF-8',
      );
      expect(
        NutProtocolError.tooManyVariables.toString(),
        'NUT response has too many variables',
      );
    });

    test('escape arms render every short form', () {
      expect(
        NutProtocolError.malformed('a\rb\tc\x00d\x01\x7f\u{a0}').debugName,
        'Malformed("a\\rb\\tc\\0d\\u{1}\\u{7f}\\u{a0}")',
      );
    });

    test('response debug covers empty and full listings', () {
      expect(
        decodeListVarResponse(
          utf8.encode('BEGIN LIST VAR ups\nEND LIST VAR ups\n'),
          'ups',
        ).toString(),
        'ListVarResponse { ups_name: "ups", variables: [] }',
      );
      expect(
        decodeListVarResponse(
          utf8.encode('BEGIN LIST VAR ups\nVAR ups a "1"\nEND LIST VAR ups\n'),
          'ups',
        ).toString(),
        'ListVarResponse { ups_name: "ups", '
        'variables: [NutVariable { name: "a", value: "1" }] }',
      );
    });

    test('same-length listings compare elementwise', () {
      final a = decodeListVarResponse(
        utf8.encode('BEGIN LIST VAR ups\nVAR ups a "1"\nEND LIST VAR ups\n'),
        'ups',
      );
      final b = decodeListVarResponse(
        utf8.encode('BEGIN LIST VAR ups\nVAR ups a "2"\nEND LIST VAR ups\n'),
        'ups',
      );
      expect(a, isNot(b));
    });

    test('second split rejects empty and doubled values', () {
      expect(
        _tryDecode(
          utf8.encode('BEGIN LIST VAR ups\nVAR ups x \nEND LIST VAR ups\n'),
          'ups',
        ),
        NutProtocolError.malformed(
          'record fields must use one separating space',
        ),
      );
      expect(
        _tryDecode(
          utf8.encode(
            'BEGIN LIST VAR ups\nVAR ups x  "1"\nEND LIST VAR ups\n',
          ),
          'ups',
        ),
        NutProtocolError.malformed(
          'record fields must use one separating space',
        ),
      );
    });

    test('displays render raw payloads', () {
      expect(
        NutProtocolError.malformed('a"b\\c').toString(),
        'malformed NUT response: a"b\\c',
      );
      expect(
        NutProtocolError.serverError('x`y').toString(),
        'NUT server error: x`y',
      );
      expect(
        NutProtocolError.upsMismatch(expected: 'e`', actual: 'a`').toString(),
        'NUT UPS name mismatch: expected `e``, got `a``',
      );
      expect(
        NutProtocolError.duplicateVariable('v`').toString(),
        'duplicate NUT variable `v``',
      );
    });

    test('values debug bytewise', () {
      expect(
        const NutVariable(name: 'a', value: 'v').toString(),
        'NutVariable { name: "a", value: "v" }',
      );
      expect(
        const ListVarResponse(upsName: 'u', variables: []).toString(),
        'ListVarResponse { ups_name: "u", variables: [] }',
      );
    });
  });

  group('equality', () {
    test('errors', () {
      NutProtocolError error(int which) => switch (which) {
            0 => NutProtocolError.invalidName('UPS name'),
            1 => NutProtocolError.responseTooLarge,
            2 => NutProtocolError.lineTooLong,
            3 => NutProtocolError.invalidUtf8,
            4 => NutProtocolError.malformed('m'),
            5 => NutProtocolError.serverError('s'),
            6 => NutProtocolError.upsMismatch(expected: 'e', actual: 'a'),
            7 => NutProtocolError.duplicateVariable('v'),
            _ => NutProtocolError.tooManyVariables,
          };
      for (var i = 0; i < 9; i++) {
        expect(error(i), error(i));
        expect(error(i).hashCode, error(i).hashCode);
      }
      expect(
        NutProtocolError.invalidName('UPS name'),
        isNot(NutProtocolError.invalidName('variable name')),
      );
      expect(
        NutProtocolError.malformed('a'),
        isNot(NutProtocolError.malformed('b')),
      );
      expect(
        NutProtocolError.serverError('a'),
        isNot(NutProtocolError.serverError('b')),
      );
      expect(
        NutProtocolError.upsMismatch(expected: 'e', actual: 'a'),
        isNot(NutProtocolError.upsMismatch(expected: 'e', actual: 'b')),
      );
      expect(
        NutProtocolError.duplicateVariable('a'),
        isNot(NutProtocolError.duplicateVariable('b')),
      );
      expect(NutProtocolError.responseTooLarge == 'err', isFalse);
      expect(
        NutProtocolError.responseTooLarge,
        isNot(NutProtocolError.lineTooLong),
      );
    });

    test('values', () {
      expect(
        const NutVariable(name: 'a', value: 'v'),
        const NutVariable(name: 'a', value: 'v'),
      );
      expect(
        const NutVariable(name: 'a', value: 'v').hashCode,
        const NutVariable(name: 'a', value: 'v').hashCode,
      );
      expect(
        const NutVariable(name: 'a', value: 'v'),
        isNot(const NutVariable(name: 'b', value: 'v')),
      );
      expect(
        const NutVariable(name: 'a', value: 'v'),
        isNot(const NutVariable(name: 'a', value: 'w')),
      );
      expect(
        const ListVarResponse(upsName: 'u', variables: []),
        const ListVarResponse(upsName: 'u', variables: []),
      );
      expect(
        const ListVarResponse(upsName: 'u', variables: []).hashCode,
        const ListVarResponse(upsName: 'u', variables: []).hashCode,
      );
      expect(
        const ListVarResponse(upsName: 'u', variables: []),
        isNot(const ListVarResponse(upsName: 'v', variables: [])),
      );
      expect(
        const ListVarResponse(upsName: 'u', variables: []),
        isNot(
          const ListVarResponse(
            upsName: 'u',
            variables: [NutVariable(name: 'a', value: 'v')],
          ),
        ),
      );
      expect(const NutVariable(name: 'a', value: 'v') == 'v', isFalse);
    });
  });

  group('sealed exhaustiveness', () {
    test('switch covers every error', () {
      String render(NutProtocolError e) => switch (e) {
            NutInvalidName() => 'name',
            NutResponseTooLarge() => 'size',
            NutLineTooLong() => 'line',
            NutInvalidUtf8() => 'utf8',
            NutMalformed() => 'malformed',
            NutServerError() => 'server',
            NutUpsMismatch() => 'mismatch',
            NutDuplicateVariable() => 'dup',
            NutTooManyVariables() => 'many',
          };
      expect(render(NutProtocolError.invalidName('f')), 'name');
      expect(render(NutProtocolError.responseTooLarge), 'size');
      expect(render(NutProtocolError.lineTooLong), 'line');
      expect(render(NutProtocolError.invalidUtf8), 'utf8');
      expect(render(NutProtocolError.malformed('m')), 'malformed');
      expect(render(NutProtocolError.serverError('s')), 'server');
      expect(
        render(NutProtocolError.upsMismatch(expected: 'e', actual: 'a')),
        'mismatch',
      );
      expect(render(NutProtocolError.duplicateVariable('v')), 'dup');
      expect(render(NutProtocolError.tooManyVariables), 'many');
    });
  });
}
