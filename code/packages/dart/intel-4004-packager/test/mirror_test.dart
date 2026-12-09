/// Mirror tests for `coding_adventures_intel4004_packager`:
/// the single reference test transcribed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_intel4004_packager/intel4004_packager.dart';
import 'package:test/test.dart';

void main() {
  group('mirrors', () {
    test('round trips hex', () {
      final text = encodeHex(
        Uint8List.fromList([0xd5, 0xb2, 0x01]),
        0,
      );
      final decoded = decodeHex(text);
      expect(decoded.binary, Uint8List.fromList([0xd5, 0xb2, 0x01]));
    });
  });
}
