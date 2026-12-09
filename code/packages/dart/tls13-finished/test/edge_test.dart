/// Edge tests for `coding_adventures_tls13_finished`:
/// exact renderings, equality, storage lifecycle, and
/// redaction.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_hmac/hmac.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_finished/tls13_finished.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:test/test.dart';

SelectedCipherSuite selected(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(1024));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

void main() {
  group('edges', () {
    test('renderings mirror the reference shapes exactly', () {
      expect(maxFinishedLength, 48);
      final storage = FinishedKeyStorage(
        selected(CipherSuite.tlsAes128GcmSha256),
        FinishedRole.server,
      );
      expect(
        '$storage',
        'FinishedKeyStorage { suite: TlsAes128GcmSha256, role: Server, '
            'key: "[REDACTED]", .. }',
      );
      final prk = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List.filled(32, 0x42)),
      );
      try {
        final key = deriveFinishedKey(prk, storage);
        expect(
          '$key',
          'FinishedKey { suite: TlsAes128GcmSha256, role: Server, '
              'hash: Sha256, key: "[REDACTED]", .. }',
        );
        expect(key.selectedSuite, storage.selectedSuite);
        expect(key.role, FinishedRole.server);
        expect(
          storage.selectedSuite.parameters.suite,
          CipherSuite.tlsAes128GcmSha256,
        );

        final transcriptHash = Uint8List.fromList(List.filled(32, 0x24));
        final verifyData = Uint8List(32);
        key.writeVerifyData(transcriptHash, verifyData);
        final verified = key.verifyPeer(transcriptHash, verifyData);
        expect(
          '$verified',
          'VerifiedFinished { suite: TlsAes128GcmSha256, role: Server, '
              'transcript_hash_length: 32, peer_verify_data_length: 32, .. }',
        );
      } finally {
        prk.dispose();
        storage.dispose();
      }
    });

    test('all three suites render their routing metadata', () {
      final cases = {
        CipherSuite.tlsAes128GcmSha256: ('TlsAes128GcmSha256', 'Sha256', 32),
        CipherSuite.tlsAes256GcmSha384: ('TlsAes256GcmSha384', 'Sha384', 48),
        CipherSuite.tlsChacha20Poly1305Sha256: (
          'TlsChacha20Poly1305Sha256',
          'Sha256',
          32,
        ),
      };
      cases.forEach((suite, names) {
        final storage = FinishedKeyStorage(
          selected(suite),
          FinishedRole.client,
        );
        expect('$storage', contains('suite: ${names.$1}'));
        expect('$storage', contains('role: Client'));
        expect(storage.role, FinishedRole.client);
        final prk = HkdfPrk.importExact(
          names.$3 == 32 ? FixedHkdfHash.sha256 : FixedHkdfHash.sha384,
          Uint8List(names.$3),
        );
        try {
          final key = deriveFinishedKey(prk, storage);
          expect('$key', contains('suite: ${names.$1}'));
          expect('$key', contains('hash: ${names.$2}'));
        } finally {
          prk.dispose();
          storage.dispose();
        }
      });
    });

    test('errors compare and hash by category', () {
      final members = [
        const HashMismatch(),
        const FinishedTranscriptHashLengthMismatch(),
        const FinishedOutputLengthMismatch(),
        const PeerVerifyDataLengthMismatch(),
        const KeyDerivationError(OutputLengthTooLarge()),
        const MacError(HmacEmptyKey()),
        const VerifyDataMismatch(),
      ];
      for (var i = 0; i < members.length; i++) {
        expect(members[i], members[i]);
        expect(members[i].hashCode, members[i].hashCode);
        for (var j = 0; j < members.length; j++) {
          if (i != j) {
            expect(members[i] == members[j], isFalse);
          }
        }
      }
      expect(const HashMismatch() == 'not an error', isFalse);
      expect(
        const KeyDerivationError(OutputLengthTooLarge()) ==
            const KeyDerivationError(FramingError(HkdfLabelError.emptyLabel)),
        isFalse,
      );
      expect(
        const MacError(HmacEmptyKey()) == const MacError(HmacInputTooLong()),
        isFalse,
      );
    });

    test('error renderings carry the exact display text', () {
      final cases = {
        const HashMismatch():
            'TLS 1.3 Finished BaseKey hash does not match the selected suite',
        const FinishedTranscriptHashLengthMismatch():
            'TLS 1.3 Finished transcript-hash length mismatch',
        const FinishedOutputLengthMismatch():
            'TLS 1.3 Finished output length mismatch',
        const PeerVerifyDataLengthMismatch():
            'TLS 1.3 peer Finished length mismatch',
        const KeyDerivationError(OutputLengthTooLarge()):
            'TLS 1.3 Finished key derivation failed: '
            'TLS 1.3 HKDF output exceeds its framing bound',
        const MacError(HmacEmptyKey()):
            'TLS 1.3 Finished HMAC failed: HMAC key must not be empty',
        const VerifyDataMismatch(): 'TLS 1.3 peer Finished verification failed',
      };
      cases.forEach((error, message) => expect('$error', message));
    });

    test('storage wipes on dispose', () {
      final storage = FinishedKeyStorage(
        selected(CipherSuite.tlsAes128GcmSha256),
        FinishedRole.server,
      );
      expect(storage.isDisposed, isFalse);
      final prk = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List.filled(32, 0x42)),
      );
      try {
        deriveFinishedKey(prk, storage);
        expect(storage.isDisposed, isFalse);
        storage.dispose();
        expect(storage.isDisposed, isTrue);
        // Idempotent.
        storage.dispose();
        // Reads after disposal fail through the dependency.
        expect(() => deriveFinishedKey(prk, storage), throwsStateError);
      } finally {
        prk.dispose();
      }
    });

    test('re-derivation is visible through live views', () {
      // The reference borrow checker forbids this coexistence
      // statically; Dart aliases the storage, so the test pins
      // the honest behavior: callers must drop views first.
      final first = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List.filled(32, 0x11)),
      );
      final second = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List.filled(32, 0x22)),
      );
      final storage = FinishedKeyStorage(
        selected(CipherSuite.tlsAes128GcmSha256),
        FinishedRole.server,
      );
      try {
        final stale = deriveFinishedKey(first, storage);
        final transcriptHash = Uint8List.fromList(List.filled(32, 0x42));
        final before = Uint8List(32);
        stale.writeVerifyData(transcriptHash, before);
        deriveFinishedKey(second, storage);
        final after = Uint8List(32);
        stale.writeVerifyData(transcriptHash, after);
        expect(after, isNot(before));
      } finally {
        first.dispose();
        second.dispose();
        storage.dispose();
      }
    });

    test('verified evidence copies peer inputs', () {
      final prk = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List.filled(32, 0x42)),
      );
      final storage = FinishedKeyStorage(
        selected(CipherSuite.tlsAes128GcmSha256),
        FinishedRole.server,
      );
      try {
        final key = deriveFinishedKey(prk, storage);
        final transcriptHash = Uint8List.fromList(List.filled(32, 0x24));
        final verifyData = Uint8List(32);
        key.writeVerifyData(transcriptHash, verifyData);
        final verified = key.verifyPeer(transcriptHash, verifyData);
        // Mutating the caller buffers leaves the evidence intact.
        transcriptHash.fillRange(0, 32, 0);
        verifyData.fillRange(0, 32, 0);
        expect(
          verified.transcriptHash,
          Uint8List.fromList(List.filled(32, 0x24)),
        );
        expect(verified.peerVerifyData.any((b) => b != 0), isTrue);
        // Evidence has identity but no value equality.
        final transcriptHash2 = Uint8List.fromList(List.filled(32, 0x24));
        final verifyData2 = Uint8List(32);
        key.writeVerifyData(transcriptHash2, verifyData2);
        final verified2 = key.verifyPeer(transcriptHash2, verifyData2);
        expect(verified == verified2, isFalse);
        expect(verified == 'not evidence', isFalse);
      } finally {
        prk.dispose();
        storage.dispose();
      }
    });

    test('verify peer gates transcript length first', () {
      final prk = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List.filled(32, 0x42)),
      );
      final storage = FinishedKeyStorage(
        selected(CipherSuite.tlsAes128GcmSha256),
        FinishedRole.server,
      );
      try {
        final key = deriveFinishedKey(prk, storage);
        expect(
          () => key.verifyPeer(Uint8List(31), Uint8List(31)),
          throwsA(const FinishedTranscriptHashLengthMismatch()),
        );
      } finally {
        prk.dispose();
        storage.dispose();
      }
    });
  });
}
