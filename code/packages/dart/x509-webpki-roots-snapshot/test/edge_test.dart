/// Edge tests for
/// `coding_adventures_x509_webpki_roots_snapshot`: exact
/// renderings, equality, u64 length bands, magic
/// boundaries, borrow aliasing, and error offsets.
library;

import 'dart:typed_data';

import 'package:coding_adventures_x509_webpki_roots_snapshot/x509_webpki_roots_snapshot.dart';
import 'package:test/test.dart';

final Uint8List _magic =
    Uint8List.fromList('webpki-roots-canonical-v1\x00'.codeUnits);

void _writeU64(List<int> out, int hi, int lo) {
  for (final v in [hi, lo]) {
    out.addAll(
      [(v >> 24) & 0xff, (v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff],
    );
  }
}

Uint8List _encodedAnchor(
  List<int> subject,
  List<int> key,
  List<int>? constraints,
) {
  final out = <int>[..._magic];
  _writeU64(out, 0, subject.length);
  out.addAll(subject);
  _writeU64(out, 0, key.length);
  out.addAll(key);
  out.add(constraints == null ? 0 : 1);
  if (constraints != null) {
    _writeU64(out, 0, constraints.length);
    out.addAll(constraints);
  }
  return Uint8List.fromList(out);
}

TrustAnchorSnapshotError _errorOf(Uint8List encoded, int expectedCount) {
  try {
    TrustAnchorSnapshot.fromBytes(encoded, expectedCount).validate();
  } on TrustAnchorSnapshotError catch (error) {
    return error;
  }
  fail('expected a snapshot error');
}

void main() {
  group('edges', () {
    test('error renderings carry kind and offset exactly', () {
      final cases = {
        TrustAnchorSnapshotErrorKind.invalidMagic: 'InvalidMagic',
        TrustAnchorSnapshotErrorKind.truncated: 'Truncated',
        TrustAnchorSnapshotErrorKind.lengthOverflow: 'LengthOverflow',
        TrustAnchorSnapshotErrorKind.emptySubject: 'EmptySubject',
        TrustAnchorSnapshotErrorKind.emptySubjectPublicKeyInfo:
            'EmptySubjectPublicKeyInfo',
        TrustAnchorSnapshotErrorKind.invalidNameConstraintsFlag:
            'InvalidNameConstraintsFlag',
        TrustAnchorSnapshotErrorKind.emptyNameConstraints:
            'EmptyNameConstraints',
        TrustAnchorSnapshotErrorKind.rootCountMismatch: 'RootCountMismatch',
      };
      cases.forEach((kind, debug) {
        final error = TrustAnchorSnapshotError(kind, 41);
        expect('$error', 'trust-anchor snapshot error $debug at byte 41');
      });
    });

    test('error equality compares kind and offset', () {
      const a = TrustAnchorSnapshotError(
        TrustAnchorSnapshotErrorKind.truncated,
        7,
      );
      const b = TrustAnchorSnapshotError(
        TrustAnchorSnapshotErrorKind.truncated,
        7,
      );
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a == 'not an error', isFalse);
      expect(
        a ==
            const TrustAnchorSnapshotError(
              TrustAnchorSnapshotErrorKind.invalidMagic,
              7,
            ),
        isFalse,
      );
      expect(
        a ==
            const TrustAnchorSnapshotError(
              TrustAnchorSnapshotErrorKind.truncated,
              8,
            ),
        isFalse,
      );
    });

    test('anchor equality compares borrowed contents', () {
      final bytes = _encodedAnchor(
        'subject'.codeUnits,
        'key'.codeUnits,
        'constraints'.codeUnits,
      );
      final a = TrustAnchorSnapshot.fromBytes(bytes, 1).iter().first;
      final b = TrustAnchorSnapshot.fromBytes(
        Uint8List.fromList(bytes),
        1,
      ).iter().first;
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a == 'not an anchor', isFalse);
      TrustAnchor parse(List<int> s, List<int> k, List<int>? c) =>
          TrustAnchorSnapshot.fromBytes(_encodedAnchor(s, k, c), 1)
              .iter()
              .first;
      expect(
        a == parse('other'.codeUnits, 'key'.codeUnits, 'constraints'.codeUnits),
        isFalse,
      );
      expect(
        a ==
            parse(
              'subjecz'.codeUnits,
              'key'.codeUnits,
              'constraints'.codeUnits,
            ),
        isFalse,
      );
      expect(
        a ==
            parse('subject'.codeUnits, 'other'.codeUnits,
                'constraints'.codeUnits),
        isFalse,
      );
      expect(
        a == parse('subject'.codeUnits, 'key'.codeUnits, 'other'.codeUnits),
        isFalse,
      );
      final noConstraints = parse('subject'.codeUnits, 'key'.codeUnits, null);
      expect(a == noConstraints, isFalse);
      expect(noConstraints == a, isFalse);
      final alsoBare = parse('subject'.codeUnits, 'key'.codeUnits, null);
      expect(noConstraints, alsoBare);
      expect(noConstraints.hashCode, alsoBare.hashCode);
    });

    test('u64 length bands split overflow from truncation', () {
      // takeBytes runs at offset 34 here (magic + one u64), so
      // LengthOverflow starts at L = 2^64 - 34.
      Uint8List withSubjectLength(int hi, int lo) {
        final out = <int>[..._magic];
        _writeU64(out, hi, lo);
        return Uint8List.fromList(out);
      }

      // Just below the overflow threshold: truncation.
      var error = _errorOf(withSubjectLength(0xffffffff, 0xffffffdd), 1);
      expect(error.kind, TrustAnchorSnapshotErrorKind.truncated);
      expect(error.offset, 34);
      // The threshold itself: 34 + (2^64 - 34) wraps past u64::MAX.
      error = _errorOf(withSubjectLength(0xffffffff, 0xffffffde), 1);
      expect(error.kind, TrustAnchorSnapshotErrorKind.lengthOverflow);
      expect(error.offset, 34);
      // u64::MAX overflows.
      error = _errorOf(withSubjectLength(0xffffffff, 0xffffffff), 1);
      expect(error.kind, TrustAnchorSnapshotErrorKind.lengthOverflow);
      // 2^63 fits the addition but exceeds every list: truncation.
      error = _errorOf(withSubjectLength(0x80000000, 0), 1);
      expect(error.kind, TrustAnchorSnapshotErrorKind.truncated);
      expect(error.offset, 34);
      // 2^63 - 1 is representable and still truncates.
      error = _errorOf(withSubjectLength(0x7fffffff, 0xffffffff), 1);
      expect(error.kind, TrustAnchorSnapshotErrorKind.truncated);
      // The key-length position behaves the same way.
      final keyOverflow = <int>[..._magic];
      _writeU64(keyOverflow, 0, 1);
      keyOverflow.add(0x61);
      _writeU64(keyOverflow, 0xffffffff, 0xffffffff);
      error = _errorOf(Uint8List.fromList(keyOverflow), 1);
      expect(error.kind, TrustAnchorSnapshotErrorKind.lengthOverflow);
      expect(error.offset, 43);
    });

    test('magic comparison rejects long and flipped inputs', () {
      // Longer than the magic but wrong: the byte mismatch arm.
      final longWrong = Uint8List.fromList([
        ...'not-a-snapshot-at-all-padded-out!!'.codeUnits,
      ]);
      expect(longWrong.length, greaterThan(_magic.length));
      expect(
        _errorOf(longWrong, 0).kind,
        TrustAnchorSnapshotErrorKind.invalidMagic,
      );
      // One flipped bit in an otherwise valid magic.
      for (final bit in [0, 7, 25]) {
        final flipped = Uint8List.fromList(_magic);
        flipped[bit] ^= 0x01;
        expect(
          _errorOf(flipped, 0).kind,
          TrustAnchorSnapshotErrorKind.invalidMagic,
        );
      }
      // Empty and magic-minus-one.
      expect(
        _errorOf(Uint8List(0), 0).kind,
        TrustAnchorSnapshotErrorKind.invalidMagic,
      );
      expect(
        _errorOf(Uint8List.fromList(_magic.sublist(0, 25)), 0).kind,
        TrustAnchorSnapshotErrorKind.invalidMagic,
      );
      // Exact magic with zero expected: valid and empty.
      final bare = TrustAnchorSnapshot.fromBytes(
        Uint8List.fromList(_magic),
        0,
      );
      expect(bare.validate, returnsNormally);
      expect(bare.iter(), isEmpty);
    });

    test('reviewed bytes are unpoisonable; borrows alias', () {
      final reviewed = reviewedWebpkiRoots();
      reviewed.encoded[0] = 0;
      // The next call is unaffected by the mutation above.
      expect(reviewedWebpkiRoots().validate, returnsNormally);
      expect(reviewed.expectedCount, reviewedRootCount);

      final bytes = _encodedAnchor(
        'subject'.codeUnits,
        'key'.codeUnits,
        null,
      );
      final snapshot = TrustAnchorSnapshot.fromBytes(bytes, 1);
      // The borrow aliases in both directions.
      bytes[_magic.length + 8] = 0x5a; // 'Z'
      expect(snapshot.encoded[_magic.length + 8], 0x5a);
      snapshot.encoded[_magic.length + 8] = 0x73; // 's'
      expect(bytes[_magic.length + 8], 0x73);
      expect(snapshot.validate, returnsNormally);
    });

    test('anchor field views alias the snapshot bytes', () {
      final bytes = _encodedAnchor(
        'subject'.codeUnits,
        'key'.codeUnits,
        'c'.codeUnits,
      );
      final snapshot = TrustAnchorSnapshot.fromBytes(bytes, 1);
      final anchor = snapshot.iter().first;
      anchor.subject[0] = 0x5a;
      expect(bytes[_magic.length + 8], 0x5a);
      bytes[_magic.length + 8] = 0x73;
      expect(anchor.subject[0], 0x73);
      expect(anchor.nameConstraints, hasLength(1));
    });

    test('metadata json keeps its exact envelope', () {
      expect(snapshotMetadataJson.length, 601);
      expect(
        snapshotMetadataJson.startsWith(
          '{\n  "format": "webpki-roots-canonical-v1",\n',
        ),
        isTrue,
      );
      expect(snapshotMetadataJson.endsWith('}\n'), isTrue);
      expect(
        snapshotMetadataJson.contains('"root_count": 121'),
        isTrue,
      );
    });

    test('multi-anchor snapshots keep order and count', () {
      final first = _encodedAnchor('a'.codeUnits, 'b'.codeUnits, null);
      final second = _encodedAnchor(
        'c'.codeUnits,
        'd'.codeUnits,
        'e'.codeUnits,
      );
      // Concatenate payloads under one magic.
      final both = Uint8List.fromList([
        ...first,
        ...second.sublist(_magic.length),
      ]);
      final snapshot = TrustAnchorSnapshot.fromBytes(both, 2);
      expect(snapshot.validate, returnsNormally);
      final anchors = snapshot.iter().toList();
      expect(anchors, hasLength(2));
      expect(anchors[0].subject, Uint8List.fromList('a'.codeUnits));
      expect(anchors[0].nameConstraints, isNull);
      expect(anchors[1].subject, Uint8List.fromList('c'.codeUnits));
      expect(
        anchors[1].nameConstraints,
        Uint8List.fromList('e'.codeUnits),
      );
      expect(_errorOf(both, 1).kind,
          TrustAnchorSnapshotErrorKind.rootCountMismatch);
      expect(_errorOf(both, 3).kind,
          TrustAnchorSnapshotErrorKind.rootCountMismatch);
      final mismatch = _errorOf(both, 3);
      expect(mismatch.offset, both.length);
    });

    test('every non-01 flag value is invalid', () {
      for (var flag = 2; flag < 256; flag++) {
        final bytes = _encodedAnchor(
          'subject'.codeUnits,
          'key'.codeUnits,
          null,
        );
        bytes[bytes.length - 1] = flag;
        final error = _errorOf(bytes, 1);
        expect(
          error.kind,
          TrustAnchorSnapshotErrorKind.invalidNameConstraintsFlag,
        );
        expect(error.offset, bytes.length - 1);
      }
    });

    test('truncation offsets point at the failed field', () {
      final complete = _encodedAnchor(
        'subject'.codeUnits,
        'key'.codeUnits,
        'constraints'.codeUnits,
      );
      Uint8List cut(int end) => complete.sublist(0, end);
      // Key length starts at 41.
      var error = _errorOf(cut(41), 1);
      expect(error.kind, TrustAnchorSnapshotErrorKind.truncated);
      expect(error.offset, 41);
      // Flag sits at 52.
      error = _errorOf(cut(52), 1);
      expect(error.kind, TrustAnchorSnapshotErrorKind.truncated);
      expect(error.offset, 52);
      // Constraints length starts at 53.
      error = _errorOf(cut(53), 1);
      expect(error.kind, TrustAnchorSnapshotErrorKind.truncated);
      expect(error.offset, 53);
      // Constraints bytes start at 61.
      error = _errorOf(cut(complete.length - 1), 1);
      expect(error.kind, TrustAnchorSnapshotErrorKind.truncated);
      expect(error.offset, 61);
      // Empty-field offsets point at the length word.
      error = _errorOf(_encodedAnchor([], 'key'.codeUnits, null), 1);
      expect(error.kind, TrustAnchorSnapshotErrorKind.emptySubject);
      expect(error.offset, _magic.length);
      error = _errorOf(_encodedAnchor('subject'.codeUnits, [], null), 1);
      expect(
        error.kind,
        TrustAnchorSnapshotErrorKind.emptySubjectPublicKeyInfo,
      );
      expect(error.offset, 41);
      error = _errorOf(
        _encodedAnchor('subject'.codeUnits, 'key'.codeUnits, []),
        1,
      );
      expect(
        error.kind,
        TrustAnchorSnapshotErrorKind.emptyNameConstraints,
      );
      expect(error.offset, 53);
    });

    test('trailing bytes after a valid anchor fail the parse', () {
      final bytes = _encodedAnchor(
        'subject'.codeUnits,
        'key'.codeUnits,
        null,
      );
      final trailed = Uint8List.fromList([...bytes, 0x00]);
      final error = _errorOf(trailed, 1);
      expect(error.kind, TrustAnchorSnapshotErrorKind.truncated);
      expect(error.offset, bytes.length);
    });
  });
}
