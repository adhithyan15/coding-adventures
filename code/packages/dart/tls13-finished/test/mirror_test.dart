/// Mirror tests for `coding_adventures_tls13_finished`:
/// every reference test transcribed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_finished/tls13_finished.dart';
import 'package:test/test.dart';

Uint8List unhex(String hex, int n) {
  assert(hex.length == n * 2);
  return Uint8List.fromList([
    for (var i = 0; i < hex.length; i += 2)
      int.parse(hex.substring(i, i + 2), radix: 16),
  ]);
}

SelectedCipherSuite selected(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(1024));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

void withSha256FinishedKey(void Function(FinishedKey key) operation) {
  final baseKey = unhex(
    'b67b7d690cc16c4e75e54213cb2d37b4e9c912bcded9105d42befd59d391ad38',
    32,
  );
  final prk = HkdfPrk.importExact(FixedHkdfHash.sha256, baseKey);
  final storage = FinishedKeyStorage(
    selected(CipherSuite.tlsAes128GcmSha256),
    FinishedRole.server,
  );
  try {
    operation(deriveFinishedKey(prk, storage));
  } finally {
    prk.dispose();
    storage.dispose();
  }
}

void main() {
  group('mirrors', () {
    test('matches rfc8448 finished key and independent sha256 verify data', () {
      // RFC 8448 section 3 supplies the server handshake traffic
      // secret and the derived finished key 008d3b66...19fc8.
      // The expected verify-data below was independently
      // generated with Python's hashlib/hmac over 00..1f.
      final transcriptHash = Uint8List.fromList(
        List.generate(32, (index) => index),
      );
      final expected = unhex(
        'b99ed8cc98ac1ef9207cef835e06391aad261c9c876c885640f0070d601dd410',
        32,
      );
      withSha256FinishedKey((key) {
        final output = Uint8List(32);
        key.writeVerifyData(transcriptHash, output);
        expect(output, expected);
      });
    });

    test('matches independent sha384 finished vector', () {
      final baseKey = Uint8List.fromList(List.generate(48, (index) => index));
      final transcriptHash = Uint8List.fromList(
        List.generate(48, (index) => 0xa0 + index),
      );
      final expected = unhex(
        '158131dd54a2bfa4d2349389dd00440fc8a75fd59001633b7aa719130ee258b9'
        '9673b7191d8f8340b74cf7720f1f456f',
        48,
      );
      final prk = HkdfPrk.importExact(FixedHkdfHash.sha384, baseKey);
      final storage = FinishedKeyStorage(
        selected(CipherSuite.tlsAes256GcmSha384),
        FinishedRole.server,
      );
      try {
        final key = deriveFinishedKey(prk, storage);
        final output = Uint8List(48);

        key.writeVerifyData(transcriptHash, output);

        expect(output, expected);
        final verified = key.verifyPeer(transcriptHash, output);
        expect(verified.peerVerifyData, expected);
      } finally {
        prk.dispose();
        storage.dispose();
      }
    });

    test('chacha suite uses the same sha256 finished policy', () {
      final baseKey = unhex(
        'b67b7d690cc16c4e75e54213cb2d37b4e9c912bcded9105d42befd59d391ad38',
        32,
      );
      final prk = HkdfPrk.importExact(FixedHkdfHash.sha256, baseKey);
      final storage = FinishedKeyStorage(
        selected(CipherSuite.tlsChacha20Poly1305Sha256),
        FinishedRole.client,
      );
      try {
        final key = deriveFinishedKey(prk, storage);
        final transcriptHash = Uint8List.fromList(List.filled(32, 0x42));
        final output = Uint8List(32);

        key.writeVerifyData(transcriptHash, output);

        expect(output, isNot(Uint8List(32)));
        expect(
          key.selectedSuite.parameters.suite,
          CipherSuite.tlsChacha20Poly1305Sha256,
        );
        expect(key.role, FinishedRole.client);
      } finally {
        prk.dispose();
        storage.dispose();
      }
    });

    test('peer verification returns exact transcript bound evidence', () {
      withSha256FinishedKey((key) {
        final transcriptHash = Uint8List.fromList(List.filled(32, 0x24));
        final verifyData = Uint8List(32);
        key.writeVerifyData(transcriptHash, verifyData);

        final verified = key.verifyPeer(transcriptHash, verifyData);

        expect(verified.selectedSuite, key.selectedSuite);
        expect(verified.role, FinishedRole.server);
        expect(verified.transcriptHash, transcriptHash);
        expect(verified.peerVerifyData, verifyData);
        final retainedVerifyData = Uint8List.fromList(verifyData);
        verifyData.fillRange(0, verifyData.length, 0);
        expect(verified.peerVerifyData, retainedVerifyData);
        final debug = '$verified';
        expect(debug.contains('peer_verify_data_length: 32'), isTrue);
        expect(debug.contains('$transcriptHash'), isFalse);
        expect(debug.contains('$retainedVerifyData'), isFalse);
      });
    });

    test('peer verification rejects a difference at every position', () {
      withSha256FinishedKey((key) {
        final transcriptHash = Uint8List.fromList(List.filled(32, 0x55));
        final valid = Uint8List(32);
        key.writeVerifyData(transcriptHash, valid);

        for (var index = 0; index < valid.length; index++) {
          final invalid = Uint8List.fromList(valid);
          invalid[index] ^= 1;
          expect(
            () => key.verifyPeer(transcriptHash, invalid),
            throwsA(const VerifyDataMismatch()),
            reason: 'difference at index $index',
          );
        }
      });
    });

    test('public length failures leave generation output unchanged', () {
      withSha256FinishedKey((key) {
        final output = Uint8List.fromList(List.filled(32, 0xa5));
        final before = Uint8List.fromList(output);

        expect(
          () => key.writeVerifyData(Uint8List(31), output),
          throwsA(const FinishedTranscriptHashLengthMismatch()),
        );
        expect(output, before);
        expect(
          () => key.writeVerifyData(
            Uint8List(32),
            Uint8List.sublistView(output, 0, 31),
          ),
          throwsA(const FinishedOutputLengthMismatch()),
        );
        expect(output, before);
        expect(
          () => key.verifyPeer(Uint8List(32), Uint8List(31)),
          throwsA(const PeerVerifyDataLengthMismatch()),
        );
      });
    });

    test('suite and base key hash must match', () {
      final sha256 = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List.filled(32, 0x11)),
      );
      final sha384 = HkdfPrk.importExact(
        FixedHkdfHash.sha384,
        Uint8List.fromList(List.filled(48, 0x22)),
      );
      try {
        expect(
          () => deriveFinishedKey(
            sha256,
            FinishedKeyStorage(
              selected(CipherSuite.tlsAes256GcmSha384),
              FinishedRole.server,
            ),
          ),
          throwsA(const HashMismatch()),
        );
        expect(
          () => deriveFinishedKey(
            sha384,
            FinishedKeyStorage(
              selected(CipherSuite.tlsAes128GcmSha256),
              FinishedRole.client,
            ),
          ),
          throwsA(const HashMismatch()),
        );
      } finally {
        sha256.dispose();
        sha384.dispose();
      }
    });

    test('debug and errors are redacted stable categories', () {
      withSha256FinishedKey((key) {
        final debug = '$key';
        expect(debug.contains('REDACTED'), isTrue);
        expect(debug.contains('008d3b66'), isFalse);
      });
      expect(
        '${const VerifyDataMismatch()}',
        'TLS 1.3 peer Finished verification failed',
      );
      expect(
        '${const FinishedTranscriptHashLengthMismatch()}',
        'TLS 1.3 Finished transcript-hash length mismatch',
      );
    });
  });
}
