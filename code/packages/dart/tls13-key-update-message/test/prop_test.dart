/// Property tests for `coding_adventures_tls13_key_update_message`,
/// using the in-lane `pbt` package: codec round-trips, decode
/// classification, response consistency, and rendering stability
/// — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_key_update_message/tls13_key_update_message.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

void main() {
  group('properties', () {
    test('codec round-trips both requests', () {
      final gen = Gen.integer(_b(0), _b(1));
      _check(
        'round-trip',
        checkProperty<BigInt>(
          _b(11601),
          PbtOptions(numTests: 200, seed: _b(11601)),
          (rng) => gen.sample(rng),
          (wire) {
            final request = KeyUpdateRequest.values
                .firstWhere((r) => r.wireValue == wire.toInt());
            final output = Uint8List.fromList([0xa5, 0xa5, 0xa5]);
            final used = encodeKeyUpdate(request, output);
            return used == keyUpdateBodyLength &&
                output[0] == wire.toInt() &&
                output[1] == 0xa5 &&
                output[2] == 0xa5 &&
                decodeKeyUpdate(output.sublist(0, used)) == request;
          },
        ),
      );
    });

    test('decode classifies every short body', () {
      final gen = Gen.bytes(0, 8);
      _check(
        'classification',
        checkProperty<Uint8List>(
          _b(11602),
          PbtOptions(numTests: 300, seed: _b(11602)),
          (rng) => gen.sample(rng),
          (body) {
            try {
              final request = decodeKeyUpdate(body);
              return body.length == 1 &&
                  request.wireValue == body[0] &&
                  body[0] <= 1;
            } on KeyUpdateError catch (e) {
              if (body.length != 1) {
                return e.kind == const InvalidBodyLength();
              }
              return body[0] >= 2 && e.kind == const InvalidRequest();
            }
          },
        ),
      );
    });

    test('response requirements are consistent', () {
      final gen = Gen.integer(_b(0), _b(1));
      _check(
        'response-consistency',
        checkProperty<BigInt>(
          _b(11603),
          PbtOptions(numTests: 200, seed: _b(11603)),
          (rng) => gen.sample(rng),
          (wire) {
            final request = KeyUpdateRequest.values
                .firstWhere((r) => r.wireValue == wire.toInt());
            final reciprocal = request.requiredResponse;
            return (request.requiresResponse == (reciprocal != null)) &&
                (reciprocal == null || !reciprocal.requiresResponse);
          },
        ),
      );
    });

    test('same-kind failures render identically', () {
      final gen = Gen.bytes(0, 8);
      final seen = <KeyUpdateErrorKind, String>{};
      var compared = 0;
      _check(
        'redaction',
        checkProperty<Uint8List>(
          _b(11604),
          PbtOptions(numTests: 300, seed: _b(11604)),
          (rng) => gen.sample(rng),
          (body) {
            try {
              decodeKeyUpdate(body);
              return true;
            } on KeyUpdateError catch (e) {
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
