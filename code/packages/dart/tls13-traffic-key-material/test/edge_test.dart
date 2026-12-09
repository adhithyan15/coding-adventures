/// Edge tests for `tls13_traffic_key_material`: every suite's
/// exact lengths/routing, byte-exact `Debug` renderings (the
/// differential re-verifies the full spellings against the
/// reference binary), payload-error construction and equality,
/// storage reuse/aliasing, explicit disposal, and the disposed-PRK
/// contract.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

SelectedCipherSuite _selected(CipherSuite suite, BigInt recordLimit) {
  final entry = CipherSuitePolicyEntry(suite, recordLimit);
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

HkdfPrk _prk(FixedHkdfHash hash, int fill) => HkdfPrk.importExact(
      hash,
      Uint8List.fromList(List<int>.filled(hash.hashLen, fill)),
    );

void main() {
  group('edges', () {
    test('every suite reports exact lengths and routing', () {
      final cases = [
        (
          CipherSuite.tlsAes128GcmSha256,
          FixedHkdfHash.sha256,
          16,
          AeadAlgorithm.aes128Gcm,
          HkdfHash.sha256,
        ),
        (
          CipherSuite.tlsAes256GcmSha384,
          FixedHkdfHash.sha384,
          32,
          AeadAlgorithm.aes256Gcm,
          HkdfHash.sha384,
        ),
        (
          CipherSuite.tlsChacha20Poly1305Sha256,
          FixedHkdfHash.sha256,
          32,
          AeadAlgorithm.chacha20Poly1305,
          HkdfHash.sha256,
        ),
      ];
      for (final (suite, hash, keyLength, aead, hkdfHash) in cases) {
        final selected = _selected(suite, BigInt.from(100));
        final material = deriveTrafficKeyMaterial(
          _prk(hash, 0x2a),
          TrafficKeyMaterialStorage(selected),
        );
        expect(material.selectedSuite, selected);
        expect(material.parameters, selected.parameters);
        expect(material.parameters.suite, suite);
        expect(material.aead, aead);
        expect(material.parameters.hkdfHash, hkdfHash);
        expect(material.parameters.keyLength, keyLength);
        expect(material.parameters.ivLength, 12);
        expect(material.key.length, keyLength);
        expect(material.iv.length, 12);
        expect(material.recordLimit, BigInt.from(100));
        // Key and IV derive under distinct labels.
        expect(material.key, isNot(material.iv));
      }
    });

    test('record limit extremes pass through', () {
      for (final suite in CipherSuite.values) {
        final maximum = suite.parameters.maximumRecordsPerKey;
        for (final limit in [BigInt.one, maximum]) {
          final material = deriveTrafficKeyMaterial(
            _prk(
              suite.parameters.hkdfHash == HkdfHash.sha384
                  ? FixedHkdfHash.sha384
                  : FixedHkdfHash.sha256,
              0x07,
            ),
            TrafficKeyMaterialStorage(_selected(suite, limit)),
          );
          expect(material.recordLimit, limit);
          expect('$material'.contains('record_limit: $limit'), isTrue);
        }
      }
    });

    test('debug renderings are byte-exact and payload-free', () {
      final cases = [
        (
          CipherSuite.tlsAes128GcmSha256,
          'TlsAes128GcmSha256',
          'Aes128Gcm',
          'Sha256',
          16,
        ),
        (
          CipherSuite.tlsAes256GcmSha384,
          'TlsAes256GcmSha384',
          'Aes256Gcm',
          'Sha384',
          32,
        ),
        (
          CipherSuite.tlsChacha20Poly1305Sha256,
          'TlsChacha20Poly1305Sha256',
          'Chacha20Poly1305',
          'Sha256',
          32,
        ),
      ];
      for (final (suite, suiteDebug, aeadDebug, hashDebug, keyLength)
          in cases) {
        final selected = _selected(suite, BigInt.from(77));
        final storage = TrafficKeyMaterialStorage(selected);
        expect(selected, storage.selectedSuite);
        expect(
          '$storage',
          'TrafficKeyMaterialStorage { '
              'suite: $suiteDebug, '
              'key_material: "[REDACTED]", .. }',
        );
        final material = deriveTrafficKeyMaterial(
          _prk(
            hashDebug == 'Sha384' ? FixedHkdfHash.sha384 : FixedHkdfHash.sha256,
            0xa5,
          ),
          storage,
        );
        final debug = '$material';
        expect(
          debug,
          'TrafficKeyMaterial { '
          'suite: $suiteDebug, '
          'aead: $aeadDebug, '
          'hash: $hashDebug, '
          'key_length: $keyLength, '
          'iv_length: 12, '
          'record_limit: 77, .. }',
        );
      }
    });

    test('payload errors carry reference Debug spellings', () {
      expect(
        const TrafficHashMismatch().debugName,
        'HashMismatch',
      );
      expect(
        const TrafficUnsupportedParameters().debugName,
        'UnsupportedParameters',
      );
      // Every dependency `{:?}` re-spelling arm, both wrappers.
      final inners = <HkdfExpandLabelError, String>{
        const OutputLengthTooLarge(): 'OutputLengthTooLarge',
        const FramingError(HkdfLabelError.emptyLabel): 'Framing(EmptyLabel)',
        const FramingError(HkdfLabelError.labelTooLong):
            'Framing(LabelTooLong)',
        const FramingError(HkdfLabelError.contextTooLong):
            'Framing(ContextTooLong)',
        const FramingError(HkdfLabelError.outputTooSmall):
            'Framing(OutputTooSmall)',
        const ExpandError(
          HkdfOutputTooLong(requested: 7, maximum: 9),
        ): 'Expand(OutputTooLong { requested: 7, maximum: 9 })',
        const ExpandError(HkdfOutputTooShort()): 'Expand(OutputTooShort)',
        const ExpandError(HkdfInputTooLong()): 'Expand(InputTooLong)',
        const ExpandError(HkdfPrfRejectedKey()): 'Expand(PrfRejectedKey)',
      };
      var useKey = true;
      for (final entry in inners.entries) {
        final error = useKey
            ? TrafficKeyDerivation(entry.key)
            : TrafficIvDerivation(entry.key);
        useKey = !useKey;
        expect(
          error.debugName,
          '${useKey ? 'IvDerivation' : 'KeyDerivation'}(${entry.value})',
        );
      }
      // Both wrappers around one shared inner, both renderings.
      const inner = OutputLengthTooLarge();
      const keyError = TrafficKeyDerivation(inner);
      const ivError = TrafficIvDerivation(inner);
      expect(keyError.debugName, 'KeyDerivation(OutputLengthTooLarge)');
      expect(ivError.debugName, 'IvDerivation(OutputLengthTooLarge)');
      expect(
        '$keyError',
        'TLS 1.3 traffic-key derivation failed: '
            'TLS 1.3 HKDF output exceeds its framing bound',
      );
      expect(
        '$ivError',
        'TLS 1.3 static-IV derivation failed: '
            'TLS 1.3 HKDF output exceeds its framing bound',
      );
      // Numeric payloads interpolate through the inner Display.
      const numeric = TrafficKeyDerivation(
        ExpandError(HkdfOutputTooLong(requested: 70000, maximum: 8160)),
      );
      expect(
        '$numeric',
        'TLS 1.3 traffic-key derivation failed: '
            'TLS 1.3 HKDF expansion failed: '
            'HKDF output length 70000 exceeds maximum 8160 (255 * HashLen)',
      );
    });

    test('errors compare by category and payload', () {
      expect(
        const TrafficHashMismatch(),
        const TrafficHashMismatch(),
      );
      expect(
        const TrafficUnsupportedParameters(),
        const TrafficUnsupportedParameters(),
      );
      expect(
        const TrafficHashMismatch() == const TrafficUnsupportedParameters(),
        isFalse,
      );
      // Both comparison directions, both hash codes.
      expect(
        const TrafficUnsupportedParameters() == const TrafficHashMismatch(),
        isFalse,
      );
      expect(
        const TrafficHashMismatch().hashCode,
        const TrafficHashMismatch().hashCode,
      );
      expect(
        const TrafficUnsupportedParameters().hashCode,
        const TrafficUnsupportedParameters().hashCode,
      );
      expect(const TrafficHashMismatch() == 'HashMismatch', isFalse);
      const left = TrafficKeyDerivation(OutputLengthTooLarge());
      const right = TrafficKeyDerivation(OutputLengthTooLarge());
      const otherInner = TrafficKeyDerivation(
        FramingError(HkdfLabelError.emptyLabel),
      );
      const otherWrapper = TrafficIvDerivation(OutputLengthTooLarge());
      expect(left, right);
      expect(left.hashCode, right.hashCode);
      expect(left == otherInner, isFalse);
      expect(left == otherWrapper, isFalse);
      expect(left == const TrafficHashMismatch(), isFalse);
      const ivLeft = TrafficIvDerivation(
        FramingError(HkdfLabelError.labelTooLong),
      );
      const ivRight = TrafficIvDerivation(
        FramingError(HkdfLabelError.labelTooLong),
      );
      expect(ivLeft, ivRight);
      expect(ivLeft.hashCode, ivRight.hashCode);
      expect(ivLeft == otherWrapper, isFalse);
      expect(maxTrafficKeyLength, 32);
      expect(maxTrafficIvLength, 12);
    });

    test('reusing storage replaces; old views alias the new bytes', () {
      final selected = _selected(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(10),
      );
      final storage = TrafficKeyMaterialStorage(selected);
      final first =
          deriveTrafficKeyMaterial(_prk(FixedHkdfHash.sha256, 0x11), storage);
      final before = Uint8List.fromList(first.key);
      final second = deriveTrafficKeyMaterial(
        _prk(FixedHkdfHash.sha256, 0x22),
        storage,
      );
      expect(second.key, isNot(before));
      // The retained view aliases storage: it reads the new bytes.
      expect(first.key, second.key);
      expect(first.iv, second.iv);
    });

    test('dispose wipes retained views', () {
      final selected = _selected(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(10),
      );
      final storage = TrafficKeyMaterialStorage(selected);
      final material = deriveTrafficKeyMaterial(
        _prk(FixedHkdfHash.sha256, 0x11),
        storage,
      );
      expect(material.key.any((byte) => byte != 0), isTrue);
      storage.dispose();
      expect(material.key.every((byte) => byte == 0), isTrue);
      expect(material.iv.every((byte) => byte == 0), isTrue);
      // Disposal is idempotent and storage stays reusable.
      storage.dispose();
      final retry = deriveTrafficKeyMaterial(
        _prk(FixedHkdfHash.sha256, 0x11),
        storage,
      );
      expect(retry.key, material.key);
    });

    test('deriving from a disposed prk fails loud', () {
      final selected = _selected(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(10),
      );
      final prk = _prk(FixedHkdfHash.sha256, 0x11);
      prk.dispose();
      expect(
        () => deriveTrafficKeyMaterial(
          prk,
          TrafficKeyMaterialStorage(selected),
        ),
        throwsStateError,
      );
    });
  });
}
