/// Property tests for `coding_adventures_tls13_alert_message`,
/// using the in-lane `pbt` package: alert round-trips,
/// determinism, the disposition model, and fixed renderings —
/// all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_alert_message/tls13_alert_message.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _tryDecode(Uint8List encoded) {
  try {
    return decodeAlertMessage(encoded);
  } on AlertError catch (e) {
    return e;
  }
}

const _standardWireValues = [
  0, 10, 20, 22, 40, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, //
  70, 71, 80, 86, 90, 109, 110, 112, 113, 115, 116, 120,
];

const _messages = [
  'TLS 1.3 alert error InvalidMessageLength',
  'TLS 1.3 alert error UnknownDescriptionForEncoding',
  'TLS 1.3 alert error ErrorAlertMustBeFatal',
  'TLS 1.3 alert error OutputTooSmall',
];

void main() {
  group('properties', () {
    test('alerts_round_trip_through_decode', () {
      final levelGen = Gen.integer(BigInt.zero, BigInt.from(255));
      final descriptionGen = Gen.integer(BigInt.zero, BigInt.from(255));
      final gen = Gen.tuple2(levelGen, descriptionGen);
      _check(
        'alert-map',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(10301),
          PbtOptions(numTests: 300, seed: BigInt.from(10301)),
          (rng) => gen.sample(rng),
          (pair) {
            final level = pair.$1.toInt();
            final description = pair.$2.toInt();
            final result = _tryDecode(Uint8List.fromList([level, description]));
            if (result is! ReceivedAlert) {
              return false;
            }
            if (result.legacyLevel != level ||
                result.description.wireValue != description) {
              return false;
            }
            final recognized = result.recognizedLegacyLevel;
            if (level == 1) {
              return recognized == AlertLevel.warning;
            }
            if (level == 2) {
              return recognized == AlertLevel.fatal;
            }
            return recognized == null;
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 6, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(10302),
          PbtOptions(numTests: 300, seed: BigInt.from(10302)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final a = _tryDecode(encoded);
            final b = _tryDecode(encoded);
            return a == b;
          },
        ),
      );
    });

    test('disposition_matches_the_model', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(255));
      _check(
        'disposition-model',
        checkProperty<BigInt>(
          BigInt.from(10303),
          PbtOptions(numTests: 300, seed: BigInt.from(10303)),
          (rng) => gen.sample(rng),
          (k) {
            final value = k.toInt();
            final description = AlertDescription.fromWire(value);
            if (description.isStandard != _standardWireValues.contains(value)) {
              return false;
            }
            final expected = switch (value) {
              0 => AlertDisposition.closeNotify,
              90 => AlertDisposition.userCanceled,
              _ => AlertDisposition.error,
            };
            return description.disposition == expected;
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final gen = Gen.list(0, 6, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'fixed-text',
        checkProperty<List<BigInt>>(
          BigInt.from(10304),
          PbtOptions(numTests: 300, seed: BigInt.from(10304)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final result = _tryDecode(encoded);
            if (result is ReceivedAlert) {
              final text = result.toString();
              if (!text.startsWith('ReceivedAlert { legacy_level: ')) {
                return false;
              }
              return text.contains('description: AlertDescription { ');
            }
            if (result is! AlertError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
