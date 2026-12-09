/// Verifies [ParseBigIntInvalidDigit]'s display against the vendored Rust
/// oracle (`test/fixtures/char_debug_oracle.txt`) over all 256 byte values.
/// Regenerate with `dart tool/regen_char_oracle.dart` (needs `rustc`).
library;

import 'dart:io';

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:test/test.dart';

void main() {
  test('invalid digit display matches Rust char debug on all bytes', () {
    final rows = File('test/fixtures/char_debug_oracle.txt').readAsLinesSync();
    expect(rows.length, equals(256));
    for (var i = 0; i < 256; i++) {
      final hex = i.toRadixString(16).toUpperCase().padLeft(2, '0');
      final got = '$hex ${ParseBigIntInvalidDigit(String.fromCharCode(i))}';
      expect(got, equals(rows[i]), reason: 'byte 0x$hex');
    }
  });
}
