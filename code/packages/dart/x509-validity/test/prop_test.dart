/// Property tests for `coding_adventures_x509_validity`, using
/// the in-lane `pbt` package: endpoint round-trips, inversion
/// detection, determinism, and rendering stability — all with
/// fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_time/x509_time.dart' as time;
import 'package:coding_adventures_x509_validity/x509_validity.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

String _two(int v) => v.toString().padLeft(2, '0');

Uint8List _utc(int year, int month, int day) => Uint8List.fromList([
      0x17,
      13,
      ...'${_two(year % 100)}${_two(month)}${_two(day)}000000Z'.codeUnits
    ]);

Uint8List _sequence(List<Uint8List> fields) {
  final flat = [for (final field in fields) ...field];
  assert(flat.length < 128);
  return Uint8List.fromList([0x30, flat.length, ...flat]);
}

void main() {
  group('properties', () {
    test('ordered pairs decode with matching endpoints', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(49)),
        Gen.integer(_b(0), _b(49)),
      );
      _check(
        'ordered-pairs',
        checkProperty<(BigInt, BigInt)>(
          _b(11901),
          PbtOptions(numTests: 300, seed: _b(11901)),
          (rng) => gen.sample(rng),
          (t) {
            final lo = t.$1.toInt();
            final hi = t.$2.toInt();
            final first = 2000 + (lo < hi ? lo : hi);
            final second = 2000 + (lo < hi ? hi : lo);
            final list = decodeX509Validity(
                Asn1Decoder(),
                Asn1Decoder().decodeExact(
                    _sequence([_utc(first, 1, 1), _utc(second, 6, 15)])));
            if (list.notBefore.year != first || list.notAfter.year != second) {
              return false;
            }
            // Classification agrees with the endpoint order.
            final before = time
                .decodeX509Time(Asn1Decoder().decodeExact(_utc(1999, 12, 31)));
            final middle = time
                .decodeX509Time(Asn1Decoder().decodeExact(_utc(first, 1, 1)));
            final after = time
                .decodeX509Time(Asn1Decoder().decodeExact(_utc(second, 6, 16)));
            return list.classify(before) == X509ValidityStatus.notYetValid &&
                list.classify(middle) == X509ValidityStatus.valid &&
                list.classify(after) == X509ValidityStatus.expired;
          },
        ),
      );
    });

    test('inverted pairs fail at the after offset', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(1), _b(49)),
        Gen.integer(_b(0), _b(48)),
      );
      _check(
        'inversion',
        checkProperty<(BigInt, BigInt)>(
          _b(11902),
          PbtOptions(numTests: 300, seed: _b(11902)),
          (rng) => gen.sample(rng),
          (t) {
            // First year strictly after the second year.
            final first = 2000 + t.$1.toInt();
            var second = 2000 + t.$2.toInt();
            if (second >= first) {
              second = first - 1;
            }
            final encoded = _sequence([_utc(first, 1, 1), _utc(second, 6, 15)]);
            try {
              decodeX509Validity(
                  Asn1Decoder(), Asn1Decoder().decodeExact(encoded));
              return false;
            } on X509ValidityError catch (e) {
              return e.kind == const InvertedRange() && e.offset == 17;
            }
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.bytes(0, 80);
      _check(
        'determinism',
        checkProperty<Uint8List>(
          _b(11903),
          PbtOptions(numTests: 300, seed: _b(11903)),
          (rng) => gen.sample(rng),
          (bytes) {
            String run() {
              final decoder = Asn1Decoder();
              try {
                final root = decoder.decodeExact(bytes);
                try {
                  final list = decodeX509Validity(decoder, root);
                  return 'ok:${list.notBefore}:${list.notAfter}';
                } on X509ValidityError catch (e) {
                  return 'err:$e';
                }
              } on Asn1Exception catch (e) {
                return 'root:$e';
              }
            }

            return run() == run();
          },
        ),
      );
    });

    test('same-kind failures render identically', () {
      final gen = Gen.bytes(0, 80);
      final seen = <X509ValidityErrorKind, String>{};
      var compared = 0;
      _check(
        'redaction',
        checkProperty<Uint8List>(
          _b(11904),
          PbtOptions(numTests: 400, seed: _b(11904)),
          (rng) => gen.sample(rng),
          (bytes) {
            final decoder = Asn1Decoder();
            try {
              final root = decoder.decodeExact(bytes);
              try {
                decodeX509Validity(decoder, root);
                return true;
              } on X509ValidityError catch (e) {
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
