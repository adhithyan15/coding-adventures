/// Property tests for `coding_adventures_tls13_finished`,
/// using the in-lane `pbt` package: round-trips,
/// verification soundness, and length gates — all with fixed
/// seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_finished/tls13_finished.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

SelectedCipherSuite selected(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(1024));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

bool _equal(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

void main() {
  group('properties', () {
    test('written verify-data verifies and is deterministic', () {
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(1)),
        Gen.bytes(48, 48),
        Gen.bytes(48, 48),
      );
      _check(
        'write-verify round-trip',
        checkProperty<(BigInt, Uint8List, Uint8List)>(
          _b(14101),
          PbtOptions(numTests: 200, seed: _b(14101)),
          (rng) => gen.sample(rng),
          (t) {
            final sha256 = t.$1.toInt() == 0;
            final hashLen = sha256 ? 32 : 48;
            final suite = sha256
                ? CipherSuite.tlsAes128GcmSha256
                : CipherSuite.tlsAes256GcmSha384;
            final prk = HkdfPrk.importExact(
              sha256 ? FixedHkdfHash.sha256 : FixedHkdfHash.sha384,
              t.$2.sublist(0, hashLen),
            );
            final storage = FinishedKeyStorage(
              selected(suite),
              FinishedRole.server,
            );
            try {
              final key = deriveFinishedKey(prk, storage);
              final transcriptHash = t.$3.sublist(0, hashLen);
              final first = Uint8List(hashLen);
              final second = Uint8List(hashLen);
              key.writeVerifyData(transcriptHash, first);
              key.writeVerifyData(transcriptHash, second);
              if (!_equal(first, second)) {
                return false;
              }
              final verified = key.verifyPeer(transcriptHash, first);
              return _equal(verified.transcriptHash, transcriptHash) &&
                  _equal(verified.peerVerifyData, first) &&
                  verified.selectedSuite == key.selectedSuite &&
                  verified.role == key.role;
            } finally {
              prk.dispose();
              storage.dispose();
            }
          },
        ),
      );
    });

    test('mutated verify-data never verifies', () {
      final gen = Gen.tuple2(Gen.bytes(32, 32), Gen.integer(_b(0), _b(31)));
      _check(
        'mutation soundness',
        checkProperty<(Uint8List, BigInt)>(
          _b(14102),
          PbtOptions(numTests: 200, seed: _b(14102)),
          (rng) => gen.sample(rng),
          (t) {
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
              final valid = Uint8List(32);
              key.writeVerifyData(t.$1, valid);
              final position = t.$2.toInt();
              // Flipping one bit must break verification (the
              // flip always changes the byte).
              final invalid = Uint8List.fromList(valid);
              invalid[position] ^= 1 << (position % 8);
              try {
                key.verifyPeer(t.$1, invalid);
                return false;
              } on FinishedError catch (e) {
                return e == const VerifyDataMismatch();
              }
            } finally {
              prk.dispose();
              storage.dispose();
            }
          },
        ),
      );
    });

    test('length gates reject before any crypto', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(64)),
        Gen.integer(_b(0), _b(64)),
      );
      _check(
        'length gates',
        checkProperty<(BigInt, BigInt)>(
          _b(14103),
          PbtOptions(numTests: 200, seed: _b(14103)),
          (rng) => gen.sample(rng),
          (t) {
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
              final transcriptHash = Uint8List(t.$1.toInt());
              final output = Uint8List.fromList(
                List.filled(t.$2.toInt(), 0xa5),
              );
              try {
                key.writeVerifyData(transcriptHash, output);
                return transcriptHash.length == 32 && output.length == 32;
              } on FinishedError catch (e) {
                final expected = transcriptHash.length != 32
                    ? const FinishedTranscriptHashLengthMismatch()
                    : const FinishedOutputLengthMismatch();
                return e == expected && output.every((byte) => byte == 0xa5);
              }
            } finally {
              prk.dispose();
              storage.dispose();
            }
          },
        ),
      );
    });
  });
}
