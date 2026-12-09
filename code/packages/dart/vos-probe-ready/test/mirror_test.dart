/// Behavioral mirrors of the Rust `vos-probe-ready` test suite:
/// the three `#[test]`s in `tests/behaviour.rs`.
library;

import 'package:coding_adventures_vos_probe_ready/vos_probe_ready.dart';
import 'package:test/test.dart';

void main() {
  group('mirrors', () {
    test('insert8 sets exactly the named bit', () {
      for (var mask = 0; mask <= 255; mask++) {
        for (var t = 0; t <= 255; t++) {
          final expect_ = t < 8 ? mask | (1 << t) : mask;
          expect(insert8(mask, t), expect_, reason: 'mask $mask t $t');
        }
      }
    });

    test('insert10 never sets a bit above nine', () {
      for (var mask = 0; mask < 1024; mask++) {
        for (var t = 0; t <= 255; t++) {
          final r = insert10(mask, t);
          expect(r >> 10, 0, reason: 'mask $mask t $t');
          final expect_ = t < 10 ? mask | (1 << t) : mask;
          expect(r, expect_);
        }
      }
    });

    test('pick8 is the highest set bit or 255', () {
      expect(pick8(0), 255);
      for (var mask = 1; mask <= 255; mask++) {
        var highest = 0;
        for (var b = 7; b >= 0; b--) {
          if (mask >> b & 1 == 1) {
            highest = b;
            break;
          }
        }
        expect(pick8(mask), highest);
      }
    });
  });
}
