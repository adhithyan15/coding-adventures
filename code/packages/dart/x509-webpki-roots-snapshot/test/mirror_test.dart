/// Mirror tests for
/// `coding_adventures_x509_webpki_roots_snapshot`: every
/// reference test transcribed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_sha256/coding_adventures_sha256.dart';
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

TrustAnchorSnapshotErrorKind _kindOf(
  Uint8List encoded,
  int expectedCount,
) {
  try {
    TrustAnchorSnapshot.fromBytes(encoded, expectedCount).validate();
  } on TrustAnchorSnapshotError catch (error) {
    return error.kind;
  }
  fail('expected a snapshot error');
}

void main() {
  group('mirrors', () {
    test('pins reviewed provenance count and root set digest', () {
      expect(upstreamRelease, '1.0.9');
      expect(upstreamTag, 'v/1.0.9');
      expect(upstreamCommit, '0a553dbc8b3f18ea05c4f881cffa3f2d005d0d30');
      expect(
        cratesIoArchiveSha256,
        '7dcd9d09a39985f5344844e66b0c530a33843579125f23e21e9f0f220850f22a',
      );
      expect(reviewedRootCount, 121);

      final snapshot = reviewedWebpkiRoots();
      expect(sha256Hex(snapshot.encoded), rootSetSha256);
      expect(
        rootSetSha256,
        '0aa729fbb339061e8aad2e49fefd83674cd6b2e45eeb586c0d456cf33b70dc01',
      );
      expect(snapshot.validate, returnsNormally);
      for (final pinnedValue in [
        upstreamRelease,
        upstreamTag,
        upstreamCommit,
        cratesIoArchiveSha256,
        rootSetSha256,
      ]) {
        expect(snapshotMetadataJson.contains(pinnedValue), isTrue);
      }
    });

    test('exposes only borrowed anchor fields and preserves order', () {
      final anchors = reviewedWebpkiRoots().iter().toList();
      expect(anchors, hasLength(reviewedRootCount));
      expect(
        anchors[0].subject,
        Uint8List.fromList([
          0x31, 0x0b, 0x30, 0x09, 0x06, 0x03, 0x55, 0x04, 0x06, 0x13, 0x02,
          0x55, 0x53, // US
          0x31, 0x17, 0x30, 0x15, 0x06, 0x03, 0x55, 0x04, 0x0a, 0x13, 0x0e,
          ...'DigiCert, Inc.'.codeUnits,
          0x31, 0x26, 0x30, 0x24, 0x06, 0x03, 0x55, 0x04, 0x03, 0x13, 0x1d,
          ...'DigiCert TLS ECC P384 Root G5'.codeUnits,
        ]),
      );
      expect(
        anchors.every((anchor) => anchor.subjectPublicKeyInfo.isNotEmpty),
        isTrue,
      );
      expect(
        anchors.where((anchor) => anchor.nameConstraints != null),
        hasLength(1),
      );
    });

    test('parses a minimal canonical snapshot', () {
      final encoded = _encodedAnchor(
        'subject'.codeUnits,
        'key'.codeUnits,
        'constraints'.codeUnits,
      );
      final snapshot = TrustAnchorSnapshot.fromBytes(encoded, 1);
      expect(snapshot.expectedCount, 1);
      expect(snapshot.validate, returnsNormally);
      final anchor = snapshot.iter().first;
      expect(anchor.subject, Uint8List.fromList('subject'.codeUnits));
      expect(
        anchor.subjectPublicKeyInfo,
        Uint8List.fromList('key'.codeUnits),
      );
      expect(
        anchor.nameConstraints,
        Uint8List.fromList('constraints'.codeUnits),
      );
    });

    test('rejects invalid magic truncation and count drift', () {
      final invalidMagic = TrustAnchorSnapshot.fromBytes(
        Uint8List.fromList('not-a-snapshot'.codeUnits),
        0,
      );
      expect(
        _kindOf(invalidMagic.encoded, 0),
        TrustAnchorSnapshotErrorKind.invalidMagic,
      );
      final invalidMagicIter = invalidMagic.iter().iterator;
      expect(
        invalidMagicIter.moveNext,
        throwsA(
          isA<TrustAnchorSnapshotError>().having(
            (e) => e.kind,
            'kind',
            TrustAnchorSnapshotErrorKind.invalidMagic,
          ),
        ),
      );
      expect(invalidMagicIter.moveNext(), isFalse);

      final truncated = Uint8List.fromList(_magic);
      expect(
        _kindOf(truncated, 1),
        TrustAnchorSnapshotErrorKind.rootCountMismatch,
      );

      final missingValue = [..._magic];
      _writeU64(missingValue, 0, 4);
      missingValue.addAll('ab'.codeUnits);
      expect(
        _kindOf(Uint8List.fromList(missingValue), 1),
        TrustAnchorSnapshotErrorKind.truncated,
      );

      final missingLength = [..._magic, 0];
      expect(
        _kindOf(Uint8List.fromList(missingLength), 1),
        TrustAnchorSnapshotErrorKind.truncated,
      );

      final overflowingLength = [..._magic];
      _writeU64(overflowingLength, 0xffffffff, 0xffffffff);
      expect(
        _kindOf(Uint8List.fromList(overflowingLength), 1),
        TrustAnchorSnapshotErrorKind.lengthOverflow,
      );

      final valid = _encodedAnchor(
        'subject'.codeUnits,
        'key'.codeUnits,
        null,
      );
      expect(
        _kindOf(valid, 2),
        TrustAnchorSnapshotErrorKind.rootCountMismatch,
      );
    });

    test('rejects truncation at each anchor field boundary', () {
      final complete = _encodedAnchor(
        'subject'.codeUnits,
        'key'.codeUnits,
        'constraints'.codeUnits,
      );
      final subjectLen = 'subject'.length;
      final keyLen = 'key'.length;
      final boundaries = [
        _magic.length + 8 + subjectLen,
        _magic.length + 8 + subjectLen + 8 + keyLen,
        _magic.length + 8 + subjectLen + 8 + keyLen + 1,
        complete.length - 1,
      ];
      for (final boundary in boundaries) {
        final truncated = complete.sublist(0, boundary);
        expect(
          _kindOf(truncated, 1),
          TrustAnchorSnapshotErrorKind.truncated,
        );
      }
    });

    test('rejects empty fields and invalid constraint flags', () {
      final emptySubject = _encodedAnchor([], 'key'.codeUnits, null);
      expect(
        _kindOf(emptySubject, 1),
        TrustAnchorSnapshotErrorKind.emptySubject,
      );

      final emptyKey = _encodedAnchor('subject'.codeUnits, [], null);
      expect(
        _kindOf(emptyKey, 1),
        TrustAnchorSnapshotErrorKind.emptySubjectPublicKeyInfo,
      );

      final emptyConstraints = _encodedAnchor(
        'subject'.codeUnits,
        'key'.codeUnits,
        [],
      );
      expect(
        _kindOf(emptyConstraints, 1),
        TrustAnchorSnapshotErrorKind.emptyNameConstraints,
      );

      final invalidFlag = _encodedAnchor(
        'subject'.codeUnits,
        'key'.codeUnits,
        null,
      );
      invalidFlag[invalidFlag.length - 1] = 2;
      expect(
        _kindOf(invalidFlag, 1),
        TrustAnchorSnapshotErrorKind.invalidNameConstraintsFlag,
      );
    });

    test('errors retain only kind and local offset', () {
      final invalidFlag = _encodedAnchor(
        'subject'.codeUnits,
        'key'.codeUnits,
        null,
      );
      invalidFlag[invalidFlag.length - 1] = 2;
      try {
        TrustAnchorSnapshot.fromBytes(invalidFlag, 1).validate();
        fail('expected an error');
      } on TrustAnchorSnapshotError catch (error) {
        expect(
          error.kind,
          TrustAnchorSnapshotErrorKind.invalidNameConstraintsFlag,
        );
        expect(error.offset, invalidFlag.length - 1);
        expect(error.toString().contains('subject'), isFalse);
      }
    });
  });
}
