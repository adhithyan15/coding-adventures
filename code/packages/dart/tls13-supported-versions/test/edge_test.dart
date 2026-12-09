/// Edge tests for
/// `coding_adventures_tls13_supported_versions`: copy
/// semantics, range validation, exact renderings, equality,
/// and check order.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';
import 'package:test/test.dart';

void main() {
  group('edges', () {
    test('construction copies the versions', () {
      final versions = [tls13Version, 0x0303];
      final offer = ClientVersionOffer(versions);
      versions[0] = 0x0303;
      versions.add(0x0305);
      // The validated offer is unaffected by caller mutation.
      expect(offer.length, 2);
      expect(offer.get(0), tls13Version);
      expect(offer.contains(tls13Version), isTrue);
      final output = Uint8List(5);
      expect(offer.encode(output), 5);
      expect(output, [4, 0x03, 0x04, 0x03, 0x03]);
    });

    test('identifiers outside u16 join the failure channel', () {
      for (final bad in [-1, 0x10000, 1 << 40]) {
        try {
          ClientVersionOffer([tls13Version, bad]);
          fail('expected an error for $bad');
        } on ArgumentError {
          // Expected: unrepresentable as the reference `u16`.
        }
      }
      // Boundaries are retained.
      final offer = ClientVersionOffer([0, tls13Version, 0xffff]);
      expect(offer.length, 3);
      expect(offer.get(0), 0);
      expect(offer.get(2), 0xffff);
    });

    test('diagnostics render exactly', () {
      final offer = ClientVersionOffer([0x7a7a, tls13Version, 0x0303]);
      expect(
        '$offer',
        'ClientVersionOffer { version_count: 3, contains_tls13: true, .. }',
      );
      final selected = offer.validateServerSelection(
        Uint8List.fromList([0x03, 0x04]),
      );
      expect('$selected', 'SelectedTls13Version { wire_id: 772 }');
    });

    test('debug names cover every variant', () {
      const names = <VersionError, String>{
        VersionError.emptyOffer: 'EmptyOffer',
        VersionError.tooManyVersions: 'TooManyVersions',
        VersionError.duplicateVersion: 'DuplicateVersion',
        VersionError.missingTls13: 'MissingTls13',
        VersionError.outputTooSmall: 'OutputTooSmall',
        VersionError.malformedServerSelection: 'MalformedServerSelection',
        VersionError.unofferedServerSelection: 'UnofferedServerSelection',
        VersionError.serverSelectedPriorVersion: 'ServerSelectedPriorVersion',
        VersionError.unsupportedServerSelection: 'UnsupportedServerSelection',
      };
      names.forEach((error, name) {
        expect(error.debugName, name);
      });
    });

    test('offers and selections compare by value', () {
      final a = ClientVersionOffer([tls13Version, 0x0303]);
      final b = ClientVersionOffer([tls13Version, 0x0303]);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a, a);
      expect(
        a == ClientVersionOffer([0x0303, tls13Version]),
        isFalse,
      );
      expect(a == ClientVersionOffer([tls13Version]), isFalse);
      expect(a == 'nope', isFalse);

      SelectedTls13Version select() => ClientVersionOffer([tls13Version])
          .validateServerSelection(Uint8List.fromList([0x03, 0x04]));
      expect(select(), select());
      expect(select().hashCode, select().hashCode);
      expect(select() == 'nope', isFalse);
    });

    test('indexing rejects out of range', () {
      final offer = ClientVersionOffer([tls13Version]);
      expect(offer.get(-1), isNull);
      expect(offer.get(1), isNull);
      expect(offer.get(1 << 40), isNull);
      expect(offer.get(0), tls13Version);
    });

    test('construction check order matches the reference', () {
      // Duplicates beat a missing TLS 1.3.
      try {
        ClientVersionOffer([0x0303, 0x0303]);
        fail('expected an error');
      } on VersionError catch (error) {
        expect(error, VersionError.duplicateVersion);
      }
      // Range beats duplicates (index 0 throws first).
      try {
        ClientVersionOffer([0x10000, 0x10000]);
        fail('expected an error');
      } on ArgumentError {
        // Expected.
      }
      // A single TLS 1.3 is the minimal valid offer.
      final minimal = ClientVersionOffer([tls13Version]);
      expect(minimal.length, 1);
      expect(minimal.isEmpty, isFalse);
    });

    test('exact capacity encodes, one short fails atomically', () {
      final offer = ClientVersionOffer([tls13Version, 0x0303]);
      final exact = Uint8List(5);
      expect(offer.encode(exact), 5);
      expect(exact, [4, 0x03, 0x04, 0x03, 0x03]);

      final short = Uint8List.fromList([9, 9, 9, 9]);
      try {
        offer.encode(short);
        fail('expected an error');
      } on VersionError catch (error) {
        expect(error, VersionError.outputTooSmall);
      }
      expect(short, [9, 9, 9, 9]);
    });

    test('selection order is shape then offer then policy', () {
      // Malformed beats everything (0x0305 is offered here).
      final offer = ClientVersionOffer([0x0305, tls13Version, 0x0303]);
      try {
        offer.validateServerSelection(Uint8List.fromList([0x03]));
        fail('expected an error');
      } on VersionError catch (error) {
        expect(error, VersionError.malformedServerSelection);
      }
      // A prior version outside the offer reports unoffered,
      // not prior.
      try {
        offer.validateServerSelection(Uint8List.fromList([0x03, 0x01]));
        fail('expected an error');
      } on VersionError catch (error) {
        expect(error, VersionError.unofferedServerSelection);
      }
      // A later version outside the offer reports unoffered,
      // not unsupported.
      try {
        offer.validateServerSelection(Uint8List.fromList([0x7a, 0x7a]));
        fail('expected an error');
      } on VersionError catch (error) {
        expect(error, VersionError.unofferedServerSelection);
      }
    });
  });
}
