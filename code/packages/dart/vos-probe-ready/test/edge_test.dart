/// Edge-case, contract, and boundary tests for `vos-probe-ready`.
library;

import 'package:coding_adventures_vos_probe_ready/vos_probe_ready.dart';
import 'package:test/test.dart';

void main() {
  group('validation', () {
    test('u8 inputs reject outside 0..255', () {
      for (final bad in [-1, -256, 256, 1 << 20]) {
        expect(() => insert8(bad, 0), throwsArgumentError);
        expect(() => insert8(0, bad), throwsArgumentError);
        expect(() => insert10(0, bad), throwsArgumentError);
        expect(() => pick8(bad), throwsArgumentError);
      }
    });

    test('u16 mask rejects outside 0..65535', () {
      expect(() => insert10(-1, 0), throwsArgumentError);
      expect(() => insert10(0x10000, 0), throwsArgumentError);
    });

    test('band edges accepted', () {
      expect(insert8(0, 0), 1);
      expect(insert8(255, 255), 255);
      expect(insert10(0, 0), 1);
      expect(insert10(0xffff, 255), 0xffff);
      expect(pick8(0), 255);
      expect(pick8(255), 7);
    });
  });

  group('boundaries', () {
    test('id 7/8 split for insert8', () {
      expect(insert8(0, 7), 0x80);
      expect(insert8(0, 8), 0);
      expect(insert8(0xff, 7), 0xff);
      expect(insert8(0xff, 8), 0xff);
    });

    test('id 9/10 split for insert10', () {
      expect(insert10(0, 9), 0x200);
      expect(insert10(0, 10), 0);
      expect(insert10(0x3ff, 9), 0x3ff);
      expect(insert10(0x3ff, 10), 0x3ff);
    });

    test('caller high bits pass through insert10 untouched', () {
      expect(insert10(0xf000, 3), 0xf008);
      expect(insert10(0xffff, 9), 0xffff);
      expect(insert10(0xffff, 10), 0xffff);
      expect(insert10(0xfc00, 0), 0xfc01);
    });

    test('pick8 single bits', () {
      for (var b = 0; b < 8; b++) {
        expect(pick8(1 << b), b);
      }
    });

    test('pick8 prefers the top bit', () {
      expect(pick8(0x81), 7);
      expect(pick8(0x03), 1);
      expect(pick8(0x7f), 6);
    });
  });
}
