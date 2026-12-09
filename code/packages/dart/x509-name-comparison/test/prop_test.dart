/// Property tests for `coding_adventures_x509_name_comparison`,
/// using the in-lane `pbt` package: multiset agreement with an
/// independent sort-based model, symmetry, and reflexivity —
/// all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_name/x509_name.dart';
import 'package:coding_adventures_x509_name_comparison/x509_name_comparison.dart';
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

/// One attribute spec: (oid last arc, value tag, value bytes).
typedef _Spec = (BigInt, BigInt, List<BigInt>);

Uint8List _attribute(_Spec spec) {
  final oid = [0x55, 0x04, spec.$1.toInt() & 0x7f];
  final tag = spec.$2.toInt() == 0 ? 0x0c : 0x13;
  final value = [for (final b in spec.$3) b.toInt() & 0xff];
  return _der(0x30, [..._der(0x06, oid), ..._der(tag, value)]);
}

Uint8List _rdn(List<_Spec> specs) {
  final attrs = [for (final s in specs) _attribute(s)]
    ..sort((a, b) => _hex(a).compareTo(_hex(b)));
  return _der(0x31, [for (final a in attrs) ...a]);
}

Uint8List _name(List<List<_Spec>> rdns) =>
    _der(0x30, [for (final r in rdns) ..._rdn(r)]);

X509Name _decode(Uint8List encoded) {
  final decoder = Asn1Decoder();
  return decodeX509Name(decoder, decoder.decodeExact(encoded));
}

bool _bytesEqual(Uint8List a, Uint8List b) {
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

bool _exactValue(
        X509AttributeTypeAndValue left, X509AttributeTypeAndValue right) =>
    _bytesEqual(left.value.encoded, right.value.encoded);

/// Independent model: per-RDN multiset equality via sorting.
/// Sorting is a total order, so sorted-sequence equality holds
/// exactly for equal multisets — a genuinely different
/// algorithm from the bitmask search.
bool _model(X509Name left, X509Name right) {
  if (left.rdnCount != right.rdnCount) {
    return false;
  }
  final leftRdns = left.rdns().toList();
  final rightRdns = right.rdns().toList();
  for (var i = 0; i < leftRdns.length; i++) {
    final l = [
      for (final a in leftRdns[i].iter())
        '${_hex(a.attributeType.encoded)}:${_hex(a.value.encoded)}'
    ]..sort();
    final r = [
      for (final a in rightRdns[i].iter())
        '${_hex(a.attributeType.encoded)}:${_hex(a.value.encoded)}'
    ]..sort();
    if (l.toString() != r.toString()) {
      return false;
    }
  }
  return true;
}

Gen<_Spec> _spec() => Gen.tuple3(
      Gen.integer(_b(0), _b(9)),
      Gen.integer(_b(0), _b(1)),
      Gen.list(1, 3, Gen.integer(_b(0x41), _b(0x43))),
    );

void main() {
  group('properties', () {
    test('comparison agrees with multiset equality', () {
      final gen = Gen.tuple2(
        Gen.list(0, 3, Gen.list(1, 4, _spec())),
        Gen.list(0, 3, Gen.list(1, 4, _spec())),
      );
      _check(
        'multiset-agreement',
        // No explicit type argument: nested record type
        // arguments confuse the generic-invocation parser.
        checkProperty(
          _b(12301),
          PbtOptions(numTests: 300, seed: _b(12301)),
          (rng) => gen.sample(rng),
          (t) {
            final left = _decode(_name(t.$1));
            final right = _decode(_name(t.$2));
            return compareX509NamesBy(left, right, _exactValue) ==
                _model(left, right);
          },
        ),
      );
    });

    test('comparison is symmetric', () {
      final gen = Gen.tuple2(
        Gen.list(0, 3, Gen.list(1, 4, _spec())),
        Gen.list(0, 3, Gen.list(1, 4, _spec())),
      );
      _check(
        'symmetry',
        // No explicit type argument: see above.
        checkProperty(
          _b(12302),
          PbtOptions(numTests: 300, seed: _b(12302)),
          (rng) => gen.sample(rng),
          (t) {
            final left = _decode(_name(t.$1));
            final right = _decode(_name(t.$2));
            return compareX509NamesBy(left, right, _exactValue) ==
                compareX509NamesBy(right, left, _exactValue);
          },
        ),
      );
    });

    test('comparison is reflexive', () {
      final gen = Gen.list(0, 3, Gen.list(1, 4, _spec()));
      _check(
        'reflexivity',
        checkProperty(
          _b(12303),
          PbtOptions(numTests: 300, seed: _b(12303)),
          (rng) => gen.sample(rng),
          (specs) {
            final name = _decode(_name(specs));
            return compareX509NamesBy(name, name, _exactValue);
          },
        ),
      );
    });
  });
}
