/// Behavioral mirrors of the Rust `tls13_aes128_gcm_record`
/// integration suite: each `test` below matches one `#[test]`
/// in `tests/tls13_aes128_gcm_record.rs`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_aes128_gcm_record/tls13_aes128_gcm_record.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';
import 'package:coding_adventures_tls13_record/tls13_record.dart';
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

SelectedCipherSuite _selected(CipherSuite suite, int limit) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(limit));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

/// One endpoint's owned chain: storage outlives the material
/// view, which outlives the protection state.
class _Endpoint {
  _Endpoint(this.storage, this.material, this.state);

  final TrafficKeyMaterialStorage storage;
  final TrafficKeyMaterial material;
  final RecordProtectionState state;
}

_Endpoint _endpoint(
  SelectedCipherSuite suite,
  FixedHkdfHash hash,
  int fill,
) {
  final prk = HkdfPrk.importExact(
    hash,
    Uint8List.fromList(List<int>.filled(hash.hashLen, fill)),
  );
  final storage = TrafficKeyMaterialStorage(suite);
  final material = deriveTrafficKeyMaterial(prk, storage);
  return _Endpoint(storage, material, RecordProtectionState(material));
}

(Tls13CiphertextPolicy, Tls13InnerPlaintextPolicy) _policies() => (
      Tls13CiphertextPolicy(1024),
      Tls13InnerPlaintextPolicy(
        [TlsContentType.handshake, TlsContentType.applicationData],
        1008,
      ),
    );

void main() {
  group('mirrors', () {
    test('round trip authenticates header type content and padding', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 2);
      final write = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final read = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final scratch = Uint8List.fromList(List<int>.filled(128, 0xa5));
      final wire = Uint8List.fromList(List<int>.filled(160, 0xcc));

      final used = sealTls13Aes128GcmRecord(
        write.state,
        ciphertextPolicy,
        innerPolicy,
        Tls13Plaintext(
          TlsContentType.handshake,
          Uint8List.fromList('server flight'.codeUnits),
          7,
        ),
        scratch,
        wire,
      );

      expect(wire.sublist(0, 3), [23, 3, 3]);
      expect((wire[3] << 8) | wire[4], used - 5);
      expect(scratch.sublist(0, 21), List<int>.filled(21, 0));
      expect(
        scratch.sublist(21).every((byte) => byte == 0xa5),
        isTrue,
      );
      expect(write.state.recordsUsed, 1);

      final openedStorage = Uint8List.fromList(
        List<int>.filled(128, 0x5a),
      );
      final opened = openTls13Aes128GcmRecord(
        read.state,
        ciphertextPolicy,
        innerPolicy,
        Uint8List.sublistView(wire, 0, used),
        openedStorage,
      );
      expect(opened.contentType, TlsContentType.handshake);
      expect(opened.content, 'server flight'.codeUnits);
      expect(opened.paddingLength, 7);
      expect('$opened'.contains('server flight'), isFalse);
      opened.dispose();

      expect(openedStorage.sublist(0, 21), List<int>.filled(21, 0));
      expect(
        openedStorage.sublist(21).every((byte) => byte == 0x5a),
        isTrue,
      );
      expect(read.state.recordsUsed, 1);
    });

    test('authentication failure consumes nonce without releasing plaintext',
        () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 2);
      final write = _endpoint(suite, FixedHkdfHash.sha256, 0x24);
      final read = _endpoint(suite, FixedHkdfHash.sha256, 0x24);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final scratch = Uint8List(64);
      final wire = Uint8List(96);
      final used = sealTls13Aes128GcmRecord(
        write.state,
        ciphertextPolicy,
        innerPolicy,
        Tls13Plaintext(
          TlsContentType.applicationData,
          Uint8List.fromList('token-shaped secret'.codeUnits),
          0,
        ),
        scratch,
        wire,
      );
      wire[used - 1] ^= 1;
      final output = Uint8List.fromList(List<int>.filled(64, 0xa5));

      try {
        openTls13Aes128GcmRecord(
          read.state,
          ciphertextPolicy,
          innerPolicy,
          Uint8List.sublistView(wire, 0, used),
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, const AuthenticationFailed());
        expect('$error'.contains('token-shaped'), isFalse);
      }
      expect(output, List<int>.filled(64, 0xa5));
      expect(read.state.recordsUsed, 1);
    });

    test('exact outer header is authenticated', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 2);
      final write = _endpoint(suite, FixedHkdfHash.sha256, 0x25);
      final read = _endpoint(suite, FixedHkdfHash.sha256, 0x25);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final scratch = Uint8List(64);
      final wire = Uint8List(96);
      final used = sealTls13Aes128GcmRecord(
        write.state,
        ciphertextPolicy,
        innerPolicy,
        Tls13Plaintext(
          TlsContentType.applicationData,
          Uint8List.fromList('header-bound'.codeUnits),
          0,
        ),
        scratch,
        wire,
      );

      wire[used] = 0;
      final changedFragmentLength = ((wire[3] << 8) | wire[4]) + 1;
      wire[3] = (changedFragmentLength >> 8) & 0xff;
      wire[4] = changedFragmentLength & 0xff;
      final output = Uint8List.fromList(List<int>.filled(64, 0xa5));
      try {
        openTls13Aes128GcmRecord(
          read.state,
          ciphertextPolicy,
          innerPolicy,
          Uint8List.sublistView(wire, 0, used + 1),
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, const AuthenticationFailed());
      }
      expect(read.state.recordsUsed, 1);
      expect(output, List<int>.filled(64, 0xa5));
    });

    test('public framing and capacity failures do not consume nonce', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 3);
      final endpoint = _endpoint(suite, FixedHkdfHash.sha256, 0x11);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final output = Uint8List.fromList(List<int>.filled(32, 0x77));

      final malformed = Uint8List(22);
      malformed.setRange(0, 5, [22, 3, 3, 0, 17]);
      try {
        openTls13Aes128GcmRecord(
          endpoint.state,
          ciphertextPolicy,
          innerPolicy,
          malformed,
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, isA<RecordFailure>());
      }
      expect(endpoint.state.recordsUsed, 0);
      expect(output, List<int>.filled(32, 0x77));

      final tooSmall = Uint8List(22);
      tooSmall.setRange(0, 5, [23, 3, 3, 0, 17]);
      try {
        openTls13Aes128GcmRecord(
          endpoint.state,
          ciphertextPolicy,
          innerPolicy,
          tooSmall,
          Uint8List.sublistView(output, 0, 0),
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, const ProtectionOutputTooSmall());
      }
      expect(endpoint.state.recordsUsed, 0);
    });

    test('seal capacity failure clears scratch before nonce use', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 1);
      final endpoint = _endpoint(suite, FixedHkdfHash.sha256, 0x31);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final scratch = Uint8List.fromList(List<int>.filled(32, 0xa5));
      final output = Uint8List.fromList(List<int>.filled(8, 0x44));

      try {
        sealTls13Aes128GcmRecord(
          endpoint.state,
          ciphertextPolicy,
          innerPolicy,
          Tls13Plaintext(
            TlsContentType.handshake,
            Uint8List.fromList('hello'.codeUnits),
            2,
          ),
          scratch,
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, const ProtectionOutputTooSmall());
      }
      expect(endpoint.state.recordsUsed, 0);
      expect(scratch.sublist(0, 8), List<int>.filled(8, 0));
      expect(output, List<int>.filled(8, 0x44));
    });

    test('non aes128 routes fail before scratch or sequence changes', () {
      final cases = [
        (CipherSuite.tlsAes256GcmSha384, FixedHkdfHash.sha384),
        (
          CipherSuite.tlsChacha20Poly1305Sha256,
          FixedHkdfHash.sha256,
        ),
      ];

      for (final (cipherSuite, hash) in cases) {
        final suite = _selected(cipherSuite, 1);
        final endpoint = _endpoint(suite, hash, 0x55);
        final (ciphertextPolicy, innerPolicy) = _policies();
        final scratch = Uint8List.fromList(List<int>.filled(32, 0xa5));
        final output = Uint8List.fromList(List<int>.filled(64, 0x44));
        try {
          sealTls13Aes128GcmRecord(
            endpoint.state,
            ciphertextPolicy,
            innerPolicy,
            Tls13Plaintext(
              TlsContentType.handshake,
              Uint8List.fromList('hello'.codeUnits),
              0,
            ),
            scratch,
            output,
          );
          fail('expected an error');
        } on RecordProtectionError catch (error) {
          expect(error.kind, const UnsupportedCipherSuite());
        }
        expect(endpoint.state.recordsUsed, 0);
        expect(scratch, List<int>.filled(32, 0xa5));
        expect(output, List<int>.filled(64, 0x44));
      }
    });

    test('authenticated but disallowed inner type is cleared and consumed', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 1);
      final write = _endpoint(suite, FixedHkdfHash.sha256, 0x61);
      final read = _endpoint(suite, FixedHkdfHash.sha256, 0x61);
      final ciphertextPolicy = Tls13CiphertextPolicy(1024);
      final writePolicy = Tls13InnerPlaintextPolicy(
        [TlsContentType.applicationData],
        1008,
      );
      final readPolicy = Tls13InnerPlaintextPolicy(
        [TlsContentType.handshake],
        1008,
      );
      final scratch = Uint8List(64);
      final wire = Uint8List(96);
      final used = sealTls13Aes128GcmRecord(
        write.state,
        ciphertextPolicy,
        writePolicy,
        Tls13Plaintext(
          TlsContentType.applicationData,
          Uint8List.fromList('secret'.codeUnits),
          0,
        ),
        scratch,
        wire,
      );
      final output = Uint8List.fromList(List<int>.filled(64, 0xa5));

      try {
        openTls13Aes128GcmRecord(
          read.state,
          ciphertextPolicy,
          readPolicy,
          Uint8List.sublistView(wire, 0, used),
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, isA<InnerPlaintextFailure>());
      }
      expect(output.sublist(0, 7), List<int>.filled(7, 0));
      expect(read.state.recordsUsed, 1);
    });

    test('sequence exhaustion is closed', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 1);
      final endpoint = _endpoint(suite, FixedHkdfHash.sha256, 0x71);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final scratch = Uint8List(32);
      final wire = Uint8List(64);
      sealTls13Aes128GcmRecord(
        endpoint.state,
        ciphertextPolicy,
        innerPolicy,
        Tls13Plaintext(
          TlsContentType.applicationData,
          Uint8List.fromList('one'.codeUnits),
          0,
        ),
        scratch,
        wire,
      );

      try {
        sealTls13Aes128GcmRecord(
          endpoint.state,
          ciphertextPolicy,
          innerPolicy,
          Tls13Plaintext(
            TlsContentType.applicationData,
            Uint8List.fromList('two'.codeUnits),
            0,
          ),
          scratch,
          wire,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, isA<StateFailure>());
      }
      expect(endpoint.state.recordsUsed, 1);
      expect(scratch.sublist(0, 4), List<int>.filled(4, 0));
    });
  });
}
