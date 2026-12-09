/// Mirror tests for
/// `coding_adventures_tls13_cipher_suite_policy`: every
/// reference test transcribed.
library;

import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:test/test.dart';

BigInt _b(int v) => BigInt.from(v);
final BigInt _u64max = BigInt.parse('18446744073709551615');

void main() {
  group('mirrors', () {
    test('standard descriptors bind exact wire algorithms and lengths', () {
      final cases = [
        (
          CipherSuite.tlsAes128GcmSha256,
          0x1301,
          AeadAlgorithm.aes128Gcm,
          HkdfHash.sha256,
          16,
          32,
          aesGcmMaxRecordsPerKey,
        ),
        (
          CipherSuite.tlsAes256GcmSha384,
          0x1302,
          AeadAlgorithm.aes256Gcm,
          HkdfHash.sha384,
          32,
          48,
          aesGcmMaxRecordsPerKey,
        ),
        (
          CipherSuite.tlsChacha20Poly1305Sha256,
          0x1303,
          AeadAlgorithm.chacha20Poly1305,
          HkdfHash.sha256,
          32,
          32,
          _u64max,
        ),
      ];

      for (final (suite, wireId, aead, hash, keyLength, hashLength, maximum)
          in cases) {
        final parameters = suite.parameters;
        expect(suite.wireId, wireId);
        expect(CipherSuite.fromWireId(wireId), suite);
        expect(parameters.suite, suite);
        expect(parameters.aead, aead);
        expect(parameters.hkdfHash, hash);
        expect(hash.outputLength, hashLength);
        expect(parameters.keyLength, keyLength);
        expect(parameters.ivLength, 12);
        expect(parameters.tagLength, 16);
        expect(parameters.maximumRecordsPerKey, maximum);
      }
    });

    test('unsupported and non tls13 wire ids fail closed', () {
      for (final wireId in [0x0000, 0x1300, 0x1304, 0x1305, 0x1306, 0xffff]) {
        expect(
          () => CipherSuite.fromWireId(wireId),
          throwsA(PolicyError.unknownCipherSuite),
        );
      }
    });

    test('entries require nonzero limits within suite maxima', () {
      expect(
        () => CipherSuitePolicyEntry(
          CipherSuite.tlsAes128GcmSha256,
          BigInt.zero,
        ),
        throwsA(PolicyError.invalidRecordLimit),
      );
      expect(
        () => CipherSuitePolicyEntry(
          CipherSuite.tlsAes256GcmSha384,
          aesGcmMaxRecordsPerKey + BigInt.one,
        ),
        throwsA(PolicyError.recordLimitExceeded),
      );

      final aes = CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        aesGcmMaxRecordsPerKey,
      );
      expect(aes.suite, CipherSuite.tlsAes128GcmSha256);
      expect(aes.recordLimit, aesGcmMaxRecordsPerKey);

      final chacha = CipherSuitePolicyEntry(
        CipherSuite.tlsChacha20Poly1305Sha256,
        _u64max,
      );
      expect(chacha.recordLimit, _u64max);
    });

    test('policies are nonempty and duplicate free', () {
      expect(
        () => CipherSuitePolicy([]),
        throwsA(PolicyError.emptyPolicy),
      );

      final first = CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        _b(10),
      );
      final duplicate = CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        _b(20),
      );
      expect(
        () => CipherSuitePolicy([first, duplicate]),
        throwsA(PolicyError.duplicateCipherSuite),
      );
    });

    test('selection requires exact policy authorization', () {
      final aes = CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        _b(99),
      );
      final chacha = CipherSuitePolicyEntry(
        CipherSuite.tlsChacha20Poly1305Sha256,
        _b(77),
      );
      final policy = CipherSuitePolicy([aes, chacha]);

      expect(policy.allows(CipherSuite.tlsAes128GcmSha256), isTrue);
      expect(policy.allows(CipherSuite.tlsAes256GcmSha384), isFalse);
      final selected = policy.select(0x1303);
      expect(
        selected.parameters.suite,
        CipherSuite.tlsChacha20Poly1305Sha256,
      );
      expect(selected.recordLimit, _b(77));
      expect(
        () => policy.select(0x1302),
        throwsA(PolicyError.disallowedCipherSuite),
      );
      expect(
        () => policy.select(0x1304),
        throwsA(PolicyError.unknownCipherSuite),
      );
    });

    test('errors are stable and redacted', () {
      final cases = [
        (
          PolicyError.unknownCipherSuite,
          'unknown TLS 1.3 cipher suite',
        ),
        (
          PolicyError.emptyPolicy,
          'empty TLS 1.3 cipher-suite policy',
        ),
        (
          PolicyError.duplicateCipherSuite,
          'duplicate TLS 1.3 cipher suite',
        ),
        (
          PolicyError.invalidRecordLimit,
          'invalid TLS 1.3 record limit',
        ),
        (
          PolicyError.recordLimitExceeded,
          'TLS 1.3 record limit exceeds suite maximum',
        ),
        (
          PolicyError.disallowedCipherSuite,
          'TLS 1.3 cipher suite is not allowed',
        ),
      ];

      for (final (error, expected) in cases) {
        expect('$error', expected);
      }
    });
  });
}
