/// Property tests for `coding_adventures_x509_time`, using the
/// in-lane `pbt` package: calendar round-trips, century
/// selection, comparison order, and rendering stability — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_time/x509_time.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

String _two(int v) => v.toString().padLeft(2, '0');

bool _leap(int year) => year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);

int _days(int year, int month) {
  if (month == 2) {
    return _leap(year) ? 29 : 28;
  }
  if (month == 4 || month == 6 || month == 9 || month == 11) {
    return 30;
  }
  return 31;
}

Uint8List _utc(
        int year, int month, int day, int hour, int minute, int second) =>
    Uint8List.fromList([
      0x17,
      13,
      ...'${_two(year % 100)}${_two(month)}${_two(day)}'
              '${_two(hour)}${_two(minute)}${_two(second)}Z'
          .codeUnits
    ]);

X509Time _decode(Uint8List encoded) =>
    decodeX509Time(Asn1Decoder().decodeExact(encoded));

void main() {
  group('properties', () {
    test('valid utc dates round-trip their fields', () {
      final gen = Gen.tuple3(
        Gen.integer(_b(1950), _b(2049)),
        Gen.integer(_b(1), _b(12)),
        Gen.tuple3(
          Gen.integer(_b(0), _b(23)),
          Gen.integer(_b(0), _b(59)),
          Gen.integer(_b(0), _b(59)),
        ),
      );
      _check(
        'utc-round-trip',
        // No explicit type argument: nested record type
        // arguments confuse the generic-invocation parser.
        checkProperty(
          _b(11801),
          PbtOptions(numTests: 300, seed: _b(11801)),
          (rng) => gen.sample(rng),
          (t) {
            final year = t.$1.toInt();
            final month = t.$2.toInt();
            // Day 28 exists in every month; the day boundary is
            // covered separately below.
            final time = _decode(_utc(year, month, 28, t.$3.$1.toInt(),
                t.$3.$2.toInt(), t.$3.$3.toInt()));
            return time.encoding == X509TimeEncoding.utcTime &&
                time.year == year &&
                time.month == month &&
                time.day == 28 &&
                time.hour == t.$3.$1.toInt() &&
                time.minute == t.$3.$2.toInt() &&
                time.second == t.$3.$3.toInt();
          },
        ),
      );
    });

    test('day validity follows the calendar', () {
      final gen = Gen.tuple3(
        Gen.integer(_b(1950), _b(2049)),
        Gen.integer(_b(1), _b(12)),
        Gen.integer(_b(1), _b(31)),
      );
      _check(
        'day-calendar',
        checkProperty<(BigInt, BigInt, BigInt)>(
          _b(11802),
          PbtOptions(numTests: 400, seed: _b(11802)),
          (rng) => gen.sample(rng),
          (t) {
            final year = t.$1.toInt();
            final month = t.$2.toInt();
            final day = t.$3.toInt();
            try {
              final time = _decode(_utc(year, month, day, 0, 0, 0));
              return day <= _days(year, month) && time.day == day;
            } on X509TimeError catch (e) {
              return day > _days(year, month) &&
                  e.kind == const TimeInvalidDay();
            }
          },
        ),
      );
    });

    test('comparison matches field order', () {
      final gen = Gen.tuple2(
        Gen.tuple3(
          Gen.integer(_b(1950), _b(2049)),
          Gen.integer(_b(1), _b(12)),
          Gen.integer(_b(1), _b(28)),
        ),
        Gen.tuple3(
          Gen.integer(_b(1950), _b(2049)),
          Gen.integer(_b(1), _b(12)),
          Gen.integer(_b(1), _b(28)),
        ),
      );
      _check(
        'comparison',
        // No explicit type argument: see 'utc-round-trip'.
        checkProperty(
          _b(11803),
          PbtOptions(numTests: 300, seed: _b(11803)),
          (rng) => gen.sample(rng),
          (t) {
            final a = _decode(_utc(
                t.$1.$1.toInt(), t.$1.$2.toInt(), t.$1.$3.toInt(), 0, 0, 0));
            final b = _decode(_utc(
                t.$2.$1.toInt(), t.$2.$2.toInt(), t.$2.$3.toInt(), 0, 0, 0));
            final fieldsA = [a.year, a.month, a.day];
            final fieldsB = [b.year, b.month, b.day];
            var expected = 0;
            for (var i = 0; i < 3; i++) {
              if (fieldsA[i] != fieldsB[i]) {
                expected = fieldsA[i] < fieldsB[i] ? -1 : 1;
                break;
              }
            }
            final actual = a.compareFields(b);
            return (actual < 0 && expected < 0) ||
                (actual == 0 && expected == 0) ||
                (actual > 0 && expected > 0);
          },
        ),
      );
    });

    test('same-kind failures render identically', () {
      final gen = Gen.bytes(2, 24);
      final seen = <X509TimeErrorKind, String>{};
      var compared = 0;
      _check(
        'redaction',
        checkProperty<Uint8List>(
          _b(11804),
          PbtOptions(numTests: 400, seed: _b(11804)),
          (rng) => gen.sample(rng),
          (tail) {
            // Time-shaped elements: alternating tags over random
            // bodies so failures reach this lane often.
            final tag = tail[0].isEven ? 0x17 : 0x18;
            final body =
                Uint8List.fromList([tag, tail.length - 1, ...tail.skip(1)]);
            final decoder = Asn1Decoder();
            try {
              final root = decoder.decodeExact(body);
              try {
                decodeX509Time(root);
                return true;
              } on X509TimeError catch (e) {
                // Offsets vary by input; the kind rendering must
                // not, so compare the kind spelling alone.
                final rendering = e.toString().split(' at byte ').first;
                final prior = seen[e.kind];
                if (prior == null) {
                  seen[e.kind] = rendering;
                  return true;
                }
                compared++;
                return prior == rendering;
              }
            } on Asn1Exception {
              return true;
            }
          },
        ),
      );
      expect(compared, greaterThan(0));
    });
  });
}
