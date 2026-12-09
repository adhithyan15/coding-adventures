/// Behavioral mirrors of the Rust `nut-protocol` test suite:
/// the five `#[test]`s in the `#[cfg(test)]` module of `src/lib.rs`.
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
  group('mirrors', () {
    test('encodes exact read only request', () {
      expect(
        encodeListVarRequest('ups-1'),
        _bytes('LIST VAR ups-1\n'),
      );
      expect(
          () => encodeListVarRequest('ups 1'), throwsA(isA<NutInvalidName>()));
    });

    test('decodes correlated variables and escapes', () {
      final response = decodeListVarResponse(
        _bytes(
          'BEGIN LIST VAR ups-1\r\n'
          'VAR ups-1 battery.charge "97.5"\r\n'
          'VAR ups-1 device.model "Rack \\"A\\"\\\\B"\r\n'
          'END LIST VAR ups-1\r\n',
        ),
        'ups-1',
      );
      expect(response.variables[0].value, '97.5');
      expect(response.variables[1].value, 'Rack "A"\\B');
    });

    test('rejects server errors and mismatched lists', () {
      expect(
        _tryDecode(_bytes('ERR UNKNOWN-UPS\n'), 'ups-1'),
        isA<NutServerError>(),
      );
      expect(
        _tryDecode(
          _bytes('BEGIN LIST VAR ups-2\nEND LIST VAR ups-2\n'),
          'ups-1',
        ),
        isA<NutUpsMismatch>(),
      );
    });

    test('rejects duplicates trailing records and missing end', () {
      final duplicate = _bytes(
        'BEGIN LIST VAR ups\n'
        'VAR ups x "1"\n'
        'VAR ups x "2"\n'
        'END LIST VAR ups\n',
      );
      expect(_tryDecode(duplicate, 'ups'), isA<NutDuplicateVariable>());
      final trailing = _bytes(
        'BEGIN LIST VAR ups\n'
        'END LIST VAR ups\n'
        'VAR ups x "1"\n',
      );
      expect(_tryDecode(trailing, 'ups'), isA<NutProtocolError>());
      expect(
        _tryDecode(_bytes('BEGIN LIST VAR ups\n'), 'ups'),
        isA<NutProtocolError>(),
      );
    });

    test('rejects invalid quoting and bounds', () {
      expect(
        _tryDecode(
          _bytes(
            'BEGIN LIST VAR ups\n'
            'VAR ups x "bad\\n"\n'
            'END LIST VAR ups\n',
          ),
          'ups',
        ),
        isA<NutProtocolError>(),
      );
      final oversized = List.filled(maxResponseBytes + 1, 0x78);
      expect(
        _tryDecode(oversized, 'ups'),
        NutProtocolError.responseTooLarge,
      );
    });
  });
}
