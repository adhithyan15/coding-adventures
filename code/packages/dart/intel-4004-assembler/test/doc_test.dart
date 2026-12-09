/// Doc test for `coding_adventures_intel_4004_assembler`: the
/// README example assembles to the documented bytes.
library;

import 'package:coding_adventures_intel_4004_assembler/intel_4004_assembler.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme example', () {
      final binary = assemble('ORG 0x000\nLDM 5\nXCH R2\nHLT\n');
      expect(binary, [0xD5, 0xB2, 0x01]);
    });
  });
}
