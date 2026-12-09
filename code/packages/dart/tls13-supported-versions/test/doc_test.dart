/// Documentation tests for
/// `coding_adventures_tls13_supported_versions`: the README
/// snippet (the reference doctest shape), exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final configured = [tls13Version];
      final offer = ClientVersionOffer(configured);
      final encoded = Uint8List(3);
      offer.encode(encoded);
      final selected =
          offer.validateServerSelection(Uint8List.fromList([0x03, 0x04]));
      expect(encoded, [2, 0x03, 0x04]);
      expect(selected.wireId, tls13Version);
    });
  });
}
