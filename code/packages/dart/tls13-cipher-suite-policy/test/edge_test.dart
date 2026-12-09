/// Edge tests for
/// `coding_adventures_tls13_cipher_suite_policy`: the
/// doctest flow, exact renderings, equality, unrepresentable
/// inputs, and boundary limits.
library;

import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:test/test.dart';

BigInt _b(int v) => BigInt.from(v);
final BigInt _u64max = BigInt.parse('18446744073709551615');

CipherSuitePolicyEntry _entry(CipherSuite suite, BigInt limit) =>
    CipherSuitePolicyEntry(suite, limit);

void main() {
  group('edges', () {
    test('doctest flow selects with bound lengths', () {
      final entries = [
        _entry(CipherSuite.tlsAes128GcmSha256, _b(1 << 20)),
      ];
      final policy = CipherSuitePolicy(entries);
      final selected = policy.select(0x1301);

      expect(selected.parameters.keyLength, 16);
      expect(selected.parameters.ivLength, 12);
      expect(selected.recordLimit, _b(1 << 20));
    });

    test('renderings mirror the derived Debug shapes exactly', () {
      expect(
        '${CipherSuite.tlsAes128GcmSha256.parameters}',
        'CipherSuiteParameters { suite: TlsAes128GcmSha256, aead: Aes128Gcm, '
            'hkdf_hash: Sha256, key_length: 16, iv_length: 12, tag_length: 16, '
            'maximum_records_per_key: 16777216 }',
      );
      expect(
        '${CipherSuite.tlsAes256GcmSha384.parameters}',
        'CipherSuiteParameters { suite: TlsAes256GcmSha384, aead: Aes256Gcm, '
            'hkdf_hash: Sha384, key_length: 32, iv_length: 12, tag_length: 16, '
            'maximum_records_per_key: 16777216 }',
      );
      expect(
        '${CipherSuite.tlsChacha20Poly1305Sha256.parameters}',
        'CipherSuiteParameters { suite: TlsChacha20Poly1305Sha256, '
            'aead: Chacha20Poly1305, hkdf_hash: Sha256, key_length: 32, '
            'iv_length: 12, tag_length: 16, maximum_records_per_key: '
            '18446744073709551615 }',
      );
      final entry = _entry(CipherSuite.tlsAes128GcmSha256, _b(99));
      expect(
        '$entry',
        'CipherSuitePolicyEntry { suite: TlsAes128GcmSha256, record_limit: 99 }',
      );
      final policy = CipherSuitePolicy([
        entry,
        _entry(CipherSuite.tlsChacha20Poly1305Sha256, _b(77)),
      ]);
      expect(
        '$policy',
        'CipherSuitePolicy { record_limits: [99, 0, 77] }',
      );
      final selected = policy.select(0x1303);
      expect(
        '$selected',
        'SelectedCipherSuite { parameters: '
            '${CipherSuite.tlsChacha20Poly1305Sha256.parameters}, '
            'record_limit: 77 }',
      );
    });

    test('value equality compares every field', () {
      final aesParams = CipherSuite.tlsAes128GcmSha256.parameters;
      expect(
        aesParams,
        CipherSuite.tlsAes128GcmSha256.parameters,
      );
      expect(
        aesParams.hashCode,
        CipherSuite.tlsAes128GcmSha256.parameters.hashCode,
      );
      expect(
        aesParams == CipherSuite.tlsAes256GcmSha384.parameters,
        isFalse,
      );
      expect(aesParams == 'not parameters', isFalse);

      final entry = _entry(CipherSuite.tlsAes128GcmSha256, _b(99));
      expect(entry, _entry(CipherSuite.tlsAes128GcmSha256, _b(99)));
      expect(
        entry.hashCode,
        _entry(CipherSuite.tlsAes128GcmSha256, _b(99)).hashCode,
      );
      expect(
        entry == _entry(CipherSuite.tlsAes256GcmSha384, _b(99)),
        isFalse,
      );
      expect(
        entry == _entry(CipherSuite.tlsAes128GcmSha256, _b(98)),
        isFalse,
      );
      expect(entry == 'not an entry', isFalse);

      final policy = CipherSuitePolicy([entry]);
      expect(policy, CipherSuitePolicy([entry]));
      expect(policy.hashCode, CipherSuitePolicy([entry]).hashCode);
      expect(
        policy ==
            CipherSuitePolicy([
              _entry(CipherSuite.tlsAes128GcmSha256, _b(98)),
            ]),
        isFalse,
      );
      expect(
        policy ==
            CipherSuitePolicy([
              _entry(CipherSuite.tlsAes256GcmSha384, _b(99)),
            ]),
        isFalse,
      );
      // Differ in slot 1 with slot 0 equal.
      expect(
        policy ==
            CipherSuitePolicy([
              _entry(CipherSuite.tlsAes128GcmSha256, _b(99)),
              _entry(CipherSuite.tlsAes256GcmSha384, _b(5)),
            ]),
        isFalse,
      );
      // Differ in slot 2 with slots 0-1 equal.
      expect(
        policy ==
            CipherSuitePolicy([
              _entry(CipherSuite.tlsAes128GcmSha256, _b(99)),
              _entry(CipherSuite.tlsChacha20Poly1305Sha256, _b(78)),
            ]),
        isFalse,
      );
      expect(policy == 'not a policy', isFalse);

      final selected = policy.select(0x1301);
      expect(selected, policy.select(0x1301));
      expect(selected.hashCode, policy.select(0x1301).hashCode);
      final other = CipherSuitePolicy([
        _entry(CipherSuite.tlsChacha20Poly1305Sha256, _b(99)),
      ]).select(0x1303);
      expect(selected == other, isFalse);
      // Same suite, different limit.
      final relimited = CipherSuitePolicy([
        _entry(CipherSuite.tlsAes128GcmSha256, _b(98)),
      ]).select(0x1301);
      expect(selected == relimited, isFalse);
      expect(selected == 'not selected', isFalse);
    });

    test('wire ids outside u16 join the unknown channel', () {
      for (final wire in [-1, 65536, 1 << 40, -(1 << 40)]) {
        expect(
          () => CipherSuite.fromWireId(wire),
          throwsA(PolicyError.unknownCipherSuite),
        );
        final policy = CipherSuitePolicy([
          _entry(CipherSuite.tlsAes128GcmSha256, _b(1)),
          _entry(CipherSuite.tlsAes256GcmSha384, _b(1)),
          _entry(CipherSuite.tlsChacha20Poly1305Sha256, _b(1)),
        ]);
        expect(
          () => policy.select(wire),
          throwsA(PolicyError.unknownCipherSuite),
        );
      }
    });

    test('negative limits join the zero channel', () {
      for (final suite in CipherSuite.values) {
        for (final limit in [
          _b(-1),
          BigInt.parse('-170141183460469231731687303715884105728')
        ]) {
          expect(
            () => CipherSuitePolicyEntry(suite, limit),
            throwsA(PolicyError.invalidRecordLimit),
          );
        }
      }
    });

    test('limits above u64 max exceed every suite maximum', () {
      final over = _u64max + BigInt.one;
      for (final suite in CipherSuite.values) {
        expect(
          () => CipherSuitePolicyEntry(suite, over),
          throwsA(PolicyError.recordLimitExceeded),
        );
      }
      expect(
        () => CipherSuitePolicyEntry(
          CipherSuite.tlsChacha20Poly1305Sha256,
          BigInt.parse('340282366920938463463374607431768211456'),
        ),
        throwsA(PolicyError.recordLimitExceeded),
      );
    });

    test('limit one and exact maxima are valid everywhere', () {
      for (final suite in CipherSuite.values) {
        expect(_entry(suite, BigInt.one).recordLimit, BigInt.one);
        final max = suite.parameters.maximumRecordsPerKey;
        expect(_entry(suite, max).recordLimit, max);
        expect(
          () => CipherSuitePolicyEntry(suite, max + BigInt.one),
          throwsA(PolicyError.recordLimitExceeded),
        );
      }
      // The AES ceiling is exactly 2^24; ChaCha admits u64::MAX - 1 too.
      expect(aesGcmMaxRecordsPerKey, _b(1 << 24));
      expect(
        _entry(CipherSuite.tlsChacha20Poly1305Sha256, _u64max - BigInt.one)
            .recordLimit,
        _u64max - BigInt.one,
      );
    });

    test('u64 max keeps all twenty digits', () {
      expect(
        CipherSuite.tlsChacha20Poly1305Sha256.parameters.maximumRecordsPerKey
            .toString(),
        '18446744073709551615',
      );
    });

    test('duplicates fail at any position', () {
      final a = _entry(CipherSuite.tlsAes128GcmSha256, _b(1));
      final b = _entry(CipherSuite.tlsAes256GcmSha384, _b(2));
      final a2 = _entry(CipherSuite.tlsAes128GcmSha256, _b(3));
      for (final entries in [
        [a, a2],
        [a2, a],
        [a, b, a2],
        [a, a2, b],
        [a, a2, a],
      ]) {
        expect(
          () => CipherSuitePolicy(entries),
          throwsA(PolicyError.duplicateCipherSuite),
        );
      }
      // All three suites at once is fine.
      final full = CipherSuitePolicy([
        a,
        b,
        _entry(CipherSuite.tlsChacha20Poly1305Sha256, _b(4)),
      ]);
      for (final suite in CipherSuite.values) {
        expect(full.allows(suite), isTrue);
        expect(full.select(suite.wireId).parameters.suite, suite);
      }
    });

    test('each suite is disallowed when absent', () {
      for (final suite in CipherSuite.values) {
        final others = CipherSuite.values
            .where((s) => s != suite)
            .map((s) => _entry(s, _b(5)))
            .toList();
        final policy = CipherSuitePolicy(others);
        expect(policy.allows(suite), isFalse);
        expect(
          () => policy.select(suite.wireId),
          throwsA(PolicyError.disallowedCipherSuite),
        );
      }
    });

    test('entry precedence rejects zero before checking maxima', () {
      // Zero is invalid even though it never exceeds a maximum;
      // negatives likewise never reach the ceiling check.
      expect(
        () => CipherSuitePolicyEntry(
          CipherSuite.tlsAes128GcmSha256,
          BigInt.zero,
        ),
        throwsA(PolicyError.invalidRecordLimit),
      );
      expect(
        () => CipherSuitePolicyEntry(
          CipherSuite.tlsAes128GcmSha256,
          _b(-(1 << 100)),
        ),
        throwsA(PolicyError.invalidRecordLimit),
      );
    });

    test('suite count matches the enum', () {
      expect(supportedCipherSuiteCount, 3);
      expect(CipherSuite.values, hasLength(supportedCipherSuiteCount));
    });
  });
}
