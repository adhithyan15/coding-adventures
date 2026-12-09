/// Behavioral mirrors of the Rust `tls13_record_protection`
/// integration suite: each `test` below matches one `#[test]`
/// in `tests/tls13_record_protection.rs`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_aes128_gcm_record/tls13_aes128_gcm_record.dart'
    as aes128;
import 'package:coding_adventures_tls13_chacha20_poly1305_record/tls13_chacha20_poly1305_record.dart'
    as chacha20;
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';
import 'package:coding_adventures_tls13_record/tls13_record.dart';
import 'package:coding_adventures_tls13_record_protection/tls13_record_protection.dart';
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

SelectedCipherSuite _selected(CipherSuite suite, int limit) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(limit));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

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

void _roundTrip(CipherSuite suiteId, FixedHkdfHash hash) {
  final suite = _selected(suiteId, 2);
  final write = _endpoint(suite, hash, 0x42);
  final read = _endpoint(suite, hash, 0x42);
  final (ciphertextPolicy, innerPolicy) = _policies();
  final scratch = Uint8List.fromList(List<int>.filled(128, 0xa5));
  final wire = Uint8List.fromList(List<int>.filled(160, 0xcc));

  final used = sealTls13Record(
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
  expect(scratch.sublist(0, 21), List<int>.filled(21, 0));
  expect(scratch.sublist(21).every((byte) => byte == 0xa5), isTrue);
  expect(write.state.recordsUsed, 1);

  final openedStorage = Uint8List.fromList(List<int>.filled(128, 0x5a));
  final opened = openTls13Record(
    read.state,
    ciphertextPolicy,
    innerPolicy,
    Uint8List.sublistView(wire, 0, used),
    openedStorage,
  );
  expect(opened.contentType, TlsContentType.handshake);
  expect(opened.content, 'server flight'.codeUnits);
  expect(opened.paddingLength, 7);
  final debug = '$opened';
  expect(debug.contains('[REDACTED]'), isTrue);
  expect(debug.contains('server flight'), isFalse);
  expect(debug.contains('Aes'), isFalse);
  expect(debug.contains('Chacha'), isFalse);
  opened.dispose();

  expect(openedStorage.sublist(0, 21), List<int>.filled(21, 0));
  expect(openedStorage.sublist(21).every((byte) => byte == 0x5a), isTrue);
  expect(read.state.recordsUsed, 1);
}

void main() {
  group('mirrors', () {
    test('aes128 route round trips and wipes opened storage', () {
      _roundTrip(CipherSuite.tlsAes128GcmSha256, FixedHkdfHash.sha256);
    });

    test('chacha20 route round trips and wipes opened storage', () {
      _roundTrip(
        CipherSuite.tlsChacha20Poly1305Sha256,
        FixedHkdfHash.sha256,
      );
    });

    test('aes256 seal fails before scratch output or sequence changes', () {
      final suite = _selected(CipherSuite.tlsAes256GcmSha384, 1);
      final endpoint = _endpoint(suite, FixedHkdfHash.sha384, 0x55);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final scratch = Uint8List.fromList(List<int>.filled(32, 0xa5));
      final output = Uint8List.fromList(List<int>.filled(64, 0x44));

      try {
        sealTls13Record(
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
    });

    test('aes256 open fails before parsing output or sequence changes', () {
      final suite = _selected(CipherSuite.tlsAes256GcmSha384, 1);
      final endpoint = _endpoint(suite, FixedHkdfHash.sha384, 0x56);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final malformed = Uint8List.fromList('not a TLS record'.codeUnits);
      final output = Uint8List.fromList(List<int>.filled(64, 0x44));

      try {
        openTls13Record(
          endpoint.state,
          ciphertextPolicy,
          innerPolicy,
          malformed,
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, const UnsupportedCipherSuite());
      }
      expect(endpoint.state.recordsUsed, 0);
      expect(output, List<int>.filled(64, 0x44));
    });

    test('route specific authentication failure is redacted and consumes nonce',
        () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 2);
      final write = _endpoint(suite, FixedHkdfHash.sha256, 0x24);
      final read = _endpoint(suite, FixedHkdfHash.sha256, 0x24);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final scratch = Uint8List(64);
      final wire = Uint8List(96);
      final used = sealTls13Record(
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
        openTls13Record(
          read.state,
          ciphertextPolicy,
          innerPolicy,
          Uint8List.sublistView(wire, 0, used),
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(
          error.kind,
          const Aes128GcmFailure(aes128.AuthenticationFailed()),
        );
        expect(error.debugName.contains('token-shaped'), isFalse);
        expect('$error'.contains('token-shaped'), isFalse);
      }
      expect(output, List<int>.filled(64, 0xa5));
      expect(read.state.recordsUsed, 1);
    });

    test('chacha20 route error remains distinguishable without nonce use', () {
      final suite = _selected(CipherSuite.tlsChacha20Poly1305Sha256, 1);
      final endpoint = _endpoint(suite, FixedHkdfHash.sha256, 0x31);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final scratch = Uint8List.fromList(List<int>.filled(32, 0xa5));
      final output = Uint8List.fromList(List<int>.filled(8, 0x44));

      try {
        sealTls13Record(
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
        expect(
          error.kind,
          const Chacha20Poly1305Failure(chacha20.ProtectionOutputTooSmall()),
        );
      }
      expect(endpoint.state.recordsUsed, 0);
      expect(scratch.sublist(0, 8), List<int>.filled(8, 0));
      expect(output, List<int>.filled(8, 0x44));
    });

    test('plaintext debug redacts borrowed content', () {
      final plaintext = Tls13Plaintext(
        TlsContentType.applicationData,
        Uint8List.fromList('credential-shaped content'.codeUnits),
        0,
      );
      final debug = '$plaintext';

      expect(debug.contains('[REDACTED]'), isTrue);
      expect(debug.contains('credential-shaped'), isFalse);
    });
  });
}
