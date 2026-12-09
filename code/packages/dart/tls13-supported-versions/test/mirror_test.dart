/// Behavioral mirrors of the Rust `tls13_supported_versions`
/// test suite: each `test` below matches one `#[test]` in the
/// reference `tests` module.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';
import 'package:test/test.dart';

void main() {
  group('mirrors', () {
    test('offer preserves preference order and unknown values', () {
      final versions = [0x7a7a, tls13Version, 0x0303];
      final offer = ClientVersionOffer(versions);

      expect(offer.length, 3);
      expect(offer.isEmpty, isFalse);
      expect(offer.get(0), 0x7a7a);
      expect(offer.get(1), tls13Version);
      expect(offer.get(2), 0x0303);
      expect(offer.get(3), isNull);
      expect(offer.contains(tls13Version), isTrue);
      expect(offer.contains(0x0302), isFalse);
      expect(offer.encodedLength, 7);

      final output = Uint8List.fromList(List<int>.filled(9, 0xa5));
      expect(offer.encode(output), 7);
      expect(output.sublist(0, 7), [6, 0x7a, 0x7a, 0x03, 0x04, 0x03, 0x03]);
      expect(output.sublist(7), [0xa5, 0xa5]);
    });

    test('offer validation is bounded and duplicate free', () {
      try {
        ClientVersionOffer([]);
        fail('expected an error');
      } on VersionError catch (error) {
        expect(error, VersionError.emptyOffer);
      }
      try {
        ClientVersionOffer([0x0303]);
        fail('expected an error');
      } on VersionError catch (error) {
        expect(error, VersionError.missingTls13);
      }
      try {
        ClientVersionOffer([tls13Version, tls13Version]);
        fail('expected an error');
      } on VersionError catch (error) {
        expect(error, VersionError.duplicateVersion);
      }

      final maximum = List<int>.filled(maxClientVersionCount, tls13Version);
      try {
        ClientVersionOffer(maximum);
        fail('expected an error');
      } on VersionError catch (error) {
        expect(error, VersionError.duplicateVersion);
      }

      final tooMany = List<int>.filled(maxClientVersionCount + 1, tls13Version);
      try {
        ClientVersionOffer(tooMany);
        fail('expected an error');
      } on VersionError catch (error) {
        expect(error, VersionError.tooManyVersions);
      }
    });

    test('maximum distinct offer fits the rfc vector', () {
      final versions = [for (var i = 0; i < maxClientVersionCount; i++) i];
      versions[maxClientVersionCount - 1] = tls13Version;

      final offer = ClientVersionOffer(versions);
      final output = Uint8List(maxClientExtensionDataLength);
      expect(offer.encode(output), maxClientExtensionDataLength);
      expect(output[0], 254);
      expect(output.sublist(253), [0x03, 0x04]);
    });

    test('short output is rejected without mutation', () {
      final versions = [tls13Version, 0x0303];
      final offer = ClientVersionOffer(versions);
      final output = Uint8List.fromList(List<int>.filled(4, 0xa5));

      try {
        offer.encode(output);
        fail('expected an error');
      } on VersionError catch (error) {
        expect(error, VersionError.outputTooSmall);
      }
      expect(output, [0xa5, 0xa5, 0xa5, 0xa5]);
    });

    test('server selection is exact offered and tls13 only', () {
      final versions = [0x0305, tls13Version, 0x0303];
      final offer = ClientVersionOffer(versions);

      final selected =
          offer.validateServerSelection(Uint8List.fromList([0x03, 0x04]));
      expect(selected.wireId, tls13Version);
      expect(
        selected,
        ClientVersionOffer([tls13Version]).validateServerSelection(
          Uint8List.fromList([0x03, 0x04]),
        ),
      );

      final malformed = [
        <int>[],
        [0x03],
        [0x03, 0x04, 0x00],
      ];
      for (final data in malformed) {
        try {
          offer.validateServerSelection(Uint8List.fromList(data));
          fail('expected an error for $data');
        } on VersionError catch (error) {
          expect(error, VersionError.malformedServerSelection);
        }
      }
      try {
        offer.validateServerSelection(Uint8List.fromList([0x03, 0x02]));
        fail('expected an error');
      } on VersionError catch (error) {
        expect(error, VersionError.unofferedServerSelection);
      }
      try {
        offer.validateServerSelection(Uint8List.fromList([0x03, 0x03]));
        fail('expected an error');
      } on VersionError catch (error) {
        expect(error, VersionError.serverSelectedPriorVersion);
      }
      try {
        offer.validateServerSelection(Uint8List.fromList([0x03, 0x05]));
        fail('expected an error');
      } on VersionError catch (error) {
        expect(error, VersionError.unsupportedServerSelection);
      }
    });

    test('diagnostics do not expose configured versions', () {
      final versions = [0xfefe, tls13Version];
      final offer = ClientVersionOffer(versions);
      final debug = '$offer';
      expect(debug.contains('version_count: 2'), isTrue);
      expect(debug.contains('contains_tls13: true'), isTrue);
      expect(debug.contains('65278'), isFalse);
      expect(debug.contains('fefe'), isFalse);

      final cases = <VersionError, String>{
        VersionError.emptyOffer: 'empty TLS version offer',
        VersionError.tooManyVersions:
            'TLS version offer exceeds the vector limit',
        VersionError.duplicateVersion: 'duplicate TLS version in offer',
        VersionError.missingTls13: 'TLS 1.3 is absent from the version offer',
        VersionError.outputTooSmall:
            'output is too small for the TLS version offer',
        VersionError.malformedServerSelection:
            'malformed TLS server version selection',
        VersionError.unofferedServerSelection:
            'server selected an unoffered TLS version',
        VersionError.serverSelectedPriorVersion:
            'server selected a version before TLS 1.3',
        VersionError.unsupportedServerSelection:
            'server selected an unsupported TLS version',
      };
      cases.forEach((error, expected) {
        expect('$error', expected);
      });
    });
  });
}
