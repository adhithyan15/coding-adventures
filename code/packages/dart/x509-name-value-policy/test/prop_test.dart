/// Property tests for `coding_adventures_x509_name_value_policy`,
/// using the in-lane `pbt` package: self-comparison,
/// determinism, and definition validation — all with fixed
/// seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_name/x509_name.dart';
import 'package:coding_adventures_x509_name_value_policy/x509_name_value_policy.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _der(int tag, List<int> value) {
  final length = value.length;
  final header = <int>[tag];
  if (length <= 127) {
    header.add(length);
  } else if (length <= 255) {
    header.addAll([0x81, length]);
  } else {
    header.addAll([0x82, length >> 8, length & 0xff]);
  }
  return Uint8List.fromList([...header, ...value]);
}

String _hex(Uint8List bytes) =>
    bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();

/// Attribute spec: (oid last arc, printable value bytes).
typedef _Spec = (BigInt, List<BigInt>);

Uint8List _attribute(_Spec spec) {
  final oid = [0x55, 0x04, spec.$1.toInt() & 0x7f];
  final value = [for (final b in spec.$2) 0x41 + (b.toInt() % 26)];
  final fields = [..._der(0x06, oid), ..._der(0x0c, value)];
  return _der(0x30, fields);
}

Uint8List _name(List<List<_Spec>> rdns) => _der(0x30, [
      for (final specs in rdns)
        ...(() {
          final attrs = [for (final s in specs) _attribute(s)]
            ..sort((a, b) => _hex(a).compareTo(_hex(b)));
          return _der(0x31, [for (final a in attrs) ...a]);
        })(),
    ]);

X509Name _decode(Uint8List encoded) {
  final decoder = Asn1Decoder();
  return decodeX509Name(decoder, decoder.decodeExact(encoded));
}

X509NameValuePolicy _policy() => X509NameValuePolicy([
      for (var arc = 0; arc < 8; arc++)
        X509NameValuePolicyEntry(
            [BigInt.from(2), BigInt.from(5), BigInt.from(4), BigInt.from(arc)],
            X509NameValueComparisonRule.directoryStringScalar),
    ]);

Gen<_Spec> _spec() => Gen.tuple2(
      Gen.integer(_b(0), _b(7)),
      Gen.list(1, 4, Gen.integer(_b(0), _b(25))),
    );

void main() {
  group('properties', () {
    test('configured self-comparison always succeeds', () {
      final gen = Gen.list(0, 3, Gen.list(1, 3, _spec()));
      _check(
        'self-comparison',
        checkProperty<List<List<_Spec>>>(
          _b(12401),
          PbtOptions(numTests: 300, seed: _b(12401)),
          (rng) => gen.sample(rng),
          (specs) {
            final policy = _policy();
            final name = _decode(_name(specs));
            return policy.compareNames(name, name);
          },
        ),
      );
    });

    test('comparison is deterministic', () {
      final gen = Gen.tuple2(
        Gen.list(0, 3, Gen.list(1, 3, _spec())),
        Gen.list(0, 3, Gen.list(1, 3, _spec())),
      );
      _check(
        'determinism',
        // No explicit type argument: nested record type
        // arguments confuse the generic-invocation parser.
        checkProperty(
          _b(12402),
          PbtOptions(numTests: 300, seed: _b(12402)),
          (rng) => gen.sample(rng),
          (t) {
            final policy = _policy();
            final left = _decode(_name(t.$1));
            final right = _decode(_name(t.$2));
            String run() {
              try {
                return 'ok:${policy.compareNames(left, right)}';
              } on X509NameValueComparisonError catch (e) {
                return 'err:$e';
              }
            }

            return run() == run();
          },
        ),
      );
    });

    test('definition validation is exact', () {
      final gen = Gen.list(0, 5, Gen.integer(_b(-2), _b(70)));
      _check(
        'definition',
        checkProperty<List<BigInt>>(
          _b(12403),
          PbtOptions(numTests: 300, seed: _b(12403)),
          (rng) => gen.sample(rng),
          (arcs) {
            // Single-arc OIDs are always invalid (length 1);
            // anything else depends on uniqueness.
            final entries = [
              for (final arc in arcs)
                X509NameValuePolicyEntry(
                    [arc], X509NameValueComparisonRule.exactDer),
            ];
            try {
              X509NameValuePolicy(entries);
              return arcs.isEmpty;
            } on X509NameValuePolicyDefinitionError catch (e) {
              return arcs.isNotEmpty && e.kind == const InvalidAttributeType();
            }
          },
        ),
      );
    });
  });
}
