/// Unit tests for the Rust-compatible debug escaping.
library;

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:test/test.dart';

void main() {
  group('debug escaping', () {
    test('escapeDebug short escapes', () {
      // Input chars: NUL TAB CR LF backslash quote tick.
      final input = String.fromCharCodes([0, 9, 13, 10, 92, 34, 39]);
      // Expected: backslash + one mark char each.
      final want = String.fromCharCodes(
          [92, 48, 92, 116, 92, 114, 92, 110, 92, 92, 92, 34, 92, 39]);
      expect(escapeDebug(input), equals(want));
    });

    test('escapeDebug minimal hex escapes', () {
      final input = String.fromCharCodes([7, 27, 127]);
      expect(
          escapeDebug(input),
          equals(String.fromCharCodes([
            92,
            117,
            123,
            55,
            125,
            92,
            117,
            123,
            49,
            98,
            125,
            92,
            117,
            123,
            55,
            102,
            125
          ])));
    });

    test('escapeDebug passes printables through', () {
      expect(escapeDebug('abc XYZ 019 _' + String.fromCharCode(233)),
          equals('abc XYZ 019 _' + String.fromCharCode(233)));
    });

    test('debugQuote wraps and escapes', () {
      expect(debugQuote('hi'), equals('"hi"'));
      expect(debugQuote('a' + String.fromCharCode(10) + 'b'),
          equals(String.fromCharCodes([34, 97, 92, 110, 98, 34])));
      expect(
          debugQuote('say "hi"'),
          equals(String.fromCharCodes(
              [34, 115, 97, 121, 32, 92, 34, 104, 105, 92, 34, 34])));
      expect(debugQuote(String.fromCharCode(39)),
          equals(String.fromCharCodes([34, 39, 34])));
    });
  });
}
