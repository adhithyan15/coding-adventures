/// Documentation tests for `coding_adventures_nut_protocol`:
/// the README snippet, exactly as written.
library;

import 'dart:convert';

import 'package:coding_adventures_nut_protocol/nut_protocol.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final request = encodeListVarRequest('ups-1');
      final bytes = utf8.encode(
        'BEGIN LIST VAR ups-1\n'
        'VAR ups-1 battery.charge "97.5"\n'
        'END LIST VAR ups-1\n',
      );
      final response = decodeListVarResponse(bytes, 'ups-1');
      expect(request, utf8.encode('LIST VAR ups-1\n'));
      expect(response.variables.single.value, '97.5');
    });
  });
}
