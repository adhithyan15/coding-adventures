/// Property tests for `coding_adventures_rsa_pss_sha512`,
/// using the in-lane `pbt` package: limits bands, scratch
/// atomicity on early failures, determinism, and same-kind
/// rendering equality — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_mgf1_sha512/rsa_pss_mgf1_sha512.dart'
    as mgf1;
import 'package:coding_adventures_rsa_pss_sha512/rsa_pss_sha512.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

/// Run validation, returning the kind rendering or
/// `ok:<scratch-hex>` for successes.
String _run(Uint8List encoded, int bits, Uint8List digest, Uint8List scratch,
    RsaPssSha512Limits limits) {
  try {
    validateRsaPssSha512EncodedMessage(encoded, bits, digest, scratch, limits);
    final hex = StringBuffer();
    for (final byte in scratch) {
      hex.write(byte.toRadixString(16).padLeft(2, '0'));
    }
    return 'ok:$hex';
  } on RsaPssSha512Error catch (e) {
    return e.toString();
  }
}

void main() {
  group('properties', () {
    test('limits validate the small bands', () {
      final gen = Gen.integer(_b(-500), _b(1000));
      _check(
        'small-bands',
        checkProperty<int>(
          _b(11301),
          PbtOptions(numTests: 300, seed: _b(11301)),
          (rng) => gen.sample(rng).toInt(),
          (maximum) {
            try {
              final limits = RsaPssSha512Limits(maximum);
              return maximum >= 130 &&
                  limits.maximumEncodedMessageBytes == maximum;
            } on RsaPssSha512LimitsError catch (e) {
              if (maximum <= 0) {
                return e.kind ==
                    const Sha512LimitsLayout(
                        layout.ZeroMaximumEncodedMessageBytes());
              }
              return e.kind ==
                  const Sha512LimitsLayout(
                      layout.MaximumEncodedMessageTooSmall());
            }
          },
        ),
      );
    });

    test('limits split at the MGF1 domain edge', () {
      final edge = mgf1.maximumMgf1MaskLength;
      final gen =
          Gen.integer(BigInt.from(edge - 1000), BigInt.from(edge + 1000));
      _check(
        'mgf1-edge',
        checkProperty<int>(
          _b(11302),
          PbtOptions(numTests: 200, seed: _b(11302)),
          (rng) => gen.sample(rng).toInt(),
          (maximum) {
            try {
              final limits = RsaPssSha512Limits(maximum);
              return maximum <= edge &&
                  limits.maximumEncodedMessageBytes == maximum;
            } on RsaPssSha512LimitsError catch (e) {
              return maximum > edge &&
                  e.kind ==
                      const Sha512LimitsMaskGeneration(
                          mgf1.MaximumMaskTooLong());
            }
          },
        ),
      );
    });

    test('early failures leave scratch untouched', () {
      final gen = Gen.tuple3(
        Gen.bytes(0, 300),
        Gen.integer(_b(0), _b(2400)),
        Gen.integer(_b(0), _b(300)),
      );
      _check(
        'atomicity',
        checkProperty<(Uint8List, BigInt, BigInt)>(
          _b(11303),
          PbtOptions(numTests: 200, seed: _b(11303)),
          (rng) => gen.sample(rng),
          (t) {
            final encoded = t.$1;
            final bits = t.$2.toInt();
            final scratch = Uint8List.fromList(List.filled(t.$3.toInt(), 0xa5));
            final digest = Uint8List(64);
            try {
              validateRsaPssSha512EncodedMessage(
                  encoded, bits, digest, scratch, RsaPssSha512Limits(512));
              return true;
            } on RsaPssSha512Error catch (e) {
              if (e.kind is Sha512Layout ||
                  e.kind is DataBlockScratchLengthMismatch) {
                return scratch.every((byte) => byte == 0xa5);
              }
              return true;
            }
          },
        ),
      );
    });

    test('validation is deterministic', () {
      final gen = Gen.tuple3(
        Gen.bytes(0, 300),
        Gen.integer(_b(0), _b(2400)),
        Gen.integer(_b(0), _b(300)),
      );
      _check(
        'determinism',
        checkProperty<(Uint8List, BigInt, BigInt)>(
          _b(11304),
          PbtOptions(numTests: 200, seed: _b(11304)),
          (rng) => gen.sample(rng),
          (t) {
            final limits = RsaPssSha512Limits(512);
            final digest = Uint8List(64);
            final first = _run(
                t.$1, t.$2.toInt(), digest, Uint8List(t.$3.toInt()), limits);
            final second = _run(
                t.$1, t.$2.toInt(), digest, Uint8List(t.$3.toInt()), limits);
            return first == second;
          },
        ),
      );
    });

    test('same-kind failures render identically', () {
      final gen = Gen.tuple2(
        Gen.bytes(0, 300),
        Gen.integer(_b(0), _b(2400)),
      );
      // Collect one rendering per kind value across the
      // campaign, then require stability: redaction means no
      // caller bytes leak into any rendering.
      final seen = <RsaPssSha512ErrorKind, String>{};
      var compared = 0;
      _check(
        'redaction',
        checkProperty<(Uint8List, BigInt)>(
          _b(11305),
          PbtOptions(numTests: 300, seed: _b(11305)),
          (rng) => gen.sample(rng),
          (t) {
            final limits = RsaPssSha512Limits(512);
            try {
              validateRsaPssSha512EncodedMessage(
                  t.$1, t.$2.toInt(), Uint8List(64), Uint8List(191), limits);
              return true;
            } on RsaPssSha512Error catch (e) {
              final rendering = e.toString();
              final prior = seen[e.kind];
              if (prior == null) {
                seen[e.kind] = rendering;
                return true;
              }
              compared++;
              return prior == rendering;
            }
          },
        ),
      );
      expect(compared, greaterThan(0));
    });
  });
}
