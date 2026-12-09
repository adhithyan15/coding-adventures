/// Property tests for
/// `coding_adventures_x509_webpki_roots_snapshot`, using the
/// in-lane `pbt` package: anchor round-trips, concatenation,
/// truncation totality, and rendering shape — all with fixed
/// seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_webpki_roots_snapshot/x509_webpki_roots_snapshot.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

final Uint8List _magic =
    Uint8List.fromList('webpki-roots-canonical-v1\x00'.codeUnits);

void _writeU64(List<int> out, int value) {
  for (var i = 7; i >= 0; i--) {
    out.add((value >> (i * 8)) & 0xff);
  }
}

Uint8List _encodedAnchor(
  Uint8List subject,
  Uint8List key,
  Uint8List? constraints,
) {
  final out = <int>[..._magic];
  _writeU64(out, subject.length);
  out.addAll(subject);
  _writeU64(out, key.length);
  out.addAll(key);
  out.add(constraints == null ? 0 : 1);
  if (constraints != null) {
    _writeU64(out, constraints.length);
    out.addAll(constraints);
  }
  return Uint8List.fromList(out);
}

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

Gen<Uint8List> _nonEmptyBytes(int maxLen) =>
    Gen((rng) => Gen.bytes(1, maxLen).sample(rng));

Gen<(Uint8List, Uint8List, Uint8List?)> _anchorGen() => Gen((rng) {
      final useConstraints = Gen.boolean().sample(rng);
      return (
        _nonEmptyBytes(24).sample(rng),
        _nonEmptyBytes(24).sample(rng),
        useConstraints ? _nonEmptyBytes(24).sample(rng) : null,
      );
    });

void main() {
  group('properties', () {
    test('anchors round-trip through parse', () {
      _check(
        'round-trip',
        checkProperty<(Uint8List, Uint8List, Uint8List?)>(
          _b(13101),
          PbtOptions(numTests: 400, seed: _b(13101)),
          (rng) => _anchorGen().sample(rng),
          (t) {
            final encoded = _encodedAnchor(t.$1, t.$2, t.$3);
            final snapshot = TrustAnchorSnapshot.fromBytes(encoded, 1);
            try {
              snapshot.validate();
            } on TrustAnchorSnapshotError {
              return false;
            }
            final anchors = snapshot.iter().toList();
            if (anchors.length != 1) {
              return false;
            }
            final anchor = anchors[0];
            if (!_equal(anchor.subject, t.$1) ||
                !_equal(anchor.subjectPublicKeyInfo, t.$2)) {
              return false;
            }
            final expected = t.$3;
            final actual = anchor.nameConstraints;
            if (expected == null || actual == null) {
              return expected == null && actual == null;
            }
            return _equal(expected, actual);
          },
        ),
      );
    });

    test('concatenated anchors keep order and count', () {
      final gen = Gen.list(0, 5, _anchorGen());
      _check(
        'concatenation',
        checkProperty<List<(Uint8List, Uint8List, Uint8List?)>>(
          _b(13102),
          PbtOptions(numTests: 400, seed: _b(13102)),
          (rng) => gen.sample(rng),
          (fields) {
            final out = <int>[..._magic];
            for (final t in fields) {
              final one = _encodedAnchor(t.$1, t.$2, t.$3);
              out.addAll(one.sublist(_magic.length));
            }
            final encoded = Uint8List.fromList(out);
            final snapshot =
                TrustAnchorSnapshot.fromBytes(encoded, fields.length);
            try {
              snapshot.validate();
            } on TrustAnchorSnapshotError {
              return false;
            }
            final anchors = snapshot.iter().toList();
            if (anchors.length != fields.length) {
              return false;
            }
            for (var i = 0; i < fields.length; i++) {
              if (!_equal(anchors[i].subject, fields[i].$1) ||
                  !_equal(
                    anchors[i].subjectPublicKeyInfo,
                    fields[i].$2,
                  )) {
                return false;
              }
              final expected = fields[i].$3;
              final actual = anchors[i].nameConstraints;
              if (expected == null || actual == null) {
                if (expected != null || actual != null) {
                  return false;
                }
              } else if (!_equal(expected, actual)) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('truncation only ever throws the lane error', () {
      final gen = Gen.tuple2(
        _anchorGen(),
        Gen.integer(_b(0), _b(200)),
      );
      _check(
        'truncation totality',
        checkProperty<((Uint8List, Uint8List, Uint8List?), BigInt)>(
          _b(13103),
          PbtOptions(numTests: 400, seed: _b(13103)),
          (rng) => gen.sample(rng),
          (t) {
            final fields = t.$1;
            final encoded = _encodedAnchor(fields.$1, fields.$2, fields.$3);
            final cut = t.$2.toInt() % (encoded.length + 1);
            final truncated = encoded.sublist(0, cut);
            final snapshot = TrustAnchorSnapshot.fromBytes(truncated, 1);
            try {
              snapshot.validate();
              // Only the uncut snapshot validates.
              return cut == encoded.length;
            } on TrustAnchorSnapshotError {
              return cut != encoded.length;
            }
          },
        ),
      );
    });

    test('error renderings embed kind and offset', () {
      final debugs = [
        'InvalidMagic',
        'Truncated',
        'LengthOverflow',
        'EmptySubject',
        'EmptySubjectPublicKeyInfo',
        'InvalidNameConstraintsFlag',
        'EmptyNameConstraints',
        'RootCountMismatch',
      ];
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(7)),
        Gen.integer(_b(0), _b(100000)),
      );
      _check(
        'rendering shape',
        checkProperty<(BigInt, BigInt)>(
          _b(13104),
          PbtOptions(numTests: 400, seed: _b(13104)),
          (rng) => gen.sample(rng),
          (t) {
            final kind = TrustAnchorSnapshotErrorKind.values[t.$1.toInt()];
            final offset = t.$2.toInt();
            final error = TrustAnchorSnapshotError(kind, offset);
            return '$error' ==
                'trust-anchor snapshot error ${debugs[t.$1.toInt()]} '
                    'at byte $offset';
          },
        ),
      );
    });
  });
}
