/// Property tests for `coding_adventures_rsa_pss_sha384`,
/// using the in-lane `pbt` package: limits bands, scratch
/// atomicity on early failures, determinism, and same-kind
/// rendering equality — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_mgf1_sha384/rsa_pss_mgf1_sha384.dart'
    as mgf1;
import 'package:coding_adventures_rsa_pss_sha384/rsa_pss_sha384.dart';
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
    RsaPssSha384Limits limits) {
  try {
    validateRsaPssSha384EncodedMessage(encoded, bits, digest, scratch, limits);
    final hex = StringBuffer();
    for (final byte in scratch) {
      hex.write(byte.toRadixString(16).padLeft(2, '0'));
    }
    return 'ok:$hex';
  } on RsaPssSha384Error catch (e) {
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
          _b(11201),
          PbtOptions(numTests: 300, seed: _b(11201)),
          (rng) => gen.sample(rng).toInt(),
          (maximum) {
            try {
              final limits = RsaPssSha384Limits(maximum);
              return maximum >= 98 &&
                  limits.maximumEncodedMessageBytes == maximum;
            } on RsaPssSha384LimitsError catch (e) {
              if (maximum <= 0) {
                return e.kind ==
                    const Sha384LimitsLayout(
                        layout.ZeroMaximumEncodedMessageBytes());
              }
              return e.kind ==
                  const Sha384LimitsLayout(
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
          _b(11202),
          PbtOptions(numTests: 200, seed: _b(11202)),
          (rng) => gen.sample(rng).toInt(),
          (maximum) {
            try {
              final limits = RsaPssSha384Limits(maximum);
              return maximum <= edge &&
                  limits.maximumEncodedMessageBytes == maximum;
            } on RsaPssSha384LimitsError catch (e) {
              return maximum > edge &&
                  e.kind ==
                      const Sha384LimitsMaskGeneration(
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
          _b(11203),
          PbtOptions(numTests: 200, seed: _b(11203)),
          (rng) => gen.sample(rng),
          (t) {
            final encoded = t.$1;
            final bits = t.$2.toInt();
            final scratch = Uint8List.fromList(List.filled(t.$3.toInt(), 0xa5));
            final digest = Uint8List(48);
            try {
              validateRsaPssSha384EncodedMessage(
                  encoded, bits, digest, scratch, RsaPssSha384Limits(512));
              return true;
            } on RsaPssSha384Error catch (e) {
              if (e.kind is Sha384Layout ||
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
          _b(11204),
          PbtOptions(numTests: 200, seed: _b(11204)),
          (rng) => gen.sample(rng),
          (t) {
            final limits = RsaPssSha384Limits(512);
            final digest = Uint8List(48);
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
      final seen = <RsaPssSha384ErrorKind, String>{};
      var compared = 0;
      _check(
        'redaction',
        checkProperty<(Uint8List, BigInt)>(
          _b(11205),
          PbtOptions(numTests: 300, seed: _b(11205)),
          (rng) => gen.sample(rng),
          (t) {
            final limits = RsaPssSha384Limits(512);
            try {
              validateRsaPssSha384EncodedMessage(
                  t.$1, t.$2.toInt(), Uint8List(48), Uint8List(207), limits);
              return true;
            } on RsaPssSha384Error catch (e) {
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
