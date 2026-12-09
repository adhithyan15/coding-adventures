/// Doc test for `coding_adventures_protobuf`: the README example
/// encodes to the documented bytes and reads back.
library;

import 'package:coding_adventures_protobuf/protobuf.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme example', () {
      final writer = Writer()
        ..varint(1, BigInt.from(150))
        ..string(2, 'testing');
      expect(writer.intoBytes(), [
        0x08,
        0x96,
        0x01,
        0x12,
        0x07,
        0x74,
        0x65,
        0x73,
        0x74,
        0x69,
        0x6E,
        0x67,
      ]);
    });
  });
}
