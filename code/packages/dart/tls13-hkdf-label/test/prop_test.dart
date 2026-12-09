/// Property tests for `coding_adventures_tls13_hkdf_label`,
/// using the in-lane `pbt` package: the framing model, input
/// validation, and expansion/derivation determinism — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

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

// Independent framing model: built from concatenation rather
// than cursor writes.
Uint8List _modelEncode(int outputLength, Uint8List label, Uint8List context) {
  return Uint8List.fromList([
    (outputLength >> 8) & 0xff,
    outputLength & 0xff,
    6 + label.length,
    ...'tls13 '.codeUnits,
    ...label,
    context.length,
    ...context,
  ]);
}

void main() {
  group('properties', () {
    test('encoded bytes match the framing model', () {
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(0xffff)),
        Gen.bytes(1, 249),
        Gen.bytes(0, 255),
      );
      _check(
        'framing model',
        checkProperty<(BigInt, Uint8List, Uint8List)>(
          _b(13701),
          PbtOptions(numTests: 400, seed: _b(13701)),
          (rng) => gen.sample(rng),
          (t) {
            final outputLength = t.$1.toInt();
            final framed = HkdfLabel(outputLength, t.$2, t.$3);
            if (framed.encodedLength !=
                2 + 1 + 6 + t.$2.length + 1 + t.$3.length) {
              return false;
            }
            final expected = _modelEncode(outputLength, t.$2, t.$3);
            final output = Uint8List.fromList(
              List.filled(expected.length + 3, 0xa5),
            );
            final encoded = framed.encode(output);
            if (!_equal(encoded, expected)) {
              return false;
            }
            // Excess capacity stays at the sentinel.
            for (var i = expected.length; i < output.length; i++) {
              if (output[i] != 0xa5) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('constructor validates exactly the reviewed bounds', () {
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(0xffff)),
        Gen.integer(_b(0), _b(260)),
        Gen.integer(_b(0), _b(260)),
      );
      _check(
        'input bounds',
        checkProperty<(BigInt, BigInt, BigInt)>(
          _b(13702),
          PbtOptions(numTests: 400, seed: _b(13702)),
          (rng) => gen.sample(rng),
          (t) {
            final label = Uint8List(t.$2.toInt());
            final context = Uint8List(t.$3.toInt());
            HkdfLabelError? expected;
            if (label.isEmpty) {
              expected = HkdfLabelError.emptyLabel;
            } else if (label.length > 249) {
              expected = HkdfLabelError.labelTooLong;
            } else if (context.length > 255) {
              expected = HkdfLabelError.contextTooLong;
            }
            try {
              HkdfLabel(t.$1.toInt(), label, context);
              return expected == null;
            } on HkdfLabelError catch (error) {
              return error == expected;
            }
          },
        ),
      );
    });

    test('expansion is deterministic and atomic', () {
      final gen = Gen.tuple3(
        Gen.bytes(1, 24),
        Gen.bytes(0, 24),
        Gen.integer(_b(0), _b(96)),
      );
      _check(
        'expansion determinism',
        checkProperty<(Uint8List, Uint8List, BigInt)>(
          _b(13703),
          PbtOptions(numTests: 200, seed: _b(13703)),
          (rng) => gen.sample(rng),
          (t) {
            final prk = hkdfExtractFixed(
              utf8Bytes('salt'),
              utf8Bytes('ikm'),
              FixedHkdfHash.sha256,
            );
            try {
              String run(Uint8List output) {
                try {
                  hkdfExpandLabelFixed(prk, t.$1, t.$2, output);
                  return 'ok:${output.map((b) => b.toRadixString(16).padLeft(2, '0')).join()}';
                } on HkdfExpandLabelError catch (e) {
                  return 'err:$e';
                }
              }

              final length = t.$3.toInt();
              final first = Uint8List.fromList(List.filled(length, 0xa5));
              final second = Uint8List.fromList(List.filled(length, 0xa5));
              final a = run(first);
              final b = run(second);
              if (a != b) {
                return false;
              }
              if (a.startsWith('err:')) {
                // Public failures leave the sentinel; the
                // unreachable PRF path would wipe instead.
                return first.every(
                      (byte) => byte == 0xa5 || byte == 0,
                    ) &&
                    second.every(
                      (byte) => byte == 0xa5 || byte == 0,
                    );
              }
              return true;
            } finally {
              prk.dispose();
            }
          },
        ),
      );
    });

    test('derivation gates lengths then derives deterministically', () {
      final gen = Gen.tuple2(
        Gen.bytes(1, 24),
        Gen.tuple3(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(30), _b(50)),
          Gen.integer(_b(30), _b(50)),
        ),
      );
      _check(
        'derivation model',
        checkProperty<(Uint8List, (BigInt, BigInt, BigInt))>(
          _b(13704),
          PbtOptions(numTests: 200, seed: _b(13704)),
          (rng) => gen.sample(rng),
          (t) {
            final algorithm = t.$2.$1.toInt() == 0
                ? FixedHkdfHash.sha256
                : FixedHkdfHash.sha384;
            final prk = hkdfExtractFixed(
              utf8Bytes('salt'),
              utf8Bytes('ikm'),
              algorithm,
            );
            try {
              final hashLen = algorithm.hashLen;
              final transcriptHash = Uint8List(t.$2.$2.toInt());
              final output = Uint8List.fromList(
                List.filled(t.$2.$3.toInt(), 0xa5),
              );
              try {
                deriveSecretFromTranscriptHashFixed(
                  prk,
                  t.$1,
                  transcriptHash,
                  output,
                );
                if (transcriptHash.length != hashLen ||
                    output.length != hashLen) {
                  return false;
                }
                // Determinism against a second run.
                final again = Uint8List(hashLen);
                deriveSecretFromTranscriptHashFixed(
                  prk,
                  t.$1,
                  transcriptHash,
                  again,
                );
                return _equal(output, again);
              } on DeriveSecretError catch (e) {
                final expected = transcriptHash.length != hashLen
                    ? TranscriptHashLengthMismatch(
                        expected: hashLen,
                        actual: transcriptHash.length,
                      )
                    : output.length != hashLen
                        ? OutputLengthMismatch(
                            expected: hashLen,
                            actual: output.length,
                          )
                        : null;
                return expected != null &&
                    e == expected &&
                    output.every((byte) => byte == 0xa5);
              }
            } finally {
              prk.dispose();
            }
          },
        ),
      );
    });
  });
}

Uint8List utf8Bytes(String text) => Uint8List.fromList(text.codeUnits);
