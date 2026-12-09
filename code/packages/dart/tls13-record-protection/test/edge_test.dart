/// Edge tests for `tls13_record_protection`: byte-exact
/// renderings (the differential re-verifies the full spellings
/// against the reference binary), kind equality, nested route
/// failures, cross-route isolation, and routing-before-parsing.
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

void main() {
  group('edges', () {
    test('debug renderings are byte-exact and algorithm-erased', () {
      final plaintext = Tls13Plaintext(
        TlsContentType.handshake,
        Uint8List.fromList([1, 2, 3]),
        7,
      );
      expect(
        '$plaintext',
        'Tls13Plaintext { content_type: Handshake, '
            'content: "[REDACTED]", padding_length: 7 }',
      );

      // The wrapper rendering carries padding length but no
      // route identifier on either route.
      for (final suiteId in [
        CipherSuite.tlsAes128GcmSha256,
        CipherSuite.tlsChacha20Poly1305Sha256,
      ]) {
        final suite = _selected(suiteId, 2);
        final write = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
        final read = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
        final (ciphertextPolicy, innerPolicy) = _policies();
        final scratch = Uint8List(64);
        final wire = Uint8List(96);
        final used = sealTls13Record(
          write.state,
          ciphertextPolicy,
          innerPolicy,
          Tls13Plaintext(
            TlsContentType.handshake,
            Uint8List.fromList([9]),
            0,
          ),
          scratch,
          wire,
        );
        final output = Uint8List(64);
        final opened = openTls13Record(
          read.state,
          ciphertextPolicy,
          innerPolicy,
          Uint8List.sublistView(wire, 0, used),
          output,
        );
        final debug = '$opened';
        expect(
          debug,
          'OpenedTls13Record { content_type: Handshake, '
          'content: "[REDACTED]", padding_length: 0 }',
        );
        expect(debug.contains('Aes'), isFalse);
        expect(debug.contains('Chacha'), isFalse);
        opened.dispose();
      }
    });

    test('kinds and errors carry reference spellings', () {
      final kinds = <RecordProtectionErrorKind, String>{
        const UnsupportedCipherSuite(): 'UnsupportedCipherSuite',
        const Aes128GcmFailure(aes128.AuthenticationFailed()):
            'Aes128Gcm(AuthenticationFailed)',
        const Aes128GcmFailure(
          aes128.RecordFailure(RecordErrorKind.fragmentTooLong),
        ): 'Aes128Gcm(Record(FragmentTooLong))',
        const Aes128GcmFailure(
          aes128.StateFailure(RecordProtectionStateError.sequenceExhausted),
        ): 'Aes128Gcm(State(SequenceExhausted))',
        const Chacha20Poly1305Failure(chacha20.AuthenticationFailed()):
            'Chacha20Poly1305(AuthenticationFailed)',
        const Chacha20Poly1305Failure(
          chacha20.InnerPlaintextFailure(
            InnerPlaintextErrorKind.disallowedContentType,
          ),
        ): 'Chacha20Poly1305(InnerPlaintext(DisallowedContentType))',
        const Chacha20Poly1305Failure(chacha20.CiphertextTooShort()):
            'Chacha20Poly1305(CiphertextTooShort)',
      };
      for (final entry in kinds.entries) {
        expect(entry.key.debugName, entry.value);
        final error = RecordProtectionError(entry.key);
        expect(
          error.debugName,
          'RecordProtectionError { kind: ${entry.value} }',
        );
        expect(
          '$error',
          'TLS 1.3 record routing error ${entry.value}',
        );
      }
    });

    test('kinds and errors compare by route and payload', () {
      expect(
        const UnsupportedCipherSuite(),
        const UnsupportedCipherSuite(),
      );
      expect(
        const UnsupportedCipherSuite() ==
            const Aes128GcmFailure(aes128.AuthenticationFailed()),
        isFalse,
      );
      expect(
        const UnsupportedCipherSuite() == 'UnsupportedCipherSuite',
        isFalse,
      );
      expect(
        const UnsupportedCipherSuite().hashCode,
        const UnsupportedCipherSuite().hashCode,
      );
      const aesLeft = Aes128GcmFailure(aes128.AuthenticationFailed());
      const aesRight = Aes128GcmFailure(aes128.AuthenticationFailed());
      const aesOther = Aes128GcmFailure(aes128.AeadFailure());
      expect(aesLeft, aesRight);
      expect(aesLeft.hashCode, aesRight.hashCode);
      expect(aesLeft == aesOther, isFalse);
      expect(
        aesLeft ==
            const Chacha20Poly1305Failure(chacha20.AuthenticationFailed()),
        isFalse,
      );
      expect(aesLeft == const UnsupportedCipherSuite(), isFalse);
      const chachaLeft = Chacha20Poly1305Failure(
        chacha20.CiphertextTooShort(),
      );
      const chachaRight = Chacha20Poly1305Failure(
        chacha20.CiphertextTooShort(),
      );
      const chachaOther = Chacha20Poly1305Failure(
        chacha20.ProtectionOutputTooSmall(),
      );
      expect(chachaLeft, chachaRight);
      expect(chachaLeft.hashCode, chachaRight.hashCode);
      expect(chachaLeft == chachaOther, isFalse);
      expect(chachaLeft == const UnsupportedCipherSuite(), isFalse);
      const errorLeft = RecordProtectionError(
        Aes128GcmFailure(aes128.AuthenticationFailed()),
      );
      const errorRight = RecordProtectionError(
        Aes128GcmFailure(aes128.AuthenticationFailed()),
      );
      const errorOther = RecordProtectionError(
        Chacha20Poly1305Failure(chacha20.AuthenticationFailed()),
      );
      expect(errorLeft, errorRight);
      expect(errorLeft.hashCode, errorRight.hashCode);
      expect(errorLeft == errorOther, isFalse);
      expect(errorLeft == aesLeft, isFalse);
    });

    test('routing follows the opening state, not the bytes', () {
      final aes = _selected(CipherSuite.tlsAes128GcmSha256, 2);
      final chacha = _selected(CipherSuite.tlsChacha20Poly1305Sha256, 2);
      final write = _endpoint(aes, FixedHkdfHash.sha256, 0x42);
      final foreignRead = _endpoint(chacha, FixedHkdfHash.sha256, 0x42);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final scratch = Uint8List(64);
      final wire = Uint8List(96);
      final used = sealTls13Record(
        write.state,
        ciphertextPolicy,
        innerPolicy,
        Tls13Plaintext(
          TlsContentType.applicationData,
          Uint8List.fromList([1, 2, 3]),
          0,
        ),
        scratch,
        wire,
      );

      // A chacha state opening AES-sealed bytes routes to
      // chacha and fails authentication there (different key).
      final output = Uint8List(64);
      try {
        openTls13Record(
          foreignRead.state,
          ciphertextPolicy,
          innerPolicy,
          Uint8List.sublistView(wire, 0, used),
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(
          error.kind,
          const Chacha20Poly1305Failure(chacha20.AuthenticationFailed()),
        );
      }
      expect(foreignRead.state.recordsUsed, 1);

      // A 384 state opening the same bytes rejects before parsing.
      final aes256 = _selected(CipherSuite.tlsAes256GcmSha384, 2);
      final rejected = _endpoint(aes256, FixedHkdfHash.sha384, 0x42);
      final pristine = Uint8List.fromList(List<int>.filled(64, 0xa5));
      try {
        openTls13Record(
          rejected.state,
          ciphertextPolicy,
          innerPolicy,
          Uint8List.sublistView(wire, 0, used),
          pristine,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, const UnsupportedCipherSuite());
      }
      expect(pristine, List<int>.filled(64, 0xa5));
      expect(rejected.state.recordsUsed, 0);
    });

    test('unsupported route rejects even empty input', () {
      final suite = _selected(CipherSuite.tlsAes256GcmSha384, 1);
      final endpoint = _endpoint(suite, FixedHkdfHash.sha384, 0x42);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final output = Uint8List.fromList(List<int>.filled(16, 0x44));
      try {
        openTls13Record(
          endpoint.state,
          ciphertextPolicy,
          innerPolicy,
          Uint8List(0),
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, const UnsupportedCipherSuite());
      }
      expect(output, List<int>.filled(16, 0x44));
      expect(endpoint.state.recordsUsed, 0);
    });

    test('wrapper dispose clears through either route', () {
      for (final suiteId in [
        CipherSuite.tlsAes128GcmSha256,
        CipherSuite.tlsChacha20Poly1305Sha256,
      ]) {
        final suite = _selected(suiteId, 2);
        final write = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
        final read = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
        final (ciphertextPolicy, innerPolicy) = _policies();
        final scratch = Uint8List(64);
        final wire = Uint8List(96);
        final used = sealTls13Record(
          write.state,
          ciphertextPolicy,
          innerPolicy,
          Tls13Plaintext(
            TlsContentType.handshake,
            Uint8List.fromList([5, 6]),
            3,
          ),
          scratch,
          wire,
        );
        final output = Uint8List.fromList(List<int>.filled(64, 0x5a));
        final opened = openTls13Record(
          read.state,
          ciphertextPolicy,
          innerPolicy,
          Uint8List.sublistView(wire, 0, used),
          output,
        );
        expect(opened.content, [5, 6]);
        expect(opened.paddingLength, 3);
        opened.dispose();
        expect(opened.content, [0, 0]);
        expect(output.sublist(0, 6), List<int>.filled(6, 0));
        opened.dispose();
        expect(output.sublist(0, 6), List<int>.filled(6, 0));
      }
    });
  });
}
