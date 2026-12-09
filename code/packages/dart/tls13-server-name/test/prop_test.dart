/// Property tests for `coding_adventures_tls13_server_name`,
/// using the in-lane `pbt` package: name round-trips,
/// determinism, the framing model, and fixed renderings — all
/// with fixed seeds.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_server_name/tls13_server_name.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _tryDecode(Uint8List encoded) {
  try {
    return TlsServerName.decodeClientHello(encoded);
  } on ServerNameError catch (e) {
    return e;
  }
}

bool _bytesEqual(Uint8List a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var index = 0; index < a.length; index++) {
    if (a[index] != b[index]) {
      return false;
    }
  }
  return true;
}

const _ldh = 'aZ09-';

const _messages = [
  'invalid TLS server DNS name',
  'malformed TLS client server-name extension',
  'unsupported TLS server-name type',
  'output is too small for the TLS server-name extension',
  'malformed TLS server-name acknowledgement',
];

void main() {
  group('properties', () {
    test('names_round_trip_through_encode', () {
      final labelGen =
          Gen.list(1, 12, Gen.integer(BigInt.zero, BigInt.from(4)));
      final labelsGen = Gen.list(1, 4, labelGen);
      _check(
        'name-map',
        checkProperty<List<List<BigInt>>>(
          BigInt.from(10001),
          PbtOptions(numTests: 300, seed: BigInt.from(10001)),
          (rng) => labelsGen.sample(rng),
          (rawLabels) {
            // Letter-framed LDH labels: always valid DNS, never a
            // numeric literal.
            final labels = <String>[];
            for (final raw in rawLabels) {
              final inner = String.fromCharCodes(
                  [for (final c in raw) _ldh.codeUnitAt(c.toInt())]);
              labels.add('h${inner}x');
            }
            final name = TlsServerName(labels.join('.'));
            final expected = utf8.encode(name.asString);
            if (name.encodedLength != expected.length + 5) {
              return false;
            }
            final output = Uint8List(name.encodedLength + 8);
            final written = name.encodeClientHello(output);
            if (written != expected.length + 5) {
              return false;
            }
            if (!_bytesEqual(Uint8List.sublistView(output, 0, written), [
              ((expected.length + 3) >> 8) & 0xff,
              (expected.length + 3) & 0xff,
              0x00,
              (expected.length >> 8) & 0xff,
              expected.length & 0xff,
              ...expected,
            ])) {
              return false;
            }
            final decoded =
                _tryDecode(Uint8List.sublistView(output, 0, written));
            return decoded == name;
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 40, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(10002),
          PbtOptions(numTests: 300, seed: BigInt.from(10002)),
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

    test('framing_matches_the_model', () {
      final gen = Gen.list(0, 40, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'framing-model',
        checkProperty<List<BigInt>>(
          BigInt.from(10003),
          PbtOptions(numTests: 500, seed: BigInt.from(10003)),
          (rng) => gen.sample(rng),
          (bytes) {
            final input = [for (final b in bytes) b.toInt()];
            final result = _tryDecode(Uint8List.fromList(input));
            // The model covers framing only; names that survive
            // framing take the DNS path (validated elsewhere).
            if (input.length < 5) {
              return result is MalformedClientExtension;
            }
            final listLength = (input[0] << 8) | input[1];
            final nameType = input[2];
            final nameLength = (input[3] << 8) | input[4];
            final rest = input.sublist(5);
            if (listLength == 0 || listLength != input.length - 2) {
              return result is MalformedClientExtension;
            }
            if (nameType != 0) {
              return result is UnsupportedNameType;
            }
            if (nameLength == 0 || nameLength != rest.length) {
              return result is MalformedClientExtension;
            }
            // Framing survived: any DNS verdict is acceptable
            // here (DNS paths are pinned by unit tests and the
            // differential).
            return result is TlsServerName || result is InvalidDnsName;
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final gen = Gen.list(0, 40, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'fixed-text',
        checkProperty<List<BigInt>>(
          BigInt.from(10004),
          PbtOptions(numTests: 300, seed: BigInt.from(10004)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final result = _tryDecode(encoded);
            if (result is TlsServerName) {
              final text = result.toString();
              if (!text.startsWith('TlsServerName { length: ')) {
                return false;
              }
              return text.contains('label_count: ') && text.endsWith(', .. }');
            }
            if (result is! ServerNameError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
